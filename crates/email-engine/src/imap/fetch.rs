//! `UID FETCH` and `UID STORE`: messages within a size limit, flags,
//! single parts.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use async_imap::Session;
use async_imap::imap_proto::SectionPath;
use async_imap::types::{Fetch, Flag as ImapFlag};
use futures_util::TryStreamExt;
use pulse_core::Timestamp;
use pulse_core::model::{
    FetchLimits, FetchedContent, FetchedMessage, Flag, FlagChange, MessageFlags,
};

use super::Stream;
use super::progress::Watched;
use super::structure::parts_of;
use super::uids::uid_list;
use crate::EmailError;

/// UIDs per body request: bounds one response while keeping round trips
/// few.
const BODY_CHUNK: usize = 25;

fn imap(error: async_imap::error::Error) -> EmailError {
    EmailError::from_imap(&error)
}

async fn uid_fetch<S: Stream>(
    session: &mut Session<Watched<S>>,
    set: &str,
    query: &str,
) -> Result<Vec<Fetch>, EmailError> {
    session.get_mut().take_reply(); // a completion left from an earlier command
    let fetches = session
        .uid_fetch(set, query)
        .await
        .map_err(imap)?
        .try_collect()
        .await
        .map_err(imap)?;
    EmailError::check_reply(session.get_mut().take_reply())?;
    Ok(fetches)
}

/// The system flags of a fetch response.
fn flags_of(fetch: &Fetch) -> MessageFlags {
    let mut flags = MessageFlags::default();
    for flag in fetch.flags() {
        match flag {
            ImapFlag::Seen => flags.seen = true,
            ImapFlag::Answered => flags.answered = true,
            ImapFlag::Flagged => flags.flagged = true,
            ImapFlag::Deleted => flags.deleted = true,
            ImapFlag::Draft => flags.draft = true,
            _ => {}
        }
    }
    flags
}

/// What [`messages`] returns: the messages, the UIDs the server listed
/// but did not send, and how far the batch reaches.
pub(crate) struct Messages {
    pub(crate) messages: Vec<FetchedMessage>,
    pub(crate) unavailable: Vec<u32>,
    pub(crate) through: u32,
}

/// Messages in `set`, metadata first so that no body over
/// `limits.message_bytes` is downloaded: those come as their header only.
/// A message without `RFC822.SIZE` counts as over the limit, with size
/// `u32::MAX`: its body is never downloaded blindly. Whole bodies stop
/// when their sizes would pass `limits.batch_bytes` (the first always
/// comes); `through` then ends before the first one left out. UIDs
/// outside `wanted` are dropped (`n:*` returns the newest message when
/// `n` is past it). A listed message whose body or header does not come
/// is `unavailable`: expunged meanwhile, or left out by the server.
pub(crate) async fn messages<S: Stream>(
    session: &mut Session<Watched<S>>,
    set: &str,
    wanted: &RangeInclusive<u32>,
    limits: FetchLimits,
) -> Result<Messages, EmailError> {
    let mut metas: Vec<(u32, MessageFlags, Option<Timestamp>, u32)> =
        uid_fetch(session, set, "(UID FLAGS INTERNALDATE RFC822.SIZE)")
            .await?
            .iter()
            .filter_map(|fetch| {
                let uid = fetch.uid.filter(|uid| wanted.contains(uid))?;
                let date = fetch
                    .internal_date()
                    .map(|date| Timestamp::from_millis(date.timestamp_millis()));
                Some((uid, flags_of(fetch), date, fetch.size.unwrap_or(u32::MAX)))
            })
            .collect();
    metas.sort_by_key(|meta| meta.0);
    let through = within_budget(&mut metas, *wanted.end(), limits);
    let (mut small, mut large) = (Vec::new(), Vec::new());
    for (uid, _, _, size) in &metas {
        if *size <= limits.message_bytes {
            small.push(*uid)
        } else {
            large.push(*uid)
        }
    }
    let mut bodies = sections(session, &small, "(UID BODY.PEEK[])", |fetch| {
        fetch.body().map(<[u8]>::to_vec)
    })
    .await?;
    // The structure comes with the header, in the same round trip.
    let mut headers = sections(
        session,
        &large,
        "(UID BODY.PEEK[HEADER] BODYSTRUCTURE)",
        |fetch| {
            let header = fetch.header()?.to_vec();
            let parts = fetch.bodystructure().map(parts_of).unwrap_or_default();
            Some((header, parts))
        },
    )
    .await?;
    let mut fetched = Messages {
        messages: Vec::with_capacity(metas.len()),
        unavailable: Vec::new(),
        through,
    };
    for (uid, flags, internal_date, size) in metas {
        let content = match (bodies.remove(&uid), headers.remove(&uid)) {
            (Some(body), _) => FetchedContent::Full(body),
            (None, Some((header, parts))) => FetchedContent::HeaderOnly { header, parts },
            (None, None) => {
                fetched.unavailable.push(uid);
                continue;
            }
        };
        fetched.messages.push(FetchedMessage {
            uid,
            flags,
            internal_date,
            size,
            content,
        });
    }
    Ok(fetched)
}

/// Drops the metadata past the byte budget of whole bodies; returns the
/// last UID the batch covers (`end` when nothing was dropped).
fn within_budget(
    metas: &mut Vec<(u32, MessageFlags, Option<Timestamp>, u32)>,
    end: u32,
    limits: FetchLimits,
) -> u32 {
    let mut bytes: u64 = 0;
    let mut any = false;
    for (index, (uid, _, _, size)) in metas.iter().enumerate() {
        if *size > limits.message_bytes {
            continue;
        }
        if any && bytes + u64::from(*size) > limits.batch_bytes {
            let through = uid - 1;
            metas.truncate(index);
            return through;
        }
        bytes += u64::from(*size);
        any = true;
    }
    end
}

