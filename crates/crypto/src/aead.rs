//! Authenticated encryption with XChaCha20-Poly1305 (spec §6).
//!
//! Output format: `nonce (24 bytes) ‖ ciphertext+tag`. Random 192-bit nonces
//! are safe to generate per message without a counter.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};

use crate::keys::KEY_LEN;
use crate::{CryptoError, PurposeKey};

const NONCE_LEN: usize = 24;

/// Encrypts `plaintext`, binding it to `aad` (data that is not secret but
/// must not be swapped, such as a blob id).
pub fn seal(key: &PurposeKey, plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
    seal_raw(key.expose_bytes(), plaintext, aad)
}

/// Decrypts data produced by [`seal`] with the same key and `aad`.
pub fn open(key: &PurposeKey, sealed: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
    open_raw(key.expose_bytes(), sealed, aad)
}

pub(crate) fn seal_raw(
    key: &[u8; KEY_LEN],
    plaintext: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = XChaCha20Poly1305::new(&Key::from(*key));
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
    let cipher = XChaCha20Poly1305::new(&Key::from(*key));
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
        assert_eq!(
            open(&key(1), &sealed[..10], b"id-1"),
            Err(CryptoError::Format)
        );
    }
}
