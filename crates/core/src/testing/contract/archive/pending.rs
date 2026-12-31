//! Pending choices: what an import restored takes effect when its
//! conversation is created, by sync or by opening the chat, and is used
//! up then.

use super::{RESTORED_AT, anna, choices, import_of, plan, restored};
use crate::model::{Category, CategorySource, Lock, PendingChoice, Reminder, Template};
use crate::ports::{RestoreRows, Store};
use crate::testing::fixtures::{OWNER, account, addr, batch, incoming, mailbox};
use crate::{TemplateId, Timestamp};

/// Sync creates Anna's chat: it is a newsletter by the user's hand, stays
/// one with more mail, and once the user resets it the choice is gone
/// (it was used up, not applied again).
pub async fn a_pending_choice_applies_when_sync_creates_the_conversation(store: &dyn Store) {
    let account = restored(store).await;
    let first = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let id = store
        .ingest(&batch(&account, vec![first], None))
        .await
        .unwrap()
        .conversations[0];

    let conversation = store.conversation(id).await.unwrap();
    assert_eq!(conversation.key, anna());
    assert_eq!(conversation.category, Category::Newsletter);
    assert_eq!(conversation.category_source, CategorySource::Manual);
    let second = incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    store
        .ingest(&batch(&account, vec![second], None))
        .await
        .unwrap();
    assert_eq!(
        store.conversation(id).await.unwrap().category,
        Category::Newsletter
    );
    assert_eq!(
        choices(store).await,
        [(anna(), Category::Newsletter), (plan(), Category::Chat)]
    );

    store.set_category(id, None).await.unwrap();
    assert_eq!(
        store.conversation(id).await.unwrap().category,
        Category::Chat
    );
    assert_eq!(choices(store).await, [(plan(), Category::Chat)]);
}

/// Opening Anna's chat (P11) creates it with the pending category; the
/// choice is used up.
pub async fn a_pending_choice_applies_when_a_chat_is_opened(store: &dyn Store) {
    let account = restored(store).await;
    let anna_mailbox = mailbox("anna@pulse.example", Some("Anna"));
    let now = Timestamp::from_millis(60_000);

    let opened = store
        .open_direct(account.id, &anna_mailbox, now)
        .await
        .unwrap();
    assert_eq!(opened.category, Category::Newsletter);
    assert_eq!(opened.category_source, CategorySource::Manual);
    let again = store
        .open_direct(account.id, &anna_mailbox, now)
        .await
        .unwrap();
    assert_eq!(again.id, opened.id);

    store.set_category(opened.id, None).await.unwrap();
    assert_eq!(
        store.conversation(opened.id).await.unwrap().category,
        Category::Chat
    );
    assert_eq!(choices(store).await, [(plan(), Category::Chat)]);
}

/// A pending reminder puts the new chat away; one overdue by then comes
/// back at once.
pub async fn a_pending_reminder_applies_to_the_new_chat(store: &dyn Store) {
    let account = account();
    let at = Timestamp::from_millis(RESTORED_AT.as_millis() - 1);
    let reminder = Reminder::new(at, Timestamp::from_millis(1));
    let choice = PendingChoice {
        account_id: account.id,
        key: anna(),
        category: None,
        pinned: false,
        muted: false,
        reminder: Some(reminder),
        lock: None,
    };
    let mut rows = import_of(&account);
    rows.choices = vec![choice.clone()];
    store.restore(&rows, RESTORED_AT).await.unwrap();
    assert_eq!(store.archive_rows().await.unwrap().choices, [choice]);

    let peer = mailbox("anna@pulse.example", None);
    let opened = store.open_direct(account.id, &peer, RESTORED_AT).await;
    let opened = opened.unwrap();
    assert!(opened.archived);
    assert_eq!(opened.reminder, Some(reminder));
    // Set on a chat, it is exported from there.
    assert_eq!(store.archive_rows().await.unwrap().choices.len(), 1);
    let back = store.bring_back_due(RESTORED_AT).await.unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].id, opened.id);
}

/// A reminder that came before the export is not repeated: the new chat
/// stands in its list, marked and still pinned.
pub async fn a_pending_reminder_that_came_only_marks_the_new_chat(store: &dyn Store) {
    let account = account();
    let at = Timestamp::from_millis;
    let reminder = Reminder {
        came_at: Some(at(700)),
        ..Reminder::new(at(500), at(1))
    };
    let choice = PendingChoice {
        account_id: account.id,
        key: anna(),
        category: None,
        pinned: true,
        muted: false,
        reminder: Some(reminder),
        lock: None,
    };
    let mut rows = import_of(&account);
    rows.choices = vec![choice];
    store.restore(&rows, RESTORED_AT).await.unwrap();
    let peer = mailbox("anna@pulse.example", None);
    let opened = store.open_direct(account.id, &peer, RESTORED_AT).await;
    let opened = opened.unwrap();
    assert!(!opened.archived && opened.pinned);
    assert_eq!(opened.reminder, Some(reminder));
    assert_eq!(store.bring_back_due(RESTORED_AT).await.unwrap(), []);
}