/// What `read` takes from each of `uids`' fetch responses, in chunks, by
/// UID.
async fn sections<S: Stream, T>(
    session: &mut Session<Watched<S>>,
    uids: &[u32],
    query: &str,
    read: fn(&Fetch) -> Option<T>,
) -> Result<HashMap<u32, T>, EmailError> {
    let mut found = HashMap::new();
    for chunk in uids.chunks(BODY_CHUNK) {
        for fetch in uid_fetch(session, &uid_list(chunk)?, query).await? {
            if let (Some(uid), Some(value)) = (fetch.uid, read(&fetch)) {
                found.insert(uid, value);
            }
        }
    }
    Ok(found)
}

/// UIDs and flags in `set`; with `changed_since` (CONDSTORE), only those
/// changed since that MODSEQ.
pub(crate) async fn flags<S: Stream>(
    session: &mut Session<Watched<S>>,
    set: &str,
    wanted: &RangeInclusive<u32>,
    changed_since: Option<u64>,
) -> Result<Vec<(u32, MessageFlags)>, EmailError> {
    let query = match changed_since {
        Some(modseq) => format!("(UID FLAGS) (CHANGEDSINCE {modseq})"),
        None => "(UID FLAGS)".to_owned(),
    };
    let mut flags: Vec<(u32, MessageFlags)> = uid_fetch(session, set, &query)
        .await?
        .iter()
        .filter_map(|fetch| {
            Some((
                fetch.uid.filter(|uid| wanted.contains(uid))?,
                flags_of(fetch),
            ))
        })
        .collect();
    flags.sort_by_key(|entry| entry.0);
    Ok(flags)
}

/// IMAP part numbers: `1`, `2.1.3`. Anything else could change the
/// command, so it is refused.
fn part_numbers(part_path: &str) -> Result<Vec<u32>, EmailError> {
    let numbers: Option<Vec<u32>> = part_path
        .split('.')
        .map(|number| number.parse::<u32>().ok().filter(|n| *n > 0))
        .collect();
    numbers
        .filter(|numbers| {
            !numbers.is_empty()
                && numbers.len() <= 32
                && part_path.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        })
        .ok_or(EmailError::InvalidInput("not an IMAP part number"))
}

/// The raw body of one part; `None` if the message or part is gone.
pub(crate) async fn part<S: Stream>(
    session: &mut Session<Watched<S>>,
    uid: u32,
    part_path: &str,
) -> Result<Option<Vec<u8>>, EmailError> {
    let numbers = part_numbers(part_path)?;
    let fetches = uid_fetch(
        session,
        &uid.to_string(),
        &format!("(UID BODY.PEEK[{part_path}])"),
    )
    .await?;
    let path = SectionPath::Part(numbers, None);
    Ok(fetches
        .iter()
        .find(|fetch| fetch.uid == Some(uid))
        .and_then(|fetch| fetch.section(&path))
        .map(<[u8]>::to_vec))
}

/// `UID STORE <uids> ±FLAGS.SILENT (<flag>)`.
pub(crate) async fn store<S: Stream>(
    session: &mut Session<Watched<S>>,
    uids: &[u32],
    change: FlagChange,
) -> Result<(), EmailError> {
    let (sign, flag) = match change {
        FlagChange::Add(flag) => ('+', flag),
        FlagChange::Remove(flag) => ('-', flag),
    };
    let name = match flag {
        Flag::Seen => "\\Seen",
        Flag::Answered => "\\Answered",
        Flag::Flagged => "\\Flagged",
        Flag::Deleted => "\\Deleted",
        Flag::Draft => "\\Draft",
    };
    session.get_mut().take_reply();
    let _: Vec<Fetch> = session
        .uid_store(uid_list(uids)?, format!("{sign}FLAGS.SILENT ({name})"))
        .await
        .map_err(imap)?
        .try_collect()
        .await
        .map_err(imap)?;
    EmailError::check_reply(session.get_mut().take_reply())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(uid: u32, size: u32) -> (u32, MessageFlags, Option<Timestamp>, u32) {
        (uid, MessageFlags::default(), None, size)
    }

    #[test]
    fn whole_bodies_stop_at_the_batch_budget() {
        let limits = FetchLimits {
            message_bytes: 100,
            batch_bytes: 150,
        };
        let mut metas = vec![meta(3, 90), meta(5, 1_000), meta(7, 50), meta(9, 20)];
        assert_eq!(within_budget(&mut metas, 20, limits), 8);
        assert_eq!(metas.iter().map(|m| m.0).collect::<Vec<_>>(), [3, 5, 7]);
        // The first message always comes, even over the budget.
        let mut first = vec![meta(4, 100), meta(6, 100)];
        let tight = FetchLimits {
            message_bytes: 100,
            batch_bytes: 10,
        };
        assert_eq!(within_budget(&mut first, 9, tight), 5);
        assert_eq!(first.len(), 1);
    }

    #[test]
    fn part_numbers_are_digits_and_dots_only() {
        assert_eq!(part_numbers("2.1").unwrap(), vec![2, 1]);
        for bad in ["", "0", "1..2", "1]<0.10> (BODY[]", "1 2", "+1"] {
            assert!(part_numbers(bad).is_err(), "{bad}");
        }
    }
}
