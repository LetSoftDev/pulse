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

/// The first retry of an [`UnreadableReason::Unavailable`] message, and
/// the shortest gap between its retries.
pub const UNAVAILABLE_RETRY_FIRST: Duration = Duration::from_secs(60);

/// The longest gap between retries of an `Unavailable` message.
pub const UNAVAILABLE_RETRY_MAX: Duration = Duration::from_secs(60 * 60);

/// When to fetch an `Unavailable` message again: after half the time
/// since it was found, between [`UNAVAILABLE_RETRY_FIRST`] and
/// [`UNAVAILABLE_RETRY_MAX`]. A short outage costs minutes; a server that
/// keeps it back for days is asked hourly. Nothing blamed the message, so
/// it is never given up.
#[must_use]
pub fn unavailable_gap(age: Duration) -> Duration {
    (age / 2).clamp(UNAVAILABLE_RETRY_FIRST, UNAVAILABLE_RETRY_MAX)
}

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
    /// Fetches that failed blaming the message
    /// ([`UnreadableReason::RefusedByServer`],
    /// [`UnreadableReason::NotParseable`]). The server not sending it
    /// ([`UnreadableReason::Unavailable`]) does not count, so an outage
    /// never uses up the tries of a message the server refuses later.
    pub attempts: u32,
    /// When to fetch it again; `None` once the tries are used up.
    pub next_retry_at: Option<Timestamp>,
    /// Found among mail that arrived after the folder's first sync, not in
    /// its history: when it is finally fetched, it is new mail to notify.
    pub arrived: bool,
}

impl UnreadableMessage {
    /// A message that could not be read for the first time, found in the
    /// folder's history (see [`with_arrived`](Self::with_arrived)).
    #[must_use]
    pub fn new(location: MessageLocation, reason: UnreadableReason, now: Timestamp) -> Self {
        let (attempts, gap) = if reason == UnreadableReason::Unavailable {
            (0, UNAVAILABLE_RETRY_FIRST)
        } else {
            (1, UNREADABLE_RETRY_GAPS[0])
        };
        Self {
            location,
            reason,
            found_at: now,
            attempts,
            next_retry_at: Some(now.plus(gap)),
            arrived: false,
        }
    }

    /// The same record, marked as found among arriving mail or not.
    #[must_use]
    pub fn with_arrived(mut self, arrived: bool) -> Self {
        self.arrived = arrived;
        self
    }

    /// The same message failing again, for `reason`. If the server is the
    /// one in doubt ([`UnreadableReason::Unavailable`]) the next try comes
    /// after [`unavailable_gap`] and no try is used up. Otherwise it is
    /// scheduled from [`UNREADABLE_RETRY_GAPS`], and the record is final
    /// once they are used up.
    #[must_use]
    pub fn failed_again(mut self, reason: UnreadableReason, now: Timestamp) -> Self {
        self.reason = reason;
        if reason == UnreadableReason::Unavailable {
            let age = now.duration_since(self.found_at);
            self.next_retry_at = Some(now.plus(unavailable_gap(age)));
        } else {
            let gap = UNREADABLE_RETRY_GAPS.get(self.attempts as usize).copied();
            self.next_retry_at = gap.map(|gap| now.plus(gap));
            self.attempts += 1;
        }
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

    fn location() -> MessageLocation {
        MessageLocation {
            folder: "INBOX".into(),
            uidvalidity: 7,
            uid: 3,
        }
    }

    #[test]
    fn three_retries_within_a_day_then_final() {
        let start = Timestamp::from_millis(0);
        let mut record =
            UnreadableMessage::new(location(), UnreadableReason::RefusedByServer, start);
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
    fn a_message_the_server_does_not_send_is_asked_for_within_minutes_then_hourly() {
        let start = Timestamp::from_millis(0);
        let mut record = UnreadableMessage::new(location(), UnreadableReason::Unavailable, start);
        assert_eq!(record.attempts, 0);
        assert_eq!(
            record.next_retry_at,
            Some(start.plus(UNAVAILABLE_RETRY_FIRST))
        );
        let mut gaps = Vec::new();
        for _ in 0..30 {
            let at = record.next_retry_at.expect("never final");
            record = record.failed_again(UnreadableReason::Unavailable, at);
            gaps.push(record.next_retry_at.unwrap().as_millis() - at.as_millis());
        }
        assert_eq!(record.attempts, 0, "the server's trouble uses up no tries");
        assert_eq!(gaps[0], 60_000);
        assert!(gaps.windows(2).all(|w| w[0] <= w[1]), "{gaps:?}");
        assert_eq!(*gaps.last().unwrap(), 60 * 60 * 1000);
    }

    #[test]
    fn a_message_blamed_after_an_outage_still_gets_its_three_tries() {
        let start = Timestamp::from_millis(0);
        let mut record = UnreadableMessage::new(location(), UnreadableReason::Unavailable, start);
        for _ in 0..10 {
            let at = record.next_retry_at.unwrap();
            record = record.failed_again(UnreadableReason::Unavailable, at);
        }
        let mut blamed = 0;
        while let Some(at) = record.next_retry_at {
            record = record.failed_again(UnreadableReason::RefusedByServer, at);
            blamed += 1;
        }
        assert_eq!(blamed, 4, "first blame, then three retries");
        assert_eq!(record.attempts, 4);
    }

    #[test]
    fn whether_it_arrived_is_kept_across_failures() {
        let start = Timestamp::from_millis(0);
        let record = UnreadableMessage::new(location(), UnreadableReason::Unavailable, start)
            .with_arrived(true);
        let again = record.failed_again(UnreadableReason::RefusedByServer, start);
        assert!(again.arrived);
        let history = UnreadableMessage::new(location(), UnreadableReason::Unavailable, start);
        assert!(!history.arrived);
    }
}
