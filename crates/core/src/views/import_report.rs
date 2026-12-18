//! What an import restored, for the message after it.

/// Counts of what [`Pulse::import`](crate::facade::Pulse::import)
/// restored. Holds no user data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Accounts added; each asks for its password or sign-in again.
    pub accounts: u32,
    /// Categories chosen by hand, applied as their conversations sync.
    pub conversations: u32,
    /// Drafts restored with their conversations.
    pub drafts: u32,
}
