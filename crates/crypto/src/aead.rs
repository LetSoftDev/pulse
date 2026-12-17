//! Authenticated encryption with XChaCha20-Poly1305 (spec §6).
//!
//! Output format: `nonce (24 bytes) ‖ ciphertext+tag`. Random 192-bit nonces
//! are safe to generate per message without a counter.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::keys::KEY_LEN;
use crate::{CryptoError, KeyPurpose, PurposeKey};

pub(crate) const NONCE_LEN: usize = 24;
pub(crate) const TAG_LEN: usize = 16;

/// Encrypts `plaintext`, binding it to `aad` (data that is not secret but
/// must not be swapped, such as a blob id).
///
/// Only a [`KeyPurpose::Blob`] key is accepted: the database key must never
/// double as a blob key, so anything else is [`CryptoError::KeyPurpose`].
pub fn seal(key: &PurposeKey, plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
    require_blob_key(key)?;
    seal_raw(key.expose_bytes(), plaintext, aad)
}

/// Decrypts data produced by [`seal`] with the same key and `aad`.
pub fn open(key: &PurposeKey, sealed: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
    require_blob_key(key)?;
    open_raw(key.expose_bytes(), sealed, aad)
}

fn require_blob_key(key: &PurposeKey) -> Result<(), CryptoError> {
    if key.purpose() == KeyPurpose::Blob {
        Ok(())
    } else {
        Err(CryptoError::KeyPurpose)
    }
}

pub(crate) fn seal_raw(
    key: &[u8; KEY_LEN],
    plaintext: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|_| CryptoError::Random)?;
    let ciphertext = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| CryptoError::Encrypt)?;
    let mut sealed = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(&ciphertext);
    Ok(sealed)
}

pub(crate) fn open_raw(
    key: &[u8; KEY_LEN],
    sealed: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let (nonce, ciphertext) = sealed
        .split_at_checked(NONCE_LEN)
        .ok_or(CryptoError::Format)?;
    let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| CryptoError::Format)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| CryptoError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyPurpose, MasterKey};

    fn key(seed: u8) -> PurposeKey {
        MasterKey::from_bytes(&[seed; 32])
            .unwrap()
            .derive(KeyPurpose::Blob)
    }

    #[test]
    fn roundtrip_with_random_nonces() {
        let key = key(1);
        let first = seal(&key, b"attachment", b"id-1").unwrap();
        let second = seal(&key, b"attachment", b"id-1").unwrap();
        assert_ne!(first, second, "fresh nonce every time");
        assert_eq!(open(&key, &first, b"id-1").unwrap(), b"attachment");
    }

    #[test]
    fn wrong_key_aad_or_tampering_fails() {
        let sealed = seal(&key(1), b"attachment", b"id-1").unwrap();
        assert_eq!(open(&key(2), &sealed, b"id-1"), Err(CryptoError::Decrypt));
        assert_eq!(open(&key(1), &sealed, b"id-2"), Err(CryptoError::Decrypt));
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert_eq!(open(&key(1), &tampered, b"id-1"), Err(CryptoError::Decrypt));
    }

    #[test]
    fn tampered_nonce_fails() {
        let mut sealed = seal(&key(1), b"attachment", b"id-1").unwrap();
        sealed[0] ^= 1;
        assert_eq!(open(&key(1), &sealed, b"id-1"), Err(CryptoError::Decrypt));
    }

    #[test]
    fn truncated_or_empty_input_is_a_format_error() {
        let sealed = seal(&key(1), b"attachment", b"id-1").unwrap();
        assert_eq!(
            open(&key(1), &sealed[..10], b"id-1"),
            Err(CryptoError::Format)
        );
        assert_eq!(open(&key(1), &[], b"id-1"), Err(CryptoError::Format));
        // Nonce present but no room for the tag: authentication fails.
        assert_eq!(
            open(&key(1), &sealed[..NONCE_LEN + 5], b"id-1"),
            Err(CryptoError::Decrypt)
        );
    }

    #[test]
    fn empty_plaintext_roundtrips() {
        let key = key(1);
        let sealed = seal(&key, b"", b"id").unwrap();
        assert_eq!(sealed.len(), NONCE_LEN + TAG_LEN);
        assert_eq!(open(&key, &sealed, b"id").unwrap(), b"");
    }

    #[test]
    fn only_the_blob_key_may_seal_and_open() {
        let master = MasterKey::from_bytes(&[1; 32]).unwrap();
        let database = master.derive(KeyPurpose::Database);
        assert_eq!(
            seal(&database, b"x", b"").unwrap_err(),
            CryptoError::KeyPurpose
        );
        let sealed = seal(&master.derive(KeyPurpose::Blob), b"x", b"").unwrap();
        assert_eq!(
            open(&database, &sealed, b"").unwrap_err(),
            CryptoError::KeyPurpose
        );
    }
}
