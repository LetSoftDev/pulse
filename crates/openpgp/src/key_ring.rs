//! The user's own keys: the one in use, and those it replaced.

use pgp::armor::{self, BlockType};
use pgp::composed::{Deserializable, SignedSecretKey};
use pgp::packet::{RevocationCode, SignatureConfig, SignatureType, Subpacket, SubpacketData};
use pgp::ser::Serialize;
use pgp::types::{KeyDetails, Password, Timestamp as PgpTimestamp};
use pulse_core::{EmailAddress, Secret};
use zeroize::Zeroizing;

use crate::{Fingerprint, MAX_KEY_BYTES, OpenPgpError, SecretKey};

/// The user's keys, the newest first. They are kept as one secret, so that
/// nothing that moves or deletes it can forget an old one.
///
/// A key that was replaced is revoked: nobody is to write to it, and nothing
/// it signs counts. It still reads the mail it got.
#[derive(Clone, Debug)]
pub struct KeyRing(Vec<SecretKey>);

impl KeyRing {
    /// One key, no old ones.
    #[must_use]
    pub fn new(key: SecretKey) -> Self {
        Self(vec![key])
    }

    /// Reads what [`Self::to_secret`] wrote. All or nothing: a key left out
    /// here would be lost with the next [`Self::renew`].
    pub fn from_secret(secret: &Secret) -> Result<Self, OpenPgpError> {
        if secret.expose().len() > MAX_KEY_BYTES {
            return Err(OpenPgpError::TooLarge);
        }
        let keys = SignedSecretKey::from_bytes_many(secret.expose())
            .map_err(|_| OpenPgpError::NotAKey)?
            .map(|key| key.map(SecretKey::from_signed))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| OpenPgpError::NotAKey)?;
        if keys.is_empty() {
            return Err(OpenPgpError::NotAKey);
        }
        Ok(Self(keys))
    }

    /// The keys' bytes, not protected in any way: only for the keychain and
    /// for an encrypted export.
    pub fn to_secret(&self) -> Result<Secret, OpenPgpError> {
        let mut bytes = Zeroizing::new(Vec::new());
        for key in &self.0 {
            bytes.extend_from_slice(key.to_secret()?.expose());
        }
        Ok(Secret::new(bytes.to_vec()))
    }

    /// All keys, the newest first. Never empty.
    #[must_use]
    pub fn keys(&self) -> &[SecretKey] {
        &self.0
    }

    /// The key with this number.
    #[must_use]
    pub fn find(&self, fingerprint: &Fingerprint) -> Option<&SecretKey> {
        self.0
            .iter()
            .find(|key| key.public_key().fingerprint() == *fingerprint)
    }

    /// Puts a new key for `address` in front and revokes the others.
    pub fn renew(self, address: &EmailAddress) -> Result<Self, OpenPgpError> {
        let mut keys = vec![SecretKey::generate(address)?];
        for key in self.0 {
            keys.push(revoked(key)?);
        }
        Ok(Self(keys))
    }

    /// The public halves as text, for an `.asc` file: the way others learn
    /// that a key was revoked.
    pub fn to_armored_public(&self) -> Result<Vec<u8>, OpenPgpError> {
        let mut keys = Vec::new();
        for key in &self.0 {
            keys.extend(key.public_key().to_bytes()?);
        }
        let mut text = Vec::new();
        armor::write(&Raw(keys), BlockType::PublicKey, &mut text, None, true)
            .map_err(|_| OpenPgpError::Failed)?;
        Ok(text)
    }
}

/// `key`, withdrawn by its owner. One that is stays as it is.
///
/// Dated by the system clock, like a new key.
fn revoked(key: SecretKey) -> Result<SecretKey, OpenPgpError> {
    let mut signed = key.signed().clone();
    if !signed.details.revocation_signatures.is_empty() {
        return Ok(key);
    }
    let primary = &signed.primary_key;
    let failed = |_| OpenPgpError::Failed;
    let mut config =
        SignatureConfig::from_key(&mut rand::rng(), primary, SignatureType::KeyRevocation)
            .map_err(failed)?;
    config.hashed_subpackets = [
        SubpacketData::SignatureCreationTime(PgpTimestamp::now()),
        SubpacketData::IssuerFingerprint(primary.fingerprint()),
        SubpacketData::RevocationReason(RevocationCode::KeySuperseded, Vec::new().into()),
    ]
    .into_iter()
    .map(Subpacket::regular)
    .collect::<Result<_, _>>()
    .map_err(failed)?;
    config.unhashed_subpackets = vec![
        Subpacket::regular(SubpacketData::IssuerKeyId(primary.legacy_key_id())).map_err(failed)?,
    ];
    let signature = config
        .sign_key(primary, &Password::empty(), primary.public_key())
        .map_err(failed)?;
    signed.details.revocation_signatures.push(signature);
    Ok(SecretKey::from_signed(signed))
}

/// Packets that are written already.
struct Raw(Vec<u8>);

impl Serialize for Raw {
    fn to_writer<W: std::io::Write>(&self, writer: &mut W) -> pgp::errors::Result<()> {
        writer.write_all(&self.0)?;
        Ok(())
    }

    fn write_len(&self) -> usize {
        self.0.len()
    }
}
