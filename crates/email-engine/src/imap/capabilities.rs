//! What the server offers, read once from `CAPABILITY` after login: the
//! commands a session may use instead of their slower fallbacks.

use async_imap::types::Capabilities;

use super::move_messages::MoveSupport;

/// The capabilities a session changes its commands for.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Features {
    /// `CONDSTORE` (RFC 7162): `SELECT (CONDSTORE)`, `HIGHESTMODSEQ` and
    /// flag fetches `CHANGEDSINCE` a mod-sequence.
    pub(super) condstore: bool,
    /// `IDLE` (RFC 2177); without it the session waits by polling.
    pub(super) idle: bool,
    /// `MOVE` and `UIDPLUS`, for moving messages.
    pub(super) moves: MoveSupport,
}

impl Features {
    /// The features `capabilities` announce.
    pub(super) fn of(capabilities: &Capabilities) -> Self {
        Self {
            condstore: capabilities.has_str("CONDSTORE"),
            idle: capabilities.has_str("IDLE"),
            moves: MoveSupport {
                atomic: capabilities.has_str("MOVE"),
                uidplus: capabilities.has_str("UIDPLUS"),
            },
        }
    }
}
