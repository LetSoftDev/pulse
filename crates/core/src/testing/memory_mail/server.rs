//! The server's state and the [`MailTransport`] half.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use tokio::sync::Notify;

use super::session::MemorySession;
use crate::model::{Account, Credentials, Envelope, FolderRole, MessageFlags, SendOutcome};
use crate::ports::{MailSession, MailTransport, SendAttempt};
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
    pub(super) send_outcomes: VecDeque<SendOutcome>,
    pub(super) connect_errors: VecDeque<CoreError>,
    /// While set, SMTP fails with it before a transaction
    /// ([`InMemoryMailServer::set_smtp_error`]).
    pub(super) smtp_error: Option<CoreError>,
    sent: Vec<SentMail>,
    /// Successful `connect` calls so far.
    connections: u32,
    /// Sign-ins with wrong credentials so far.
    refused_logins: u32,
    /// `send` calls so far, refused or not.
    send_attempts: u32,
    /// While set, `send` waits before connecting, like a server that
    /// does not answer.
    pub(super) sends_held: bool,
    /// While set, `send` waits after the end of the message, like a server
    /// slow to answer.
    pub(super) answers_held: bool,
    /// `connect` waits while set.
    pub(super) connects_held: bool,
    /// Whether a `connect` has waited for that.
    pub(super) connect_waited: bool,
    /// Armed by `panic_next_connection` / `panic_next_send`.
    pub(super) panic_on_connect: bool,
    pub(super) panic_on_send: bool,
    /// While set, the server cannot be reached ([`Self::set_offline`]).
    pub(super) offline: bool,
    /// Outages so far: a session opened before the last one is closed.
    pub(super) outages: u32,
    /// Armed by `hang_next_logout`.
    pub(super) hang_logout: bool,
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
    /// UIDs whose fetch the server refuses with an answer that cannot be
    /// parsed, closing the session (like mail nested deeper than
    /// `pulse-email`'s guard).
    pub(super) refused: Vec<u32>,
    /// UIDs whose fetch the server refuses with a `NO` without a code,
    /// the session staying usable.
    pub(super) denied: Vec<u32>,
    /// While set, every fetch of messages or flags fails with `Protocol`
    /// (a `NO` without a code), the session staying usable.
    pub(super) outage: bool,
    /// While set, every fetch of messages (whole or header only) fails
    /// with `Protocol`, the session staying usable; flags are still
    /// served.
    pub(super) bodies_refused: bool,
    /// UIDs the server lists but whose body it does not send.
    pub(super) omitted: Vec<u32>,
    /// UIDs whose single-part fetch fails with `Protocol` and ends the
    /// session.
    pub(super) parts_refused: Vec<u32>,
    /// While set, moving messages out fails with `Protocol`.
    pub(super) moves_refused: bool,
    /// While set, searching by Message-ID fails with `Protocol`.
    pub(super) searches_refused: bool,
    /// While set, changing flags fails with `Protocol` (a read-only
    /// folder).
    pub(super) flags_refused: bool,
    /// The folder has mod-sequences (`InMemoryMailServer::use_condstore`).
    pub(super) condstore: bool,
}

#[derive(Clone)]
pub(super) struct MemoryMessage {
    pub(super) flags: MessageFlags,
    pub(super) internal_date: Option<Timestamp>,
    pub(super) raw: Vec<u8>,
    /// The folder's `changes` after this message last changed.
    pub(super) modseq: u64,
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

    /// Every message accepted so far, oldest first.
    #[must_use]
    pub fn sent(&self) -> Vec<SentMail> {
        self.state().sent.clone()
    }

    /// Adds a folder with `role` (none at first: only `INBOX` and `Sent`).
    pub fn add_folder(&self, login: &str, name: &str, role: Option<FolderRole>) {
        if let Some(user) = self.state().users.get_mut(login) {
            user.folders
                .insert(name.to_owned(), MemoryFolder::new(role));
        }
    }

    /// Puts `raw` into `folder` as if it had arrived at `internal_date`,
    /// unread; returns its UID. `None` if the user or folder is missing.
    pub fn deliver(
        &self,
        login: &str,
        folder: &str,
        raw: &[u8],
        internal_date: Option<Timestamp>,
    ) -> Option<u32> {
        let flags = MessageFlags::default();
        self.deliver_with_flags(login, folder, raw, internal_date, flags)
    }

    /// [`Self::deliver`] with the flags another client already set.
    pub fn deliver_with_flags(
        &self,
        login: &str,
        folder: &str,
        raw: &[u8],
        internal_date: Option<Timestamp>,
        flags: MessageFlags,
    ) -> Option<u32> {
        let uid = self
            .state()
            .users
            .get_mut(login)?
            .folders
            .get_mut(folder)?
            .add(MemoryMessage {
                flags,
                internal_date,
                raw: raw.to_vec(),
                modseq: 0,
            });
        self.shared.changed.notify_waiters();
        Some(uid)
    }

