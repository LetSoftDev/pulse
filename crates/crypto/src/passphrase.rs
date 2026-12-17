//! Passphrase-protected export files (spec §6): Argon2id + XChaCha20-Poly1305.
//!
//! Format (all integers little-endian):
//! `"PLSP" ‖ version u8 ‖ memory_kib u32 ‖ iterations u32 ‖ parallelism u32 ‖
//! salt (16) ‖ nonce (24) ‖ ciphertext+tag`. Everything before the nonce is
//! authenticated as associated data, so parameters cannot be downgraded.
//!
//! Callers should keep the passphrase in a `Zeroizing<String>` and the UI
//! should NFC-normalise it, so the same text typed on another platform
//! derives the same key. Key derivation is deliberately slow and memory
//! hungry: run these functions on a blocking thread, never on the UI thread.

use argon2::{Algorithm, Argon2, Block, Params, Version};
use zeroize::Zeroizing;

use crate::CryptoError;
use crate::aead::{NONCE_LEN, TAG_LEN, open_raw, seal_raw};
use crate::keys::KEY_LEN;

const MAGIC: &[u8; 4] = b"PLSP";
const VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const HEADER_LEN: usize = MAGIC.len() + 1 + 4 * 3 + SALT_LEN;
/// Smallest possible body: a nonce and an authentication tag.
const MIN_BODY_LEN: usize = NONCE_LEN + TAG_LEN;

/// Argon2id cost parameters.
///
/// They are checked against fixed bounds both when sealing and when opening:
/// the floor is the OWASP Argon2id minimum, and the ceiling limits what a
/// hostile file can make us spend (memory and CPU) before authentication.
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
    /// Smallest accepted memory (19 MiB, the OWASP Argon2id floor).
    pub const MIN_MEMORY_KIB: u32 = 19 * 1024;
    /// Largest accepted memory (256 MiB).
    pub const MAX_MEMORY_KIB: u32 = 256 * 1024;
    /// Smallest accepted iteration count (OWASP floor at 19 MiB).
    pub const MIN_ITERATIONS: u32 = 2;
    /// Largest accepted iteration count.
    pub const MAX_ITERATIONS: u32 = 8;
    /// Smallest accepted parallelism.
    pub const MIN_PARALLELISM: u32 = 1;
    /// Largest accepted parallelism.
    pub const MAX_PARALLELISM: u32 = 16;

    /// Checks the bounds above; runs before any memory is allocated.
    fn validate(self) -> Result<(), CryptoError> {
        let in_bounds = (Self::MIN_MEMORY_KIB..=Self::MAX_MEMORY_KIB).contains(&self.memory_kib)
            && (Self::MIN_ITERATIONS..=Self::MAX_ITERATIONS).contains(&self.iterations)
            && (Self::MIN_PARALLELISM..=Self::MAX_PARALLELISM).contains(&self.parallelism);
        if in_bounds {
            Ok(())
        } else {
            Err(CryptoError::KdfParams)
        }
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

/// Encrypts `plaintext` under `passphrase`. An empty passphrase is
/// [`CryptoError::EmptyPassphrase`]; parameters outside the bounds of
/// [`KdfParams`] are [`CryptoError::KdfParams`].
pub fn seal_with_passphrase(
    passphrase: &str,
    plaintext: &[u8],
    params: KdfParams,
) -> Result<Vec<u8>, CryptoError> {
    if passphrase.is_empty() {
        return Err(CryptoError::EmptyPassphrase);
    }
    params.validate()?;
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|_| CryptoError::Random)?;
    let mut file = header(params, &salt);
    let key = derive(passphrase, &salt, params)?;
    let sealed = seal_raw(&key, plaintext, &file)?;
    file.extend_from_slice(&sealed);
    Ok(file)
}

