//! Tests of [`AttachmentService`] against the in-memory server and store.

use super::*;
use crate::model::Settings;
use crate::ports::{BlobRefRepo, ConversationRepo, MessageRepo, SettingsRepo};
use crate::services::{SendRequest, SendService};
use crate::testing::server_fixture::{ServerFixture, mime_with_file, with_file};
use crate::testing::{FakeMimeCodec, RecordingWorkers};
use crate::{BlobId, ConversationId, Timestamp};

pub(super) fn service(f: &ServerFixture) -> AttachmentService {
    AttachmentService::new(
        f.store.clone(),
        f.blobs.clone(),
        Arc::new(FakeMimeCodec),
        f.sessions.clone(),
        f.reader.clone(),
        f.clock.clone(),
        f.events.clone(),
    )
}

/// A message with these `image/jpeg` files.
fn with_photos(message_id: &str, contents: &[&str]) -> Vec<u8> {
    use std::fmt::Write as _;
    let mut head = format!("From: anna@pulse.example\r\nMessage-ID: <{message_id}>\r\n");
    for (index, content) in contents.iter().enumerate() {
        let hex: String = content.bytes().map(|b| format!("{b:02x}")).collect();
        let _ = write!(head, "Attachment: image/jpeg {hex} {index}.jpg\r\n");
    }
    head.push_str("\r\nLook");
    head.into_bytes()
}

/// The first attachment of the stored message `id`.
async fn first_attachment(f: &ServerFixture, id: crate::MessageId) -> Attachment {
    f.store.message(id).await.unwrap().attachments[0].clone()
}

#[tokio::test]
async fn a_downloaded_attachment_is_stored_and_its_blob_recorded() {
    let f = ServerFixture::new().await;
    let message = f.arrive(&with_file("f1@pulse.example", b"%PDF")).await;
    let attachment = first_attachment(&f, message).await;
    let mut events = f.events.subscribe();

    let downloaded = service(&f).download(attachment.id).await.unwrap();

    let blob = downloaded.blob.expect("the download is recorded");
    assert_eq!(f.blobs.get(blob).await.unwrap(), b"%PDF");
    assert_eq!(
        f.store.attachment(attachment.id).await.unwrap().blob,
        Some(blob)
    );
    let conversation = f.store.message(message).await.unwrap().conversation_id;
    assert_eq!(
        events.try_recv(),
        Some(CoreEvent::MessagesChanged { conversation })
    );
}

#[tokio::test]
async fn a_second_download_only_touches_it() {
    let f = ServerFixture::new().await;
    let first = f.arrive(&with_file("f1@pulse.example", b"one")).await;
    let second = f.arrive(&with_file("f2@pulse.example", b"two")).await;
    let (first, second) = (
        first_attachment(&f, first).await,
        first_attachment(&f, second).await,
    );
    let service = service(&f);
    let first_blob = service.download(first.id).await.unwrap().blob;
    f.clock.advance(std::time::Duration::from_secs(1));
    let second_blob = service.download(second.id).await.unwrap().blob;
    f.clock.advance(std::time::Duration::from_secs(1));
    let runs = f.sessions.runs();

    let again = service.download(first.id).await.unwrap();

    assert_eq!(again.blob, first_blob);
    assert_eq!(f.sessions.runs(), runs, "no server work for a download");
    // The touch made the first the most recently used: the second goes.
    let evicted = f.store.evict_attachments(3, &[]).await.unwrap();
    assert_eq!(evicted, vec![second_blob.unwrap()]);
}

#[tokio::test]
async fn a_large_message_downloads_its_part_through_the_structure() {
    let f = ServerFixture::new().await;
    let at = f.deliver("INBOX", &mime_with_file("big@pulse.example", "a,b\r\n1,2"));
    let message = f.store_partial(&at).await;
    let attachment = first_attachment(&f, message).await;
    assert_eq!(attachment.meta.part_path, "2");

    let downloaded = service(&f).download(attachment.id).await.unwrap();

    let content = f.blobs.get(downloaded.blob.unwrap()).await.unwrap();
    assert_eq!(content, b"a,b\r\n1,2");
}

