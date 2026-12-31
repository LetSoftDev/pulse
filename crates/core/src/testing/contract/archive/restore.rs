//! What an import writes ([`ArchiveRepo::restore`](crate::ports::ArchiveRepo::restore)).

use super::{
    RESTORED_AT, anna, changed_settings, choice, choices, every_conversation, import_of, plan,
    restored_draft,
};
use crate::model::{
    Category, CategorySource, ConversationKey, Fingerprint, JoinedAddress, OwnKey, PublicKey,
    Settings,
};
use crate::ports::{RestoreRows, Store};
use crate::testing::fixtures::{account, account_at, addr};
use crate::views::ChatListQuery;
use crate::{AccountId, CoreError};

/// Settings, accounts, contacts, choices and the draft with its
/// conversation are all there after one call; the draft has no reply
/// target and its conversation took its choice directly.
pub async fn restore_writes_everything_in_one_go(store: &dyn Store) {
    let account = account();
    let import = import_of(&account);
    store.restore(&import, RESTORED_AT).await.unwrap();

    assert_eq!(store.settings().await.unwrap(), changed_settings());
    assert_eq!(
        store.accounts().await.unwrap(),
        std::slice::from_ref(&account)
    );
    let contacts: Vec<_> = store
        .contacts("", 100)
        .await
        .unwrap()
        .into_iter()
        .map(|contact| (contact.address, contact.name))
        .collect();
    let expected: Vec<_> = import
        .contacts
        .iter()
        .map(|contact| (contact.address.clone(), contact.name.clone()))
        .collect();
    assert_eq!(contacts, expected);

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].title.as_deref(), Some("Quarterly plan"));
    let conversation = store.conversation(chats[0].conversation_id).await.unwrap();
    assert_eq!(conversation.key, plan());
    assert_eq!(conversation.category_source, CategorySource::Manual);
    assert_eq!(conversation.created_at, RESTORED_AT);
    assert_eq!(conversation.account_id, account.id);

    let draft = store.draft(conversation.id).await.unwrap().unwrap();
    let given = &import.drafts[0];
    assert_eq!(draft.account_id, account.id);
    assert_eq!(draft.body_text, given.body_text);
    assert_eq!(draft.bcc, given.bcc);
    assert_eq!(draft.attachments, given.attachments);
    assert_eq!(draft.reply_to, None);
    assert_eq!(draft.updated_at, RESTORED_AT);
    assert!(
        store
            .blobs_in_use()
            .await
            .unwrap()
            .contains(&given.attachments[0].blob)
    );

    assert_eq!(
        choices(store).await,
        [(anna(), Category::Newsletter), (plan(), Category::Chat)]
    );
}

/// With an account stored, even one being deleted, nothing is written.
pub async fn restore_into_a_pulse_with_accounts_is_refused(store: &dyn Store) {
    let existing = account_at("existing@pulse.example");
    store.insert_account(&existing).await.unwrap();
    let import = import_of(&account());

    let refused = store.restore(&import, RESTORED_AT).await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
    store.begin_account_deletion(existing.id).await.unwrap();
    let refused = store.restore(&import, RESTORED_AT).await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );

    assert_eq!(store.settings().await.unwrap(), Settings::default());
    assert!(store.accounts().await.unwrap().is_empty());
    assert!(store.contacts("", 100).await.unwrap().is_empty());
    assert!(every_conversation(store).await.is_empty());
}

