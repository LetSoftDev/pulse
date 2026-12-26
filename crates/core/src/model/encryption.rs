//! End-to-end encryption (technical specification §08, ADR 0024): how an
//! encrypted message was read, and the keys it takes.

use std::fmt;

use sha2::{Digest, Sha256};

use crate::{AccountId, EmailAddress, Secret, Timestamp};

string_enum! {
    /// How far Pulse got with an encrypted message. A message that was not
    /// encrypted has none.
    pub enum Encryption {
        /// Not read: encrypted for a key Pulse does not have.
        NoKey => "no_key",
        /// Not read yet: too large to be fetched with the rest of the mail.
        NotLoaded => "not_loaded",
        /// Not read: changed on its way, cut off, or not what it says it is.
        /// Nothing of it is shown.
        Damaged => "damaged",
        /// Read; nobody signed it.
        Unsigned => "unsigned",
        /// Read; signed with the key Pulse knows for its sender. That says
        /// the same person wrote as before, not yet who that is.
        Signed => "signed",
        /// Read; signed with a key Pulse does not know for its sender.
        UnknownSigner => "unknown_signer",
        /// Read; the signature is damaged, or made for someone else.
        BadSignature => "bad_signature",
    }
}

impl Encryption {
    /// Whether the message was read: its text is there.
    #[must_use]
    pub const fn is_read(self) -> bool {
        match self {
            Self::NoKey | Self::NotLoaded | Self::Damaged => false,
            Self::Unsigned | Self::Signed | Self::UnknownSigner | Self::BadSignature => true,
        }
    }
}

string_enum! {
    /// Whether the mail of a conversation goes out encrypted: what the user
    /// chose, or closed by the first encrypted message. Until then
    /// [`LockState`](crate::rules::LockState) decides.
    pub enum Lock {
        /// Encrypted, or not at all.
        Closed => "closed",
        /// In the clear; the user was warned.
        Open => "open",
    }
}

/// The SHA-256 of what was decrypted, to know the same content again. It can
/// confirm a guess at a short message, so `Debug` hides it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ContentDigest([u8; 32]);

impl ContentDigest {
    /// The digest of `content`.
    #[must_use]
    pub fn of(content: &[u8]) -> Self {
        Self(Sha256::digest(content).into())
    }

    /// A stored one.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Its bytes, for the store.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for ContentDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ContentDigest([redacted])")
    }
}

/// The number people compare to be sure they have the right key. It names a
/// person's key, so `Debug` hides it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint(String);

impl Fingerprint {
    /// From its hexadecimal digits, without spaces.
    #[must_use]
    pub fn new(digits: impl Into<String>) -> Self {
        Self(digits.into())
    }

    /// The digits, without spaces.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fingerprint([redacted])")
    }
}

/// A public key: what others encrypt to, and what checks a signature.
///
/// `Debug` shows neither the key nor its number: a key holds an address.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey {
    /// The key, as [`OpenPgp`](crate::ports::OpenPgp) wrote it.
    pub bytes: Vec<u8>,
    /// Its number.
    pub fingerprint: Fingerprint,
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublicKey").finish_non_exhaustive()
    }
}

/// A key of the user, both halves. The secret one goes to the keychain only.
#[derive(Clone, Debug)]
pub struct KeyPair {
    /// What reads mail and signs it.
    pub secret: Secret,
    /// What others get.
    pub public: PublicKey,
}

/// The user's key of an account, as the store keeps it: without its secret
/// half, which is in the keychain
/// ([`SecretRef::for_encryption`](crate::model::SecretRef::for_encryption)).
/// An account with one has encryption switched on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnKey {
    /// The account.
    pub account_id: AccountId,
    /// The public half.
    pub public: PublicKey,
    /// When Pulse got it.
    pub created_at: Timestamp,
}

/// The key someone the user writes with uses, as `account_id` learnt it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerKey {
    /// The account whose mail brought it.
    pub account_id: AccountId,
    /// Whose it is, by their word only.
    pub address: EmailAddress,
    /// The key.
    pub public: PublicKey,
    /// When it came.
    pub first_seen: Timestamp,
    /// Whether they ever asked for encrypted mail (`prefer-encrypt=mutual`).
    /// Kept once it is true: anybody can write a header that does not ask.
    pub asks: bool,
}

/// What an `Autocrypt` header says.
///
/// `Debug` does not show the key: it holds an address.
#[derive(Clone, PartialEq, Eq)]
pub struct SentKey {
    /// The sender's key, as bytes; not looked into.
    pub key: Vec<u8>,
    /// Whether the sender would like encrypted mail.
    pub asks: bool,
}

impl fmt::Debug for SentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SentKey")
            .field("asks", &self.asks)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_shows_no_key() {
        let public = PublicKey {
            bytes: b"anna@pulse.example".to_vec(),
            fingerprint: Fingerprint::new("ABCDEF"),
        };
        let pair = KeyPair {
            secret: Secret::from("hunter2".to_owned()),
            public: public.clone(),
        };
        let peer = PeerKey {
            account_id: AccountId::new(),
            address: EmailAddress::parse("anna@pulse.example").unwrap(),
            public,
            first_seen: Timestamp::from_millis(1),
            asks: true,
        };
        let sent = SentKey {
            key: b"anna@pulse.example".to_vec(),
            asks: true,
        };
        let digest = ContentDigest::from_bytes([97; 32]);
        let debug = format!(
            "{pair:?} {peer:?} {:?} {digest:?} {sent:?}",
            peer.public.fingerprint
        );
        for hidden in ["97, 97", "ABCDEF", "anna", "hunter2", "97, 110"] {
            assert!(!debug.contains(hidden), "{debug}");
        }
    }
}
