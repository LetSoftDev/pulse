//! Tests of [`DeleteService`] against the in-memory server and store.

use super::*;
use crate::events::CoreEvent;
use crate::model::{
    DownloadedBlob, FiledMessage, FolderRole, OutboxState, ProviderKind, SendOutcome,
};
use crate::ports::{ConversationRepo, MessageRepo, OutboxRepo, QueuedSend};
use crate::services::{SendRequest, SendService};
use crate::testing::fixtures::{account, account_at, batch, mailbox, reaction};
use crate::testing::server_fixture::{ServerFixture, with_file};
use crate::testing::{FakeMimeCodec, RecordingWorkers};
use crate::{Timestamp, testing::fixtures::OWNER};

pub(super) fn service(f: &ServerFixture) -> DeleteService {
    DeleteService::new(
        f.store.clone(),
        f.blobs.clone(),
        f.sessions.clone(),
        f.events.clone(),
    )
}

/// A fixture whose server has a `Trash`, its folder list stored.
pub(super) async fn with_trash() -> ServerFixture {
    let f = ServerFixture::new().await;
    f.server.add_folder(OWNER, "Trash", Some(FolderRole::Trash));
    f.save_folders().await;
    f
}

pub(super) fn mail(id: &str) -> Vec<u8> {
    with_file(id, b"file")
}

pub(super) async fn gone_here(f: &ServerFixture, id: MessageId) -> bool {
    matches!(f.store.message(id).await, Err(CoreError::NotFound(_)))
}

