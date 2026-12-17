# pulse-crypto

Key management and encryption for Pulse (spec §6).

- **Master key** — 32 random bytes kept in the OS keychain by the runtime.
- **Purpose keys** — HKDF-SHA256 from the master key: `pulse/v1/database`
  (SQLCipher) and `pulse/v1/blob` (attachments, outbox MIME).
- **AEAD** — XChaCha20-Poly1305, output `nonce ‖ ciphertext`. Only the
  blob key is accepted; the database key is rejected (`KeyPurpose`).
- **Passphrase files** (`PLSP`) — Argon2id + XChaCha20-Poly1305 for exports
  and the keychain fallback. Cost bounds enforced on seal and open:
  19–256 MiB memory, 2–8 iterations, 1–16 lanes (default 64 MiB × 3). Slow
  by design: call on a blocking thread. Callers keep the passphrase in
  `Zeroizing<String>`, NFC-normalised by the UI; empty is rejected.
- **Zeroization** — keys, derived keys, plaintext of passphrase files and
  Argon2 memory are wiped on drop; `Debug` never prints key bytes.

May depend on: RustCrypto crates, `getrandom`, `zeroize`. Must not depend on
any other Pulse crate, do I/O, or log.

Test: `cargo test -p pulse-crypto`.
