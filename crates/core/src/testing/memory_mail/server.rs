//! The server's state and the [`MailTransport`] half.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use tokio::sync::Notify;

use super::session::MemorySession;
use crate::model::{Account, Credentials, Envelope, FolderRole, MessageFlags, SendOutcome};
use crate::ports::{MailSession, MailTransport};
use crate::{CoreError, CoreResult, Secret, Timestamp};

/// IMAP and SMTP in memory, for tests. Users are added with
/// [`Self::add_user`] and log in with their password, or with an OAuth
/// access token equal to it (as GreenMail does). Sending delivers to the
/// INBOX of every recipient who is a user here.
///
/// - Hosts ending in `.invalid` (RFC 2606) are unreachable: `connect` and
///   `send` fail with `Network`.
/// - [`MailSession::idle`] honours `max_wait` with a tokio timer: the only
///   timer in `pulse-core`, and only behind the `testing` feature.
/// - MIME is read one multipart level deep, enough for `BODYSTRUCTURE`
///   and `fetch_part` on the contract's messages.
#[derive(Clone, Default)]
pub struct InMemoryMailServer {
    pub(super) shared: Arc<Shared>,
}

#[derive(Default)]
pub(super) struct Shared {
    state: Mutex<State>,
    /// Notified on every change to any folder; idling sessions re-check.
    pub(super) changed: Notify,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) users: HashMap<String, User>,
    send_outcomes: VecDeque<SendOutcome>,
    connect_errors: VecDeque<CoreError>,
    sent: Vec<SentMail>,
}

pub(super) struct User {
    secret: Secret,
    pub(super) folders: BTreeMap<String, MemoryFolder>,
}

pub(super) struct MemoryFolder {
    pub(super) role: Option<FolderRole>,
    pub(super) uidvalidity: u32,
    pub(super) uid_next: u32,
    pub(super) messages: BTreeMap<u32, MemoryMessage>,
    /// Counts changes to the folder; an idling session compares it.
    pub(super) changes: u64,
}

#[derive(Clone)]
pub(super) struct MemoryMessage {
    pub(super) flags: MessageFlags,
    pub(super) internal_date: Option<Timestamp>,
    pub(super) raw: Vec<u8>,
}

/// A message the server accepted, as the test sees it.
#[derive(Clone)]
pub struct SentMail {
    /// The envelope it was sent with.
    pub envelope: Envelope,
    /// The bytes.
    pub mime: Vec<u8>,
}

/// Shows the envelope (which hides its addresses) and the size only: the
/// bytes are mail.
impl fmt::Debug for SentMail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SentMail")
            .field("envelope", &self.envelope)
            .field("mime_bytes", &self.mime.len())
            .finish()
    }
}

impl InMemoryMailServer {
    /// A server with no users.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a user with an `INBOX` and a `Sent` folder (role `Sent`).
    /// `login` is what [`Account::login_name`] returns.
    pub fn add_user(&self, login: &str, secret: &Secret) {
        let mut folders = BTreeMap::new();
        folders.insert(
            "INBOX".to_owned(),
            MemoryFolder::new(Some(FolderRole::Inbox)),
        );
        folders.insert("Sent".to_owned(), MemoryFolder::new(Some(FolderRole::Sent)));
        let user = User {
            secret: secret.clone(),
            folders,
        };
        self.state().users.insert(login.to_owned(), user);
    }

    /// The next `connect` (or `send`, which connects too) fails with
    /// `error`; queued errors are used in order.
    pub fn fail_next_connection(&self, error: CoreError) {
        self.state().connect_errors.push_back(error);
    }

    /// The next `send` returns `outcome` without delivering anything
    /// (unless it is `Accepted`); queued outcomes are used in order.
    pub fn push_send_outcome(&self, outcome: SendOutcome) {
        self.state().send_outcomes.push_back(outcome);
    }

