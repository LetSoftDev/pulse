//! Addresses of one person that the user joined into one chat (ADR 0036).

use crate::EmailAddress;

/// An address that belongs to a person known by another one, on every
/// account: its mail is in the chat with [`Self::main`]. [`crate::rules`] has
/// what a list of them says about a person.
///
/// `Debug` is safe to log: [`EmailAddress`]'s redacts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedAddress {
    /// The address.
    pub address: EmailAddress,
    /// The one the person's chats are kept under. It is never itself joined
    /// to another.
    pub main: EmailAddress,
}
