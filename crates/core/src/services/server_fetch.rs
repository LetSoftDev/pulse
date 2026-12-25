//! Fetching one message or part from the server on demand, over a
//! session [`on_session`](crate::ports::on_session) lends. Plain functions
//! the on-demand services share.

use crate::model::{FetchLimits, FetchedContent, MessageLocation};
use crate::ports::MailSession;
use crate::{CoreError, CoreResult};

/// The largest message or part fetched on demand (64 MiB): the whole
/// download is held in memory and stored as one blob.
pub const MAX_FETCH_BYTES: u32 = 64 * 1024 * 1024;

/// The message at the first of `locations` that still has it, fetched
/// whole. A location is skipped when its folder is gone, its UIDVALIDITY
/// changed or its UID was expunged. `NotFound` if none has it;
/// `Validation` if it is larger than `max_bytes` (callers pass
/// [`MAX_FETCH_BYTES`]).
pub(crate) async fn fetch_whole(
    session: &mut dyn MailSession,
    locations: &[MessageLocation],
    max_bytes: u32,
) -> CoreResult<Vec<u8>> {
    for location in locations {
        let Some(content) = fetch_one(session, location, max_bytes).await? else {
            continue;
        };
        return match content {
            FetchedContent::Full(raw) => Ok(raw),
            FetchedContent::HeaderOnly { .. } => Err(too_large()),
        };
    }
    Err(gone())
}

/// The raw header of the message at the first of `locations` that still has
/// it; its body is not fetched. `NotFound` as for [`fetch_whole`].
pub(crate) async fn fetch_header(
    session: &mut dyn MailSession,
    locations: &[MessageLocation],
) -> CoreResult<Vec<u8>> {
    for location in locations {
        // A limit of 0 brings the header, never the body.
        match fetch_one(session, location, 0).await? {
            Some(FetchedContent::HeaderOnly { header, .. }) => return Ok(header),
            // An empty message comes whole.
            Some(FetchedContent::Full(raw)) => return Ok(raw),
            None => {}
        }
    }
    Err(gone())
}

/// The raw body and transfer encoding of part `part_path` of the message
/// at the first location that still has it, found through the message's
/// structure. Errors as for [`fetch_whole`]; `Validation` if the part is
/// larger than `max_bytes`.
pub(crate) async fn fetch_part_of(
    session: &mut dyn MailSession,
    locations: &[MessageLocation],
    part_path: &str,
    max_bytes: u32,
) -> CoreResult<(Vec<u8>, String)> {
    for location in locations {
        // A limit of 0 always brings the structure, never the body.
        let Some(FetchedContent::HeaderOnly { parts, .. }) =
            fetch_one(session, location, 0).await?
        else {
            continue;
        };
        let Some(part) = parts.into_iter().find(|part| part.path == part_path) else {
            continue;
        };
        if part.size > max_bytes {
            return Err(too_large());
        }
        match session
            .fetch_part(
                &location.folder,
                location.uidvalidity,
                location.uid,
                part_path,
            )
            .await
        {
            Ok(body) => return Ok((body, part.encoding)),
            Err(CoreError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Err(gone())
}

/// The message at `location`, or `None` if it is no longer there.
async fn fetch_one(
    session: &mut dyn MailSession,
    location: &MessageLocation,
    max_bytes: u32,
) -> CoreResult<Option<FetchedContent>> {
    let uid = location.uid;
    let batch = match session
        .fetch_messages(
            &location.folder,
            uid..=uid,
            FetchLimits::per_message(max_bytes),
        )
        .await
    {
        Ok(batch) => batch,
        Err(CoreError::NotFound(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    if batch.uidvalidity != location.uidvalidity {
        return Ok(None);
    }
    Ok(batch
        .messages
        .into_iter()
        .find(|message| message.uid == uid)
        .map(|message| message.content))
}

fn gone() -> CoreError {
    CoreError::NotFound("the message is no longer on the server".into())
}

fn too_large() -> CoreError {
    CoreError::Validation("the message is too large to download (over 64 MB)".into())
}
