//! A whole [`PulseCore`] over the fakes, for the client's tests: the UI
//! is tested against the real facade and services, with the in-memory
//! store, blobs, mail server and workers underneath
//! (`docs/ENGINEERING.md` §6: reuse the core's fakes).

#![allow(clippy::unwrap_used, clippy::missing_panics_doc)]

use std::sync::Arc;

use crate::facade::Pulse;
use crate::model::{AutoLock, IncomingMessage, OwnerAnswer};
use crate::ports::{MessageRepo, MimeCodec};
use crate::services::{AddressBookService, AppLockService, IngestService};
use crate::testing::fixtures::{OWNER, incoming, reaction};
use crate::testing::server_fixture::{
    ServerFixture, with_file, with_invitation, with_photo, with_photo_and_invitation,
};
use crate::testing::{
    FakeAddressBook, FakeArchiveCodec, FakeMimeCodec, FakeOwnerCheck, FakeServerFinder,
    FakeUnsubscriber, RecordingNotifier, RecordingWorkers,
};
use crate::{AttachmentId, ConversationId, CorePorts, MessageId, PulseCore, Timestamp};

/// A [`PulseCore`] over a [`ServerFixture`], with helpers that make mail
/// arrive the way sync does (stored, then the events published).
pub struct FakeCore {
    /// The facade under test.
    pub core: Arc<PulseCore>,
    /// The ports underneath: store, blobs, server, clock, events, account.
    pub world: ServerFixture,
    /// What the facade asked the background workers to do.
    pub workers: Arc<RecordingWorkers>,
    /// The servers domains announce, for a new account.
    pub finder: Arc<FakeServerFinder>,
    /// The unsubscribe requests senders got.
    pub unsubscriber: Arc<FakeUnsubscriber>,
    /// The export files the facade sealed; seal an archive here to have
    /// a file to import.
    pub archives: Arc<FakeArchiveCodec>,
    /// The notices the facade showed; not those of new mail, which sync
    /// shows.
    pub notifier: Arc<RecordingNotifier>,
    /// The user's address book; the facade shows it once the setting is on
    /// and it was read.
    pub address_book: Arc<FakeAddressBook>,
    /// Who is asked before the app lock opens or changes.
    pub owner_check: Arc<FakeOwnerCheck>,
    ingest: IngestService,
}

impl FakeCore {
    /// One account, signed in on the in-memory server.
    pub async fn new() -> Self {
        Self::over(ServerFixture::new().await)
    }

    /// No account yet (the welcome screen); the server knows the user of
    /// [`account`](crate::testing::fixtures::account) with the password
    /// [`PASSWORD`](crate::testing::server_fixture::PASSWORD).
    #[must_use]
    pub fn empty() -> Self {
        Self::over(ServerFixture::empty())
    }

    /// Like [`empty`](Self::empty), opening the export files of
    /// `archives` (another core's), to import what that core exported.
    #[must_use]
    pub fn empty_with_archives(archives: Arc<FakeArchiveCodec>) -> Self {
        Self::with_archives(ServerFixture::empty(), archives)
    }

    fn over(world: ServerFixture) -> Self {
        Self::with_archives(world, Arc::new(FakeArchiveCodec::new()))
    }

    fn with_archives(world: ServerFixture, archives: Arc<FakeArchiveCodec>) -> Self {
        let workers = Arc::new(RecordingWorkers::new());
        let finder = Arc::new(FakeServerFinder::new());
        let unsubscriber = Arc::new(FakeUnsubscriber::new());
        let notifier = Arc::new(RecordingNotifier::new());
        let address_book = Arc::new(FakeAddressBook::new());
        let owner_check = Arc::new(FakeOwnerCheck::new());
        let core = Arc::new(PulseCore::new(CorePorts {
            store: world.store.clone(),
            blobs: world.blobs.clone(),
            search: world.store.clone(),
            transport: world.server.clone(),
            finder: finder.clone(),
            unsubscriber: unsubscriber.clone(),
            codec: Arc::new(FakeMimeCodec),
            archive: archives.clone(),
            credentials: world.credentials.clone(),
            keys: world.keys.clone(),
            reader: world.reader.clone(),
            writer: world.writer.clone(),
            workers: workers.clone(),
            sessions: world.sessions.clone(),
            clock: world.clock.clone(),
            events: world.events.clone(),
            notifier: notifier.clone(),
            address_book: Arc::new(AddressBookService::new(
                address_book.clone(),
                world.store.clone(),
                world.events.clone(),
            )),
            app_lock: Arc::new(AppLockService::new(
                owner_check.clone(),
                world.store.clone(),
                notifier.clone(),
                world.clock.clone(),
                world.events.clone(),
                AutoLock::Off,
            )),
        }));
        let ingest = IngestService::new(
            world.store.clone(),
            world.clock.clone(),
            world.events.clone(),
        );
        Self {
            core,
            world,
            workers,
            finder,
            unsubscriber,
            archives,
            notifier,
            address_book,
            owner_check,
            ingest,
        }
    }

