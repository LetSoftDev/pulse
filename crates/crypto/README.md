# pulse-crypto

Key management and encryption for Pulse (spec §6).

- **Master key** — 32 random bytes kept in the OS keychain by the runtime.
- **Purpose keys** — HKDF-SHA256 from the master key: `pulse/v1/database`
  (SQLCipher) and `pulse/v1/blob` (attachments, outbox MIME).
- **AEAD** — XChaCha20-Poly1305, output `nonce ‖ ciphertext`.
- **Passphrase files** — Argon2id + XChaCha20-Poly1305 for exports.

May depend on: RustCrypto crates, `getrandom`, `zeroize`. Must not depend on
any other Pulse crate, do I/O, or log.

Test: `cargo test -p pulse-crypto`.
