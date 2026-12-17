//! Passphrase-protected export files (spec §6): Argon2id + XChaCha20-Poly1305.
//!
//! Format (all integers little-endian):
//! `"PLSP" ‖ version u8 ‖ memory_kib u32 ‖ iterations u32 ‖ parallelism u32 ‖
//! salt (16) ‖ nonce (24) ‖ ciphertext+tag`. Everything before the nonce is
//! authenticated as associated data, so parameters cannot be downgraded.

use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

use crate::CryptoError;
use crate::aead::{open_raw, seal_raw};
use crate::keys::KEY_LEN;

const MAGIC: &[u8; 4] = b"PLSP";
const VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const HEADER_LEN: usize = MAGIC.len() + 1 + 4 * 3 + SALT_LEN;

/// Argon2id cost parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory in KiB.
    pub memory_kib: u32,
    /// Passes over memory.
    pub iterations: u32,
    /// Lanes.
    pub parallelism: u32,
}

impl KdfParams {
    /// Largest memory accepted when opening a file (1 GiB), so a crafted
    /// file cannot exhaust memory.
    pub const MAX_MEMORY_KIB: u32 = 1024 * 1024;
    /// Largest iteration count accepted when opening a file.
    pub const MAX_ITERATIONS: u32 = 16;
    /// Largest parallelism accepted when opening a file.
    pub const MAX_PARALLELISM: u32 = 16;

    fn argon2(self) -> Result<Argon2<'static>, CryptoError> {
        let in_bounds = self.memory_kib <= Self::MAX_MEMORY_KIB
            && self.iterations <= Self::MAX_ITERATIONS
            && self.parallelism <= Self::MAX_PARALLELISM;
        if !in_bounds {
            return Err(CryptoError::KdfParams);
        }
        let params = Params::new(
            self.memory_kib,
            self.iterations,
            self.parallelism,
            Some(KEY_LEN),
        )
        .map_err(|_| CryptoError::KdfParams)?;
        Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
    }
}

impl Default for KdfParams {
    /// 64 MiB, 3 passes, 1 lane: about half a second on a laptop.
    fn default() -> Self {
        Self {
            memory_kib: 64 * 1024,
            iterations: 3,
            parallelism: 1,
        }
    }
}

/// Encrypts `plaintext` under `passphrase`.
pub fn seal_with_passphrase(
    passphrase: &str,
    plaintext: &[u8],
    params: KdfParams,
) -> Result<Vec<u8>, CryptoError> {
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|_| CryptoError::Random)?;
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.push(VERSION);
    header.extend_from_slice(&params.memory_kib.to_le_bytes());
    header.extend_from_slice(&params.iterations.to_le_bytes());
    header.extend_from_slice(&params.parallelism.to_le_bytes());
    header.extend_from_slice(&salt);
    let key = derive(passphrase, &salt, params)?;
    let sealed = seal_raw(&key, plaintext, &header)?;
    header.extend_from_slice(&sealed);
    Ok(header)
}

/// Decrypts data produced by [`seal_with_passphrase`]. A wrong passphrase
/// is [`CryptoError::Decrypt`].
pub fn open_with_passphrase(passphrase: &str, data: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let (header, sealed) = data
        .split_at_checked(HEADER_LEN)
        .ok_or(CryptoError::Format)?;
    if &header[..4] != MAGIC || header[4] != VERSION {
        return Err(CryptoError::Format);
    }
    let read_u32 = |at: usize| -> Result<u32, CryptoError> {
        let bytes: [u8; 4] = header[at..at + 4]
            .try_into()
            .map_err(|_| CryptoError::Format)?;
        Ok(u32::from_le_bytes(bytes))
    };
    let params = KdfParams {
        memory_kib: read_u32(5)?,
        iterations: read_u32(9)?,
        parallelism: read_u32(13)?,
    };
    let salt = &header[17..17 + SALT_LEN];
    let key = derive(passphrase, salt, params)?;
    open_raw(&key, sealed, header)
}

fn derive(
    passphrase: &str,
    salt: &[u8],
    params: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, CryptoError> {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    params
        .argon2()?
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|_| CryptoError::KdfParams)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cheap parameters keep tests fast; production uses the default.
    const FAST: KdfParams = KdfParams {
        memory_kib: 1024,
        iterations: 1,
        parallelism: 1,
    };

    #[test]
    fn roundtrip_and_wrong_passphrase() {
        let sealed = seal_with_passphrase("correct horse", b"export", FAST).unwrap();
        assert_eq!(&sealed[..4], b"PLSP");
        assert_eq!(
            open_with_passphrase("correct horse", &sealed).unwrap(),
            b"export"
        );
        assert_eq!(
            open_with_passphrase("wrong", &sealed),
            Err(CryptoError::Decrypt)
        );
    }

    #[test]
    fn header_is_authenticated() {
        let mut sealed = seal_with_passphrase("pw", b"export", FAST).unwrap();
        sealed[9] = 2; // iterations 1 -> 2
        assert_eq!(
            open_with_passphrase("pw", &sealed),
            Err(CryptoError::Decrypt)
        );
    }

    #[test]
    fn hostile_parameters_and_garbage_are_rejected() {
        let mut sealed = seal_with_passphrase("pw", b"export", FAST).unwrap();
        sealed[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            open_with_passphrase("pw", &sealed),
            Err(CryptoError::KdfParams)
        );
        assert_eq!(
            open_with_passphrase("pw", b"PLSP"),
            Err(CryptoError::Format)
        );
        assert_eq!(
            open_with_passphrase("pw", &[0u8; 80]),
            Err(CryptoError::Format)
        );
    }
}