    /// The user has Pulse lock after `auto`; it is open now.
    pub async fn set_auto_lock(&self, auto: AutoLock) {
        let answer = self.core.set_auto_lock(auto, "test".into()).await;
        assert_eq!(answer.unwrap(), OwnerAnswer::Confirmed);
    }

    /// The user turns the names of the address book on, and it is read.
    pub async fn show_contacts(&self) {
        let mut settings = self.core.settings().await.unwrap();
        settings.show_contacts = true;
        self.core.update_settings(settings).await.unwrap();
        self.core.read_address_book().await.unwrap();
    }

    /// A message from `from` to the account owner, with `text`, dated
    /// `millis`; stored and announced as sync does. Returns its
    /// conversation.
    pub async fn seed_incoming(
        &self,
        message_id: &str,
        from: &str,
        text: &str,
        millis: i64,
    ) -> ConversationId {
        let mut message = incoming(message_id, from, &[OWNER], millis);
        message.body_text = text.to_owned();
        self.arrive(message).await
    }

    /// The mail `message_id` with which `from` puts `emoji` on the message
    /// `on`. Returns its conversation.
    pub async fn seed_reaction(
        &self,
        message_id: &str,
        from: &str,
        on: &str,
        emoji: &str,
        millis: i64,
    ) -> ConversationId {
        self.arrive(reaction(message_id, from, &[OWNER], on, emoji, millis))
            .await
    }

    /// Like [`seed_incoming`](Self::seed_incoming), with an HTML part
    /// `html` too (what *Show original* cleans).
    pub async fn seed_html(
        &self,
        message_id: &str,
        from: &str,
        text: &str,
        html: &str,
        millis: i64,
    ) -> ConversationId {
        let mut message = incoming(message_id, from, &[OWNER], millis);
        message.body_text = text.to_owned();
        message.body_html = Some(html.to_owned());
        self.arrive(message).await
    }

    /// A message from Anna with the text `text` and the HTML `html`, on the
    /// server's INBOX with a picture inside for each Content-ID of
    /// `pictures`. Returns its conversation and the message.
    pub async fn seed_with_pictures(
        &self,
        message_id: &str,
        text: &str,
        html: &str,
        pictures: &[&str],
    ) -> (ConversationId, MessageId) {
        let mail = FakeMimeCodec::mail(message_id, "anna@pulse.example", &[OWNER], 1_000);
        let mut raw: Vec<u8> = pictures
            .iter()
            .flat_map(|id| format!("Image: {id} 0a0b\r\n").into_bytes())
            .collect();
        raw.extend(mail);
        let mut message = incoming(message_id, "anna@pulse.example", &[OWNER], 1_000);
        message.body_text = text.to_owned();
        message.body_html = Some(html.to_owned());
        message.location = Some(self.world.deliver("INBOX", &raw));
        let conversation = self.arrive(message).await;
        let page = self.world.store.messages_page(conversation, None, 1).await;
        (conversation, page.unwrap()[0].id)
    }

    /// An issue of the newsletter of `news@shop.example`, subject `Weekly
    /// offers`, on the server's INBOX. `links` is the value of its
    /// `List-Unsubscribe` (separated by spaces). Returns its conversation.
    pub async fn seed_newsletter(
        &self,
        message_id: &str,
        links: &str,
        one_click: bool,
    ) -> ConversationId {
        let from = "news@shop.example";
        let mail = FakeMimeCodec::mail(message_id, from, &[OWNER], 1_000);
        let post = if one_click { "yes" } else { "no" };
        let header = format!("List-Unsubscribe: {links}\r\nList-Unsubscribe-Post: {post}\r\n");
        let mut message = incoming(message_id, from, &[OWNER], 1_000);
        message.subject = Some("Weekly offers".into());
        message.headers.list_unsubscribe = true;
        let raw = [header.as_bytes(), &mail].concat();
        message.location = Some(self.world.deliver("INBOX", &raw));
        self.arrive(message).await
    }

