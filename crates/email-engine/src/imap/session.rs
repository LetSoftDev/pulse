//! [`MailSession`] over one async-imap session.

use std::ops::RangeInclusive;
use std::time::Duration;

use async_imap::Session;
use async_imap::types::Name;
use async_trait::async_trait;
use futures_util::TryStreamExt;
use pulse_core::model::{
    FetchLimits, FetchedBatch, FlagBatch, FlagChange, Folder, FolderStatus, IdleBaseline,
    IdleOutcome, UidSearch,
};
use pulse_core::ports::MailSession;
use pulse_core::{CoreResult, Timestamp};
use tokio::sync::Notify;

use super::progress::{Progress, Watched, until_idle};
use super::uids::{imap_date, quote, uid_list, uid_range};
use super::{Stream, append, fetch, folders};
use crate::EmailError;

/// An authenticated IMAP session. A command fails with `Timeout` when no
/// byte moves for the command timeout (`progress.rs`); a timeout, a
/// broken connection, a TLS failure or an answer that cannot be parsed
/// (`EmailError::closes_session`) closes the session, and later calls fail with
/// `SessionClosed` (drop it and reconnect). IDLE is in `idle.rs`.
pub(crate) struct ImapSession<S: Stream> {
    pub(super) session: Option<Session<Watched<S>>>,
    pub(super) progress: Progress,
    condstore: bool,
    pub(super) idle_supported: bool,
    pub(super) selected: Option<Selected>,
    pub(super) timeout: Duration,
}

/// The selected folder, as `SELECT` reported it.
#[derive(Clone)]
pub(super) struct Selected {
    pub(super) folder: String,
    pub(super) uidvalidity: u32,
    pub(super) uid_next: u32,
    messages: u32,
    highest_modseq: Option<u64>,
}

pub(super) fn imap(error: async_imap::error::Error) -> EmailError {
    EmailError::from_imap(&error)
}

fn folder_error(error: async_imap::error::Error) -> EmailError {
    EmailError::from_folder_refusal(&error)
}

/// `INBOX` is case-insensitive (RFC 3501 §5.1); every other name is kept.
pub(super) fn canonical(folder: &str) -> String {
    if folder.eq_ignore_ascii_case("INBOX") {
        "INBOX".to_owned()
    } else {
        folder.to_owned()
    }
}

/// async-imap ends `SELECT` and `STATUS` without an error when the
/// connection closes mid-answer: a missing UIDVALIDITY means exactly that,
/// since every server sends one.
fn require_uidvalidity(mailbox: &async_imap::types::Mailbox) -> Result<u32, EmailError> {
    mailbox.uid_validity.ok_or(EmailError::ConnectionLost)
}

fn sorted(uids: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut uids: Vec<u32> = uids.into_iter().collect();
    uids.sort_unstable();
    uids
}