#[tokio::test]
async fn the_next_location_is_tried_when_one_is_gone() {
    let f = ServerFixture::new().await;
    f.server.add_folder(
        f.account.login_name(),
        "Sent",
        Some(crate::model::FolderRole::Sent),
    );
    let raw = with_file("f1@pulse.example", b"kept");
    let inbox = f.deliver("INBOX", &raw);
    let sent = f.deliver("Sent", &raw);
    let message = f.store_whole(&raw, &[inbox.clone(), sent]).await;
    f.server.expunge(f.account.login_name(), "INBOX", inbox.uid);
    let attachment = first_attachment(&f, message).await;

    let downloaded = service(&f).download(attachment.id).await.unwrap();

    assert_eq!(
        f.blobs.get(downloaded.blob.unwrap()).await.unwrap(),
        b"kept"
    );
}

#[tokio::test]
async fn a_message_not_on_the_server_yet_takes_the_file_from_its_outbox_job() {
    let f = ServerFixture::new().await;
    let chat: ConversationId = f
        .store
        .open_direct(
            f.account.id,
            &crate::testing::fixtures::mailbox("anna@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap()
        .id;
    let drafts = crate::services::DraftService::new(
        f.store.clone(),
        f.blobs.clone(),
        Arc::new(FakeMimeCodec),
    );
    let file = drafts
        .attach("plan.pdf".into(), "application/pdf".into(), b"%PDF-1")
        .await
        .unwrap();
    let send = SendService::new(
        f.store.clone(),
        f.blobs.clone(),
        f.writer.clone(),
        Arc::new(RecordingWorkers::new()),
        f.clock.clone(),
        f.events.clone(),
    );
    send.send(SendRequest {
        conversation: chat,
        body_text: "The plan".into(),
        bcc: Vec::new(),
        attachments: vec![file],
        reply_to: None,
        forward_of: None,
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    })
    .await
    .unwrap();
    let local = f.store.messages_page(chat, None, 1).await.unwrap()[0].id;
    let attachment = first_attachment(&f, local).await;

    let downloaded = service(&f).download(attachment.id).await.unwrap();

    assert_eq!(
        f.blobs.get(downloaded.blob.unwrap()).await.unwrap(),
        b"%PDF-1"
    );
    assert_eq!(f.sessions.runs(), 0, "no server work");
}

#[tokio::test]
async fn a_message_gone_everywhere_is_not_found_and_stores_nothing() {
    let f = ServerFixture::new().await;
    let at = f.deliver("INBOX", &with_file("f1@pulse.example", b"gone"));
    let message = f
        .store_whole(
            &with_file("f1@pulse.example", b"gone"),
            std::slice::from_ref(&at),
        )
        .await;
    f.server.expunge(f.account.login_name(), "INBOX", at.uid);
    let attachment = first_attachment(&f, message).await;

    let result = service(&f).download(attachment.id).await;

    assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
    assert_eq!(f.blobs.count(), 0, "nothing stored");
    assert_eq!(f.store.attachment(attachment.id).await.unwrap().blob, None);
}

/// The cache is one byte under its limit; the download itself pushes it
/// over, and only the least recently used file goes.
#[tokio::test]
async fn downloads_beyond_the_cache_limit_evict_the_oldest() {
    let f = ServerFixture::new().await;
    let limit = Settings::MIN_ATTACHMENT_CACHE_BYTES;
    f.store
        .save_settings(&Settings {
            attachment_cache_bytes: limit,
            ..Settings::default()
        })
        .await
        .unwrap();
    // Three downloads, the oldest first, together one byte under the
    // limit (their files are small; the sizes are what the cache counts).
    let sizes = [
        40 * 1024 * 1024,
        40 * 1024 * 1024,
        limit - 80 * 1024 * 1024 - 1,
    ];
    let mut cached: Vec<BlobId> = Vec::new();
    for (index, (id, bytes)) in ["c1", "c2", "c3"].into_iter().zip(sizes).enumerate() {
        let message = f
            .arrive(&with_file(&format!("{id}@pulse.example"), b"x"))
            .await;
        let attachment = first_attachment(&f, message).await;
        let blob = f.blobs.put(b"x").await.unwrap();
        f.store
            .set_attachment_blob(
                attachment.id,
                Some(DownloadedBlob { blob, bytes }),
                Timestamp::from_millis(i64::try_from(index).unwrap()),
            )
            .await
            .unwrap();
        cached.push(blob);
    }
    assert!(
        f.store
            .evict_attachments(limit, &[])
            .await
            .unwrap()
            .is_empty(),
        "under the limit before the download"
    );
    let message = f.arrive(&with_file("new@pulse.example", b"new")).await;
    let attachment = first_attachment(&f, message).await;

    let downloaded = service(&f).download(attachment.id).await.unwrap();

    assert!(
        matches!(f.blobs.get(cached[0]).await, Err(CoreError::NotFound(_))),
        "the least recently used file is deleted"
    );
    assert_eq!(f.blobs.get(cached[1]).await.unwrap(), b"x");
    assert_eq!(f.blobs.get(cached[2]).await.unwrap(), b"x");
    assert_eq!(f.blobs.get(downloaded.blob.unwrap()).await.unwrap(), b"new");
}

/// Its own download never evicts the file it is about to return, even one
/// larger than the whole cache: the caller opens it next.
#[tokio::test]
async fn a_download_never_evicts_its_own_file() {
    let f = ServerFixture::new().await;
    f.store
        .save_settings(&Settings {
            attachment_cache_bytes: 3,
            ..Settings::default()
        })
        .await
        .unwrap();
    let message = f.arrive(&with_file("big@pulse.example", b"four")).await;
    let attachment = first_attachment(&f, message).await;

    let downloaded = service(&f).download(attachment.id).await.unwrap();

    let blob = downloaded.blob.expect("the download is kept");
    assert_eq!(f.blobs.get(blob).await.unwrap(), b"four");
}

/// Two downloads of one attachment at once fetch it once, and both get
/// the file that stays: a second fetch would replace (and delete) the
/// file the first one returned.
#[tokio::test]
async fn two_downloads_of_one_attachment_share_one_file() {
    let f = ServerFixture::new().await;
    let message = f.arrive(&with_file("f1@pulse.example", b"%PDF")).await;
    let attachment = first_attachment(&f, message).await;
    let service = service(&f);
    f.sessions.hold(true);

    let (first, second, ()) = tokio::join!(
        service.download(attachment.id),
        service.download(attachment.id),
        async {
            // Both downloads get as far as they can before the release.
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
            f.sessions.hold(false);
        }
    );

    let (first, second) = (first.unwrap().blob, second.unwrap().blob);
    assert_eq!(first, second);
    assert_eq!(f.blobs.get(first.unwrap()).await.unwrap(), b"%PDF");
    assert_eq!(f.sessions.runs(), 1, "fetched once");
}

#[tokio::test]
async fn content_downloads_once_and_returns_the_bytes() {
    let f = ServerFixture::new().await;
    let message = f.arrive(&with_file("f1@pulse.example", b"%PDF")).await;
    let attachment = first_attachment(&f, message).await;
    let service = service(&f);

    assert_eq!(service.content(attachment.id).await.unwrap(), b"%PDF");
    let runs = f.sessions.runs();
    assert_eq!(service.content(attachment.id).await.unwrap(), b"%PDF");
    assert_eq!(f.sessions.runs(), runs, "fetched once");
}

#[tokio::test]
async fn content_of_a_missing_attachment_is_not_found() {
    let f = ServerFixture::new().await;
    let error = service(&f)
        .content(crate::AttachmentId::new())
        .await
        .unwrap_err();
    assert!(matches!(error, CoreError::NotFound(_)), "{error:?}");
}

/// The file is read while its download still pins it: another download
/// that pushes the cache over its limit cannot evict it in between.
#[tokio::test]
async fn content_is_read_before_another_download_can_evict_it() {
    let f = ServerFixture::new().await;
    f.store
        .save_settings(&Settings {
            attachment_cache_bytes: 3,
            ..Settings::default()
        })
        .await
        .unwrap();
    let first = f.arrive(&with_file("a@pulse.example", b"aaa")).await;
    let second = f.arrive(&with_file("b@pulse.example", b"bbb")).await;
    let (first, second) = (
        first_attachment(&f, first).await,
        first_attachment(&f, second).await,
    );
    let service = service(&f);
    let gate = f.blobs.pause_gets();

    let (bytes, ()) = tokio::join!(service.content(first.id), async {
        gate.parked().await;
        service.download(second.id).await.unwrap();
        gate.release();
    });

    assert_eq!(bytes.unwrap(), b"aaa");
}

#[tokio::test]
async fn photos_of_a_message_are_drawn_from_one_fetch_and_then_remembered() {
    let f = ServerFixture::new().await;
    let raw = with_photos(
        "p1@pulse.example",
        &["photo one", "photo two", "no picture"],
    );
    let message = f.arrive(&raw).await;
    let files = f.store.message(message).await.unwrap().attachments;
    let mut events = f.events.subscribe();
    let service = service(&f);
    let runs = f.sessions.runs();

    let previews = service.photo_previews(message).await.unwrap();

    assert_eq!(previews.len(), 2);
    assert_eq!(&*previews[&files[1].id].bytes, b"photo two");
    assert!(!previews.contains_key(&files[2].id), "it cannot be shown");
    assert_eq!(f.sessions.runs(), runs + 1, "one fetch for all of them");
    assert_eq!(events.try_recv(), None, "nobody asked for a download");

    f.server.set_offline(true);
    assert_eq!(service.photo_previews(message).await.unwrap(), previews);
}

#[tokio::test]
async fn an_unreachable_server_is_an_error_to_try_again() {
    let f = ServerFixture::new().await;
    let message = f.arrive(&with_photos("p1@pulse.example", &["photo"])).await;
    let service = service(&f);
    f.server.set_offline(true);

    let offline = service.photo_previews(message).await;
    assert!(matches!(offline, Err(CoreError::Network(_))), "{offline:?}");

    f.server.set_offline(false);
    assert_eq!(service.photo_previews(message).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_photo_gone_from_the_server_and_other_files_are_left_out() {
    let f = ServerFixture::new().await;
    let gone = f.arrive(&with_photos("p1@pulse.example", &["photo"])).await;
    let at = f.store.message_locations(gone).await.unwrap()[0].clone();
    f.server.expunge(f.account.login_name(), &at.folder, at.uid);
    let pdf = f.arrive(&with_file("f1@pulse.example", b"photo")).await;
    let service = service(&f);

    assert!(service.photo_previews(gone).await.unwrap().is_empty());
    let runs = f.sessions.runs();
    assert!(service.photo_previews(pdf).await.unwrap().is_empty());
    assert_eq!(f.sessions.runs(), runs, "a PDF is not downloaded for it");
}

/// The files of an encrypted message are inside of what was encrypted.
#[tokio::test]
async fn a_file_of_an_encrypted_message_is_decrypted() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let content = "Attachment: application/pdf 25504446 plan.pdf\r\n\r\nSee the file";
    let raw = f.encrypted("e1@pulse.example", content, None).await;
    let message = f.arrive(&raw).await;
    let file = first_attachment(&f, message).await;

    let downloaded = service(&f).download(file.id).await.unwrap();

    let blob = downloaded.blob.unwrap();
    assert_eq!(f.blobs.get(blob).await.unwrap(), b"%PDF");
}

/// A server could otherwise slip a file into a message somebody signed.
#[tokio::test]
async fn a_file_of_other_encrypted_content_is_refused() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let content = |hex: &str| format!("Attachment: application/pdf {hex} plan.pdf\r\n\r\nHi");
    let raw = f.encrypted("e1@pulse.example", &content("25"), None).await;
    let other = f.encrypted("e1@pulse.example", &content("26"), None).await;
    let at = f.deliver("INBOX", &other);
    let id = f.store_whole(&raw, &[at]).await;
    let file = first_attachment(&f, id).await;

    let refused = service(&f).download(file.id).await;

    assert!(
        matches!(refused, Err(CoreError::Protocol(_))),
        "{refused:?}"
    );
}

/// Nor may it change a picture, which is shown without anybody asking.
#[tokio::test]
async fn a_photo_of_other_encrypted_content_is_not_shown() {
    let shown = async |stored: &str, on_server: &str| {
        let f = ServerFixture::new().await;
        f.keys.enable(f.account.id).await.unwrap();
        let hex = |photo: &str| -> String { photo.bytes().map(|b| format!("{b:02x}")).collect() };
        let content = |photo| format!("Attachment: image/png {} a.png\r\n\r\nHi", hex(photo));
        let raw = f
            .encrypted("e1@pulse.example", &content(stored), None)
            .await;
        let other = f
            .encrypted("e1@pulse.example", &content(on_server), None)
            .await;
        let at = f.deliver("INBOX", &other);
        let id = f.store_whole(&raw, &[at]).await;
        service(&f).photo_previews(id).await.map(|all| all.len())
    };
    assert_eq!(shown("photo 1", "photo 1").await, Ok(1));
    let refused = shown("photo 1", "photo 2").await;
    assert!(matches!(refused, Ok(0) | Err(_)), "{refused:?}");
}
