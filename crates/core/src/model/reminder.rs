//! Reminders: a chat put away until later (ADR 0021).

use crate::Timestamp;

/// When a chat comes back. While the chat is in the archive it waits; once
/// back in its list, the reminder is what marks it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reminder {
    /// When it comes back.
    pub at: Timestamp,
    /// When the user asked. Mail read before that (history still being
    /// loaded) does not bring the chat back.
    pub set_at: Timestamp,
}
