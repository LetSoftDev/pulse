//! Whom the composer's message goes to, and how.

use crate::rules::{LockState, Recipients};

/// The answer of [`Pulse::recipients`](crate::facade::Pulse::recipients).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addressing {
    /// Whom it goes to.
    pub recipients: Recipients,
    /// The lock; `None` while the account has encryption switched off.
    pub lock: Option<LockState>,
}
