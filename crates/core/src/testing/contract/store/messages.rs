//! Message paging cases of the [`Store`] contract.

use super::setup;
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, batch, incoming};
use crate::{ConversationId, MessageId};

/// Pages hold the newest messages before a given message, returned oldest
/// first. Messages sharing a date are never skipped (Date headers have
/// one-second resolution, so ties are common).
pub async fn messages_page_is_oldest_first_and_paginates(store: &dyn Store) {
    let account = setup(store).await;
    let messages = vec![
        incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000),
        incoming("a3@pulse.example", "anna@pulse.example", &[OWNER], 3_000),
        incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000),
        incoming("b2@pulse.example", "anna@pulse.example", &[OWNER], 2_000),
    ];
    let id = store
        .ingest(&batch(&account, messages, None))
        .await
        .unwrap()
        .conversations[0];

    let headers = |page: &[crate::model::Message]| {
        page.iter()
            .map(|m| m.message_id_header.clone())
            .collect::<Vec<_>>()
    };
    // Same date: storage (ingest) order decides, so a2 comes before b2.
    let newest = store.messages_page(id, None, 2).await.unwrap();
    assert_eq!(
        headers(&newest),
        vec!["b2@pulse.example", "a3@pulse.example"]
    );
    let older = store
        .messages_page(id, Some(newest[0].id), 2)
        .await
        .unwrap();
    assert_eq!(
        headers(&older),
        vec!["a1@pulse.example", "a2@pulse.example"],
        "the tie with b2 is kept"
    );
    let oldest = store.messages_page(id, Some(older[0].id), 2).await.unwrap();
    assert!(oldest.is_empty());

    assert!(
        store
            .messages_page(ConversationId::new(), None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .messages_page(id, Some(MessageId::new()), 10)
            .await
            .unwrap()
            .is_empty(),
        "unknown `before`"
    );
}