    /// A message from Anna with one attachment (`plan.pdf`, `content`),
    /// on the server's INBOX and stored with that location, so the
    /// attachment can be downloaded. Returns its conversation and the
    /// attachment.
    pub async fn seed_with_attachment(
        &self,
        message_id: &str,
        content: &[u8],
    ) -> (ConversationId, AttachmentId) {
        self.seed_file(with_file(message_id, content)).await
    }

    /// Like [`seed_with_attachment`](Self::seed_with_attachment), with a
    /// photo (`sofa.jpg`). The fake codec draws a preview when `content`
    /// starts with `photo`.
    pub async fn seed_with_photo(
        &self,
        message_id: &str,
        content: &[u8],
    ) -> (ConversationId, AttachmentId) {
        self.seed_file(with_photo(message_id, content)).await
    }

    /// Like [`seed_with_attachment`](Self::seed_with_attachment), with a
    /// calendar file (`invite.ics`), as from [`meeting`](crate::testing::meeting).
    pub async fn seed_with_invitation(
        &self,
        message_id: &str,
        content: &[u8],
    ) -> (ConversationId, AttachmentId) {
        self.seed_file(with_invitation(message_id, content)).await
    }

    /// Both of them in one message; the attachment is the photo.
    pub async fn seed_with_photo_and_invitation(
        &self,
        message_id: &str,
        photo: &[u8],
        invitation: &[u8],
    ) -> (ConversationId, AttachmentId) {
        let raw = with_photo_and_invitation(message_id, photo, invitation);
        self.seed_file(raw).await
    }

    /// Delivers and stores `raw`; returns its first attachment.
    async fn seed_file(&self, raw: Vec<u8>) -> (ConversationId, AttachmentId) {
        let location = self.world.deliver("INBOX", &raw);
        let mut message = FakeMimeCodec
            .parse(raw, Timestamp::from_millis(1_000))
            .await
            .unwrap();
        message.location = Some(location);
        let conversation = self.arrive(message).await;
        let page = self
            .world
            .store
            .messages_page(conversation, None, 1)
            .await
            .unwrap();
        (conversation, page[0].attachments[0].id)
    }

    /// Stores `message` and announces it, as sync does. Returns its
    /// conversation.
    pub async fn arrive(&self, message: IncomingMessage) -> ConversationId {
        let outcome = self
            .ingest
            .ingest(&self.world.account, vec![message], None)
            .await
            .unwrap();
        let id = outcome.inserted[0];
        self.world.store.message(id).await.unwrap().conversation_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;
    use crate::views::ChatListQuery;

    #[tokio::test]
    async fn fake_core_lists_seeded_mail_and_serves_its_files() {
        let fake = FakeCore::new().await;
        let mut events = fake.core.subscribe();
        let chat = fake
            .seed_incoming("m1@pulse.example", "anna@pulse.example", "Hi", 1_000)
            .await;
        assert!(events.try_recv().is_some(), "the ingest is announced");
        let rows = fake
            .core
            .chat_list(ChatListQuery::new(Category::Chat))
            .await
            .unwrap();
        assert_eq!(rows[0].conversation_id, chat);
        assert_eq!(rows[0].preview.as_deref(), Some("Hi"));

        let news = fake.seed_newsletter("n1@shop.example", "https://news.example/u", true);
        let news = news.await;
        let rows = fake
            .core
            .chat_list(ChatListQuery::new(Category::Newsletter));
        assert_eq!(rows.await.unwrap()[0].conversation_id, news);
        let offer = fake.core.unsubscribe_offer(news).await.unwrap();
        fake.core.unsubscribe(offer).await.unwrap();
        assert_eq!(fake.unsubscriber.asked(), ["https://news.example/u"]);

        let (_, file) = fake.seed_with_attachment("f1@pulse.example", b"%PDF").await;
        assert_eq!(fake.core.attachment_content(file).await.unwrap(), b"%PDF");
    }

    #[tokio::test]
    async fn an_empty_fake_core_has_no_accounts() {
        let fake = FakeCore::empty();
        assert!(fake.core.accounts().await.unwrap().is_empty());
    }
}
