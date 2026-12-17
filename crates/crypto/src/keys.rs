//! The master key and the purpose keys derived from it (spec §6).

use std::fmt;

use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::CryptoError;

/// Length of every symmetric key in Pulse.
pub const KEY_LEN: usize = 32;

/// What a derived key is for. Each purpose gets an independent key, so a
/// leak of one never exposes the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPurpose {
    /// SQLCipher database key.
    Database,
    /// Attachment and outbox blob encryption.
    Blob,
}

impl KeyPurpose {
    /// HKDF `info` label. Part of the on-disk format: never change it.
    const fn label(self) -> &'static [u8] {
        match self {
            Self::Database => b"pulse/v1/database",
            Self::Blob => b"pulse/v1/blob",
        }
    }
}

/// The 32-byte root secret kept in the OS keychain. Zeroized on drop; its
/// `Debug` output is redacted.
pub struct MasterKey(Zeroizing<[u8; KEY_LEN]>);

impl MasterKey {
    /// A new random key (first run).
    pub fn generate() -> Result<Self, CryptoError> {
        let mut bytes = Zeroizing::new([0u8; KEY_LEN]);
        getrandom::fill(bytes.as_mut()).map_err(|_| CryptoError::Random)?;
        Ok(Self(bytes))
    }

    /// Rebuilds the key read from the keychain.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CryptoError> {
        if bytes.len() != KEY_LEN {
            return Err(CryptoError::KeyLength {
                expected: KEY_LEN,
                actual: bytes.len(),
            });
        }
        // Copy straight into wiped memory: a plain `[u8; 32]` moved into
        // `Zeroizing` would leave an unwiped copy on the stack.
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        key.copy_from_slice(bytes);
        Ok(Self(key))
    }

    /// The raw key, to store in the keychain. Never log it.
    #[must_use]
    pub fn expose_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    /// Derives the key for `purpose` with HKDF-SHA256.
    #[must_use]
    pub fn derive(&self, purpose: KeyPurpose) -> PurposeKey {
        let hkdf = Hkdf::<Sha256>::new(None, self.0.as_ref());
        let mut bytes = Zeroizing::new([0u8; KEY_LEN]);
        // A 32-byte output is far below HKDF-SHA256's 8160-byte limit.
        hkdf.expand(purpose.label(), bytes.as_mut())
            .expect("32 bytes is a valid HKDF-SHA256 output length");
        PurposeKey { purpose, bytes }
    }
}

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterKey([redacted])")
    }
}

/// A key derived for one [`KeyPurpose`]. Zeroized on drop.
pub struct PurposeKey {
    purpose: KeyPurpose,
    bytes: Zeroizing<[u8; KEY_LEN]>,
}

impl PurposeKey {
    /// What this key may be used for.
    #[must_use]
    pub const fn purpose(&self) -> KeyPurpose {
        self.purpose
    }

    /// The raw key. Never log it.
    #[must_use]
    pub fn expose_bytes(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }
}

impl fmt::Debug for PurposeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PurposeKey")
            .field("purpose", &self.purpose)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivation_is_deterministic_and_purpose_separated() {
        let master = MasterKey::from_bytes(&[7; 32]).unwrap();
        let database = master.derive(KeyPurpose::Database);
        assert_eq!(
            database.expose_bytes(),
            master.derive(KeyPurpose::Database).expose_bytes()
        );
        assert_ne!(
            database.expose_bytes(),
            master.derive(KeyPurpose::Blob).expose_bytes()
        );
        assert_ne!(database.expose_bytes(), master.expose_bytes());
        assert_eq!(database.purpose(), KeyPurpose::Database);
    }

    #[test]
    fn generated_keys_differ_and_roundtrip() {
        let first = MasterKey::generate().unwrap();
        assert_ne!(
            first.expose_bytes(),
            MasterKey::generate().unwrap().expose_bytes()
        );
        let copy = MasterKey::from_bytes(first.expose_bytes()).unwrap();
        assert_eq!(copy.expose_bytes(), first.expose_bytes());
    }

    #[test]
    fn wrong_length_is_rejected() {
        assert_eq!(
            MasterKey::from_bytes(&[1; 16]).unwrap_err(),
            CryptoError::KeyLength {
                expected: 32,
                actual: 16
            }
        );
    }

    #[test]
    fn debug_never_shows_key_bytes() {
        let master = MasterKey::from_bytes(&[0xAB; 32]).unwrap();
        assert_eq!(format!("{master:?}"), "MasterKey([redacted])");
        let derived = master.derive(KeyPurpose::Blob);
        assert_eq!(format!("{derived:?}"), "PurposeKey { purpose: Blob, .. }");
        assert_eq!(
            format!("{derived:#?}"),
            "PurposeKey {\n    purpose: Blob,\n    ..\n}"
        );
    }
}
