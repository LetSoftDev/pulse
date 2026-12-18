//! Fetching a UID range and turning it into parsed messages, isolating
//! messages the server or the parser cannot handle (spec §4 "poison
//! messages").

use std::ops::RangeInclusive;

use pulse_core::model::{
    FetchLimits, FetchedBatch, FetchedContent, FetchedMessage, IncomingMessage, MessageLocation,
    PartialMessage, UnreadableMessage, UnreadableReason,
};
use pulse_core::rules::text_part_to_fetch;
use pulse_core::{CoreError, CoreResult};

use crate::SyncContext;
use crate::connection::Connection;

/// What one range gave: messages to store and messages to record as
/// unreadable, up to `through`. UIDs up to `through` in neither are not
/// in the folder.
#[derive(Debug)]
pub(crate) struct Fetched {
    pub(crate) messages: Vec<IncomingMessage>,
    pub(crate) unreadable: Vec<UnreadableMessage>,
    /// The highest UID covered: the range's end, or lower when the batch
    /// byte budget ran out. The caller continues from `through + 1`.
    pub(crate) through: u32,
}

/// Where one folder's range is fetched from.
pub(crate) struct Source<'a> {
    pub(crate) folder: &'a str,
    pub(crate) uidvalidity: u32,
}

/// Fetches `range` of the folder, at most
/// [`SyncSettings::batch_bytes`](crate::SyncSettings) of whole bodies.
///
/// A `Protocol` error (a refusal without a code, or an answer
/// `pulse-email` refuses to read) may come from one bad message or from a
/// server in trouble. Before blaming messages, the server must prove it
/// serves this folder: a fetch in this range succeeded, or, failing that,
/// a flags-only fetch of the range does. Without that proof the pass ends
/// with `Network`, and nothing is recorded. With it the range is bisected,
/// reconnecting as needed, until one UID is left; that UID is tried once
/// more as its header only, then recorded as
/// [`UnreadableReason::RefusedByServer`]. A message the parser refuses is
/// [`UnreadableReason::NotParseable`]; one the server lists but does not
/// send is [`UnreadableReason::Unavailable`]. Every record is fetched
/// again later (`retry.rs`), so a refusal that was the server's after all
/// costs a delay, not the message.
///
/// `NotFound` when the folder's UIDVALIDITY is no longer the source's:
/// the caller resets the folder.
pub(crate) async fn fetch_range(
    conn: &mut Connection,
    ctx: &SyncContext,
    source: &Source<'_>,
    range: RangeInclusive<u32>,
) -> CoreResult<Fetched> {
    let mut fetched = Fetched {
        messages: Vec::new(),
        unreadable: Vec::new(),
        through: *range.end(),
    };
    let mut proven = false;
    // Ranges still to fetch; the lowest is on top, so when the byte
    // budget stops a batch, everything below it is done.
    let mut pending = vec![range];
    while let Some(range) = pending.pop() {
        let batch = match fetch(conn, ctx, source, range.clone()).await {
            Ok(batch) => batch,
            Err(CoreError::Protocol(_)) => {
                if !proven {
                    prove_server_serves(conn, source, range.clone()).await?;
                    proven = true;
                }
                isolate(conn, ctx, source, range, &mut pending, &mut fetched).await?;
                continue;
            }
            Err(other) => return Err(other),
        };
        proven = true;
        let through = batch.through;
        read_batch(conn, ctx, source, batch, &mut fetched).await?;
        if through < *range.end() {
            fetched.through = through;
            break;
        }
    }
    Ok(fetched)
}

/// One `fetch_messages` call, its UIDVALIDITY checked.
async fn fetch(
    conn: &mut Connection,
    ctx: &SyncContext,
    source: &Source<'_>,
    range: RangeInclusive<u32>,
) -> CoreResult<FetchedBatch> {
    let limits = FetchLimits {
        message_bytes: ctx.settings.full_fetch_limit,
        batch_bytes: ctx.settings.batch_bytes,
    };
    let result = conn
        .session()
        .await?
        .fetch_messages(source.folder, range, limits)
        .await;
    let batch = conn.after(result)?;
    if batch.uidvalidity != source.uidvalidity {
        return Err(uidvalidity_changed());
    }
    Ok(batch)
}

/// A server that refuses even the flags of `range` is in trouble, not
/// its messages: `Network`, so the pass is retried later.
async fn prove_server_serves(
    conn: &mut Connection,
    source: &Source<'_>,
    range: RangeInclusive<u32>,
) -> CoreResult<()> {
    let result = conn
        .session()
        .await?
        .fetch_flags(source.folder, range, None)
        .await;
    match conn.after(result) {
        Ok(batch) if batch.uidvalidity == source.uidvalidity => Ok(()),
        Ok(_) => Err(uidvalidity_changed()),
        Err(CoreError::Protocol(_)) => Err(CoreError::Network(
            "the mail server refuses to fetch messages".into(),
        )),
        Err(other) => Err(other),
    }
}