#[tokio::test]
async fn messages_go_to_trash_and_are_deleted_here() {
    let f = with_trash().await;
    let first = f.arrive(&mail("t1@pulse.example")).await;
    let second = f.arrive(&mail("t2@pulse.example")).await;
    let attachment = f.store.message(first).await.unwrap().attachments[0].id;
    let blob = f.blobs.put(b"file").await.unwrap();
    f.store
        .set_attachment_blob(
            attachment,
            Some(DownloadedBlob { blob, bytes: 4 }),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let chat = f.store.message(first).await.unwrap().conversation_id;
    let mut events = f.events.subscribe();

    service(&f)
        .delete_on_provider(&[first, second])
        .await
        .unwrap();

    assert_eq!(
        f.ids_on_server("Trash"),
        vec!["t1@pulse.example", "t2@pulse.example"]
    );
    assert!(f.ids_on_server("INBOX").is_empty());
    assert!(gone_here(&f, first).await && gone_here(&f, second).await);
    assert!(matches!(
        f.blobs.get(blob).await,
        Err(CoreError::NotFound(_))
    ));
    let published: Vec<CoreEvent> = std::iter::from_fn(|| events.try_recv()).collect();
    assert!(published.contains(&CoreEvent::ConversationsChanged {
        account: f.account.id
    }));
    assert!(published.contains(&CoreEvent::MessagesChanged { conversation: chat }));
    assert_eq!(
        f.store
            .conversation(chat)
            .await
            .unwrap()
            .stats
            .message_count,
        0
    );
}

/// The jobs of the messages are read in one call, not one per message.
#[tokio::test]
async fn the_send_check_reads_the_jobs_at_once() {
    let f = with_trash().await;
    let first = f.arrive(&mail("t1@pulse.example")).await;
    let second = f.arrive(&mail("t2@pulse.example")).await;

    service(&f)
        .delete_on_provider(&[first, second])
        .await
        .unwrap();

    assert_eq!(f.store.job_reads(), 0);
}

#[tokio::test]
async fn a_message_on_two_folders_leaves_both() {
    let f = with_trash().await;
    let raw = mail("t1@pulse.example");
    let inbox = f.deliver("INBOX", &raw);
    let sent = f.deliver("Sent", &raw);
    let message = f.store_whole(&raw, &[inbox, sent]).await;

    service(&f).delete_on_provider(&[message]).await.unwrap();

    assert!(f.ids_on_server("INBOX").is_empty());
    assert!(f.ids_on_server("Sent").is_empty());
    assert_eq!(f.ids_on_server("Trash").len(), 2);
    assert!(gone_here(&f, message).await);
}

#[tokio::test]
async fn gmail_moves_from_all_mail() {
    let mut gmail = account();
    gmail.provider = ProviderKind::Gmail;
    let f = ServerFixture::with_account(gmail).await;
    f.server
        .add_folder(OWNER, "[Gmail]/All Mail", Some(FolderRole::All));
    f.server
        .add_folder(OWNER, "[Gmail]/Trash", Some(FolderRole::Trash));
    f.save_folders().await;
    let raw = mail("g1@pulse.example");
    let all = f.deliver("[Gmail]/All Mail", &raw);
    let message = f.store_whole(&raw, &[all]).await;

    service(&f).delete_on_provider(&[message]).await.unwrap();

    assert_eq!(f.ids_on_server("[Gmail]/Trash"), vec!["g1@pulse.example"]);
    assert!(f.ids_on_server("[Gmail]/All Mail").is_empty());
}

#[tokio::test]
async fn a_send_that_may_be_out_blocks_the_delete() {
    let f = with_trash().await;
    let on_server = f.arrive(&mail("t1@pulse.example")).await;
    let chat = f
        .store
        .open_direct(
            f.account.id,
            &mailbox("ben@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap()
        .id;
    let send = SendService::new(
        f.store.clone(),
        f.blobs.clone(),
        f.writer.clone(),
        Arc::new(RecordingWorkers::new()),
        f.clock.clone(),
        f.events.clone(),
    );
    let job_id = send.send(request(chat)).await.unwrap();
    let mut job = f.store.outbox_job(job_id).await.unwrap();
    job.start_sending().unwrap();
    f.store.save_job(&job, OutboxState::Queued).await.unwrap();
    job.record_outcome(
        SendOutcome::Unknown("reset".into()),
        Timestamp::from_millis(2),
        ProviderKind::Generic,
    )
    .unwrap();
    f.store.save_job(&job, OutboxState::Sending).await.unwrap();

    let result = service(&f)
        .delete_on_provider(&[on_server, job.message_id])
        .await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert_eq!(f.ids_on_server("INBOX"), vec!["t1@pulse.example"]);
    assert!(f.ids_on_server("Trash").is_empty());
    assert!(!gone_here(&f, on_server).await);
    assert_eq!(f.sessions.runs(), 0, "nothing was sent to the server");
}

pub(super) fn request(chat: crate::ConversationId) -> SendRequest {
    SendRequest {
        conversation: chat,
        body_text: "Hello".into(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    }
}

#[tokio::test]
async fn a_message_not_on_the_server_yet_is_refused() {
    let f = with_trash().await;
    let chat = f
        .store
        .open_direct(
            f.account.id,
            &mailbox("ben@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap()
        .id;
    let send = SendService::new(
        f.store.clone(),
        f.blobs.clone(),
        f.writer.clone(),
        Arc::new(RecordingWorkers::new()),
        f.clock.clone(),
        f.events.clone(),
    );
    let job = send.send(request(chat)).await.unwrap();
    let message = f.store.outbox_job(job).await.unwrap().message_id;

    let result = service(&f).delete_on_provider(&[message]).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert!(!gone_here(&f, message).await);
}

#[tokio::test]
async fn no_trash_folder_means_no_delete() {
    let f = ServerFixture::new().await;
    f.save_folders().await;
    let message = f.arrive(&mail("t1@pulse.example")).await;

    let result = service(&f).delete_on_provider(&[message]).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert_eq!(f.ids_on_server("INBOX"), vec!["t1@pulse.example"]);
    assert!(!gone_here(&f, message).await);
}

#[tokio::test]
async fn messages_of_two_accounts_are_refused() {
    let f = with_trash().await;
    let mine = f.arrive(&mail("t1@pulse.example")).await;
    let other = account_at("second@pulse.example");
    crate::ports::AccountRepo::insert_account(f.store.as_ref(), &other)
        .await
        .unwrap();
    let theirs = f
        .store
        .ingest(&crate::testing::fixtures::batch(
            &other,
            vec![crate::testing::fixtures::incoming(
                "t2@pulse.example",
                "anna@pulse.example",
                &["second@pulse.example"],
                1_000,
            )],
            None,
        ))
        .await
        .unwrap()
        .inserted[0];

    let result = service(&f).delete_on_provider(&[mine, theirs]).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert_eq!(f.ids_on_server("INBOX"), vec!["t1@pulse.example"]);
}

#[tokio::test]
async fn a_failure_part_way_keeps_what_was_not_moved() {
    let f = with_trash().await;
    f.server.add_folder(OWNER, "Archive", None);
    let in_archive = mail("a1@pulse.example");
    let archived = f.deliver("Archive", &in_archive);
    let archived = f.store_whole(&in_archive, &[archived]).await;
    let inboxed = f.arrive(&mail("t1@pulse.example")).await;
    f.server.refuse_move(OWNER, "INBOX");

    let result = service(&f).delete_on_provider(&[archived, inboxed]).await;

    assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
    assert_eq!(f.ids_on_server("Trash"), vec!["a1@pulse.example"]);
    assert!(gone_here(&f, archived).await, "what moved is deleted here");
    assert!(!gone_here(&f, inboxed).await, "what did not move stays");
}

#[tokio::test]
async fn the_trash_fallback_name_is_used() {
    let f = ServerFixture::new().await;
    f.server.add_folder(OWNER, "Deleted Items", None);
    f.save_folders().await;
    let message = f.arrive(&mail("t1@pulse.example")).await;

    service(&f).delete_on_provider(&[message]).await.unwrap();

    assert_eq!(f.ids_on_server("Deleted Items"), vec!["t1@pulse.example"]);
}

/// Without their message, the mails of the reactions to it would show up in
/// the chat as messages. One that did not go out yet stays the user's.
#[tokio::test]
async fn the_reactions_to_a_message_go_with_it() {
    let f = with_trash().await;
    let message = f.arrive(&mail("t1@pulse.example")).await;
    let put = |id: &str| {
        let mail = FakeMimeCodec::mail(id, "anna@pulse.example", &[OWNER], 2_000);
        [
            b"In-Reply-To: <t1@pulse.example>\r\nReaction: \xF0\x9F\x91\x8D\r\n".as_slice(),
            &mail,
        ]
        .concat()
    };
    let there = f.arrive(&put("r1@pulse.example")).await;
    let anna = "anna@pulse.example";
    let local = reaction("r2@x", anna, &[OWNER], "t1@pulse.example", "👍", 3_000);
    let stored = f.store.ingest(&batch(&f.account, vec![local], None)).await;
    // Sent, say, and its copy not found yet.
    let local = stored.unwrap().inserted[0];
    let now = Timestamp::from_millis(4_000);
    let own = reaction("r3@x", OWNER, &[anna], "t1@pulse.example", "🎉", 4_000);
    let send = QueuedSend {
        account_id: f.account.id,
        message: FiledMessage::new(&f.account.own_addresses(), own),
        mime_blob: BlobId::new(),
        now,
        due: now,
        send_at: None,
        clears_draft: None,
        typed: None,
    };
    let waiting = f.store.enqueue(&send).await.unwrap().message_id;
    assert_eq!(f.store.reactions_to(&[message]).await.unwrap().len(), 3);

    service(&f).delete_on_provider(&[message]).await.unwrap();

    assert!(gone_here(&f, message).await && gone_here(&f, there).await);
    assert!(gone_here(&f, local).await && !gone_here(&f, waiting).await);
    let trash = f.ids_on_server("Trash");
    assert_eq!(trash, ["t1@pulse.example", "r1@pulse.example"]);
}
