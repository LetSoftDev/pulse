//! What removing an account would lose.

/// How many messages of an account are not settled yet: the warning
/// before it is removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnfinishedSends {
    /// May or may not have gone out.
    pub uncertain: u32,
    /// Wait for the time the user chose (*Send later*).
    pub scheduled: u32,
}
