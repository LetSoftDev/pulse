//! A message as its sender wrote it: "Save original (.eml)" gives the
//! bytes the server holds, "Show original" the stored HTML cleaned for
//! showing, with the pictures the message carries, and the choice whose
//! remote images load.

use std::sync::Arc;

use crate::model::{Direction, EmbeddedImages, ImageSender, RemoteImages};
use crate::ports::{BlobStore, MailSessions, MimeCodec, Store, on_session};
use crate::services::MailReader;
use crate::services::server_fetch::{MAX_FETCH_BYTES, fetch_whole};
use crate::views::{OriginalView, SenderImages};
use crate::{CoreError, CoreResult, MessageId};

/// Fetches originals for saving and cleans them for showing. Stores no
/// mail.
pub struct OriginalService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    sessions: Arc<dyn MailSessions>,
    codec: Arc<dyn MimeCodec>,
    reader: Arc<MailReader>,
}

impl OriginalService {
    /// The service over these ports.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        sessions: Arc<dyn MailSessions>,
        codec: Arc<dyn MimeCodec>,
        reader: Arc<MailReader>,
    ) -> Self {
        Self {
            store,
            blobs,
            sessions,
            codec,
            reader,
        }
    }

    /// See [`Pulse::original_message`](crate::facade::Pulse::original_message).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn view(
        &self,
        id: MessageId,
        remote: RemoteImages,
        embedded: EmbeddedImages,
    ) -> CoreResult<OriginalView> {
        let message = self.store.message(id).await?;
        if message.html_omitted {
            return Ok(OriginalView::Omitted);
        }
        match message.body_html {
            Some(html) => Ok(OriginalView::Html(
                self.codec.clean_html(html, remote, embedded).await?,
            )),
            None => Ok(OriginalView::Text(whole_text(
                message.body_text,
                message.quoted_text,
            ))),
        }
    }

    /// See [`Pulse::sender_images`](crate::facade::Pulse::sender_images).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn sender_images(&self, id: MessageId) -> CoreResult<Option<SenderImages>> {
        let Some(sender) = self.image_sender(id).await? else {
            return Ok(None);
        };
        let images = if self.store.loads_images_from(&sender).await? {
            RemoteImages::Allowed
        } else {
            RemoteImages::Blocked
        };
        Ok(Some(SenderImages {
            sender: sender.address,
            images,
        }))
    }

    /// See [`Pulse::remember_sender_images`](crate::facade::Pulse::remember_sender_images).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn remember_sender_images(
        &self,
        id: MessageId,
        images: RemoteImages,
    ) -> CoreResult<()> {
        let sender = self
            .image_sender(id)
            .await?
            .ok_or_else(|| CoreError::Validation("the message is from the user".into()))?;
        let load = images == RemoteImages::Allowed;
        self.store.set_loads_images_from(&sender, load).await
    }

    /// See [`Pulse::image_senders`](crate::facade::Pulse::image_senders).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn image_senders(&self) -> CoreResult<Vec<ImageSender>> {
        self.store.image_senders().await
    }

    /// See [`Pulse::forget_image_sender`](crate::facade::Pulse::forget_image_sender).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn forget_image_sender(&self, sender: &ImageSender) -> CoreResult<()> {
        self.store.set_loads_images_from(sender, false).await
    }

    /// Whose choice about remote images holds for the message; `None` for
    /// mail from the account's own address: it is the user's own, or forged.
    async fn image_sender(&self, id: MessageId) -> CoreResult<Option<ImageSender>> {
        let message = self.store.message(id).await?;
        let own = self.store.account(message.account_id).await?.address;
        let address = message.from.address;
        let somebody_else = message.direction == Direction::Incoming && address != own;
        Ok(somebody_else.then_some(ImageSender {
            account_id: message.account_id,
            address,
        }))
    }

    /// See [`Pulse::embedded_images`](crate::facade::Pulse::embedded_images).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn embedded_images(&self, id: MessageId) -> CoreResult<EmbeddedImages> {
        // Sync did not fetch a partial message because of its size; its
        // pictures are attachments the user can download one by one.
        let message = self.store.message(id).await?;
        if message.partial {
            return Ok(EmbeddedImages::default());
        }
        let raw = self.source(id).await?;
        let raw = self.reader.plain(&message, raw).await?;
        self.codec.embedded_images(raw).await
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

