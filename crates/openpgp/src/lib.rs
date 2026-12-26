//! OpenPGP for Pulse (technical specification §08, ADR 0024): the user's own
//! key, other people's public keys, and messages encrypted between them.
//!
//! `pgp` (rPGP) does the cryptography and reads the format. It leaves to its
//! callers what a key or a signature is *worth*: whether it expired, was
//! revoked, or hangs on a weak algorithm. Pulse decides that in one place,
//! `policy`, from a closed list of what it accepts.
//!
//! The crate does no I/O. Every function is CPU work on untrusted input:
//! call it on a blocking thread, where a panic of the parser is caught.

mod decrypt;
mod encrypt;
mod error;
mod packets;
mod policy;
mod public_key;
mod secret_key;

pub use decrypt::{Decrypted, SignatureCheck, decrypt};
pub use encrypt::encrypt;
pub use error::{KeyProblem, OpenPgpError};
pub use public_key::{Fingerprint, MAX_KEY_BYTES, PublicKey};
pub use secret_key::SecretKey;

/// The largest message, encrypted or decrypted: what Pulse downloads at most.
/// A small message may unpack to a huge one.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