/// A refused `range`: split it, or, for one UID, try its header alone and
/// record it when that fails too.
async fn isolate(
    conn: &mut Connection,
    ctx: &SyncContext,
    source: &Source<'_>,
    range: RangeInclusive<u32>,
    pending: &mut Vec<RangeInclusive<u32>>,
    fetched: &mut Fetched,
) -> CoreResult<()> {
    if range.start() < range.end() {
        let middle = range.start() + (range.end() - range.start()) / 2;
        pending.push(middle + 1..=*range.end());
        pending.push(*range.start()..=middle);
        return Ok(());
    }
    let uid = *range.start();
    let header_only = conn
        .session()
        .await?
        .fetch_messages(source.folder, range, FetchLimits::per_message(0))
        .await;
    match conn.after(header_only) {
        Ok(batch) if batch.uidvalidity == source.uidvalidity => {
            read_batch(conn, ctx, source, batch, fetched).await
        }
        Ok(_) => Err(uidvalidity_changed()),
        Err(CoreError::Protocol(_)) => {
            fetched.unreadable.push(unreadable(
                ctx,
                source,
                uid,
                UnreadableReason::RefusedByServer,
            ));
            Ok(())
        }
        Err(other) => Err(other),
    }
}

/// Reads every message of `batch` into `fetched`; its unavailable UIDs
/// are recorded.
async fn read_batch(
    conn: &mut Connection,
    ctx: &SyncContext,
    source: &Source<'_>,
    batch: FetchedBatch,
    fetched: &mut Fetched,
) -> CoreResult<()> {
    for message in batch.messages {
        read_message(conn, ctx, source, message, fetched).await?;
    }
    for uid in batch.unavailable {
        fetched
            .unreadable
            .push(unreadable(ctx, source, uid, UnreadableReason::Unavailable));
    }
    Ok(())
}

/// Parses one fetched message into `fetched`. Gmail lists drafts in "All
/// Mail" as `\Draft` messages: they are not mail, so they are skipped.
async fn read_message(
    conn: &mut Connection,
    ctx: &SyncContext,
    source: &Source<'_>,
    message: FetchedMessage,
    fetched: &mut Fetched,
) -> CoreResult<()> {
    if message.flags.draft {
        return Ok(());
    }
    let fallback_date = message.internal_date.unwrap_or_else(|| ctx.clock.now());
    let parsed = match message.content {
        FetchedContent::Full(raw) => ctx.codec.parse(raw, fallback_date).await,
        FetchedContent::HeaderOnly { header, parts } => {
            let text = match text_part_to_fetch(&parts, ctx.settings.text_part_limit) {
                Some(part) => text_part(conn, source, message.uid, &part.path).await?,
                None => None,
            };
            let partial = PartialMessage {
                header,
                parts,
                text,
                fallback_date,
            };
            ctx.codec.parse_partial(partial).await
        }
    };
    match parsed {
        Ok(mut incoming) => {
            incoming.seen = message.flags.seen;
            incoming.location = Some(location(source, message.uid));
            fetched.messages.push(incoming);
        }
        Err(CoreError::Protocol(_) | CoreError::Validation(_)) => {
            fetched.unreadable.push(unreadable(
                ctx,
                source,
                message.uid,
                UnreadableReason::NotParseable,
            ));
        }
        Err(other) => return Err(other),
    }
    Ok(())
}

/// The text part of a header-only message, for its bubble. Only a
/// network failure stops the pass: a part that is gone, refused or
/// unreadable leaves the message without text, stored from its header.
async fn text_part(
    conn: &mut Connection,
    source: &Source<'_>,
    uid: u32,
    path: &str,
) -> CoreResult<Option<(String, Vec<u8>)>> {
    let result = conn
        .session()
        .await?
        .fetch_part(source.folder, source.uidvalidity, uid, path)
        .await;
    match conn.after(result) {
        Ok(bytes) => Ok(Some((path.to_owned(), bytes))),
        Err(CoreError::NotFound(_) | CoreError::Protocol(_) | CoreError::Validation(_)) => Ok(None),
        Err(other) => Err(other),
    }
}

fn location(source: &Source<'_>, uid: u32) -> MessageLocation {
    MessageLocation {
        folder: source.folder.to_owned(),
        uidvalidity: source.uidvalidity,
        uid,
    }
}

fn unreadable(
    ctx: &SyncContext,
    source: &Source<'_>,
    uid: u32,
    reason: UnreadableReason,
) -> UnreadableMessage {
    UnreadableMessage::new(location(source, uid), reason, ctx.clock.now())
}

pub(crate) fn uidvalidity_changed() -> CoreError {
    CoreError::NotFound("the folder's UIDVALIDITY changed".into())
}
