//! The user's own key.

use std::fmt;

use pgp::composed::{
    Deserializable, EncryptionCaps, KeyType, SecretKeyParamsBuilder, SignedSecretKey,
    SubkeyParamsBuilder,
};
use pgp::crypto::ecc_curve::ECCCurve;
use pgp::crypto::hash::HashAlgorithm;
use pgp::crypto::sym::SymmetricKeyAlgorithm;
use pgp::ser::Serialize;
use pgp::types::CompressionAlgorithm;
use pulse_core::{EmailAddress, Secret};

use crate::{MAX_KEY_BYTES, OpenPgpError, PublicKey};

/// The key that reads the user's encrypted mail and signs what they send.
/// Wiped from memory when dropped (`pgp` does that for each secret number);
/// `Debug` shows nothing of it.
#[derive(Clone)]
pub struct SecretKey(SignedSecretKey);

impl SecretKey {
    /// A new key for `address`: Ed25519 for signing and Curve25519 for
    /// encryption, in the form every OpenPGP mail program reads (Autocrypt
    /// Level 1). It does not expire: a forgotten renewal would cut people
    /// off from each other. The user can replace it at any time.
    ///
    /// The key is dated by the system clock: `pgp` signs new keys with it, and
    /// takes no other.
    pub fn generate(address: &EmailAddress) -> Result<Self, OpenPgpError> {
        let encryption = SubkeyParamsBuilder::default()
            .key_type(KeyType::ECDH(ECCCurve::Curve25519Legacy))
            .can_encrypt(EncryptionCaps::All)
            .build()
            .map_err(|_| OpenPgpError::Failed)?;
        SecretKeyParamsBuilder::default()
            .key_type(KeyType::Ed25519Legacy)
            .can_certify(true)
            .can_sign(true)
            .primary_user_id(format!("<{}>", address.as_str()))
            .preferred_symmetric_algorithms(
                [SymmetricKeyAlgorithm::AES256, SymmetricKeyAlgorithm::AES128][..].into(),
            )
            .preferred_hash_algorithms([HashAlgorithm::Sha512, HashAlgorithm::Sha256][..].into())
            // `pgp` is built without BZip2, so others must not use it.
            .preferred_compression_algorithms(
                [CompressionAlgorithm::ZLIB, CompressionAlgorithm::ZIP][..].into(),
            )
            .subkey(encryption)
            .build()
            .map_err(|_| OpenPgpError::Failed)?
            .generate(&mut rand::rng())
            .map(Self)
            .map_err(|_| OpenPgpError::Failed)
    }

    /// Reads a key written by [`Self::to_secret`].
    pub fn from_secret(secret: &Secret) -> Result<Self, OpenPgpError> {
        if secret.expose().len() > MAX_KEY_BYTES {
            return Err(OpenPgpError::TooLarge);
        }
        SignedSecretKey::from_bytes(secret.expose())
            .map(Self)
            .map_err(|_| OpenPgpError::NotAKey)
    }

    /// The key's bytes, not protected in any way: only for the keychain and
    /// for an encrypted export.
    pub fn to_secret(&self) -> Result<Secret, OpenPgpError> {
        self.0
            .to_bytes()
            .map(Secret::new)
            .map_err(|_| OpenPgpError::Failed)
    }

    /// The part to give to others.
    #[must_use]
    pub fn public_key(&self) -> PublicKey {
        PublicKey::from_signed(self.0.to_public_key())
    }

    pub(crate) const fn from_signed(key: SignedSecretKey) -> Self {
        Self(key)
    }

    pub(crate) const fn signed(&self) -> &SignedSecretKey {
        &self.0
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([redacted])")
    }
}
