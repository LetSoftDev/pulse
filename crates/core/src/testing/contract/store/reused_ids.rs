//! Mail that carries the Message-ID of another message.

use super::setup;
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, batch, incoming};

/// The sender chooses the id, so whoever sends first must not be able to
/// hide someone else's mail behind it; its own copies are still one message.
pub async fn mail_that_reuses_an_id_is_not_hidden(store: &dyn Store) {
    let account = setup(store).await;
    let mut first = incoming("id@pulse.example", "x@other.example", &[OWNER], 1_000);
    first.body_text = "Nothing to see".into();
    let mut real = incoming("id@pulse.example", "anna@pulse.example", &[OWNER], 5_000);
    real.body_text = "The contract is signed".into();
    store
        .ingest(&batch(&account, vec![first], None))
        .await
        .unwrap();
    let outcome = store
        .ingest(&batch(&account, vec![real.clone()], None))
        .await
        .unwrap();
    assert_eq!((outcome.inserted.len(), outcome.duplicates), (1, 0));
    let shown = store.message(outcome.inserted[0]).await.unwrap();
    assert_eq!(shown.body_text, real.body_text);

    let again = store
        .ingest(&batch(&account, vec![real], None))
        .await
        .unwrap();
    assert_eq!((again.inserted.len(), again.duplicates), (0, 1));
}
