//! Pulse cryptography (spec §6): the master key, purpose keys derived from
//! it, authenticated encryption for blobs, and passphrase-protected export
//! files.
//!
//! This crate only wraps vetted RustCrypto primitives; it never implements
//! cryptography itself (`docs/ENGINEERING.md` §5). Key material is zeroized
//! on drop (including the ChaCha20 state, hash state and Argon2 working
//! memory, through the upstream `zeroize` features; the one-time Poly1305
//! key is not) and never printed by `Debug`. Passphrase
//! key derivation has fixed cost bounds (see [`KdfParams`]) and should run on
//! a blocking thread.

mod aead;
mod error;
mod keys;
mod passphrase;

pub use aead::{open, seal};
pub use error::CryptoError;
pub use keys::{KeyPurpose, MasterKey, PurposeKey};
pub use passphrase::{KdfParams, open_with_passphrase, seal_with_passphrase};