impl<S: Stream + 'static> ImapSession<S> {
    /// Wraps a logged-in session and reads its capabilities. `progress`
    /// is the one [`Watched::new`] returned for the session's stream.
    pub(crate) async fn start(
        session: Session<Watched<S>>,
        progress: Progress,
        timeout: Duration,
    ) -> Result<Self, EmailError> {
        let mut this = Self {
            session: Some(session),
            progress,
            condstore: false,
            idle_supported: false,
            selected: None,
            timeout,
        };
        let capabilities = this
            .call(async |session| session.capabilities().await.map_err(imap))
            .await?;
        this.condstore = capabilities.has_str("CONDSTORE");
        this.idle_supported = capabilities.has_str("IDLE");
        Ok(this)
    }

    /// Runs one command until it ends or its connection goes quiet for the
    /// timeout. The session is kept unless the error leaves the connection
    /// unusable.
    pub(super) async fn call<T>(
        &mut self,
        command: impl AsyncFnOnce(&mut Session<Watched<S>>) -> Result<T, EmailError>,
    ) -> Result<T, EmailError> {
        let mut session = self.session.take().ok_or(EmailError::SessionClosed)?;
        let progress = self.progress.clone();
        match until_idle(command(&mut session), &progress, self.timeout).await {
            Ok(Ok(value)) => {
                self.session = Some(session);
                Ok(value)
            }
            Ok(Err(error)) => {
                if error.closes_session() {
                    self.selected = None;
                } else {
                    self.session = Some(session);
                }
                Err(error)
            }
            Err(_) => {
                self.selected = None;
                Err(EmailError::Timeout)
            }
        }
    }

    /// Selects `folder` unless it is selected already (or `fresh` asks for
    /// a new `SELECT`, for an up-to-date `HIGHESTMODSEQ`). A failed
    /// `SELECT` leaves no folder selected (RFC 3501 §6.3.1).
    pub(super) async fn select(
        &mut self,
        folder: &str,
        fresh: bool,
    ) -> Result<Selected, EmailError> {
        let folder = canonical(folder);
        if let Some(selected) = &self.selected
            && selected.folder == folder
            && !fresh
        {
            return Ok(selected.clone());
        }
        self.selected = None;
        let condstore = self.condstore;
        let name = folder.clone();
        let mailbox = self
            .call(async move |session| {
                let result = if condstore {
                    session.select_condstore(&name).await
                } else {
                    session.select(&name).await
                };
                let mailbox = result.map_err(folder_error)?;
                require_uidvalidity(&mailbox)?;
                Ok(mailbox)
            })
            .await?;
        let selected = Selected {
            folder,
            uidvalidity: require_uidvalidity(&mailbox)?,
            uid_next: mailbox.uid_next.unwrap_or(1),
            messages: mailbox.exists,
            highest_modseq: mailbox.highest_modseq,
        };
        self.selected = Some(selected.clone());
        Ok(selected)
    }

    /// Selects `folder` and checks its UIDVALIDITY.
    async fn select_checked(&mut self, folder: &str, uidvalidity: u32) -> Result<(), EmailError> {
        if self.select(folder, false).await?.uidvalidity == uidvalidity {
            Ok(())
        } else {
            Err(EmailError::UidValidityChanged)
        }
    }

    async fn search(&mut self, folder: &str, query: String) -> Result<UidSearch, EmailError> {
        let selected = self.select(folder, false).await?;
        let uids = self
            .call(async move |session| session.uid_search(query).await.map_err(imap))
            .await?;
        Ok(UidSearch {
            uidvalidity: selected.uidvalidity,
            uids: sorted(uids),
        })
    }
}