/// Decrypts data produced by [`seal_with_passphrase`]. A wrong passphrase
/// is [`CryptoError::Decrypt`]. The plaintext may be a key, so it is wiped on
/// drop.
pub fn open_with_passphrase(
    passphrase: &str,
    data: &[u8],
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    if passphrase.is_empty() {
        return Err(CryptoError::EmptyPassphrase);
    }
    // Cheap structural checks first: nothing costly runs on junk input.
    if data.len() < HEADER_LEN + MIN_BODY_LEN {
        return Err(CryptoError::Format);
    }
    let (header, sealed) = data.split_at(HEADER_LEN);
    if &header[..MAGIC.len()] != MAGIC || header[MAGIC.len()] != VERSION {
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
    let salt = &header[HEADER_LEN - SALT_LEN..];
    let key = derive(passphrase, salt, params)?;
    open_raw(&key, sealed, header).map(Zeroizing::new)
}

/// The authenticated file header: everything before the nonce.
fn header(params: KdfParams, salt: &[u8; SALT_LEN]) -> Vec<u8> {
    let mut header = Vec::with_capacity(HEADER_LEN + MIN_BODY_LEN);
    header.extend_from_slice(MAGIC);
    header.push(VERSION);
    header.extend_from_slice(&params.memory_kib.to_le_bytes());
    header.extend_from_slice(&params.iterations.to_le_bytes());
    header.extend_from_slice(&params.parallelism.to_le_bytes());
    header.extend_from_slice(salt);
    header
}

fn derive(
    passphrase: &str,
    salt: &[u8],
    params: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, CryptoError> {
    params.validate()?;
    let argon_params = Params::new(
        params.memory_kib,
        params.iterations,
        params.parallelism,
        Some(KEY_LEN),
    )
    .map_err(|_| CryptoError::KdfParams)?;
    let block_count = argon_params.block_count();
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon_params);

    // Our own working memory, so an allocation failure is an error rather
    // than an abort, and so it is wiped when dropped.
    let mut memory = Zeroizing::new(Vec::<Block>::new());
    memory
        .try_reserve_exact(block_count)
        .map_err(|_| CryptoError::KdfParams)?;
    memory.resize(block_count, Block::default());

    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon2
        .hash_password_into_with_memory(
            passphrase.as_bytes(),
            salt,
            key.as_mut(),
            memory.as_mut_slice(),
        )
        .map_err(|_| CryptoError::KdfParams)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cheapest accepted parameters keep tests fast.
    const FAST: KdfParams = KdfParams {
        memory_kib: KdfParams::MIN_MEMORY_KIB,
        iterations: KdfParams::MIN_ITERATIONS,
        parallelism: 1,
    };

    /// A syntactically valid file with the given parameters and filler where
    /// the nonce and ciphertext go, so only the parameter check can fail.
    fn crafted(params: KdfParams) -> Vec<u8> {
        let mut data = header(params, &[0u8; SALT_LEN]);
        data.extend_from_slice(&[0u8; MIN_BODY_LEN]);
        data
    }

    fn with_each_hostile_params(check: impl Fn(KdfParams)) {
        let bad = [
            KdfParams {
                memory_kib: KdfParams::MAX_MEMORY_KIB + 1,
                ..FAST
            },
            KdfParams {
                iterations: KdfParams::MAX_ITERATIONS + 1,
                ..FAST
            },
            KdfParams {
                parallelism: KdfParams::MAX_PARALLELISM + 1,
                ..FAST
            },
            KdfParams {
                parallelism: 0,
                ..FAST
            },
            KdfParams {
                memory_kib: KdfParams::MIN_MEMORY_KIB - 1,
                ..FAST
            },
            KdfParams {
                iterations: KdfParams::MIN_ITERATIONS - 1,
                ..FAST
            },
            KdfParams {
                memory_kib: u32::MAX,
                iterations: u32::MAX,
                parallelism: u32::MAX,
            },
        ];
        bad.into_iter().for_each(check);
    }

    #[test]
    fn roundtrip_and_wrong_passphrase() {
        let sealed = seal_with_passphrase("correct horse", b"export", FAST).unwrap();
        assert_eq!(&sealed[..4], b"PLSP");
        assert_eq!(
            open_with_passphrase("correct horse", &sealed)
                .unwrap()
                .as_slice(),
            b"export"
        );
        assert_eq!(
            open_with_passphrase("wrong", &sealed).unwrap_err(),
            CryptoError::Decrypt
        );
    }

    #[test]
    fn empty_plaintext_roundtrips() {
        let sealed = seal_with_passphrase("pw", b"", FAST).unwrap();
        assert!(open_with_passphrase("pw", &sealed).unwrap().is_empty());
    }

    #[test]
    fn empty_passphrase_is_rejected() {
        assert_eq!(
            seal_with_passphrase("", b"x", FAST).unwrap_err(),
            CryptoError::EmptyPassphrase
        );
        let sealed = seal_with_passphrase("pw", b"x", FAST).unwrap();
        assert_eq!(
            open_with_passphrase("", &sealed).unwrap_err(),
            CryptoError::EmptyPassphrase
        );
    }

    #[test]
    fn header_is_authenticated() {
        let sealed = seal_with_passphrase("pw", b"export", FAST).unwrap();
        let (header, body) = sealed.split_at(HEADER_LEN);
        // The key is derived from the untouched header, so only the
        // associated data differs: this fails if the header is not bound.
        let salt = &header[HEADER_LEN - SALT_LEN..];
        let key = derive("pw", salt, FAST).unwrap();
        assert_eq!(open_raw(&key, body, header).unwrap(), b"export");
        for position in [0, 4, 5, 9, 13, 17] {
            let mut tampered = header.to_vec();
            tampered[position] ^= 1;
            assert_eq!(
                open_raw(&key, body, &tampered).unwrap_err(),
                CryptoError::Decrypt,
                "header byte {position} must be authenticated"
            );
        }
    }

    #[test]
    fn tampered_salt_or_nonce_fails() {
        let sealed = seal_with_passphrase("pw", b"export", FAST).unwrap();
        for position in [HEADER_LEN - 1, HEADER_LEN] {
            let mut tampered = sealed.clone();
            tampered[position] ^= 1;
            assert_eq!(
                open_with_passphrase("pw", &tampered).unwrap_err(),
                CryptoError::Decrypt
            );
        }
    }

    #[test]
    fn hostile_parameters_are_rejected_when_sealing() {
        with_each_hostile_params(|params| {
            assert_eq!(
                seal_with_passphrase("pw", b"x", params).unwrap_err(),
                CryptoError::KdfParams
            );
        });
    }

    #[test]
    fn hostile_parameters_are_rejected_when_opening_before_any_hashing() {
        with_each_hostile_params(|params| {
            assert_eq!(
                open_with_passphrase("pw", &crafted(params)).unwrap_err(),
                CryptoError::KdfParams
            );
        });
        // Sanity: the crafted file is otherwise well formed.
        assert_eq!(
            open_with_passphrase("pw", &crafted(FAST)).unwrap_err(),
            CryptoError::Decrypt
        );
    }

    #[test]
    fn malformed_files_are_format_errors() {
        assert_eq!(
            open_with_passphrase("pw", &[]).unwrap_err(),
            CryptoError::Format
        );
        assert_eq!(
            open_with_passphrase("pw", b"PLSP").unwrap_err(),
            CryptoError::Format
        );
        assert_eq!(
            open_with_passphrase("pw", &[0u8; 80]).unwrap_err(),
            CryptoError::Format
        );

        let valid = crafted(FAST);
        let mut wrong_magic = valid.clone();
        wrong_magic[0] = b'X';
        assert_eq!(
            open_with_passphrase("pw", &wrong_magic).unwrap_err(),
            CryptoError::Format
        );
        let mut wrong_version = valid.clone();
        wrong_version[4] = VERSION + 1;
        assert_eq!(
            open_with_passphrase("pw", &wrong_version).unwrap_err(),
            CryptoError::Format
        );
        // Header present but too short for nonce + tag.
        assert_eq!(
            open_with_passphrase("pw", &valid[..HEADER_LEN + MIN_BODY_LEN - 1]).unwrap_err(),
            CryptoError::Format
        );
        assert_eq!(
            open_with_passphrase("pw", &valid[..HEADER_LEN]).unwrap_err(),
            CryptoError::Format
        );
    }
}