    /// Every message accepted so far, oldest first.
    #[must_use]
    pub fn sent(&self) -> Vec<SentMail> {
        self.state().sent.clone()
    }

    /// Bumps a folder's UIDVALIDITY and renumbers its messages from 1, as
    /// a server does after rebuilding the folder.
    pub fn reset_uidvalidity(&self, login: &str, folder: &str) {
        let mut state = self.state();
        if let Some(folder) = state
            .users
            .get_mut(login)
            .and_then(|user| user.folders.get_mut(folder))
        {
            folder.uidvalidity += 1;
            let messages: Vec<MemoryMessage> = folder.messages.values().cloned().collect();
            folder.messages.clear();
            folder.uid_next = 1;
            for message in messages {
                folder.add(message);
            }
        }
        drop(state);
        self.shared.changed.notify_waiters();
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Checks the host, the next scripted failure and the credentials.
    fn log_in(
        &self,
        host: &str,
        account: &Account,
        credentials: &Credentials,
    ) -> CoreResult<String> {
        if host.ends_with(".invalid") {
            return Err(CoreError::Network(
                "the mail server could not be reached".into(),
            ));
        }
        let mut state = self.state();
        if let Some(error) = state.connect_errors.pop_front() {
            return Err(error);
        }
        let login = account.login_name().to_owned();
        let given = match credentials {
            Credentials::Password(secret) => secret,
            Credentials::OAuth2 { access_token } => access_token,
        };
        match state.users.get(&login) {
            Some(user) if user.secret.expose() == given.expose() => Ok(login),
            _ => Err(CoreError::Auth("the server refused the credentials".into())),
        }
    }
}

impl MemoryFolder {
    fn new(role: Option<FolderRole>) -> Self {
        Self {
            role,
            uidvalidity: 1,
            uid_next: 1,
            messages: BTreeMap::new(),
            changes: 0,
        }
    }

    pub(super) fn add(&mut self, message: MemoryMessage) -> u32 {
        let uid = self.uid_next;
        self.uid_next += 1;
        self.messages.insert(uid, message);
        self.changes += 1;
        uid
    }
}

#[async_trait]
impl MailTransport for InMemoryMailServer {
    async fn connect(
        &self,
        account: &Account,
        credentials: &Credentials,
    ) -> CoreResult<Box<dyn MailSession>> {
        let login = self.log_in(&account.imap.host, account, credentials)?;
        Ok(Box::new(MemorySession::new(self.clone(), login)))
    }

