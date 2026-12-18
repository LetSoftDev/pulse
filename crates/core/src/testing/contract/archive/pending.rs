//! Pending choices: a restored category takes effect when its
//! conversation is created, by sync or by opening the chat, and is used
//! up then.

use super::{anna, choices, plan, restored};
use crate::Timestamp;
use crate::model::{Category, CategorySource};
use crate::ports::{ArchiveRepo, Store};
use crate::testing::fixtures::{OWNER, batch, incoming, mailbox};

/// Sync creates Anna's chat: it is a newsletter by the user's hand, stays
/// one with more mail, and once the user resets it the choice is gone
/// (it was used up, not applied again).
pub async fn a_pending_choice_applies_when_sync_creates_the_conversation(
    store: &(impl Store + ArchiveRepo),
) {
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
pub async fn a_pending_choice_applies_when_a_chat_is_opened(store: &(impl Store + ArchiveRepo)) {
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
