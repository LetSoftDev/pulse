//! [`MailSession`] over one async-imap session.

use std::ops::RangeInclusive;
use std::time::Duration;

use async_imap::Session;
use async_imap::types::{Flag as ImapFlag, Name};
use async_trait::async_trait;
use futures_util::TryStreamExt;
use pulse_core::model::{
    FetchLimits, FetchedBatch, Flag, FlagBatch, FlagChange, Folder, FolderStatus, IdleBaseline,
    IdleOutcome, UidSearch,
};
use pulse_core::ports::MailSession;
use pulse_core::{CoreResult, Timestamp};
use tokio::sync::Notify;

use super::capabilities::Features;
use super::move_messages::move_to;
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
    pub(super) features: Features,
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
    /// `PERMANENTFLAGS` names flags, and `\Seen` is not one of them: the
    /// server would drop a change of it without a word (RFC 3501 §7.1).
    seen_is_lost: bool,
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
            features: Features::default(),
            selected: None,
            timeout,
        };
        let capabilities = this
            .call(async |session| session.capabilities().await.map_err(imap))
            .await?;
        this.features = Features::of(&capabilities);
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
        let condstore = self.features.condstore;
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
            seen_is_lost: !mailbox.permanent_flags.is_empty()
                && !mailbox.permanent_flags.contains(&ImapFlag::Seen),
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
            .call(async move |session| {
                session.get_mut().take_reply();
                let uids = session.uid_search(query).await.map_err(imap)?;
                // A refused SEARCH must not read as "nothing found".
                EmailError::check_reply(session.get_mut().take_reply())?;
                Ok(uids)
            })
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
        let items = if self.features.condstore {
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
        let changed_since = changed_since.filter(|_| self.features.condstore);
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
        let seen = matches!(
            change,
            FlagChange::Add(Flag::Seen) | FlagChange::Remove(Flag::Seen)
        );
        if seen && self.selected.as_ref().is_some_and(|s| s.seen_is_lost) {
            return Err(EmailError::Refused.into());
        }
        self.call(async |session| fetch::store(session, uids, change).await)
            .await?;
        Ok(())
    }

    async fn move_messages(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
        target: &str,
    ) -> CoreResult<()> {
        uid_list(uids)?;
        let target = canonical(target);
        if canonical(folder) == target {
            return Err(EmailError::InvalidInput("a message cannot move to its own folder").into());
        }
        self.select_checked(folder, uidvalidity).await?;
        let support = self.features.moves;
        self.call(async |session| move_to(session, uids, &target, support).await)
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
#[path = "session_tests.rs"]
pub(super) mod tests;
