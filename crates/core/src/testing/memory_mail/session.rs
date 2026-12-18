//! The [`MailSession`] half: one logged-in user's view of the folders.

use std::ops::RangeInclusive;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Notify;

use super::server::{InMemoryMailServer, MemoryFolder, MemoryMessage, State};
use super::structure;
use crate::model::{
    FetchLimits, FetchedBatch, FetchedContent, FetchedMessage, Flag, FlagBatch, FlagChange, Folder,
    FolderStatus, IdleBaseline, IdleOutcome, MessageFlags, UidSearch,
};
use crate::ports::{MAX_IDLE_WAIT, MailSession};
use crate::{CoreError, CoreResult, Timestamp};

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

/// `uids`, or an empty range when its start is past its end: the port
/// answers that with an empty batch, and `BTreeMap::range` would panic.
fn nonempty(uids: RangeInclusive<u32>) -> RangeInclusive<u32> {
    if uids.start() > uids.end() {
        // Never matches: UIDs start at 1.
        0..=0
    } else {
        uids
    }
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

/// The header of a raw message: everything up to and including the first
/// blank line.
fn header_of(raw: &[u8]) -> Vec<u8> {
    let end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map_or(raw.len(), |at| at + 4);
    raw[..end].to_vec()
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
                highest_modseq: None,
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
        let range = nonempty(uids.clone());
        let refused = self.with_folder(folder, None, |folder| {
            Ok(folder.refused.iter().any(|uid| range.contains(uid)))
        })?;
        if refused {
            self.closed = true;
            return Err(CoreError::Protocol(
                "the server's answer could not be read".into(),
            ));
        }
        if self.with_folder(folder, None, |folder| {
            let denied = folder.denied.iter().any(|uid| range.contains(uid));
            Ok(folder.outage || folder.bodies_refused || denied)
        })? {
            return Err(CoreError::Protocol(
                "the mail server refused a command".into(),
            ));
        }
        self.with_folder(folder, None, |folder| {
            let mut batch = FetchedBatch {
                uidvalidity: folder.uidvalidity,
                messages: Vec::new(),
                unavailable: Vec::new(),
                through: *uids.end(),
            };
            let mut bytes: u64 = 0;
            for (uid, message) in folder.messages.range(nonempty(uids)) {
                let size = u32::try_from(message.raw.len()).unwrap_or(u32::MAX);
                let whole = size <= limits.message_bytes;
                if whole {
                    let taken = !batch.messages.is_empty() || !batch.unavailable.is_empty();
                    if taken && bytes + u64::from(size) > limits.batch_bytes {
                        batch.through = uid - 1;
                        break;
                    }
                    bytes += u64::from(size);
                }
                if folder.omitted.contains(uid) {
                    batch.unavailable.push(*uid);
                    continue;
                }
                let content = if whole {
                    FetchedContent::Full(message.raw.clone())
                } else {
                    FetchedContent::HeaderOnly {
                        header: header_of(&message.raw),
                        parts: structure::parts(&message.raw)
                            .into_iter()
                            .map(|part| part.meta)
                            .collect(),
                    }
                };
                batch.messages.push(FetchedMessage {
                    uid: *uid,
                    flags: message.flags,
                    internal_date: message.internal_date,
                    size,
                    content,
                });
            }
            Ok(batch)
        })
    }

    async fn fetch_flags(
        &mut self,
        folder: &str,
        uids: RangeInclusive<u32>,
        _changed_since: Option<u64>,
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
                .map(|(uid, message)| (*uid, message.flags))
                .collect();
            Ok(FlagBatch {
                uidvalidity: folder.uidvalidity,
                highest_modseq: None,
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
            for uid in uids {
                if let Some(message) = folder.messages.get_mut(uid) {
                    match change {
                        FlagChange::Add(flag) => set(&mut message.flags, flag, true),
                        FlagChange::Remove(flag) => set(&mut message.flags, flag, false),
                    }
                }
            }
            folder.changes += 1;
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
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.dropped()
    }
}
