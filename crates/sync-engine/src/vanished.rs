//! Mail that left a synced folder without Pulse: another program deleted
//! or moved it (ADR 0019). The provider is the source of truth for mail
//! (spec §03), so what was deleted there goes here too; what was only
//! filed elsewhere stays.

use std::collections::HashSet;

use pulse_core::model::{FolderCursor, FolderStatus, Message, MessageLocation};
use pulse_core::rules::{is_searchable_message_id, sync_plan, with_fallback_roles};
use pulse_core::services::forget_gone_messages;
use pulse_core::{AccountId, CoreError, CoreResult, MessageId, Timestamp};

use crate::SyncContext;
use crate::connection::Connection;
use crate::fetch::uidvalidity_changed;
use crate::marks::take_over_flags;
use crate::whereabouts::{Place, Whereabouts};

/// Messages looked up per pass, a search per folder each: new mail must
/// not wait long after a large clean-up. The next pass goes on at once.
const LOOKUPS_PER_PASS: usize = 25;

/// What the worker knows about a folder's missing mail between passes.
#[derive(Debug, Default)]
pub(crate) struct Compared {
    /// The folder's state when its mail was last compared: until messages
    /// are missing from the count, there is nothing to look for.
    at: Option<FolderStatus>,
    /// UIDVALIDITY and UID of messages whose whereabouts are not known:
    /// not asked about again on this connection.
    unsure: HashSet<(u32, u32)>,
}

impl Compared {
    /// Whether a message may have left since the last comparison. New mail
    /// raises UIDNEXT and the count alike; a UID the server skipped only
    /// costs a needless comparison.
    fn may_miss(&self, status: &FolderStatus) -> bool {
        self.at.as_ref().is_none_or(|at| {
            at.uidvalidity != status.uidvalidity
                || status.uid_next.saturating_sub(at.uid_next)
                    != status.messages.saturating_sub(at.messages)
                || status.messages < at.messages
        })
    }
}

/// Compares the stored mail of `cursor`'s folder with the server's, whose
/// state at the start of the pass was `status`. Returns whether more is
/// left for the next pass.
pub(crate) async fn compare_folder(
    conn: &mut Connection,
    ctx: &SyncContext,
    cursor: &FolderCursor,
    status: &FolderStatus,
    compared: &mut Compared,
) -> CoreResult<bool> {
    if !compared.may_miss(status) {
        compared.at = Some(*status);
        return Ok(false);
    }
    let (account, folder) = (cursor.account_id, cursor.folder.as_str());
    // Read before the search: what is stored now was on the server before
    // it, so a UID the search lacks has left.
    let stored = ctx
        .store
        .located_in(account, folder, cursor.uidvalidity)
        .await?;
    let (mut missing, mut still_here) = (Vec::new(), None);
    if !stored.is_empty() {
        let everything = Timestamp::from_millis(0);
        let result = conn.session().await?.uids_since(folder, everything).await;
        let listed = conn.after(result)?;
        if listed.uidvalidity != cursor.uidvalidity {
            return Err(uidvalidity_changed());
        }
        if listed.uids.len() < usize::try_from(status.messages).unwrap_or(usize::MAX) {
            // It lists fewer than it counts: it may be holding mail back,
            // or one left just now. The next pass looks again.
            return Ok(false);
        }
        let listed: HashSet<u32> = listed.uids.into_iter().collect();
        let (present, absent): (Vec<_>, Vec<_>) = stored
            .into_iter()
            .partition(|(uid, _)| listed.contains(uid));
        missing = absent;
        missing.retain(|(uid, _)| !compared.unsure.contains(&(cursor.uidvalidity, *uid)));
        still_here = present.last().map(|(_, id)| *id);
    }
    let more = missing.len() > LOOKUPS_PER_PASS;
    missing.truncate(LOOKUPS_PER_PASS);
    if !missing.is_empty() {
        settle(conn, ctx, cursor, (&missing, still_here), compared).await?;
    }
    if !more {
        compared.at = Some(*status);
    }
    Ok(more)
}

