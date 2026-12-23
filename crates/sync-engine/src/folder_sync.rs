//! One sync pass over one folder (spec §4): UIDVALIDITY check, new mail,
//! a bounded slice of backfill, flag changes, and mail that left.

use std::ops::RangeInclusive;
use std::time::Duration;

use pulse_core::events::CoreEvent;
use pulse_core::model::{
    Account, FolderCursor, FolderStatus, IdleBaseline, IncomingMessage, UnreadableMessage,
};
use pulse_core::services::IngestService;
use pulse_core::{CoreError, CoreResult, MessageId, Timestamp};

use crate::SyncContext;
use crate::connection::Connection;
use crate::fetch::{Source, fetch_range, uidvalidity_changed};
use crate::notify;
use crate::retry::retry_unreadable;
use crate::vanished::{Compared, compare_folder};

/// Backfill batches per pass, so new mail is never stuck behind a long
/// history download: the worker runs the next pass at once while
/// [`PassOutcome::unfinished`] is set.
const BACKFILL_BATCHES_PER_PASS: u32 = 4;

/// What a pass did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PassOutcome {
    /// The folder state the pass synced up to: IDLE's baseline.
    pub(crate) synced: IdleBaseline,
    /// New messages stored.
    pub(crate) inserted: usize,
    /// More history is left to backfill, or more missing mail to look for:
    /// the next pass is to run at once.
    pub(crate) unfinished: bool,
}

/// One folder's sync state kept by the worker between passes.
#[derive(Debug, Default)]
pub(crate) struct FolderMemory {
    /// When flags were last re-read without CONDSTORE.
    pub(crate) flags_read_at: Option<Timestamp>,
    /// The folder has no CONDSTORE: its flags are re-read every
    /// `flag_refresh`.
    polled: bool,
    /// For finding mail that left the folder.
    compared: Compared,
}

impl FolderMemory {
    /// When the flags are to be re-read next, if that goes by the clock.
    pub(crate) fn flags_due(&self, refresh: Duration) -> Option<Timestamp> {
        self.flags_read_at
            .filter(|_| self.polled)
            .map(|at| at.plus(refresh))
    }
}

/// Syncs `folder` once. A UIDVALIDITY change found on the way resets
/// the folder and starts again from the new state.
pub(crate) async fn sync_folder(
    conn: &mut Connection,
    ctx: &SyncContext,
    ingest: &IngestService,
    folder: &str,
    memory: &mut FolderMemory,
) -> CoreResult<PassOutcome> {
    match sync_pass(conn, ctx, ingest, folder, memory).await {
        Err(CoreError::NotFound(_)) => {
            // The folder vanished or its UIDVALIDITY changed: the status
            // call in the next pass decides which.
            sync_pass(conn, ctx, ingest, folder, memory).await
        }
        other => other,
    }
}

async fn sync_pass(
    conn: &mut Connection,
    ctx: &SyncContext,
    ingest: &IngestService,
    folder: &str,
    memory: &mut FolderMemory,
) -> CoreResult<PassOutcome> {
    let account = conn.account().clone();
    let result = conn.session().await?.folder_status(folder).await;
    let status = conn.after(result)?;
    let mut cursor = current_cursor(ctx, &account, folder, &status).await?;
    let source = Source {
        folder,
        uidvalidity: status.uidvalidity,
        uid_next: status.uid_next,
    };
    let mut outcome = PassOutcome {
        synced: IdleBaseline {
            uidvalidity: status.uidvalidity,
            uid_next: status.uid_next,
        },
        inserted: 0,
        unfinished: false,
    };
    let mut pass = Pass {
        conn,
        ctx,
        ingest,
        account: &account,
        source: &source,
        cursor: &mut cursor,
        withheld: false,
    };
    let arrived = pass.new_mail(status.uid_next.saturating_sub(1)).await?;
    outcome.inserted += arrived.len();
    notify::new_mail(ctx, &arrived).await;
    if pass.withheld {
        // The server sends nothing from this folder now: the next pass
        // (after IDLE, or a wake) asks again; the other folders go on.
        tracing::debug!("the server withholds a folder's mail");
        return Ok(outcome);
    }
    let retried = retry_unreadable(pass.conn, ctx, ingest, &account, &source).await?;
    outcome.inserted += retried.inserted;
    notify::new_mail(ctx, &retried.arrived).await;
    let floor = history_floor(pass.conn, ctx, &account, folder, &status).await?;
    outcome.inserted += pass.backfill(floor).await?;
    if pass.withheld {
        return Ok(outcome);
    }
    // By the range, not `backfill_done`: a pass that has nothing to fetch
    // must not be run again at once.
    outcome.unfinished = pass
        .cursor
        .next_backfill_range(ctx.settings.batch_size)
        .is_some();

    refresh_flags(pass.conn, ctx, folder, &status, pass.cursor, memory).await?;
    let compared = &mut memory.compared;
    outcome.unfinished |= compare_folder(pass.conn, ctx, pass.cursor, &status, compared).await?;
    pass.store(Vec::new(), Vec::new()).await?;
    Ok(outcome)
}

