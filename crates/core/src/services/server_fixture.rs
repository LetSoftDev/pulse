//! The world of the on-demand services' tests: an account whose mail is on
//! the in-memory server and stored with its locations, as sync stores it.

use std::sync::Arc;

use crate::events::EventBus;
use crate::model::{Account, FetchLimits, FetchedContent, MessageLocation, PartialMessage};
use crate::ports::{
    AccountRepo, MailTransport, MessageRepo, MimeCodec, SecretStore, SyncStateRepo,
};
use crate::services::CredentialService;
use crate::testing::fixtures::{OWNER, account, batch};
use crate::testing::{
    DirectSessions, FakeAuthenticator, FakeMimeCodec, FixedClock, InMemoryBlobStore,
    InMemoryMailServer, InMemorySecretStore, InMemoryStore,
};
use crate::{MessageId, Secret, Timestamp};

const PASSWORD: &str = "owner-pw";

pub(crate) struct ServerFixture {
    pub(crate) store: Arc<InMemoryStore>,
    pub(crate) blobs: Arc<InMemoryBlobStore>,
    pub(crate) server: Arc<InMemoryMailServer>,
    pub(crate) sessions: Arc<DirectSessions>,
    pub(crate) clock: Arc<FixedClock>,
    pub(crate) events: EventBus,
    pub(crate) account: Account,
}

impl ServerFixture {
    pub(crate) async fn new() -> Self {
        Self::with_account(account()).await
    }

    pub(crate) async fn with_account(account: Account) -> Self {
        let store = Arc::new(InMemoryStore::new());
        store.insert_account(&account).await.unwrap();
        let secrets = Arc::new(InMemorySecretStore::new());
        let password = Secret::from(PASSWORD.to_owned());
        secrets
            .put(&crate::model::SecretRef::for_account(account.id), &password)
            .await
            .unwrap();
        let server = Arc::new(InMemoryMailServer::new());
        server.add_user(account.login_name(), &password);
        let clock = Arc::new(FixedClock::new(Timestamp::from_millis(10_000)));
        let credentials = Arc::new(CredentialService::new(
            secrets,
            Arc::new(FakeAuthenticator::new()),
            clock.clone(),
        ));
        let sessions = Arc::new(DirectSessions::new(
            store.clone(),
            server.clone(),
            credentials,
        ));
        Self {
            store,
            blobs: Arc::new(InMemoryBlobStore::new()),
            server,
            sessions,
            clock,
            events: EventBus::default(),
            account,
        }
    }

    /// Puts `raw` in `folder` on the server; returns its location.
    pub(crate) fn deliver(&self, folder: &str, raw: &[u8]) -> MessageLocation {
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
    pub(crate) async fn store_whole(&self, raw: &[u8], at: &[MessageLocation]) -> MessageId {
        let parsed = FakeMimeCodec
            .parse(raw.to_vec(), Timestamp::from_millis(1_000))
            .await
            .unwrap();
        self.store_at(parsed, at).await
    }

    /// Stores the message at `at` from its header and part list, as sync
    /// stores mail over its whole-fetch limit.
    pub(crate) async fn store_partial(&self, at: &MessageLocation) -> MessageId {
        let password = crate::model::Credentials::Password(Secret::from(PASSWORD.to_owned()));
        let mut session = self.server.connect(&self.account, &password).await.unwrap();
        let batch = session
            .fetch_messages(&at.folder, at.uid..=at.uid, FetchLimits::per_message(10))
            .await
            .unwrap();
        let FetchedContent::HeaderOnly { header, parts } = batch.messages[0].content.clone() else {
            panic!("the message came whole");
        };
        let parsed = FakeMimeCodec
            .parse_partial(PartialMessage {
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
    pub(crate) async fn save_folders(&self) {
        let password = crate::model::Credentials::Password(Secret::from(PASSWORD.to_owned()));
        let mut session = self.server.connect(&self.account, &password).await.unwrap();
        let folders = crate::rules::with_fallback_roles(session.list_folders().await.unwrap());
        self.store
            .save_folders(self.account.id, &folders)
            .await
            .unwrap();
    }

    /// The Message-IDs of the mail in `folder` on the server.
    pub(crate) fn ids_on_server(&self, folder: &str) -> Vec<String> {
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

    /// Delivers `raw` to INBOX and stores it whole.
    pub(crate) async fn arrive(&self, raw: &[u8]) -> MessageId {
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
pub(crate) fn with_file(message_id: &str, content: &[u8]) -> Vec<u8> {
    let hex: String = content.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "From: anna@pulse.example\r\nTo: {OWNER}\r\nSubject: File\r\nMessage-ID: <{message_id}>\r\n\
         Date: 2000\r\nAttachment: application/pdf {hex} plan.pdf\r\n\r\nSee the file"
    )
    .into_bytes()
}

/// A real MIME message (the in-memory server reads its structure) with a
/// `7bit` attachment as part 2.
pub(crate) fn mime_with_file(message_id: &str, content: &str) -> Vec<u8> {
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
