//! "Save original (.eml)": a message's bytes as the server holds them.

use std::sync::Arc;

use crate::ports::{BlobStore, MailSessions, Store, on_session};
use crate::services::server_fetch::{MAX_FETCH_BYTES, fetch_whole};
use crate::{CoreError, CoreResult, MessageId};

/// Fetches originals for saving. Stores nothing.
pub struct OriginalService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    sessions: Arc<dyn MailSessions>,
}

impl OriginalService {
    /// The service over these ports.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        sessions: Arc<dyn MailSessions>,
    ) -> Self {
        Self {
            store,
            blobs,
            sessions,
        }
    }

    /// See [`Pulse::message_source`](crate::facade::Pulse::message_source).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn source(&self, id: MessageId) -> CoreResult<Vec<u8>> {
        let message = self.store.message(id).await?;
        let locations = self.store.message_locations(id).await?;
        if locations.is_empty() {
            let job =
                self.store.job_for_message(id).await?.ok_or_else(|| {
                    CoreError::NotFound("the message is not on the server".into())
                })?;
            return self.blobs.get(job.mime_blob).await;
        }
        on_session(&*self.sessions, message.account_id, move |session| {
            Box::pin(async move { fetch_whole(session, &locations, MAX_FETCH_BYTES).await })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timestamp;
    use crate::model::MessageLocation;
    use crate::ports::{ConversationRepo, MessageRepo, OutboxRepo};
    use crate::services::server_fetch::fetch_part_of;
    use crate::services::server_fixture::{ServerFixture, mime_with_file, with_file};
    use crate::services::{SendRequest, SendService};
    use crate::testing::fixtures::mailbox;
    use crate::testing::{FakeMimeCodec, RecordingWorkers};

    fn service(f: &ServerFixture) -> OriginalService {
        OriginalService::new(f.store.clone(), f.blobs.clone(), f.sessions.clone())
    }

    #[tokio::test]
    async fn the_original_is_the_servers_bytes() {
        let f = ServerFixture::new().await;
        let raw = with_file("o1@pulse.example", b"%PDF");
        let message = f.arrive(&raw).await;

        assert_eq!(service(&f).source(message).await.unwrap(), raw);
        assert_eq!(f.blobs.count(), 0, "nothing stored");
    }

    #[tokio::test]
    async fn a_message_not_sent_yet_gives_its_outbox_mime() {
        let f = ServerFixture::new().await;
        let chat = f
            .store
            .open_direct(
                f.account.id,
                &mailbox("anna@pulse.example", None),
                Timestamp::from_millis(1),
            )
            .await
            .unwrap()
            .id;
        let send = SendService::new(
            f.store.clone(),
            f.blobs.clone(),
            Arc::new(FakeMimeCodec),
            Arc::new(RecordingWorkers::new()),
            f.clock.clone(),
            f.events.clone(),
        );
        let job = send
            .send(SendRequest {
                conversation: chat,
                body_text: "Not yet sent".into(),
                bcc: Vec::new(),
                attachments: Vec::new(),
                reply_to: None,
                forward_of: None,
                draft_revision: None,
            })
            .await
            .unwrap();
        let local = f.store.messages_page(chat, None, 1).await.unwrap()[0].id;
        let mime_blob = f.store.outbox_job(job).await.unwrap().mime_blob;

        let source = service(&f).source(local).await.unwrap();

        assert_eq!(source, f.blobs.get(mime_blob).await.unwrap());
        assert_eq!(f.sessions.runs(), 0);
    }

    #[tokio::test]
    async fn a_message_gone_from_the_server_is_not_found() {
        let f = ServerFixture::new().await;
        let raw = with_file("o1@pulse.example", b"gone");
        let at = f.deliver("INBOX", &raw);
        let message = f.store_whole(&raw, std::slice::from_ref(&at)).await;
        f.server.expunge(f.account.login_name(), "INBOX", at.uid);

        let result = service(&f).source(message).await;

        assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
    }

    /// Runs `fetch_whole` and `fetch_part_of` with a limit of 10 bytes.
    async fn with_limit(
        f: &ServerFixture,
        at: MessageLocation,
    ) -> (CoreResult<Vec<u8>>, CoreResult<(Vec<u8>, String)>) {
        let locations = vec![at];
        let whole = {
            let locations = locations.clone();
            on_session(&*f.sessions, f.account.id, move |session| {
                Box::pin(async move { Ok(fetch_whole(session, &locations, 10).await) })
            })
            .await
            .unwrap()
        };
        let part = on_session(&*f.sessions, f.account.id, move |session| {
            Box::pin(async move { Ok(fetch_part_of(session, &locations, "2", 10).await) })
        })
        .await
        .unwrap();
        (whole, part)
    }

    #[tokio::test]
    async fn a_message_over_the_limit_is_refused() {
        let f = ServerFixture::new().await;
        let at = f.deliver(
            "INBOX",
            &mime_with_file("big@pulse.example", "more than ten bytes"),
        );

        let (whole, part) = with_limit(&f, at).await;

        assert!(matches!(whole, Err(CoreError::Validation(_))), "{whole:?}");
        assert!(matches!(part, Err(CoreError::Validation(_))), "{part:?}");
    }
}