/// One pass's fetching and storing, with the cursor it moves.
struct Pass<'a> {
    conn: &'a mut Connection,
    ctx: &'a SyncContext,
    ingest: &'a IngestService,
    account: &'a Account,
    source: &'a Source<'a>,
    cursor: &'a mut FolderCursor,
    /// A fetch found the folder withheld ([`Fetched::withheld`]): the
    /// pass stops fetching from it.
    ///
    /// [`Fetched::withheld`]: crate::fetch::Fetched
    withheld: bool,
}

impl Pass<'_> {
    /// New mail, in explicit ranges up to `newest` (from the UIDNEXT seen
    /// at the start): the cursor moves to each batch's `through` even
    /// when UIDs in it are missing (expunged), so they are never asked
    /// for again. Returns the messages stored: mail that arrived.
    async fn new_mail(&mut self, newest: u32) -> CoreResult<Vec<MessageId>> {
        let mut inserted = Vec::new();
        while self.cursor.high_uid < newest {
            let end = self
                .cursor
                .high_uid
                .saturating_add(self.ctx.settings.batch_size)
                .min(newest);
            let range = self.cursor.high_uid + 1..=end;
            let mut fetched = fetch_range(self.conn, self.ctx, self.source, range).await?;
            if fetched.withheld {
                self.withheld = true;
                break;
            }
            self.cursor.advance_high(fetched.through);
            // Mail that arrived: fetched later, it is still new mail.
            for record in &mut fetched.unreadable {
                record.arrived = true;
            }
            inserted.extend(self.store(fetched.messages, fetched.unreadable).await?);
        }
        Ok(inserted)
    }

    /// History, newest first, down to `floor` (the history window), at
    /// most [`BACKFILL_BATCHES_PER_PASS`] ranges. A range the byte budget
    /// cuts short is finished in more batches before the cursor moves
    /// below it.
    async fn backfill(&mut self, floor: u32) -> CoreResult<usize> {
        let mut inserted = 0;
        for _ in 0..BACKFILL_BATCHES_PER_PASS {
            let Some(range) = self
                .cursor
                .next_backfill_range(self.ctx.settings.batch_size)
            else {
                break;
            };
            let bottom = (*range.start()).max(floor);
            if bottom > *range.end() {
                self.cursor.record_backfill(floor, true);
                self.store(Vec::new(), Vec::new()).await?;
                break;
            }
            let mut next = bottom;
            loop {
                let fetched =
                    fetch_range(self.conn, self.ctx, self.source, next..=*range.end()).await?;
                if fetched.withheld {
                    self.withheld = true;
                    return Ok(inserted);
                }
                let done = fetched.through >= *range.end();
                if done {
                    self.cursor.record_backfill(bottom, bottom <= floor);
                }
                inserted += self
                    .store(fetched.messages, fetched.unreadable)
                    .await?
                    .len();
                if done {
                    break;
                }
                next = fetched.through + 1;
            }
        }
        Ok(inserted)
    }

    async fn store(
        &mut self,
        messages: Vec<IncomingMessage>,
        unreadable: Vec<UnreadableMessage>,
    ) -> CoreResult<Vec<MessageId>> {
        store(self.ingest, self.account, messages, unreadable, self.cursor).await
    }
}

