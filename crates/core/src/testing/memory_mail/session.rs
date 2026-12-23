//! The [`MailSession`] half: one logged-in user's view of the folders.

use std::ops::RangeInclusive;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Notify;

use self::fetch::{header_of, nonempty};
use super::server::{InMemoryMailServer, MemoryFolder, MemoryMessage, State};
use super::structure;
use crate::model::{
    FetchLimits, FetchedBatch, Flag, FlagBatch, FlagChange, Folder, FolderStatus, IdleBaseline,
    IdleOutcome, MessageFlags, UidSearch,
};
use crate::ports::{MAX_IDLE_WAIT, MailSession};
use crate::{CoreError, CoreResult, Timestamp};

#[path = "session_fetch.rs"]
mod fetch;

pub(super) struct MemorySession {
    server: InMemoryMailServer,
    login: String,
    /// Set by a refused fetch: every later call fails with `Network`, as
    /// on a real connection after an answer that could not be parsed.
    closed: bool,
    /// The server's outage count when this session opened: a later
    /// outage closes it ([`InMemoryMailServer::set_offline`]).
    opened_after: u32,
}

impl MemorySession {
    pub(super) fn new(server: InMemoryMailServer, login: String, opened_after: u32) -> Self {
        Self {
            server,
            login,
            closed: false,
            opened_after,
        }
    }

    /// Whether an earlier refusal or an outage ended the connection.
    fn dropped(&self) -> bool {
        self.closed || self.server.state().outages != self.opened_after
    }

    fn check_open(&self) -> CoreResult<()> {
        if self.dropped() {
            return Err(CoreError::Network("the connection is closed".into()));
        }
        Ok(())
    }

    /// Runs `action` on the folder; `NotFound` if it does not exist or, when
    /// `uidvalidity` is given, if it changed.
    fn with_folder<T>(
        &self,
        name: &str,
        uidvalidity: Option<u32>,
        action: impl FnOnce(&mut MemoryFolder) -> CoreResult<T>,
    ) -> CoreResult<T> {
        self.check_open()?;
        let mut state = self.server.state();
        let folder = Self::folder(&mut state, &self.login, name)?;
        if uidvalidity.is_some_and(|expected| expected != folder.uidvalidity) {
            return Err(CoreError::NotFound(
                "the folder's UIDVALIDITY changed".into(),
            ));
        }
        action(folder)
    }

    fn folder<'a>(
        state: &'a mut State,
        login: &str,
        name: &str,
    ) -> CoreResult<&'a mut MemoryFolder> {
        let name = if name.eq_ignore_ascii_case("INBOX") {
            "INBOX"
        } else {
            name
        };
        state
            .users
            .get_mut(login)
            .and_then(|user| user.folders.get_mut(name))
            .ok_or_else(|| CoreError::NotFound("no such folder".into()))
    }

    fn changes(&self, folder: &str) -> CoreResult<u64> {
        self.with_folder(folder, None, |folder| Ok(folder.changes))
    }
}

/// Whether two names are the same folder (INBOX is case-insensitive).
fn same_folder(one: &str, other: &str) -> bool {
    one == other || (one.eq_ignore_ascii_case("INBOX") && other.eq_ignore_ascii_case("INBOX"))
}

fn set(flags: &mut MessageFlags, flag: Flag, value: bool) {
    match flag {
        Flag::Seen => flags.seen = value,
        Flag::Answered => flags.answered = value,
        Flag::Flagged => flags.flagged = value,
        Flag::Deleted => flags.deleted = value,
        Flag::Draft => flags.draft = value,
    }
}

#[async_trait]
impl MailSession for MemorySession {
    async fn list_folders(&mut self) -> CoreResult<Vec<Folder>> {
        self.check_open()?;
        let state = self.server.state();
        let user = state
            .users
            .get(&self.login)
            .ok_or_else(|| CoreError::Auth("logged out".into()))?;
        Ok(user
            .folders
            .iter()
            .map(|(name, folder)| Folder {
                name: name.clone(),
                role: folder.role,
            })
            .collect())
    }

    async fn folder_status(&mut self, folder: &str) -> CoreResult<FolderStatus> {
        self.with_folder(folder, None, |folder| {
            Ok(FolderStatus {
                uidvalidity: folder.uidvalidity,
                uid_next: folder.uid_next,
                highest_modseq: folder.highest_modseq(),
                messages: u32::try_from(folder.messages.len()).unwrap_or(u32::MAX),
            })
        })
    }

    async fn fetch_messages(
        &mut self,
        folder: &str,
        uids: RangeInclusive<u32>,
        limits: FetchLimits,
    ) -> CoreResult<FetchedBatch> {
        self.fetch_batch(folder, uids, limits)
    }

    async fn fetch_flags(
        &mut self,
        folder: &str,
        uids: RangeInclusive<u32>,
        changed_since: Option<u64>,
    ) -> CoreResult<FlagBatch> {
        self.with_folder(folder, None, |folder| {
            if folder.outage {
                return Err(CoreError::Protocol(
                    "the mail server refused a command".into(),
                ));
            }
            let flags = folder
                .messages
                .range(nonempty(uids))
                .filter(|(_, message)| changed_since.is_none_or(|since| message.modseq > since))
                .map(|(uid, message)| (*uid, message.flags))
                .collect();
            Ok(FlagBatch {
                uidvalidity: folder.uidvalidity,
                highest_modseq: folder.highest_modseq(),
                flags,
            })
        })
    }

