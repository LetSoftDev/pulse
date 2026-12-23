//! An account as the account list and settings show it.

use crate::model::{Account, AccountActivity, SendingState};

/// An account in the account list and settings.
///
/// `Debug` is safe to log: [`Account`]'s redacts its address and hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountView {
    /// The account.
    pub account: Account,
    /// What its sync worker is doing.
    pub activity: AccountActivity,
    /// Whether its mail can go out.
    pub sending: SendingState,
    /// How many of its messages Pulse could not read; not those the server
    /// only held back, which come later by themselves.
    pub unreadable: u32,
}