/// A plain-text message as it was written: the new text, then the quote
/// that was split off for the bubble.
fn whole_text(body: String, quote: Option<String>) -> String {
    match quote.filter(|quote| !quote.trim().is_empty()) {
        Some(quote) if body.trim().is_empty() => quote,
        Some(quote) => format!("{body}\n\n{quote}"),
        None => body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timestamp;
    use crate::model::{CleanHtml, IncomingMessage, MessageLocation};
    use crate::ports::{ConversationRepo, MessageRepo, OutboxRepo};
    use crate::services::server_fetch::fetch_part_of;
    use crate::services::{SendRequest, SendService};
    use crate::testing::fixtures::{OWNER, batch, incoming, mailbox};
    use crate::testing::server_fixture::{ServerFixture, mime_with_file, with_file};
    use crate::testing::{FakeMimeCodec, RecordingWorkers};

    fn service(f: &ServerFixture) -> OriginalService {
        OriginalService::new(
            f.store.clone(),
            f.blobs.clone(),
            f.sessions.clone(),
            Arc::new(FakeMimeCodec),
            f.reader.clone(),
        )
    }

    /// Stores `message` for the fixture's account, as sync does.
    async fn stored(f: &ServerFixture, message: IncomingMessage) -> MessageId {
        f.store
            .ingest(&batch(&f.account, vec![message], None))
            .await
            .unwrap()
            .inserted[0]
    }

    fn html_mail(html: Option<&str>) -> IncomingMessage {
        let mut message = incoming("h1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        message.body_html = html.map(str::to_owned);
        message
    }

    #[tokio::test]
    async fn an_html_message_is_cleaned_by_the_codec() {
        let f = ServerFixture::new().await;
        let message = stored(&f, html_mail(Some("<p>Hi & bye</p>"))).await;

        let view = service(&f)
            .view(message, RemoteImages::Blocked, EmbeddedImages::default())
            .await
            .unwrap();

        // The fake codec escapes what it is given.
        assert_eq!(
            view,
            OriginalView::Html(CleanHtml::new("&lt;p&gt;Hi &amp; bye&lt;/p&gt;".into(), 0))
        );
    }

    #[tokio::test]
    async fn a_text_message_shows_text_and_quote() {
        let f = ServerFixture::new().await;
        let mut mail = html_mail(None);
        mail.body_text = "Sounds good".into();
        mail.quoted_text = Some("> Lunch on Friday?".into());
        let with_quote = stored(&f, mail).await;
        let mut mail = incoming("t2@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
        mail.body_text = "Just text".into();
        let without_quote = stored(&f, mail).await;

        let service = service(&f);

        assert_eq!(
            service
                .view(with_quote, RemoteImages::Blocked, EmbeddedImages::default())
                .await
                .unwrap(),
            OriginalView::Text("Sounds good\n\n> Lunch on Friday?".into())
        );
        assert_eq!(
            service
                .view(
                    without_quote,
                    RemoteImages::Blocked,
                    EmbeddedImages::default()
                )
                .await
                .unwrap(),
            OriginalView::Text("Just text".into())
        );
    }

    #[tokio::test]
    async fn omitted_html_says_so() {
        let f = ServerFixture::new().await;
        let mut mail = html_mail(Some("<p>too large</p>"));
        mail.html_omitted = true;
        let message = stored(&f, mail).await;

        let view = service(&f)
            .view(message, RemoteImages::Blocked, EmbeddedImages::default())
            .await
            .unwrap();

        assert_eq!(view, OriginalView::Omitted);
    }

    #[tokio::test]
    async fn a_missing_message_is_not_found() {
        let f = ServerFixture::new().await;

        let result = service(&f)
            .view(
                MessageId::new(),
                RemoteImages::Blocked,
                EmbeddedImages::default(),
            )
            .await;

        assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
    }

    #[tokio::test]
    async fn remote_images_choice_reaches_the_codec() {
        let f = ServerFixture::new().await;
        let html = r#"<p>News<img src="https://img.example/a.png"></p>"#;
        let message = stored(&f, html_mail(Some(html))).await;
        let service = service(&f);

        let removed = |view: OriginalView| match view {
            OriginalView::Html(clean) => clean.remote_images_removed(),
            other => panic!("not HTML: {other:?}"),
        };

        // The fake codec counts every `<img` as removed when images are
        // blocked, and none when they are allowed.
        let blocked = service
            .view(message, RemoteImages::Blocked, EmbeddedImages::default())
            .await
            .unwrap();
        let allowed = service
            .view(message, RemoteImages::Allowed, EmbeddedImages::default())
            .await
            .unwrap();
        assert_eq!(removed(blocked), 1);
        assert_eq!(removed(allowed), 0);
    }

    /// A mail in the fake codec's format whose HTML shows one picture, on
    /// the server; stored as `partial` or whole.
    async fn with_picture(f: &ServerFixture, partial: bool) -> MessageId {
        let mut raw = FakeMimeCodec::mail("h1@pulse.example", "anna@pulse.example", &[OWNER], 1);
        raw.splice(0..0, *b"Image: logo@pulse.example 0a0b\r\n");
        let mut message = html_mail(Some(r#"<img src="cid:logo@pulse.example">"#));
        message.location = Some(f.deliver("INBOX", &raw));
        message.partial = partial;
        stored(f, message).await
    }

    #[tokio::test]
    async fn embedded_pictures_are_fetched_and_shown() {
        let f = ServerFixture::new().await;
        let message = with_picture(&f, false).await;
        let service = service(&f);
        let missing = |view: OriginalView| match view {
            OriginalView::Html(clean) => clean.embedded_images_missing(),
            other => panic!("not HTML: {other:?}"),
        };

        let before = service
            .view(message, RemoteImages::Blocked, EmbeddedImages::default())
            .await
            .unwrap();
        assert_eq!(missing(before), 1);
        assert_eq!(f.sessions.runs(), 0, "showing fetches nothing");

        let images = service.embedded_images(message).await.unwrap();
        assert_eq!(images.find("logo@pulse.example").unwrap().bytes, [10, 11]);
        let after = service
            .view(message, RemoteImages::Blocked, images)
            .await
            .unwrap();
        assert_eq!(missing(after), 0);
        assert_eq!(f.blobs.count(), 0, "nothing stored");
    }

    /// Sync did not fetch it because of its size: showing it must not.
    #[tokio::test]
    async fn a_partial_message_is_not_fetched_for_its_pictures() {
        let f = ServerFixture::new().await;
        let message = with_picture(&f, true).await;

        let images = service(&f).embedded_images(message).await.unwrap();

        assert_eq!(images, EmbeddedImages::default());
        assert_eq!(f.sessions.runs(), 0);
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
            f.writer.clone(),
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

    #[tokio::test]
    async fn the_choice_covers_all_mail_of_the_sender_and_nobody_else() {
        let f = ServerFixture::new().await;
        let mail = |id: &str, from: &str| incoming(id, from, &[OWNER], 1_000);
        let first = stored(&f, mail("s1@pulse.example", "news@shop.example")).await;
        let second = stored(&f, mail("s2@pulse.example", "news@shop.example")).await;
        let bank = stored(&f, mail("s3@pulse.example", "info@bank.example")).await;
        let service = service(&f);
        let images = async |id| service.sender_images(id).await.unwrap().unwrap().images;
        assert_eq!(images(first).await, RemoteImages::Blocked);

        service
            .remember_sender_images(first, RemoteImages::Allowed)
            .await
            .unwrap();
        assert_eq!(images(second).await, RemoteImages::Allowed);
        assert_eq!(images(bank).await, RemoteImages::Blocked);
        let listed = service.image_senders().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].address.as_str(), "news@shop.example");

        service.forget_image_sender(&listed[0]).await.unwrap();
        assert_eq!(images(second).await, RemoteImages::Blocked);
        service
            .remember_sender_images(first, RemoteImages::Allowed)
            .await
            .unwrap();

        service
            .remember_sender_images(second, RemoteImages::Blocked)
            .await
            .unwrap();
        assert_eq!(images(first).await, RemoteImages::Blocked);
    }

    #[tokio::test]
    async fn mail_from_the_own_address_has_no_choice() {
        let f = ServerFixture::new().await;
        let own = stored(&f, incoming("o1@pulse.example", OWNER, &[OWNER], 1_000)).await;
        let service = service(&f);

        assert_eq!(service.sender_images(own).await.unwrap(), None);
        let refused = service
            .remember_sender_images(own, RemoteImages::Allowed)
            .await;
        assert!(
            matches!(refused, Err(CoreError::Validation(_))),
            "{refused:?}"
        );
    }
}
