//! The world of the on-demand services' tests: an account whose mail is on
//! the in-memory server and stored with its locations, as sync stores it.
//! Public (feature `testing`) so the client's tests reuse it through
//! [`FakeCore`](super::FakeCore).

#![allow(clippy::unwrap_used, clippy::missing_panics_doc)]

use std::sync::Arc;

use crate::events::EventBus;
use crate::model::{
    Account, FetchLimits, FetchedContent, MessageLocation, PartialMessage, PublicKey, SentKey,
};
use crate::ports::{
    AccountRepo, Clock, KeyRepo, MailTransport, MessageRepo, SecretStore, SyncStateRepo,
};
use crate::services::{CredentialService, KeyService, MailReader, MailWriter};
use crate::testing::fixtures::{OWNER, account, addr, batch};
use crate::testing::{
    DirectSessions, FakeAuthenticator, FakeMimeCodec, FakeOpenPgp, FixedClock, InMemoryBlobStore,
    InMemoryMailServer, InMemorySecretStore, InMemoryStore, mail_reader, mail_writer,
};
use crate::{MessageId, Secret, Timestamp};

/// The account's password on the server and in the secret store.
pub const PASSWORD: &str = "owner-pw";

/// An account (`OWNER`, password `owner-pw`) whose password is in the
/// secret store and known to the in-memory server.
pub struct ServerFixture {
    /// The store, holding the account.
    pub store: Arc<InMemoryStore>,
    /// The blob store.
    pub blobs: Arc<InMemoryBlobStore>,
    /// The mail server, with the account's user.
    pub server: Arc<InMemoryMailServer>,
    /// On-demand sessions over the server.
    pub sessions: Arc<DirectSessions>,
    /// The secret store holding the account's password.
    pub secrets: Arc<InMemorySecretStore>,
    /// The browser sign-in behind `credentials`.
    pub auth: Arc<FakeAuthenticator>,
    /// The credentials the sessions sign in with: give the same one to
    /// anything else that talks to the server.
    pub credentials: Arc<CredentialService>,
    /// The keys of encrypted mail, over [`FakeOpenPgp`].
    pub keys: Arc<KeyService>,
    /// Reads fetched mail with those keys.
    pub reader: Arc<MailReader>,
    /// Writes outgoing mail.
    pub writer: Arc<MailWriter>,
    /// Starts at 10 000 ms.
    pub clock: Arc<FixedClock>,
    /// The events of the services built on this fixture.
    pub events: EventBus,
    /// The account.
    pub account: Account,
}

impl ServerFixture {
    /// The fixture with [`account`].
    pub async fn new() -> Self {
        Self::with_account(account()).await
    }

    /// The fixture with `account`.
    pub async fn with_account(account: Account) -> Self {
        let fixture = Self::empty_with(account);
        fixture
            .store
            .insert_account(&fixture.account)
            .await
            .unwrap();
        fixture
            .secrets
            .put(
                &crate::model::SecretRef::for_account(fixture.account.id),
                &Secret::from(PASSWORD.to_owned()),
            )
            .await
            .unwrap();
        fixture
    }

    /// The same world with no account stored yet (the server knows the
    /// user of [`account`], so adding
    /// it with the password `owner-pw` works).
    #[must_use]
    pub fn empty() -> Self {
        Self::empty_with(account())
    }

    fn empty_with(account: Account) -> Self {
        let store = Arc::new(InMemoryStore::new());
        let secrets = Arc::new(InMemorySecretStore::new());
        let password = Secret::from(PASSWORD.to_owned());
        let server = Arc::new(InMemoryMailServer::new());
        server.add_user(account.login_name(), &password);
        let clock = Arc::new(FixedClock::new(Timestamp::from_millis(10_000)));
        let auth = Arc::new(FakeAuthenticator::new());
        let credentials = Arc::new(CredentialService::new(
            secrets.clone(),
            auth.clone(),
            clock.clone(),
        ));
        let sessions = Arc::new(DirectSessions::new(
            store.clone(),
            server.clone(),
            credentials.clone(),
        ));
        let (keys, reader) = mail_reader(store.clone(), secrets.clone(), clock.clone());
        let blobs = Arc::new(InMemoryBlobStore::new());
        let writer = mail_writer(store.clone(), blobs.clone(), secrets.clone(), clock.clone());
        Self {
            store,
            blobs,
            server,
            sessions,
            secrets,
            auth,
            credentials,
            keys,
            reader,
            writer,
            clock,
            events: EventBus::default(),
            account,
        }
    }

    /// Puts `raw` in `folder` on the server; returns its location.
    pub fn deliver(&self, folder: &str, raw: &[u8]) -> MessageLocation {
        let uid = self
            .server
            .deliver(self.account.login_name(), folder, raw, None)
            .unwrap();
        MessageLocation {
            folder: folder.into(),
            uidvalidity: 1,
            uid,
        }
    }

    /// Stores `raw` (fake format) as received at `at`, whole, as sync does.
    pub async fn store_whole(&self, raw: &[u8], at: &[MessageLocation]) -> MessageId {
        let parsed = self
            .reader
            .read(&self.account, raw.to_vec(), Timestamp::from_millis(1_000))
            .await
            .unwrap();
        self.store_at(parsed, at).await
    }