/// A pin and a mute without a category are pending like one: exported
/// again while they wait, and set on the new chat, which stays sorted
/// automatically.
pub async fn a_pending_pin_and_mute_apply_to_the_new_chat(store: &dyn Store) {
    let account = account();
    let choice = PendingChoice {
        account_id: account.id,
        key: anna(),
        category: None,
        pinned: true,
        muted: true,
        reminder: None,
        lock: None,
    };
    let mut rows = import_of(&account);
    rows.choices = vec![choice.clone()];
    store.restore(&rows, RESTORED_AT).await.unwrap();
    assert_eq!(store.archive_rows().await.unwrap().choices, [choice]);

    let opened = store
        .open_direct(
            account.id,
            &mailbox("anna@pulse.example", None),
            RESTORED_AT,
        )
        .await
        .unwrap();
    assert!(opened.pinned && opened.muted);
    assert_eq!(opened.category_source, CategorySource::Auto);
    store.set_pinned(opened.id, false).await.unwrap();
    store.set_muted(opened.id, false).await.unwrap();
    assert_eq!(store.archive_rows().await.unwrap().choices, []);
}

/// A closed lock comes back closed, or mail would go out in the clear.
/// Nothing else has to be set for it.
pub async fn a_pending_lock_applies_to_the_new_chat(store: &dyn Store) {
    let account = account();
    let choice = PendingChoice {
        account_id: account.id,
        key: anna(),
        category: None,
        pinned: false,
        muted: false,
        reminder: None,
        lock: Some(Lock::Closed),
    };
    let mut rows = import_of(&account);
    rows.choices = vec![choice.clone()];
    store.restore(&rows, RESTORED_AT).await.unwrap();
    let waiting = store.archive_rows().await.unwrap().choices;
    assert_eq!(waiting, std::slice::from_ref(&choice));

    let peer = mailbox("anna@pulse.example", None);
    let opened = store.open_direct(account.id, &peer, RESTORED_AT).await;

    assert_eq!(opened.unwrap().lock, Some(Lock::Closed));
    assert_eq!(store.archive_rows().await.unwrap().choices, [choice]);
}

/// A restored block is there before the mail: the sender's first message
/// makes a chat in the archive, and the export names the sender again.
pub async fn restored_blocks_hold_for_the_mail_to_come(store: &dyn Store) {
    // Blocked before the accounts were removed, and about to be the user's.
    store.block_sender(&addr(OWNER)).await.unwrap();
    let account = restored(store).await;
    let spam = incoming("s1@casino.example", "win@casino.example", &[OWNER], 1_000);
    let outcome = store.ingest(&batch(&account, vec![spam], None)).await;
    let chat = outcome.unwrap().conversations[0];
    assert!(store.conversation(chat).await.unwrap().archived);
    let blocked = store.archive_rows().await.unwrap().blocked;
    assert_eq!(blocked, import_of(&account).blocked);

    // The restored draft made its thread; the mail then says what it is.
    let to = [OWNER, "anna@pulse.example"];
    let mut in_thread = incoming("s2@casino.example", "win@casino.example", &to, 2_000);
    in_thread.references = vec!["plan@pulse.example".into()];
    let outcome = store.ingest(&batch(&account, vec![in_thread], None)).await;
    let thread = store.conversation(outcome.unwrap().conversations[0]).await;
    let thread = thread.unwrap();
    assert!(thread.key == plan() && thread.archived);
}

/// A restored person is one before the mail comes: whichever address writes
/// first, the chat is the one the choice waited for.
pub async fn restored_joins_hold_for_the_mail_to_come(store: &dyn Store) {
    let account = restored(store).await;
    let from_home = incoming("h1@home.example", "anna@home.example", &[OWNER], 1_000);
    let outcome = store.ingest(&batch(&account, vec![from_home], None)).await;
    let chat = outcome.unwrap().conversations[0];
    let chat = store.conversation(chat).await.unwrap();
    assert_eq!(chat.key, anna());
    assert_eq!(chat.category, Category::Newsletter);
    assert_eq!(chat.title.as_deref(), Some("Anna"));
    let joined = store.archive_rows().await.unwrap().joined;
    assert_eq!(joined, import_of(&account).joined);
    let confirmed = store.confirmed_senders().await.unwrap();
    assert_eq!(confirmed, import_of(&account).confirmed);
    assert_eq!(store.archive_rows().await.unwrap().confirmed, confirmed);
}

/// Restored templates stand beside those there are; one that is there already
/// stays as the user left it.
pub async fn restored_templates_replace_none(store: &dyn Store) {
    let account = account();
    let import = import_of(&account);
    let mine = Template {
        id: TemplateId::new(),
        name: "Address".into(),
        text: "1 Forest Street".into(),
    };
    let second = Template {
        id: TemplateId::new(),
        ..import.templates[0].clone()
    };
    let changed = Template {
        text: "Changed since".into(),
        ..second.clone()
    };
    store.save_template(&mine).await.unwrap();
    store.save_template(&changed).await.unwrap();
    let rows = RestoreRows {
        templates: vec![import.templates[0].clone(), second],
        ..import.clone()
    };
    store.restore(&rows, RESTORED_AT).await.unwrap();
    let mut expected = [mine, changed, import.templates[0].clone()];
    expected.sort_by_key(|template| template.id);
    let mut stored = store.templates().await.unwrap();
    stored.sort_by_key(|template| template.id);
    assert_eq!(stored, expected);
    let mut read = store.archive_rows().await.unwrap().templates;
    read.sort_by_key(|template| template.id);
    assert_eq!(read, expected);
}