    /// Deletes a folder, as another client would.
    pub fn remove_folder(&self, login: &str, folder: &str) {
        if let Some(user) = self.state().users.get_mut(login) {
            user.folders.remove(folder);
        }
        self.shared.changed.notify_waiters();
    }

    /// Removes a message, as another client's delete and expunge would.
    pub fn expunge(&self, login: &str, folder: &str, uid: u32) {
        if let Some(folder) = self
            .state()
            .users
            .get_mut(login)
            .and_then(|user| user.folders.get_mut(folder))
        {
            folder.messages.remove(&uid);
            folder.changes += 1;
        }
        self.shared.changed.notify_waiters();
    }

    /// The bytes of every message in `folder`, lowest UID first; empty if
    /// the user or folder is missing.
    #[must_use]
    pub fn raw_messages(&self, login: &str, folder: &str) -> Vec<Vec<u8>> {
        self.state()
            .users
            .get(login)
            .and_then(|user| user.folders.get(folder))
            .map(|folder| folder.messages.values().map(|m| m.raw.clone()).collect())
            .unwrap_or_default()
    }

    /// The flags of the message at `uid`; `None` if it is not there.
    #[must_use]
    pub fn flags_of(&self, login: &str, folder: &str, uid: u32) -> Option<MessageFlags> {
        self.state()
            .users
            .get(login)?
            .folders
            .get(folder)?
            .messages
            .get(&uid)
            .map(|message| message.flags)
    }

    /// Successful `connect` calls so far.
    #[must_use]
    pub fn connections(&self) -> u32 {
        self.state().connections
    }

    /// Sign-ins with wrong credentials so far.
    #[must_use]
    pub fn refused_logins(&self) -> u32 {
        self.state().refused_logins
    }

    /// `send` calls so far, including refused ones.
    #[must_use]
    pub fn send_attempts(&self) -> u32 {
        self.state().send_attempts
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
    fn log_in_to_smtp(&self, account: &Account, credentials: &Credentials) -> CoreResult<()> {
        if let Some(error) = self.state().smtp_error.clone() {
            return Err(error);
        }
        self.log_in(&account.smtp.host, account, credentials)
            .map(|_| ())
    }

    fn log_in(
        &self,
        host: &str,
        account: &Account,
        credentials: &Credentials,
    ) -> CoreResult<String> {
        if host.ends_with(".invalid") || self.state().offline {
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
            _ => {
                state.refused_logins += 1;
                Err(CoreError::Auth("the server refused the credentials".into()))
            }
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
            refused: Vec::new(),
            denied: Vec::new(),
            outage: false,
            bodies_refused: false,
            omitted: Vec::new(),
            parts_refused: Vec::new(),
            moves_refused: false,
            searches_refused: false,
            flags_refused: false,
            condstore: false,
        }
    }

    pub(super) fn highest_modseq(&self) -> Option<u64> {
        self.condstore.then_some(self.changes)
    }

    pub(super) fn add(&mut self, mut message: MemoryMessage) -> u32 {
        let uid = self.uid_next;
        self.uid_next += 1;
        self.changes += 1;
        message.modseq = self.changes;
        self.messages.insert(uid, message);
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
        loop {
            // Created before the check, so a release in between is seen.
            let released = self.shared.changed.notified();
            if !self.state().connects_held {
                break;
            }
            self.state().connect_waited = true;
            released.await;
        }
        if std::mem::take(&mut self.state().panic_on_connect) {
            panic!("the in-memory server was told to panic on connect");
        }
        let login = self.log_in(&account.imap.host, account, credentials)?;
        let outages = {
            let mut state = self.state();
            state.connections += 1;
            state.outages
        };
        Ok(Box::new(MemorySession::new(self.clone(), login, outages)))
    }

    async fn check_sending(&self, account: &Account, credentials: &Credentials) -> CoreResult<()> {
        self.log_in_to_smtp(account, credentials)
    }

    async fn send(
        &self,
        account: &Account,
        credentials: &Credentials,
        envelope: &Envelope,
        mime: &[u8],
        attempt: &SendAttempt,
    ) -> CoreResult<SendOutcome> {
        loop {
            // Created before the check, so a release in between is seen.
            let released = self.shared.changed.notified();
            if !self.state().sends_held {
                break;
            }
            released.await;
        }
        self.state().send_attempts += 1;
        if std::mem::take(&mut self.state().panic_on_send) {
            panic!("the in-memory server was told to panic on send");
        }
        self.log_in_to_smtp(account, credentials)?;
        attempt.advance(mime.len() as u64 / 2);
        if !attempt.commit() {
            return Ok(SendOutcome::Stopped);
        }
        loop {
            let released = self.shared.changed.notified();
            if !self.state().answers_held {
                break;
            }
            released.await;
        }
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
                    modseq: 0,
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
#[path = "server_tests.rs"]
mod tests;
