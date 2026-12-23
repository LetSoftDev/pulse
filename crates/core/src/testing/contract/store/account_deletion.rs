//! Account deletion cases of the [`Store`] contract: in batches, hidden
//! from the start (spec §3.1).

use super::drafts::{draft, queued};
use super::messages::with_attachment;
use super::setup;
use crate::model::{DownloadedBlob, OutboxState};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account_at, batch, incoming};
use crate::views::ChatListQuery;
use crate::{AccountId, BlobId, CoreError, Timestamp};

/// Five messages in batches of two: three steps, the last one also
/// deleting the account; the blobs of all steps are exactly the
/// account's, draft files included; the other account keeps its own.
pub async fn an_account_is_deleted_in_batches(store: &dyn Store) {
    let doomed = setup(store).await;
    let kept = account_at("second@pulse.example");
    store.insert_account(&kept).await.unwrap();
    let mut expected = Vec::new();
    let mut chat = None;
    for index in 0..5 {
        let attachment = with_attachment(store, &doomed, &format!("b{index}@pulse.example")).await;
        let blob = BlobId::new();
        store
            .set_attachment_blob(
                attachment,
                Some(DownloadedBlob { blob, bytes: 1 }),
                Timestamp::from_millis(1),
            )
            .await
            .unwrap();
        expected.push(blob);
        let message = store.attachment(attachment).await.unwrap().message_id;
        chat = Some(store.message(message).await.unwrap().conversation_id);
    }
    let saved = draft(&doomed, chat.unwrap(), "unsent", 1);
    store.save_draft(&saved).await.unwrap();
    expected.push(saved.attachments[0].blob);
    let other = with_attachment(store, &kept, "k1@pulse.example").await;

    assert_eq!(store.begin_account_deletion(doomed.id).await.unwrap(), 5);
    let mut blobs = Vec::new();
    let mut remaining = Vec::new();
    loop {
        let step = store.delete_account_batch(doomed.id, 2).await.unwrap();
        blobs.extend(step.blobs);
        remaining.push(step.remaining);
        if step.done {
            break;
        }
    }

    assert_eq!(remaining, vec![3, 1, 0]);
    blobs.sort();
    expected.sort();
    assert_eq!(blobs, expected);
    assert!(matches!(
        store.account(doomed.id).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.delete_account_batch(doomed.id, 2).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(store.accounts_being_deleted().await.unwrap().is_empty());
    assert_eq!(store.accounts().await.unwrap(), vec![kept]);
    assert!(store.attachment(other).await.is_ok());
}

/// From `begin` on, the account is left out of the account list and the
/// chat list but can still be read, and is listed as being deleted;
/// beginning again is fine. Other accounts are not affected.
pub async fn an_account_being_deleted_is_hidden(store: &dyn Store) {
    let doomed = setup(store).await;
    let kept = account_at("second@pulse.example");
    store.insert_account(&kept).await.unwrap();
    let doomed_chat = store
        .ingest(&batch(
            &doomed,
            vec![incoming(
                "h1@pulse.example",
                "anna@pulse.example",
                &[OWNER],
                1_000,
            )],
            None,
        ))
        .await
        .unwrap()
        .conversations[0];
    let kept_chat = store
        .ingest(&batch(
            &kept,
            vec![incoming(
                "h2@pulse.example",
                "anna@pulse.example",
                &["second@pulse.example"],
                1_000,
            )],
            None,
        ))
        .await
        .unwrap()
        .conversations[0];
    let category = store.conversation(doomed_chat).await.unwrap().category;

    store.begin_account_deletion(doomed.id).await.unwrap();

    assert_eq!(store.accounts().await.unwrap(), vec![kept.clone()]);
    assert_eq!(store.account(doomed.id).await.unwrap(), doomed);
    let listed: Vec<_> = store
        .chat_list(&ChatListQuery::new(category))
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.conversation_id)
        .collect();
    assert_eq!(listed, vec![kept_chat]);
    assert_eq!(
        store.accounts_being_deleted().await.unwrap(),
        vec![doomed.id]
    );
    assert_eq!(store.begin_account_deletion(doomed.id).await.unwrap(), 1);
}

/// `begin` refuses while a send is running, changing nothing; once the
/// attempt is over it begins.
pub async fn deletion_is_refused_while_a_send_is_running(store: &dyn Store) {
    let account = setup(store).await;
    let mut job = queued(store, &account, "r1@pulse.example", 1_000).await;
    job.start_sending().unwrap();
    store.save_job(&job, OutboxState::Queued).await.unwrap();

    assert!(matches!(
        store.begin_account_deletion(account.id).await,
        Err(CoreError::Validation(_))
    ));
    assert_eq!(store.accounts().await.unwrap(), vec![account.clone()]);
    assert!(store.accounts_being_deleted().await.unwrap().is_empty());

    job.release(Timestamp::from_millis(9_000), "offline".into())
        .unwrap();
    store.save_job(&job, OutboxState::Sending).await.unwrap();
    assert_eq!(store.begin_account_deletion(account.id).await.unwrap(), 1);
}

/// A batch needs a begun deletion and a limit; a missing account is
/// `NotFound`.
pub async fn a_batch_without_begin_is_refused(store: &dyn Store) {
    let account = setup(store).await;
    assert!(matches!(
        store.delete_account_batch(account.id, 10).await,
        Err(CoreError::Validation(_))
    ));
    store.begin_account_deletion(account.id).await.unwrap();
    assert!(matches!(
        store.delete_account_batch(account.id, 0).await,
        Err(CoreError::Validation(_))
    ));
    let missing = AccountId::new();
    assert!(matches!(
        store.begin_account_deletion(missing).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.delete_account_batch(missing, 10).await,
        Err(CoreError::NotFound(_))
    ));
}