/// Finds out where the `missing` messages are, and follows. `still_here`
/// is a message the folder still has: a server that cannot find that one
/// cannot tell that another is gone.
async fn settle(
    conn: &mut Connection,
    ctx: &SyncContext,
    cursor: &FolderCursor,
    (missing, still_here): (&[(u32, MessageId)], Option<MessageId>),
    compared: &mut Compared,
) -> CoreResult<()> {
    let account = conn.account().clone();
    // Not the stored list: the message may be in a folder made since.
    let result = conn.session().await?.list_folders().await;
    let folders = with_fallback_roles(conn.after(result)?);
    let synced = sync_plan(account.provider, &folders).map_or(Vec::new(), |plan| plan.folders);
    let ids: Vec<MessageId> = missing.iter().map(|(_, id)| *id).collect();
    let jobs = ctx.store.jobs_for_messages(&ids).await?;
    let messages = ctx.store.messages(&ids).await?;
    let known = match still_here {
        Some(id) => ctx.store.messages(&[id]).await?.pop(),
        None => None,
    };

    let mut wanted: Vec<(MessageLocation, &Message)> = Vec::new();
    for (uid, id) in missing {
        let old = MessageLocation {
            folder: cursor.folder.clone(),
            uidvalidity: cursor.uidvalidity,
            uid: *uid,
        };
        // Deleted here meanwhile, by the user.
        let Some(message) = messages.iter().find(|message| message.id == *id) else {
            continue;
        };
        let places = ctx.store.message_locations(*id).await?;
        if places
            .iter()
            .any(|at| *at != old && synced.contains(&at.folder))
        {
            // Mail to oneself, deleted from one of its two folders.
            ctx.store.move_location(account.id, &old, None).await?;
        } else if jobs.iter().any(|job| job.message_id == *id)
            || !is_searchable_message_id(&message.message_id_header)
        {
            compared.unsure.insert((old.uidvalidity, old.uid));
        } else {
            wanted.push((old, message));
        }
    }

    let headers = wanted
        .iter()
        .map(|(_, message)| &*message.message_id_header);
    let headers: Vec<&str> = headers.collect();
    let known = known.map(|message| (cursor.folder.clone(), message.message_id_header));
    let found = Whereabouts::ask(conn, &folders, &headers, known).await?;
    let mut gone = Vec::new();
    for ((old, message), place) in wanted.into_iter().zip(found) {
        match place {
            Place::Gone => gone.push(message.id),
            // Still where it was: the list was wrong, not the store.
            Place::At(new) if new != old => follow(conn, ctx, account.id, (&old, &new)).await?,
            Place::At(_) | Place::Unsure => {
                compared.unsure.insert((old.uidvalidity, old.uid));
            }
        }
    }
    if gone.is_empty() {
        return Ok(());
    }
    tracing::info!(messages = gone.len(), "mail deleted by another program");
    forget(ctx, account.id, &gone).await
}

/// The message at `old` is at `new` now. Its flags there are read once, for
/// what changed on the way (the star taken off, then archived): a folder that
/// is not synced is not looked at again.
async fn follow(
    conn: &mut Connection,
    ctx: &SyncContext,
    account: AccountId,
    (old, new): (&MessageLocation, &MessageLocation),
) -> CoreResult<()> {
    let result = conn
        .session()
        .await?
        .fetch_flags(&new.folder, new.uid..=new.uid, None)
        .await;
    let flags = match conn.after(result) {
        Ok(batch) => Some(batch).filter(|batch| batch.uidvalidity == new.uidvalidity),
        Err(CoreError::NotFound(_) | CoreError::Protocol(_)) => None,
        Err(other) => return Err(other),
    };
    ctx.store.move_location(account, old, Some(new)).await?;
    match flags {
        Some(batch) => take_over_flags(ctx, account, &new.folder, &batch).await,
        None => Ok(()),
    }
}

async fn forget(ctx: &SyncContext, account: AccountId, gone: &[MessageId]) -> CoreResult<()> {
    match forget_gone_messages(&*ctx.store, &*ctx.blobs, &ctx.events, account, gone).await {
        // A send of one began meanwhile: it stays until the next comparison.
        Err(CoreError::Validation(_)) => Ok(()),
        other => other,
    }
}