#[async_trait]
impl<S: Stream + 'static> MailSession for ImapSession<S> {
    async fn list_folders(&mut self) -> CoreResult<Vec<Folder>> {
        let folders = self
            .call(async |session| {
                session.get_mut().take_reply();
                let names: Vec<Name> = session
                    .list(Some(""), Some("*"))
                    .await
                    .map_err(imap)?
                    .try_collect()
                    .await
                    .map_err(imap)?;
                // A refused LIST must not read as "no folders".
                EmailError::check_reply(session.get_mut().take_reply())?;
                Ok(folders::to_folders(&names))
            })
            .await?;
        Ok(folders)
    }

    async fn folder_status(&mut self, folder: &str) -> CoreResult<FolderStatus> {
        let name = canonical(folder);
        // STATUS on the selected folder is discouraged (RFC 3501 §6.3.10):
        // select it again instead.
        if self
            .selected
            .as_ref()
            .is_some_and(|selected| selected.folder == name)
        {
            let selected = self.select(&name, true).await?;
            return Ok(FolderStatus {
                uidvalidity: selected.uidvalidity,
                uid_next: selected.uid_next,
                highest_modseq: selected.highest_modseq,
                messages: selected.messages,
            });
        }
        let items = if self.condstore {
            "(MESSAGES UIDNEXT UIDVALIDITY HIGHESTMODSEQ)"
        } else {
            "(MESSAGES UIDNEXT UIDVALIDITY)"
        };
        let mailbox = self
            .call(async move |session| {
                let mailbox = session.status(&name, items).await.map_err(folder_error)?;
                require_uidvalidity(&mailbox)?;
                Ok(mailbox)
            })
            .await?;
        Ok(FolderStatus {
            uidvalidity: require_uidvalidity(&mailbox)?,
            uid_next: mailbox.uid_next.unwrap_or(1),
            highest_modseq: mailbox.highest_modseq,
            messages: mailbox.exists,
        })
    }

    async fn fetch_messages(
        &mut self,
        folder: &str,
        uids: RangeInclusive<u32>,
        limits: FetchLimits,
    ) -> CoreResult<FetchedBatch> {
        let selected = self.select(folder, false).await?;
        let Some(set) = uid_range(&uids) else {
            return Ok(FetchedBatch {
                uidvalidity: selected.uidvalidity,
                messages: Vec::new(),
                unavailable: Vec::new(),
                through: *uids.end(),
            });
        };
        let fetched = self
            .call(async |session| fetch::messages(session, &set, &uids, limits).await)
            .await?;
        Ok(FetchedBatch {
            uidvalidity: selected.uidvalidity,
            messages: fetched.messages,
            unavailable: fetched.unavailable,
            through: fetched.through,
        })
    }

    async fn fetch_flags(
        &mut self,
        folder: &str,
        uids: RangeInclusive<u32>,
        changed_since: Option<u64>,
    ) -> CoreResult<FlagBatch> {
        let selected = self.select(folder, true).await?;
        let changed_since = changed_since.filter(|_| self.condstore);
        let flags = match uid_range(&uids) {
            Some(set) => {
                self.call(async |session| fetch::flags(session, &set, &uids, changed_since).await)
                    .await?
            }
            None => Vec::new(),
        };
        Ok(FlagBatch {
            uidvalidity: selected.uidvalidity,
            highest_modseq: selected.highest_modseq,
            flags,
        })
    }

    async fn fetch_part(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uid: u32,
        part_path: &str,
    ) -> CoreResult<Vec<u8>> {
        self.select_checked(folder, uidvalidity).await?;
        let part = self
            .call(async |session| fetch::part(session, uid, part_path).await)
            .await?;
        Ok(part.ok_or(EmailError::MessageNotFound)?)
    }

    async fn uids_since(&mut self, folder: &str, since: Timestamp) -> CoreResult<UidSearch> {
        Ok(self
            .search(folder, format!("SINCE {}", imap_date(since)))
            .await?)
    }

    async fn store_flags(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
        change: FlagChange,
    ) -> CoreResult<()> {
        uid_list(uids)?;
        self.select_checked(folder, uidvalidity).await?;
        self.call(async |session| fetch::store(session, uids, change).await)
            .await?;
        Ok(())
    }

    async fn find_by_message_id(&mut self, folder: &str, message_id: &str) -> CoreResult<Vec<u32>> {
        if !message_id.is_ascii() {
            return Err(EmailError::InvalidInput("a Message-ID is ASCII").into());
        }
        let quoted = quote(&format!("<{message_id}>"))?;
        Ok(self
            .search(folder, format!("HEADER Message-ID {quoted}"))
            .await?
            .uids)
    }

    async fn append(&mut self, folder: &str, mime: &[u8]) -> CoreResult<()> {
        let name = canonical(folder);
        self.call(async move |session| append::append(session, &name, mime).await)
            .await?;
        Ok(())
    }

    async fn idle(
        &mut self,
        folder: &str,
        synced: IdleBaseline,
        max_wait: Duration,
        wake: &Notify,
    ) -> CoreResult<IdleOutcome> {
        Ok(self.idle_in(folder, synced, max_wait, wake).await?)
    }

    async fn logout(&mut self) -> CoreResult<()> {
        let result = self
            .call(async |session| session.logout().await.map_err(imap))
            .await;
        self.session = None;
        self.selected = None;
        Ok(result?)
    }

    fn is_closed(&self) -> bool {
        self.session.is_none()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::imap::{Watched, log_in};
    use crate::test_servers::{ImapStep, imap_server};
    use pulse_core::CoreError;
    use pulse_core::model::{FetchedContent, Flag, FolderRole};
    use pulse_core::{Secret, model::Credentials};
    use tokio::net::TcpStream;
    use tokio::task::JoinHandle;

    const GREETING: &str = "* OK [CAPABILITY IMAP4rev1 AUTH=XOAUTH2] ready\r\n";

    /// A session logged in with XOAUTH2 against a scripted server whose
    /// CAPABILITY reply is `capabilities`; `steps` follow.
    pub(crate) async fn scripted(
        capabilities: &'static str,
        steps: Vec<ImapStep>,
        idle_push: Option<&'static str>,
    ) -> (ImapSession<TcpStream>, JoinHandle<Vec<String>>) {
        scripted_with_timeout(capabilities, steps, idle_push, Duration::from_secs(5)).await
    }

    async fn scripted_with_timeout(
        capabilities: &'static str,
        steps: Vec<ImapStep>,
        idle_push: Option<&'static str>,
        timeout: Duration,
    ) -> (ImapSession<TcpStream>, JoinHandle<Vec<String>>) {
        let mut script = vec![
            ("AUTHENTICATE XOAUTH2", "{tag} OK done\r\n"),
            ("CAPABILITY", capabilities),
        ];
        script.extend(steps);
        let (port, server) = imap_server(GREETING, script, idle_push).await;
        let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (stream, progress) = Watched::new(tcp);
        let credentials = Credentials::OAuth2 {
            access_token: Secret::from("tok".to_owned()),
        };
        let logged_in = log_in(stream, true, "anna@pulse.example", &credentials)
            .await
            .unwrap();
        (
            ImapSession::start(logged_in, progress, timeout)
                .await
                .unwrap(),
            server,
        )
    }

    pub(crate) const FULL: &str = "* CAPABILITY IMAP4rev1 IDLE CONDSTORE\r\n{tag} OK done\r\n";
    pub(crate) const BARE: &str = "* CAPABILITY IMAP4rev1\r\n{tag} OK done\r\n";
    pub(crate) const SELECT_INBOX: ImapStep = (
        "SELECT \"INBOX\"",
        "* 3 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [UIDNEXT 12] ok\r\n* OK [HIGHESTMODSEQ 99] ok\r\n{tag} OK [READ-WRITE] done\r\n",
    );

    #[tokio::test]
    async fn folders_get_roles_once_and_inbox_its_canonical_name() {
        let (mut session, server) = scripted(
            FULL,
            vec![(
                "LIST",
                "* LIST () \"/\" \"Inbox\"\r\n* LIST (\\HasNoChildren \\Sent) \"/\" \"Sent Items\"\r\n\
                 * LIST (\\Noselect \\HasChildren) \"/\" \"[Gmail]\"\r\n* LIST (\\All) \"/\" \"[Gmail]/All Mail\"\r\n\
                 * LIST (\\Sent) \"/\" \"Old Sent\"\r\n{tag} OK done\r\n",
            )],
            None,
        )
        .await;
        let folders = session.list_folders().await.unwrap();
        let summary: Vec<(&str, Option<FolderRole>)> = folders
            .iter()
            .map(|folder| (folder.name.as_str(), folder.role))
            .collect();
        assert_eq!(
            summary,
            [
                ("INBOX", Some(FolderRole::Inbox)),
                ("Sent Items", Some(FolderRole::Sent)),
                ("[Gmail]/All Mail", Some(FolderRole::All)),
                ("Old Sent", None),
            ]
        );
        Folder::check_list(&folders).unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn status_uses_condstore_and_a_missing_folder_is_not_found() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                (
                    "STATUS \"Sent Items\" (MESSAGES UIDNEXT UIDVALIDITY HIGHESTMODSEQ)",
                    "* STATUS \"Sent Items\" (MESSAGES 3 UIDNEXT 12 UIDVALIDITY 7 HIGHESTMODSEQ 99)\r\n{tag} OK done\r\n",
                ),
                ("STATUS \"Nope\"", "{tag} NO [NONEXISTENT] Nope does not exist\r\n"),
            ],
            None,
        )
        .await;
        let status = session.folder_status("Sent Items").await.unwrap();
        assert_eq!(
            status,
            FolderStatus {
                uidvalidity: 7,
                uid_next: 12,
                highest_modseq: Some(99),
                messages: 3
            }
        );
        let error = session.folder_status("Nope").await.unwrap_err();
        assert!(matches!(error, CoreError::NotFound(_)), "{error:?}");
        assert!(!format!("{error:?}").contains("Nope"));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn fetch_respects_the_size_limit_and_the_requested_range() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 5:* (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "* 1 FETCH (UID 5 FLAGS (\\Seen) INTERNALDATE \"17-Dec-2026 10:00:00 +0000\" RFC822.SIZE 22)\r\n\
                     * 2 FETCH (UID 6 FLAGS () INTERNALDATE \"17-Dec-2026 10:00:00 +0000\" RFC822.SIZE 5000)\r\n{tag} OK done\r\n",
                ),
                ("UID FETCH 5 (UID BODY.PEEK[])", "* 1 FETCH (UID 5 BODY[] {22}\r\nSubject: hi\r\n\r\nhello\r\n)\r\n{tag} OK done\r\n"),
                (
                    "UID FETCH 6 (UID BODY.PEEK[HEADER] BODYSTRUCTURE)",
                    "* 2 FETCH (UID 6 BODY[HEADER] {16}\r\nSubject: big\r\n\r\n \
                     BODYSTRUCTURE (\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 4980 80))\r\n{tag} OK done\r\n",
                ),
                // `20:*` past the newest UID: the server returns the newest.
                (
                    "UID FETCH 20:* (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "* 2 FETCH (UID 6 FLAGS () INTERNALDATE \"17-Dec-2026 10:00:00 +0000\" RFC822.SIZE 5000)\r\n{tag} OK done\r\n",
                ),
            ],
            None,
        )
        .await;
        let batch = session
            .fetch_messages("inbox", 5..=u32::MAX, FetchLimits::per_message(1000))
            .await
            .unwrap();
        assert_eq!(batch.uidvalidity, 7);
        assert_eq!(batch.messages.len(), 2);
        assert_eq!(
            batch.messages[0].content,
            FetchedContent::Full(b"Subject: hi\r\n\r\nhello\r\n".to_vec())
        );
        assert!(batch.messages[0].flags.seen);
        assert_eq!(
            batch.messages[0].internal_date,
            Some(Timestamp::from_millis(1_797_501_600_000))
        );
        let FetchedContent::HeaderOnly { header, parts } = &batch.messages[1].content else {
            panic!("expected the header only");
        };
        assert_eq!(header, b"Subject: big\r\n\r\n");
        assert_eq!((parts[0].path.as_str(), parts[0].size), ("1", 4980));
        assert_eq!(batch.messages[1].size, 5000);
        let past = session
            .fetch_messages("INBOX", 20..=u32::MAX, FetchLimits::per_message(1000))
            .await
            .unwrap();
        assert!(past.messages.is_empty());
        server.await.unwrap();
    }

    /// A server that omits `RFC822.SIZE` gives no size to compare: the
    /// body is not downloaded blindly. A listed message whose body does
    /// not come (expunged meanwhile, or left out) is `unavailable`, never
    /// silently skipped.
    #[tokio::test]
    async fn an_unknown_size_is_over_the_limit_and_missing_bodies_are_unavailable() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 5:6 (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "* 1 FETCH (UID 5 FLAGS ())\r\n* 2 FETCH (UID 6 FLAGS () RFC822.SIZE 9)\r\n{tag} OK done\r\n",
                ),
                ("UID FETCH 6 (UID BODY.PEEK[])", "{tag} OK done\r\n"),
                (
                    "UID FETCH 5 (UID BODY.PEEK[HEADER] BODYSTRUCTURE)",
                    "* 1 FETCH (UID 5 BODY[HEADER] {10}\r\nSubject: x \
                     BODYSTRUCTURE (\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 4 1))\r\n{tag} OK done\r\n",
                ),
            ],
            None,
        )
        .await;
        let batch = session
            .fetch_messages("INBOX", 5..=6, FetchLimits::per_message(1000))
            .await
            .unwrap();
        assert_eq!(batch.messages.len(), 1);
        assert_eq!(batch.unavailable, [6], "UID 6 was listed but not sent");
        assert_eq!(batch.through, 6);
        let message = &batch.messages[0];
        assert_eq!((message.uid, message.size), (5, u32::MAX));
        assert!(
            matches!(message.content, FetchedContent::HeaderOnly { .. }),
            "{:?}",
            message.content
        );
        server.await.unwrap();
    }

    /// Whole bodies stop at the batch budget; the batch says how far it
    /// reaches, and nothing past it is downloaded.
    #[tokio::test]
    async fn a_batch_ends_early_at_its_byte_budget() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 5:7 (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "* 1 FETCH (UID 5 FLAGS () RFC822.SIZE 9)\r\n\
                     * 2 FETCH (UID 6 FLAGS () RFC822.SIZE 9)\r\n\
                     * 3 FETCH (UID 7 FLAGS () RFC822.SIZE 9)\r\n{tag} OK done\r\n",
                ),
                (
                    "UID FETCH 5,6 (UID BODY.PEEK[])",
                    "* 1 FETCH (UID 5 BODY[] {9}\r\nSubject:a)\r\n\
                     * 2 FETCH (UID 6 BODY[] {9}\r\nSubject:b)\r\n{tag} OK done\r\n",
                ),
            ],
            None,
        )
        .await;
        let limits = FetchLimits {
            message_bytes: 1000,
            batch_bytes: 20,
        };
        let batch = session
            .fetch_messages("INBOX", 5..=7, limits)
            .await
            .unwrap();
        let uids: Vec<u32> = batch.messages.iter().map(|m| m.uid).collect();
        assert_eq!(uids, [5, 6]);
        assert_eq!(batch.through, 6);
        server.await.unwrap();
    }

    /// A tagged `NO [UNAVAILABLE]` to `UID FETCH` blames the server: it is
    /// `Network`, never a poison message.
    #[tokio::test]
    async fn a_busy_fetch_refusal_is_a_network_error() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 5:7 (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "{tag} NO [UNAVAILABLE] backend down\r\n",
                ),
                (
                    "UID FETCH 5:7 (UID FLAGS INTERNALDATE RFC822.SIZE)",
                    "{tag} NO Some messages could not be FETCHed\r\n",
                ),
            ],
            None,
        )
        .await;
        let error = session
            .fetch_messages("INBOX", 5..=7, FetchLimits::per_message(1000))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Network(_)), "{error:?}");
        // Without a code the refusal may be about one message: Protocol,
        // and the session stays usable.
        let error = session
            .fetch_messages("INBOX", 5..=7, FetchLimits::per_message(1000))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Protocol(_)), "{error:?}");
        assert!(!session.is_closed());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn flags_parts_search_and_append() {
        let (mut session, server) = scripted(
            FULL,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 5 (UID BODY.PEEK[2])",
                    "* 1 FETCH (UID 5 BODY[2] {4}\r\nabcd)\r\n{tag} OK done\r\n",
                ),
                (
                    "UID STORE 5,6 +FLAGS.SILENT (\\Flagged)",
                    "{tag} OK done\r\n",
                ),
                (
                    "UID SEARCH HEADER Message-ID \"<a@pulse.example>\"",
                    "* SEARCH 6 5\r\n{tag} OK done\r\n",
                ),
                (
                    "UID SEARCH SINCE 17-Dec-2026",
                    "* SEARCH\r\n{tag} OK done\r\n",
                ),
                SELECT_INBOX,
                (
                    "UID FETCH 1:* (UID FLAGS) (CHANGEDSINCE 90)",
                    "* 1 FETCH (UID 5 MODSEQ (95) FLAGS (\\Seen \\Flagged))\r\n{tag} OK done\r\n",
                ),
                (
                    "APPEND \"Sent Items\" (\\Seen) {10}",
                    "{tag} OK [APPENDUID 7 13] done\r\n",
                ),
            ],
            None,
        )
        .await;
        assert_eq!(
            session.fetch_part("INBOX", 7, 5, "2").await.unwrap(),
            b"abcd"
        );
        session
            .store_flags("INBOX", 7, &[5, 6], FlagChange::Add(Flag::Flagged))
            .await
            .unwrap();
        // A stale UIDVALIDITY sends nothing.
        let stale = session
            .store_flags("INBOX", 8, &[5], FlagChange::Add(Flag::Seen))
            .await
            .unwrap_err();
        assert!(matches!(stale, CoreError::NotFound(_)), "{stale:?}");
        assert_eq!(
            session
                .find_by_message_id("INBOX", "a@pulse.example")
                .await
                .unwrap(),
            vec![5, 6]
        );
        let injected = session
            .find_by_message_id("INBOX", "a@b\r\nA1 LOGOUT")
            .await
            .unwrap_err();
        assert!(matches!(injected, CoreError::Validation(_)), "{injected:?}");
        let since = session
            .uids_since("INBOX", Timestamp::from_millis(1_797_501_600_000))
            .await
            .unwrap();
        assert_eq!(
            since,
            UidSearch {
                uidvalidity: 7,
                uids: Vec::new()
            }
        );
        let flags = session
            .fetch_flags("INBOX", 1..=u32::MAX, Some(90))
            .await
            .unwrap();
        assert_eq!(flags.highest_modseq, Some(99));
        assert_eq!(flags.flags.len(), 1);
        assert!(flags.flags[0].1.seen && flags.flags[0].1.flagged);
        session.append("Sent Items", b"Subject: x").await.unwrap();
        server.await.unwrap();
    }

    /// RFC 5530 codes decide; the server's text is never kept.
    #[tokio::test]
    async fn a_refused_select_or_status_is_classified_by_its_code() {
        let (mut session, server) = scripted(
            BARE,
            vec![
                ("STATUS \"Gone\"", "{tag} NO [NONEXISTENT] zzz gone\r\n"),
                ("STATUS \"Busy\"", "{tag} NO [INUSE] zzz locked\r\n"),
                ("SELECT \"Busy\"", "{tag} NO [UNAVAILABLE] zzz offline\r\n"),
                ("SELECT \"Mine\"", "{tag} NO [NOPERM] zzz not yours\r\n"),
            ],
            None,
        )
        .await;
        let gone = session.folder_status("Gone").await.unwrap_err();
        assert!(matches!(gone, CoreError::NotFound(_)), "{gone:?}");
        let busy = session.folder_status("Busy").await.unwrap_err();
        assert!(busy.is_transient(), "{busy:?}");
        let busy = session
            .fetch_messages("Busy", 1..=5, FetchLimits::per_message(1000))
            .await
            .unwrap_err();
        assert!(busy.is_transient(), "{busy:?}");
        let refused = session
            .fetch_messages("Mine", 1..=5, FetchLimits::per_message(1000))
            .await
            .unwrap_err();
        assert!(matches!(refused, CoreError::Protocol(_)), "{refused:?}");
        for error in [gone, busy, refused] {
            assert!(!format!("{error:?}").contains("zzz"), "{error:?}");
        }
        server.await.unwrap();
    }

    /// The timeout is for silence, not for the whole command: a body that
    /// keeps arriving takes as long as it takes; a stall fails.
    #[tokio::test]
    async fn a_slow_but_steady_server_is_not_timed_out() {
        let (mut session, server) = scripted_with_timeout(
            BARE,
            vec![
                SELECT_INBOX,
                (
                    "UID FETCH 5 (UID BODY.PEEK[1])",
                    "* 1 FETCH (UID 5 BODY[1] {24}\r\nabc{pause}def{pause}ghi{pause}jkl{pause}mno{pause}pqr{pause}stu{pause}vwx)\r\n{tag} OK done\r\n",
                ),
                ("UID FETCH 5 (UID BODY.PEEK[1])", "{stall}"),
            ],
            None,
            Duration::from_secs(1),
        )
        .await;
        // Seven pauses of 200 ms: 1.4 s in all, past the 1 s timeout, while
        // no single silence comes near it.
        let part = session.fetch_part("INBOX", 7, 5, "1").await.unwrap();
        assert_eq!(part, b"abcdefghijklmnopqrstuvwx");
        let stalled = session.fetch_part("INBOX", 7, 5, "1").await.unwrap_err();
        assert!(stalled.is_transient(), "{stalled:?}");
        server.abort();
    }

    #[tokio::test]
    async fn a_broken_connection_closes_the_session() {
        let (mut session, server) = scripted(FULL, Vec::new(), None).await;
        server.await.unwrap(); // the script ends: the server hangs up
        let error = session.folder_status("INBOX").await.unwrap_err();
        assert!(error.is_transient(), "{error:?}");
        assert!(session.is_closed());
        let error = session.list_folders().await.unwrap_err();
        assert!(error.is_transient(), "{error:?}");
    }
}
