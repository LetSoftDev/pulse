//! The marks the user puts on messages, and those on their way to the
//! server (ADR 0016, 0040).

use super::{Flag, FlagChange, MessageFlags, MessageLocation};

/// A mark on a message that the server keeps as a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// It was read: `\Seen`.
    Read,
    /// It has a star: `\Flagged`.
    Star,
}

impl Mark {
    /// Every mark.
    pub const ALL: [Self; 2] = [Self::Read, Self::Star];

    /// The flag the server keeps it as.
    #[must_use]
    pub const fn flag(self) -> Flag {
        match self {
            Self::Read => Flag::Seen,
            Self::Star => Flag::Flagged,
        }
    }

    /// Whether `flags` have it.
    #[must_use]
    pub const fn is_in(self, flags: MessageFlags) -> bool {
        match self {
            Self::Read => flags.seen,
            Self::Star => flags.flagged,
        }
    }
}

/// The flag one server copy of a message should have: what the user chose
/// in Pulse and the server does not know yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerMark {
    /// The copy.
    pub location: MessageLocation,
    /// Which flag.
    pub mark: Mark,
    /// Whether it is set or removed there.
    pub set: bool,
}

impl ServerMark {
    /// What the server is to do.
    #[must_use]
    pub const fn change(&self) -> FlagChange {
        if self.set {
            FlagChange::Add(self.mark.flag())
        } else {
            FlagChange::Remove(self.mark.flag())
        }
    }
}
