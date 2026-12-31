//! What an export reads ([`ArchiveRepo::archive_rows`](crate::ports::ArchiveRepo::archive_rows)).

use super::{RESTORED_AT, changed_settings, choice, choices, import_of, plan, restored_draft};
use crate::model::{Category, ConversationKey, Draft, Lock, PendingChoice};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account, account_at, addr, batch, incoming, mailbox};

/// An untouched conversation and one that is only archived are left out
/// (archived flags are not exported); a manual category and a draft are
/// in, with the key and title of the draft's conversation; the settings,
/// the account and every contact come along.
pub async fn archive_rows_lists_only_what_the_user_changed(store: &dyn Store) {
    let account = account();
    store.insert_account(&account).await.unwrap();
    store.save_settings(&changed_settings()).await.unwrap();
    let mut ids = Vec::new();
    for (index, peer) in ["bob", "carl", "dana", "eve"].iter().enumerate() {
        let from = format!("{peer}@pulse.example");
        let message = incoming(&format!("m{index}@pulse.example"), &from, &[OWNER], 1_000);
        let outcome = store
            .ingest(&batch(&account, vec![message], None))
            .await
            .unwrap();
        ids.push(outcome.conversations[0]);
    }
    store
        .set_category(ids[1], Some(Category::Newsletter))
        .await
        .unwrap();
    store.set_archived(ids[2], true).await.unwrap();
    let draft = Draft {
        conversation_id: ids[3],
        account_id: account.id,
        body_text: "Unsent".into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: Vec::new(),
        updated_at: RESTORED_AT,
        from: None,
        to: None,
        unsigned: false,
    };
    store.save_draft(&draft).await.unwrap();

    let rows = store.archive_rows().await.unwrap();

    assert_eq!(rows.settings, changed_settings());
    assert_eq!(rows.accounts, std::slice::from_ref(&account));
    assert_eq!(rows.contacts, store.contacts("", 100).await.unwrap());
    assert_eq!(rows.contacts.len(), 4);
    let carl = ConversationKey::Direct {
        peer: addr("carl@pulse.example"),
    };
    assert_eq!(
        rows.choices,
        [choice(account.id, carl, Category::Newsletter)]
    );
    assert_eq!(rows.drafts.len(), 1);
    let eve = store.conversation(ids[3]).await.unwrap();
    assert_eq!(rows.drafts[0].key, eve.key);
    assert_eq!(rows.drafts[0].title, eve.title);
    assert_eq!(rows.drafts[0].draft, draft);
}

/// A pinned, muted or locked conversation is in, with no category of its
/// own.
pub async fn archive_rows_keep_pinned_and_muted_chats(store: &dyn Store) {
    let account = account();
    store.insert_account(&account).await.unwrap();
    let peer = mailbox("bob@pulse.example", None);
    let chat = store
        .open_direct(account.id, &peer, RESTORED_AT)
        .await
        .unwrap();
    store.set_pinned(chat.id, true).await.unwrap();
    store.set_muted(chat.id, true).await.unwrap();
    store.set_lock(chat.id, Lock::Closed).await.unwrap();
    let set = PendingChoice {
        account_id: account.id,
        key: chat.key,
        category: None,
        pinned: true,
        muted: true,
        reminder: None,
        lock: Some(Lock::Closed),
    };
    assert_eq!(store.archive_rows().await.unwrap().choices, [set]);
}

/// An account being deleted is left out with its choices (applied and
/// pending) and drafts; the other account's stay.
pub async fn archive_rows_leave_out_accounts_being_deleted(store: &dyn Store) {
    let kept = account();
    let doomed = account_at("second@pulse.example");
    let mut rows = import_of(&kept);
    rows.accounts.push(doomed.clone());
    rows.choices
        .push(choice(doomed.id, super::anna(), Category::Chat));
    rows.drafts
        .push(restored_draft(doomed.id, plan(), "Doomed"));
    store.restore(&rows, RESTORED_AT).await.unwrap();

    store.begin_account_deletion(doomed.id).await.unwrap();
    let read = store.archive_rows().await.unwrap();

    assert_eq!(read.accounts, std::slice::from_ref(&kept));
    assert!(read.choices.iter().all(|c| c.account_id == kept.id));
    assert_eq!(read.drafts.len(), 1);
    assert_eq!(read.drafts[0].draft.account_id, kept.id);
    assert_eq!(
        choices(store).await,
        [
            (super::anna(), Category::Newsletter),
            (plan(), Category::Chat)
        ]
    );
}