    /// Stores the message at `at` from its header and part list, as sync
    /// stores mail over its whole-fetch limit.
    pub async fn store_partial(&self, at: &MessageLocation) -> MessageId {
        let password = crate::model::Credentials::Password(Secret::from(PASSWORD.to_owned()));
        let mut session = self.server.connect(&self.account, &password).await.unwrap();
        let batch = session
            .fetch_messages(&at.folder, at.uid..=at.uid, FetchLimits::per_message(10))
            .await
            .unwrap();
        let FetchedContent::HeaderOnly { header, parts } = batch.messages[0].content.clone() else {
            panic!("the message came whole");
        };
        let parsed = self
            .reader
            .read_partial(PartialMessage {
                header,
                parts,
                text: None,
                fallback_date: Timestamp::from_millis(1_000),
            })
            .await
            .unwrap();
        self.store_at(parsed, std::slice::from_ref(at)).await
    }

    /// Saves the server's folder list to the store, as sync does (roles by
    /// name filled in).
    pub async fn save_folders(&self) {
        let password = crate::model::Credentials::Password(Secret::from(PASSWORD.to_owned()));
        let mut session = self.server.connect(&self.account, &password).await.unwrap();
        let folders = crate::rules::with_fallback_roles(session.list_folders().await.unwrap());
        self.store
            .save_folders(self.account.id, &folders)
            .await
            .unwrap();
    }

    /// The Message-IDs of the mail in `folder` on the server.
    pub fn ids_on_server(&self, folder: &str) -> Vec<String> {
        self.server
            .raw_messages(self.account.login_name(), folder)
            .iter()
            .filter_map(|raw| {
                String::from_utf8_lossy(raw)
                    .lines()
                    .find_map(|line| line.strip_prefix("Message-ID: <"))
                    .map(|rest| rest.trim_end_matches('>').to_owned())
            })
            .collect()
    }

    /// Mail from Anna whose content is encrypted for the account's key
    /// (which must be there), signed by `signer`.
    pub async fn encrypted(
        &self,
        message_id: &str,
        content: &str,
        signer: Option<&PublicKey>,
    ) -> Vec<u8> {
        let own = self.store.own_key(self.account.id).await.unwrap();
        let body = FakeOpenPgp::encrypted(content, &own.unwrap().public, signer);
        FakeMimeCodec::encrypted(message_id, "anna@pulse.example", &[OWNER], &body)
    }

    /// The key of `address` becomes known, as from their mail; `asks`: they
    /// ask for encrypted mail.
    pub async fn knows_key(&self, address: &str, asks: bool) -> PublicKey {
        self.learns(address, FakeOpenPgp::key_of(address, 1), asks)
            .await
    }

    /// `address` sent their key `public`; `asks` for encrypted mail.
    pub async fn learns(&self, address: &str, public: PublicKey, asks: bool) -> PublicKey {
        let sent = SentKey {
            key: public.bytes.clone(),
            asks,
        };
        let (address, now) = (addr(address), self.clock.now());
        let learned = self.keys.learn(&self.account, &address, &sent, now).await;
        learned.unwrap();
        public
    }

    /// Delivers `raw` to INBOX and stores it whole.
    pub async fn arrive(&self, raw: &[u8]) -> MessageId {
        let at = self.deliver("INBOX", raw);
        self.store_whole(raw, &[at]).await
    }

    async fn store_at(
        &self,
        parsed: crate::model::IncomingMessage,
        at: &[MessageLocation],
    ) -> MessageId {
        let mut id = None;
        for location in at {
            let mut message = parsed.clone();
            message.location = Some(location.clone());
            let outcome = self
                .store
                .ingest(&batch(&self.account, vec![message], None))
                .await
                .unwrap();
            id = id.or(outcome.inserted.first().copied());
        }
        id.unwrap()
    }
}

/// A fake-format message from Anna to the owner with one attachment.
pub fn with_file(message_id: &str, content: &[u8]) -> Vec<u8> {
    with_attachment(message_id, "application/pdf", content, "plan.pdf")
}

/// [`with_file`] with a photo.
pub fn with_photo(message_id: &str, content: &[u8]) -> Vec<u8> {
    with_attachment(message_id, "image/jpeg", content, "sofa.jpg")
}

/// [`with_file`] with a calendar file.
pub fn with_invitation(message_id: &str, content: &[u8]) -> Vec<u8> {
    with_attachment(message_id, "text/calendar", content, "invite.ics")
}

/// [`with_photo`] and a calendar file after it.
pub fn with_photo_and_invitation(message_id: &str, photo: &[u8], invitation: &[u8]) -> Vec<u8> {
    let photo = String::from_utf8(with_photo(message_id, photo)).unwrap();
    let hex: String = invitation.iter().map(|b| format!("{b:02x}")).collect();
    let second = format!("\r\nAttachment: text/calendar {hex} invite.ics\r\n\r\n");
    photo.replacen("\r\n\r\n", &second, 1).into_bytes()
}

fn with_attachment(message_id: &str, mime_type: &str, content: &[u8], name: &str) -> Vec<u8> {
    let hex: String = content.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "From: anna@pulse.example\r\nTo: {OWNER}\r\nSubject: File\r\nMessage-ID: <{message_id}>\r\n\
         Date: 2000\r\nAttachment: {mime_type} {hex} {name}\r\n\r\nSee the file"
    )
    .into_bytes()
}

/// A real MIME message (the in-memory server reads its structure) with a
/// `7bit` attachment as part 2.
pub fn mime_with_file(message_id: &str, content: &str) -> Vec<u8> {
    format!(
        "From: anna@pulse.example\r\nTo: {OWNER}\r\nSubject: Big\r\nMessage-ID: <{message_id}>\r\n\
         Date: 2000\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nSee the file\r\n\
         --b\r\nContent-Type: application/octet-stream; name=\"rows.csv\"\r\n\
         Content-Disposition: attachment; filename=\"rows.csv\"\r\n\
         Content-Transfer-Encoding: 7bit\r\n\r\n{content}\r\n--b--\r\n"
    )
    .into_bytes()
}
