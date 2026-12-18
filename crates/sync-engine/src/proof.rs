//! Whether the server serves a folder's mail, asked when a range gave
//! nothing but refusals (`fetch.rs`): a refusal alone cannot tell a
//! message at fault from a server in trouble.

use std::ops::RangeInclusive;

use pulse_core::model::FetchLimits;
use pulse_core::{AccountId, CoreError, CoreResult};

use crate::SyncContext;
use crate::connection::Connection;
use crate::fetch::{Source, uidvalidity_changed};

/// What the folder's other messages showed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Proof {
    /// The server sent another message's header: the refusals are the
    /// messages' own.
    Served,
    /// The folder holds no other message that could show it (the refused
    /// ones are all it has, apart from messages already recorded).
    NoOtherMail,
    /// The server lists the folder's messages but sends none of them, or
    /// does not even list them: an outage.
    Withheld,
}

/// The first window of UIDs searched on each side of the range; each next
/// one is [`WINDOW_GROWTH`] times wider, so a sparse folder is crossed in
/// a few fetches (eight reach UID 1 from anywhere).
const FIRST_WINDOW: u32 = 16;
const WINDOW_GROWTH: u32 = 16;

/// Other messages whose header is asked for, nearest first.
const PROOF_TRIES: usize = 8;

/// Asks for the headers of the messages nearest to `range` on either
/// side, found by listing their flags in widening windows. Messages
/// already recorded as unreadable are no proof and are skipped.
pub(crate) async fn prove(
    conn: &mut Connection,
    ctx: &SyncContext,
    source: &Source<'_>,
    range: &RangeInclusive<u32>,
) -> CoreResult<Proof> {
    let account = conn.account().id;
    let recorded = recorded(ctx, account, source).await?;
    let Some(nearest) = nearest_messages(conn, source, range, &recorded).await? else {
        return Ok(Proof::Withheld);
    };
    if nearest.is_empty() {
        return Ok(Proof::NoOtherMail);
    }
    for uid in nearest {
        let result = conn
            .session()
            .await?
            .fetch_messages(source.folder, uid..=uid, FetchLimits::per_message(0))
            .await;
        match conn.after(result) {
            Ok(batch) if batch.uidvalidity != source.uidvalidity => {
                return Err(uidvalidity_changed());
            }
            Ok(batch) if !batch.messages.is_empty() => return Ok(Proof::Served),
            // Expunged meanwhile.
            Ok(_) => {}
            // An answer too deeply nested to read is data too.
            Err(CoreError::Protocol(_)) if !conn.is_open() => return Ok(Proof::Served),
            Err(CoreError::Protocol(_)) => {}
            Err(other) => return Err(other),
        }
    }
    Ok(Proof::Withheld)
}

/// UIDs of the folder already recorded as unreadable.
async fn recorded(
    ctx: &SyncContext,
    account: AccountId,
    source: &Source<'_>,
) -> CoreResult<Vec<u32>> {
    let records = ctx.store.unreadable_messages(account).await?;
    Ok(records
        .into_iter()
        .filter(|r| r.location.folder == source.folder)
        .filter(|r| r.location.uidvalidity == source.uidvalidity)
        .map(|r| r.location.uid)
        .collect())
}

/// Up to [`PROOF_TRIES`] other messages of the folder, nearest to `range`
/// first; `None` when the server refuses to list them.
async fn nearest_messages(
    conn: &mut Connection,
    source: &Source<'_>,
    range: &RangeInclusive<u32>,
    skip: &[u32],
) -> CoreResult<Option<Vec<u32>>> {
    let top = source.uid_next.saturating_sub(1);
    // The next UID to look at on each side; 0 / past `top` when done.
    let mut below = range.start().saturating_sub(1);
    let mut above = range.end().saturating_add(1);
    let mut width = FIRST_WINDOW;
    let mut found = Vec::new();
    while found.len() < PROOF_TRIES && (below >= 1 || above <= top) {
        if below >= 1 {
            let low = below.saturating_sub(width - 1).max(1);
            let Some(uids) = list(conn, source, low..=below).await? else {
                return Ok(None);
            };
            found.extend(uids.into_iter().filter(|uid| !skip.contains(uid)));
            below = low - 1;
        }
        if above <= top {
            let high = above.saturating_add(width - 1).min(top);
            let Some(uids) = list(conn, source, above..=high).await? else {
                return Ok(None);
            };
            found.extend(uids.into_iter().filter(|uid| !skip.contains(uid)));
            above = high.saturating_add(1);
            if high == u32::MAX {
                break;
            }
        }
        width = width.saturating_mul(WINDOW_GROWTH);
    }
    let distance = |uid: &u32| {
        if uid < range.start() {
            range.start() - uid
        } else {
            uid - range.end()
        }
    };
    found.sort_by_key(distance);
    found.truncate(PROOF_TRIES);
    Ok(Some(found))
}

/// The UIDs of `window` the folder holds (a flags fetch: a few bytes per
/// message); `None` when the server refuses.
async fn list(
    conn: &mut Connection,
    source: &Source<'_>,
    window: RangeInclusive<u32>,
) -> CoreResult<Option<Vec<u32>>> {
    let result = conn
        .session()
        .await?
        .fetch_flags(source.folder, window, None)
        .await;
    match conn.after(result) {
        Ok(batch) if batch.uidvalidity != source.uidvalidity => Err(uidvalidity_changed()),
        Ok(batch) => Ok(Some(batch.flags.into_iter().map(|(uid, _)| uid).collect())),
        Err(CoreError::Protocol(_)) => Ok(None),
        Err(other) => Err(other),
    }
}
