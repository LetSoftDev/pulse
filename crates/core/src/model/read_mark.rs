//! Read marks on their way to the server (ADR 0016).

use super::MessageLocation;

/// The `\Seen` flag one server copy of a message should have: what the
/// user chose in Pulse and the server does not know yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadMark {
    /// The copy.
    pub location: MessageLocation,
    /// Read (`\Seen` is set) or unread (it is removed).
    pub seen: bool,
}