    async fn send(
        &self,
        account: &Account,
        credentials: &Credentials,
        envelope: &Envelope,
        mime: &[u8],
    ) -> CoreResult<SendOutcome> {
        self.log_in(&account.smtp.host, account, credentials)?;
        let mut state = self.state();
        if let Some(outcome) = state.send_outcomes.pop_front()
            && outcome != SendOutcome::Accepted
        {
            return Ok(outcome);
        }
        for recipient in envelope.recipients() {
            if let Some(inbox) = state
                .users
                .get_mut(recipient.as_str())
                .and_then(|user| user.folders.get_mut("INBOX"))
            {
                inbox.add(MemoryMessage {
                    flags: MessageFlags::default(),
                    internal_date: None,
                    raw: mime.to_vec(),
                });
            }
        }
        state.sent.push(SentMail {
            envelope: envelope.clone(),
            mime: mime.to_vec(),
        });
        drop(state);
        self.shared.changed.notify_waiters();
        Ok(SendOutcome::Accepted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthMethod, SecretRef};
    use crate::testing::contract::transport::{TransportFixture, test_message};
    use crate::testing::fixtures::account_at;

    fn fixture() -> TransportFixture {
        let server = InMemoryMailServer::new();
        let password = |text: &str| Secret::from(text.to_owned());
        server.add_user("anna@pulse.example", &password("anna-pw"));
        server.add_user("ben@pulse.example", &password("ben-pw"));
        let mut sender = account_at("anna@pulse.example");
        sender.auth = AuthMethod::Password(SecretRef::for_account(sender.id));
        TransportFixture {
            transport: Arc::new(server),
            sender,
            sender_credentials: Credentials::Password(password("anna-pw")),
            recipient: account_at("ben@pulse.example"),
            recipient_credentials: Credentials::OAuth2 {
                access_token: password("ben-pw"),
            },
            wrong_credentials: Credentials::Password(password("nope")),
        }
    }

    crate::mail_transport_contract_tests!(fixture());

    /// A failing test prints what it compares: sent mail shows its size,
    /// never its addresses or bytes, even with synthetic data.
    #[test]
    fn sent_mail_debug_hides_the_message() {
        let sent = SentMail {
            envelope: Envelope::new(
                crate::testing::fixtures::addr("anna@pulse.example"),
                [crate::testing::fixtures::addr("ben@pulse.example")],
            )
            .unwrap(),
            mime: b"Subject: secret plans".to_vec(),
        };
        let shown = format!("{sent:?}");
        assert!(
            !shown.contains("secret") && !shown.contains("pulse.example"),
            "{shown}"
        );
        assert!(shown.contains("21"), "the size is shown: {shown}");
    }

    #[tokio::test]
    async fn idle_reports_mail_from_another_session() {
        let fixture = fixture();
        let mut idler = fixture
            .transport
            .connect(&fixture.recipient, &fixture.recipient_credentials)
            .await
            .unwrap();
        let envelope = Envelope::new(
            fixture.sender.address.clone(),
            [fixture.recipient.address.clone()],
        )
        .unwrap();
        let (_, mime) = test_message(0);
        let wake = Notify::new();
        let status = idler.folder_status("INBOX").await.unwrap();
        let synced = crate::model::IdleBaseline {
            uidvalidity: status.uidvalidity,
            uid_next: status.uid_next,
        };
        let (outcome, sent) = tokio::join!(
            idler.idle("INBOX", synced, std::time::Duration::from_secs(60), &wake),
            fixture.transport.send(
                &fixture.sender,
                &fixture.sender_credentials,
                &envelope,
                &mime
            ),
        );
        assert_eq!(sent.unwrap(), SendOutcome::Accepted);
        assert_eq!(outcome.unwrap(), crate::model::IdleOutcome::Changed);
    }

    #[tokio::test]
    async fn idle_times_out_after_max_wait() {
        let fixture = fixture();
        let mut session = fixture
            .transport
            .connect(&fixture.recipient, &fixture.recipient_credentials)
            .await
            .unwrap();
        let status = session.folder_status("INBOX").await.unwrap();
        let synced = crate::model::IdleBaseline {
            uidvalidity: status.uidvalidity,
            uid_next: status.uid_next,
        };
        let outcome = session
            .idle(
                "INBOX",
                synced,
                std::time::Duration::from_millis(20),
                &Notify::new(),
            )
            .await
            .unwrap();
        assert_eq!(outcome, crate::model::IdleOutcome::TimedOut);
    }

    #[tokio::test]
    async fn scripted_failures_come_first() {
        let fixture = fixture();
        let server = InMemoryMailServer::new();
        server.add_user("anna@pulse.example", &Secret::from("anna-pw".to_owned()));
        server.fail_next_connection(CoreError::Network("down".into()));
        server.push_send_outcome(SendOutcome::Unknown("eof".into()));
        let first = server
            .connect(&fixture.sender, &fixture.sender_credentials)
            .await;
        assert!(matches!(first, Err(CoreError::Network(_))));
        let envelope = Envelope::new(
            fixture.sender.address.clone(),
            [fixture.recipient.address.clone()],
        )
        .unwrap();
        let outcome = server
            .send(
                &fixture.sender,
                &fixture.sender_credentials,
                &envelope,
                b"x",
            )
            .await
            .unwrap();
        assert_eq!(outcome, SendOutcome::Unknown("eof".into()));
        assert!(server.sent().is_empty());
    }
}
