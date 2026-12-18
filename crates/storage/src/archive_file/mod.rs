//! Export files (ADR 0013): the archive as JSON inside `pulse-crypto`'s
//! `PLSP` passphrase envelope (Argon2id, XChaCha20-Poly1305).

mod codec;
mod format;
#[cfg(test)]
mod tests;

pub use codec::PassphraseArchiveCodec;
