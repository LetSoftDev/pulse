//! Someone's public key.

use std::fmt;

use pgp::composed::{ArmorOptions, Deserializable, SignedPublicKey, SignedPublicSubKey};
use pgp::packet::{Packet, PacketParser, Signature, SignatureType};
use pgp::ser::Serialize;
use pgp::types::KeyDetails;
use pulse_core::model::Fingerprint;
use pulse_core::{EmailAddress, Timestamp};

use crate::{KeyProblem, OpenPgpError, packets, policy};

/// The largest key read. Real ones are a few kilobytes, up to some hundred
/// with other people's signatures on them.
pub const MAX_KEY_BYTES: usize = 1024 * 1024;

/// The most keys read from one file.
const MOST_KEYS: usize = 32;

/// What each block of the text form begins with.
const BLOCK: &[u8] = b"-----BEGIN PGP";

/// The number of `key`: 40 hexadecimal digits.
pub(crate) fn fingerprint(key: &impl KeyDetails) -> Fingerprint {
    Fingerprint::new(key.fingerprint().to_string().to_uppercase())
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

/// The packets of each key in `file`, which may be text with several blocks:
/// a primary key and what follows it.
fn split(file: &[u8]) -> Result<Vec<Vec<u8>>, OpenPgpError> {
    let starts: Vec<usize> = file
        .windows(BLOCK.len())
        .enumerate()
        .filter_map(|(at, text)| (text == BLOCK).then_some(at))
        .take(MOST_KEYS + 1)
        .collect();
    let mut blocks = vec![file];
    if let [first, rest @ ..] = starts.as_slice() {
        let ends = rest.iter().copied().chain([file.len()]);
        let starts = [first].into_iter().chain(rest);
        blocks = starts
            .zip(ends)
            .map(|(from, to)| &file[*from..to])
            .collect();
    }
    let mut keys: Vec<Vec<u8>> = Vec::new();
    for block in blocks {
        let bytes = packets::to_binary(block).map_err(|_| OpenPgpError::NotAKey)?;
        // One it cannot read is skipped, as `pgp` does when it reads a key.
        for packet in PacketParser::new(&bytes[..]).filter_map(Result::ok) {
            if matches!(packet, Packet::PublicKey(_)) {
                keys.push(Vec::new());
            }
            // What comes before the first key belongs to one of another kind.
            let Some(key) = keys.last_mut() else {
                continue;
            };
            packet.to_writer(key).map_err(|_| OpenPgpError::NotAKey)?;
            if keys.len() > MOST_KEYS {
                return Err(OpenPgpError::SeveralKeys);
            }
        }
    }
    Ok(keys)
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

    /// Reads every key of a file someone gave the user: often one, but a key
    /// may come with those it replaced. Those that cannot be read are left
    /// out; `NotAKey` if none is left.
    pub fn parse_file(file: &[u8]) -> Result<Vec<Self>, OpenPgpError> {
        if file.len() > MAX_KEY_BYTES {
            return Err(OpenPgpError::TooLarge);
        }
        let keys: Vec<Self> = split(file)?
            .iter()
            .filter_map(|key| Self::parse(key).ok())
            .collect();
        if keys.is_empty() {
            return Err(OpenPgpError::NotAKey);
        }
        Ok(keys)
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
        fingerprint(&self.0.primary_key)
    }

    /// Whether something may be encrypted to this key at `now`, and if not,
    /// why.
    pub fn check(&self, now: Timestamp) -> Result<(), KeyProblem> {
        self.encryption_key(now).map(|_| ())
    }

    /// Whose key it says it is.
    #[must_use]
    pub fn addresses(&self, now: Timestamp) -> Vec<EmailAddress> {
        policy::names(&self.0, policy::seconds(now))
            .filter_map(|name| {
                let address = name
                    .rsplit_once('<')
                    .and_then(|(_, rest)| rest.strip_suffix('>'))
                    .unwrap_or(name);
                EmailAddress::parse(address).ok()
            })
            .collect()
    }

    /// Whether its owner withdrew it as a whole.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        !self.0.details.revocation_signatures.is_empty()
    }

    /// When its owner last said something about it: of two copies, the one
    /// where that is later is the newer.
    #[must_use]
    pub fn last_statement(&self) -> Timestamp {
        policy::to_timestamp(policy::last_statement(&self.0))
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