/// Rows that contradict each other are refused before anything is
/// written: accounts sharing an address or an id, a choice or a draft of
/// an account not in the import, two drafts of one conversation, addresses
/// joined in a way they cannot be, or blocked one without the other.
pub async fn restore_refuses_inconsistent_rows(store: &dyn Store) {
    let owner = account();
    let stranger = AccountId::new();
    let mut broken: Vec<RestoreRows> = Vec::new();
    let mut same_address = import_of(&owner);
    same_address.accounts.push(account());
    broken.push(same_address);
    let mut same_alias = import_of(&owner);
    let mut second = account_at("second@pulse.example");
    second.aliases = vec![owner.address.clone()];
    same_alias.accounts.push(second);
    broken.push(same_alias);
    let mut same_id = import_of(&owner);
    same_id.accounts.push(account_at("second@pulse.example"));
    same_id.accounts[1].id = owner.id;
    broken.push(same_id);
    let mut stray_choice = import_of(&owner);
    stray_choice
        .choices
        .push(choice(stranger, anna(), Category::Chat));
    broken.push(stray_choice);
    let mut stray_draft = import_of(&owner);
    stray_draft
        .drafts
        .push(restored_draft(stranger, anna(), "Lost"));
    broken.push(stray_draft);
    let mut two_drafts = import_of(&owner);
    two_drafts
        .drafts
        .push(restored_draft(owner.id, plan(), "Second"));
    broken.push(two_drafts);
    let joined = |address: &str, main: &str| JoinedAddress {
        address: addr(address),
        main: addr(main),
    };
    let mut joined_twice = import_of(&owner);
    let again = joined("anna@home.example", "ben@pulse.example");
    joined_twice.joined.push(again);
    broken.push(joined_twice);
    let mut joined_in_a_row = import_of(&owner);
    let next = joined("ben@pulse.example", "anna@home.example");
    joined_in_a_row.joined.push(next);
    broken.push(joined_in_a_row);
    let mut chat_of_a_joined_one = import_of(&owner);
    // It has a choice.
    let to_ben = joined("anna@pulse.example", "ben@pulse.example");
    chat_of_a_joined_one.joined = vec![to_ben];
    broken.push(chat_of_a_joined_one);
    let mut blocked_apart = import_of(&owner);
    blocked_apart.blocked = vec![addr("anna@home.example")];
    broken.push(blocked_apart);

    for rows in &broken {
        let refused = store.restore(rows, RESTORED_AT).await;
        assert!(
            matches!(refused, Err(CoreError::Validation(_))),
            "{refused:?}"
        );
    }

    assert_eq!(store.settings().await.unwrap(), Settings::default());
    assert!(store.accounts().await.unwrap().is_empty());
    assert!(store.accounts_being_deleted().await.unwrap().is_empty());
    assert!(store.contacts("", 100).await.unwrap().is_empty());
    assert!(every_conversation(store).await.is_empty());
}

/// Only non-empty drafts get a conversation; choices for conversations
/// that do not exist wait as pending choices, and an empty draft is
/// dropped.
pub async fn restore_creates_conversations_only_for_drafts(store: &dyn Store) {
    let owner = account();
    let mut import = import_of(&owner);
    let mut empty = restored_draft(owner.id, anna(), "  ");
    empty.bcc.clear();
    empty.attachments.clear();
    import.drafts.push(empty);
    let marek = ConversationKey::Direct {
        peer: crate::testing::fixtures::addr("marek@pulse.example"),
    };
    import
        .choices
        .push(choice(owner.id, marek.clone(), Category::OtherMail));
    store.restore(&import, RESTORED_AT).await.unwrap();

    let all = every_conversation(store).await;
    assert_eq!(all.len(), 1);
    assert_eq!(store.conversation(all[0]).await.unwrap().key, plan());
    let rows = store.archive_rows().await.unwrap();
    assert_eq!(rows.drafts.len(), 1);
    assert_eq!(
        choices(store).await,
        [
            (anna(), Category::Newsletter),
            (marek, Category::OtherMail),
            (plan(), Category::Chat)
        ]
    );
}

/// The keys come with the accounts; a key of no account is refused.
pub async fn restore_brings_the_keys(store: &dyn Store) {
    let owner = account();
    let key = |account_id| OwnKey {
        account_id,
        public: PublicKey {
            bytes: b"key".to_vec(),
            fingerprint: Fingerprint::new("AB"),
        },
        created_at: RESTORED_AT,
    };
    let mut import = import_of(&owner);
    import.keys = vec![key(crate::AccountId::new())];
    let refused = store.restore(&import, RESTORED_AT).await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );

    import.keys = vec![key(owner.id)];
    store.restore(&import, RESTORED_AT).await.unwrap();

    assert_eq!(store.own_key(owner.id).await.unwrap(), Some(key(owner.id)));
}
