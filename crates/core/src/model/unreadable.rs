//! Server messages Pulse could not read (spec §4): recorded so a folder's
//! sync moves past them, and so the user can open them elsewhere.

use std::time::Duration;

use crate::Timestamp;
use crate::model::MessageLocation;

/// When a message that could not be read is fetched again, after each
/// failed try: three more tries within about a day. A server in trouble
/// for an hour or two does not leave mail behind; one that keeps refusing
/// a message lets the folder move on for good.
pub const UNREADABLE_RETRY_GAPS: [Duration; 3] = [
    Duration::from_secs(60 * 60),
    Duration::from_secs(6 * 60 * 60),
    Duration::from_secs(17 * 60 * 60),
];

/// How often an [`UnreadableReason::Unavailable`] message is fetched again
/// once the [`UNREADABLE_RETRY_GAPS`] are used up. Nothing blamed it, so
/// it is never given up: it comes when the server sends it.
pub const UNAVAILABLE_RETRY_GAP: Duration = Duration::from_secs(24 * 60 * 60);

string_enum! {
    /// Why a message could not be read.
    pub enum UnreadableReason {
        /// The server refused to send it, or sent something Pulse cannot
        /// parse (`Protocol` from `fetch_messages`, even for that UID
        /// alone and as a header only).
        RefusedByServer => "refused_by_server",
        /// The bytes are not mail Pulse can read (`Protocol` from
        /// `MimeCodec::parse`: no sender, no header, too large).
        NotParseable => "not_parseable",
        /// The server did not send it, and nothing shows the message is at
        /// fault: it was listed without its body (expunged while it was
        /// fetched, or left out by a server in trouble), or refused while
        /// the folder held no other message that could show the server
        /// works. Never final: fetched again for as long as it takes.
        Unavailable => "unavailable",
    }
}

/// A message the sync engine skipped. Stored with the batch that moves
/// the folder's cursor past it, and dropped with the folder's locations
/// when its UIDVALIDITY changes.
///
/// `Debug` hides the folder name, like [`MessageLocation`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableMessage {
    /// Where it is on the server.
    pub location: MessageLocation,
    /// Why it was skipped.
    pub reason: UnreadableReason,
    /// When it was found.
    pub found_at: Timestamp,
    /// How many fetches failed so far.
    pub attempts: u32,
    /// When to fetch it again; `None` once the tries are used up.
    pub next_retry_at: Option<Timestamp>,
}

impl UnreadableMessage {
    /// A message that could not be read for the first time.
    #[must_use]
    pub fn new(location: MessageLocation, reason: UnreadableReason, now: Timestamp) -> Self {
        Self {
            location,
            reason,
            found_at: now,
            attempts: 1,
            next_retry_at: Some(now.plus(UNREADABLE_RETRY_GAPS[0])),
        }
    }

    /// The same message failing again, for `reason`: the next try is
    /// scheduled from [`UNREADABLE_RETRY_GAPS`]. When they are used up the
    /// record is final, unless the server is the one in doubt
    /// ([`UnreadableReason::Unavailable`]): then it is tried again every
    /// [`UNAVAILABLE_RETRY_GAP`].
    #[must_use]
    pub fn failed_again(mut self, reason: UnreadableReason, now: Timestamp) -> Self {
        self.reason = reason;
        let gap = UNREADABLE_RETRY_GAPS
            .get(self.attempts as usize)
            .copied()
            .or((reason == UnreadableReason::Unavailable).then_some(UNAVAILABLE_RETRY_GAP));
        self.next_retry_at = gap.map(|gap| now.plus(gap));
        self.attempts += 1;
        self
    }

    /// Whether to fetch it again at `now`.
    #[must_use]
    pub fn is_due(&self, now: Timestamp) -> bool {
        self.next_retry_at.is_some_and(|at| at <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_retries_within_a_day_then_final() {
        let location = MessageLocation {
            folder: "INBOX".into(),
            uidvalidity: 7,
            uid: 3,
        };
        let start = Timestamp::from_millis(0);
        let mut record = UnreadableMessage::new(location, UnreadableReason::RefusedByServer, start);
        let mut tries = vec![record.next_retry_at];
        while let Some(at) = record.next_retry_at {
            assert!(record.is_due(at));
            record = record.failed_again(UnreadableReason::NotParseable, at);
            tries.push(record.next_retry_at);
        }
        assert_eq!(record.attempts, 4);
        assert_eq!(record.reason, UnreadableReason::NotParseable);
        let last = tries[2].unwrap();
        assert!(last.as_millis() <= 24 * 60 * 60 * 1000, "{tries:?}");
    }

    #[test]
    fn a_message_the_server_does_not_send_is_never_given_up() {
        let location = MessageLocation {
            folder: "INBOX".into(),
            uidvalidity: 7,
            uid: 3,
        };
        let mut at = Timestamp::from_millis(0);
        let mut record = UnreadableMessage::new(location, UnreadableReason::Unavailable, at);
        for _ in 0..10 {
            at = record.next_retry_at.expect("never final");
            record = record.failed_again(UnreadableReason::Unavailable, at);
        }
        assert_eq!(record.next_retry_at, Some(at.plus(UNAVAILABLE_RETRY_GAP)));
        // Blamed once the server is shown to work: final like the rest.
        let blamed = record.failed_again(UnreadableReason::RefusedByServer, at);
        assert_eq!(blamed.next_retry_at, None);
    }
}
