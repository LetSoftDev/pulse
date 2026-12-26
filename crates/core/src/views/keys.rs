//! Someone's encryption keys, as the user looks at them (ADR 0028).

use crate::model::{Fingerprint, KeyState};
use crate::{AccountId, EmailAddress};

/// What one account of the user knows about someone's key; see
/// [`Pulse::person_keys`](crate::facade::Pulse::person_keys).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonKeys {
    /// The account.
    pub account: AccountId,
    /// Its address.
    pub account_address: EmailAddress,
    /// The number of the user's own key: what the other person compares.
    pub own: Fingerprint,
    /// The key in use, if one is known.
    pub known: Option<KnownKeyView>,
    /// The number of another key that came since, until the user decides.
    pub offered: Option<Fingerprint>,
}

/// The key in use for someone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownKeyView {
    /// Its number.
    pub fingerprint: Fingerprint,
    /// Whether the user compared it with the owner.
    pub verified: bool,
    /// Whether it can still be used.
    pub state: KeyState,
}

/// What came of a key file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadedKey {
    /// It is the first key of this person, and in use now.
    Stored,
    /// Another key is in use: the user decides which one is right.
    Offered,
    /// It is the key in use. If the file is newer, it was updated.
    Known,
}