    async fn fetch_part(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uid: u32,
        part_path: &str,
    ) -> CoreResult<Vec<u8>> {
        let refused = self.with_folder(folder, Some(uidvalidity), |folder| {
            Ok(folder.parts_refused.contains(&uid))
        })?;
        if refused {
            self.closed = true;
            return Err(CoreError::Protocol(
                "the server's answer could not be read".into(),
            ));
        }
        self.with_folder(folder, Some(uidvalidity), |folder| {
            let message = folder
                .messages
                .get(&uid)
                .ok_or_else(|| CoreError::NotFound("no such message".into()))?;
            structure::parts(&message.raw)
                .into_iter()
                .find(|part| part.meta.path == part_path)
                .map(|part| part.body)
                .ok_or_else(|| CoreError::NotFound("no such part".into()))
        })
    }

    async fn uids_since(&mut self, folder: &str, since: Timestamp) -> CoreResult<UidSearch> {
        self.with_folder(folder, None, |folder| {
            let uids = folder
                .messages
                .iter()
                .filter(|(_, message)| message.internal_date.is_none_or(|date| date >= since))
                .map(|(uid, _)| *uid)
                .collect();
            Ok(UidSearch {
                uidvalidity: folder.uidvalidity,
                uids,
            })
        })
    }

    async fn store_flags(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
        change: FlagChange,
    ) -> CoreResult<()> {
        if uids.is_empty() {
            return Err(CoreError::Validation("no messages given".into()));
        }
        self.with_folder(folder, Some(uidvalidity), |folder| {
            if folder.flags_refused {
                return Err(CoreError::Protocol("the folder is read-only".into()));
            }
            folder.changes += 1;
            for uid in uids {
                if let Some(message) = folder.messages.get_mut(uid) {
                    message.modseq = folder.changes;
                    match change {
                        FlagChange::Add(flag) => set(&mut message.flags, flag, true),
                        FlagChange::Remove(flag) => set(&mut message.flags, flag, false),
                    }
                }
            }
            Ok(())
        })?;
        self.server.shared.changed.notify_waiters();
        Ok(())
    }

    async fn move_messages(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
        target: &str,
    ) -> CoreResult<()> {
        if uids.is_empty() {
            return Err(CoreError::Validation("no messages given".into()));
        }
        if same_folder(folder, target) {
            return Err(CoreError::Validation(
                "a message cannot move to its own folder".into(),
            ));
        }
        // Checks the connection, the folder and its UIDVALIDITY.
        self.with_folder(folder, Some(uidvalidity), |folder| {
            if folder.moves_refused {
                return Err(CoreError::Protocol("the server refused the move".into()));
            }
            Ok(())
        })?;
        let mut state = self.server.state();
        // Checked before anything leaves the source: a missing target moves
        // nothing.
        Self::folder(&mut state, &self.login, target)?;
        let source = Self::folder(&mut state, &self.login, folder)?;
        let taken: Vec<MemoryMessage> = uids
            .iter()
            .filter_map(|uid| source.messages.remove(uid))
            .collect();
        source.changes += 1;
        let target = Self::folder(&mut state, &self.login, target)?;
        for message in taken {
            target.add(message);
        }
        drop(state);
        self.server.shared.changed.notify_waiters();
        Ok(())
    }

    async fn find_by_message_id(&mut self, folder: &str, message_id: &str) -> CoreResult<Vec<u32>> {
        if message_id.contains(['\r', '\n']) {
            return Err(CoreError::Validation(
                "a Message-ID cannot contain a line break".into(),
            ));
        }
        let wanted = format!("message-id: <{}>", message_id.to_ascii_lowercase());
        self.with_folder(folder, None, |folder| {
            if folder.searches_refused {
                return Err(CoreError::Protocol("the search was refused".into()));
            }
            Ok(folder
                .messages
                .iter()
                .filter(|(_, message)| {
                    String::from_utf8_lossy(&header_of(&message.raw))
                        .to_ascii_lowercase()
                        .lines()
                        .any(|line| line.trim_end() == wanted)
                })
                .map(|(uid, _)| *uid)
                .collect())
        })
    }

    async fn append(&mut self, folder: &str, mime: &[u8]) -> CoreResult<()> {
        self.with_folder(folder, None, |folder| {
            let flags = MessageFlags {
                seen: true,
                ..MessageFlags::default()
            };
            folder.add(MemoryMessage {
                flags,
                internal_date: None,
                raw: mime.to_vec(),
                modseq: 0,
            });
            Ok(())
        })?;
        self.server.shared.changed.notify_waiters();
        Ok(())
    }

    async fn idle(
        &mut self,
        folder: &str,
        synced: IdleBaseline,
        max_wait: Duration,
        wake: &Notify,
    ) -> CoreResult<IdleOutcome> {
        let current = self.with_folder(folder, None, |folder| {
            Ok((folder.uidvalidity, folder.uid_next))
        })?;
        if current != (synced.uidvalidity, synced.uid_next) {
            return Ok(IdleOutcome::Changed);
        }
        let start = self.changes(folder)?;
        let timer = tokio::time::sleep(max_wait.min(MAX_IDLE_WAIT));
        tokio::pin!(timer);
        loop {
            // Registered before the check, so a change in between is not lost.
            let changed = self.server.shared.changed.notified();
            if self.changes(folder)? != start {
                return Ok(IdleOutcome::Changed);
            }
            tokio::select! {
                () = changed => {}
                () = wake.notified() => return Ok(IdleOutcome::Woken),
                () = &mut timer => return Ok(IdleOutcome::TimedOut),
            }
        }
    }

    async fn logout(&mut self) -> CoreResult<()> {
        if std::mem::take(&mut self.server.state().hang_logout) {
            std::future::pending::<()>().await;
        }
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.dropped()
    }
}
