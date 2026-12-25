//! Reminders: a chat put away until later (ADR 0021).

use super::MessageStatus;
use crate::Timestamp;

/// When a chat comes back, and once back in its list, why it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reminder {
    /// When it comes back.
    pub at: Timestamp,
    /// When the user asked. Mail from before that (history still being
    /// loaded) is no news.
    pub set_at: Timestamp,
    /// When it came back; `None` while the chat waits in the archive. Later
    /// than `at` if Pulse did not run then.
    pub came_at: Option<Timestamp>,
}

impl Reminder {
    /// A reminder for `at`, asked for at `set_at`.
    #[must_use]
    pub const fn new(at: Timestamp, set_at: Timestamp) -> Self {
        Self {
            at,
            set_at,
            came_at: None,
        }
    }

    /// Whether a reminder for `at` finds the chat without an answer, if its
    /// last message, dated `date`, is in `status`: it went out before the
    /// reminder came. One sent at that very time (*Send later*) is not yet
    /// unanswered.
    #[must_use]
    pub fn finds_no_reply(at: Timestamp, status: MessageStatus, date: Timestamp) -> bool {
        status == MessageStatus::Sent && date < at
    }

    /// What the chat list sorts by, if it is later than the last message.
    #[must_use]
    pub fn listed_at(&self) -> Timestamp {
        self.came_at.unwrap_or(self.at)
    }
}
