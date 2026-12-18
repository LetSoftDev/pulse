//! `fetch_messages` of the in-memory session: whole messages up to the
//! size limit, header and part list beyond it, batches cut by bytes.

use std::ops::RangeInclusive;

use super::super::structure;
use super::MemorySession;
use crate::model::{FetchLimits, FetchedBatch, FetchedContent, FetchedMessage};
use crate::{CoreError, CoreResult};

/// `uids`, or an empty range when its start is past its end: the port
/// answers that with an empty batch, and `BTreeMap::range` would panic.
pub(super) fn nonempty(uids: RangeInclusive<u32>) -> RangeInclusive<u32> {
    if uids.start() > uids.end() {
        // Never matches: UIDs start at 1.
        0..=0
    } else {
        uids
    }
}

/// The header of a raw message: everything up to and including the first
/// blank line.
pub(super) fn header_of(raw: &[u8]) -> Vec<u8> {
    let end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map_or(raw.len(), |at| at + 4);
    raw[..end].to_vec()
}

impl MemorySession {
    /// See `MailSession::fetch_messages`; refused and denied UIDs fail
    /// the call as `InMemoryMailServer`'s faults say.
    pub(super) fn fetch_batch(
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
}
