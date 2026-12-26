//! Someone's public key.

use std::fmt;

use pgp::composed::{ArmorOptions, Deserializable, SignedPublicKey, SignedPublicSubKey};
use pgp::packet::{Packet, PacketParser, Signature, SignatureType};
use pgp::ser::Serialize;
use pgp::types::KeyDetails;
use pulse_core::Timestamp;

use crate::{KeyProblem, OpenPgpError, packets, policy};

/// The largest key read. Real ones are a few kilobytes, up to some hundred
/// with other people's signatures on them.
pub const MAX_KEY_BYTES: usize = 1024 * 1024;

/// What each block of the text form begins with.
const BLOCK: &[u8] = b"-----BEGIN PGP";

/// The number people compare to be sure they have the right key: 40
/// hexadecimal digits. It names a person's key, so `Debug` hides it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint(String);

impl Fingerprint {
    pub(crate) fn of(key: &impl KeyDetails) -> Self {
        Self(key.fingerprint().to_string().to_uppercase())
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

/// Every signature in `key` that says the key is revoked. They belong right
/// after the primary key, but an owner may just have added theirs to the end
/// of the file, where `pgp` drops it. Whether they are real is checked with
/// all the others.
fn revocations(key: &[u8]) -> Vec<Signature> {
    PacketParser::new(key)
        .filter_map(|packet| match packet {
            Ok(Packet::Signature(signature))
                if signature.typ() == Some(SignatureType::KeyRevocation) =>
            {
                Some(signature)
            }
            _ => None,
        })
        .collect()
}

/// A public key, reduced to what it proves about itself: other people's
/// signatures and pictures are dropped when it is read.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey(SignedPublicKey);

impl PublicKey {
    /// Reads one key, as bytes (an `Autocrypt` header) or as text (an
    /// `.asc` file). It may be read and still not be usable: see
    /// [`Self::check`].
    pub fn parse(bytes: &[u8]) -> Result<Self, OpenPgpError> {
        if bytes.len() > MAX_KEY_BYTES {
            return Err(OpenPgpError::TooLarge);
        }
        // Only the first block of a text would be read, and what comes after
        // it may be a revocation.
        if bytes.windows(BLOCK.len()).filter(|at| *at == BLOCK).count() > 1 {
            return Err(OpenPgpError::SeveralKeys);
        }
        let bytes = packets::to_binary(bytes).map_err(|_| OpenPgpError::NotAKey)?;
        let mut keys =
            SignedPublicKey::from_bytes_many(&bytes[..]).map_err(|_| OpenPgpError::NotAKey)?;
        let mut key = keys
            .next()
            .and_then(Result::ok)
            .ok_or(OpenPgpError::NotAKey)?;
        if keys.next().is_some() {
            return Err(OpenPgpError::SeveralKeys);
        }
        key.details.revocation_signatures = revocations(&bytes);
        Ok(Self::from_signed(key))
    }

    pub(crate) fn from_signed(mut key: SignedPublicKey) -> Self {
        policy::keep_what_is_proven(&mut key);
        Self(key)
    }

    /// The key as bytes, for storing and for an `Autocrypt` header.
    pub fn to_bytes(&self) -> Result<Vec<u8>, OpenPgpError> {
        self.0.to_bytes().map_err(|_| OpenPgpError::Failed)
    }

    /// The key as text, for an `.asc` file.
    pub fn to_armored(&self) -> Result<String, OpenPgpError> {
        self.0
            .to_armored_string(ArmorOptions::default())
            .map_err(|_| OpenPgpError::Failed)
    }

    /// The number to compare with the key's owner.
    #[must_use]
    pub fn fingerprint(&self) -> Fingerprint {
        Fingerprint::of(&self.0.primary_key)
    }

    /// Whether something may be encrypted to this key at `now`, and if not,
    /// why.
    pub fn check(&self, now: Timestamp) -> Result<(), KeyProblem> {
        self.encryption_key(now).map(|_| ())
    }

    pub(crate) fn encryption_key(&self, now: Timestamp) -> Result<&SignedPublicSubKey, KeyProblem> {
        policy::encryption_key(&self.0, policy::seconds(now))
    }

    pub(crate) const fn signed(&self) -> &SignedPublicKey {
        &self.0
    }
}

impl fmt::Debug for PublicKey {
    /// A key holds its owner's address.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PublicKey([redacted])")
    }
}