/// The stored cursor, or a new one when the folder is new or its
/// UIDVALIDITY changed (then everything stored from it is dropped first).
async fn current_cursor(
    ctx: &SyncContext,
    account: &Account,
    folder: &str,
    status: &FolderStatus,
) -> CoreResult<FolderCursor> {
    match ctx.store.cursor(account.id, folder).await? {
        Some(cursor) if cursor.uidvalidity == status.uidvalidity => Ok(cursor),
        stale => {
            if stale.is_some() {
                ctx.store.reset_folder(account.id, folder).await?;
            }
            Ok(FolderCursor::new(
                account.id,
                folder,
                status.uidvalidity,
                status.uid_next,
            ))
        }
    }
}

/// The lowest UID inside the account's history window; 1 for "all".
async fn history_floor(
    conn: &mut Connection,
    ctx: &SyncContext,
    account: &Account,
    folder: &str,
    status: &FolderStatus,
) -> CoreResult<u32> {
    let Some(days) = account.history_days else {
        return Ok(1);
    };
    let window = Duration::from_secs(u64::from(days) * 24 * 60 * 60);
    let millis = i64::try_from(window.as_millis()).unwrap_or(i64::MAX);
    let since = Timestamp::from_millis(ctx.clock.now().as_millis().saturating_sub(millis));
    let result = conn.session().await?.uids_since(folder, since).await;
    let search = conn.after(result)?;
    if search.uidvalidity != status.uidvalidity {
        return Err(uidvalidity_changed());
    }
    // Nothing in the window: nothing to backfill.
    Ok(search.uids.first().copied().unwrap_or(status.uid_next))
}

/// Takes over `\Seen` set or removed on the server (another client read
/// the mail, or marked it unread; ADR 0016).
/// With CONDSTORE only changes since the stored HIGHESTMODSEQ are read;
/// without it, the newest `flag_window` UIDs every `flag_refresh`.
async fn refresh_flags(
    conn: &mut Connection,
    ctx: &SyncContext,
    folder: &str,
    status: &FolderStatus,
    cursor: &mut FolderCursor,
    memory: &mut FolderMemory,
) -> CoreResult<()> {
    memory.polled = status.highest_modseq.is_none();
    if cursor.high_uid == 0 {
        return Ok(());
    }
    let now = ctx.clock.now();
    let (range, since): (RangeInclusive<u32>, Option<u64>) =
        match (status.highest_modseq, cursor.highest_modseq) {
            (Some(server), Some(known)) if server == known => return Ok(()),
            (Some(_), Some(known)) => (1..=cursor.high_uid, Some(known)),
            _ => {
                let due = memory
                    .flags_read_at
                    .is_none_or(|at| now >= at.plus(ctx.settings.flag_refresh));
                if !due {
                    return Ok(());
                }
                let low = cursor
                    .high_uid
                    .saturating_sub(ctx.settings.flag_window)
                    .max(1);
                (low..=cursor.high_uid, None)
            }
        };
    let result = conn
        .session()
        .await?
        .fetch_flags(folder, range, since)
        .await;
    let batch = conn.after(result)?;
    if batch.uidvalidity != cursor.uidvalidity {
        return Err(uidvalidity_changed());
    }
    let flags: Vec<(u32, bool)> = batch
        .flags
        .iter()
        .map(|(uid, flags)| (*uid, flags.seen))
        .collect();
    let changed = ctx
        .store
        .apply_server_seen(cursor.account_id, folder, cursor.uidvalidity, &flags)
        .await?;
    if !changed.is_empty() {
        ctx.events.publish(CoreEvent::ConversationsChanged {
            account: cursor.account_id,
        });
    }
    for conversation in changed {
        ctx.events
            .publish(CoreEvent::MessagesChanged { conversation });
    }
    cursor.highest_modseq = batch.highest_modseq.or(status.highest_modseq);
    memory.flags_read_at = Some(now);
    Ok(())
}

/// Stores one batch with the cursor that moves past it; returns the new
/// messages.
async fn store(
    ingest: &IngestService,
    account: &Account,
    messages: Vec<IncomingMessage>,
    unreadable: Vec<UnreadableMessage>,
    cursor: &FolderCursor,
) -> CoreResult<Vec<MessageId>> {
    let outcome = ingest
        .ingest_folder(account, messages, unreadable, Some(cursor.clone()))
        .await?;
    Ok(outcome.inserted)
}
