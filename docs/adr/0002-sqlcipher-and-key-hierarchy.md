# 0002. SQLCipher, the key hierarchy, and FTS5 inside the encrypted database

- Status: Accepted
- Date: 2026-12-17

## Context

All local mail data must be encrypted at rest (spec §6, TZ §07), search must
work offline (FR-05), and contributors should need as little as possible
besides `cargo` and a C compiler. A wrong key or tampered data must fail
loudly, never return garbage.

## Decision

**SQLCipher build.** rusqlite 0.44 with the `bundled-sqlcipher` feature
compiles SQLCipher 4 from source and takes its crypto from the platform:
Apple CommonCrypto on macOS, the system OpenSSL `libcrypto` on Linux. What
each platform needs installed is in the [README's Building
section](../../README.md#building).

**Key hierarchy** (`pulse-crypto`):

- A random 32-byte `MasterKey` is the only root secret. The runtime
  (milestone 2) keeps it in the OS keychain through the `SecretStore` port;
  `pulse-crypto` itself never talks to the keychain.
- HKDF-SHA256 derives one `PurposeKey` per use, with the `info` labels
  `pulse/v1/database` and `pulse/v1/blob`. The labels are part of the
  on-disk format and must never change. A leak of one purpose key does not
  expose the other or the master key.
- Each `PurposeKey` knows its purpose, and every consumer checks it:
  `Database::open` accepts only the database key, `FileBlobStore::open` and
  `seal`/`open` only the blob key. Using the wrong one is an error, not a
  silent key reuse.
- Keys live in zeroizing buffers, are wiped on drop and never appear in
  `Debug` output.

**Database** (`pulse-storage`):

- The database key is passed to SQLCipher as a raw 256-bit key,
  `PRAGMA key = "x'…'"`, so SQLCipher's own passphrase KDF is skipped (the
  key is already random). The statement is built in a zeroizing buffer.
  SQLCipher reports a wrong key only on the first read, so `Database::open`
  reads once and returns `StorageError::WrongKey`.
- Every open sets pragmas so that no plaintext reaches disk outside the
  encrypted file (temp data in memory, freed pages zeroed) and the schema's
  integrity rules actually apply (foreign keys, triggers on replace). The
  list and the reason for each is in
  [`crates/storage/src/database.rs`](../../crates/storage/src/database.rs).
- The schema is defensive: `STRICT` tables, `CHECK` lists on every enum
  column, and a composite foreign key `messages (conversation_id,
  account_id) → conversations (id, account_id)`, so a message can never
  point at another account's conversation.
- Migrations use a small in-house runner on `PRAGMA user_version`
  (`crates/storage/src/migrations.rs`, about 40 lines): one transaction per
  file, and a database newer than the code is refused. It avoids a
  migration dependency that would have to track rusqlite versions.

**Full-text search** is an FTS5 external-content table in the same database,
kept in step by triggers, so there are no separate unencrypted index files.
The FTS5 `secure-delete` option is on, because FTS5 ignores
`PRAGMA secure_delete` and would otherwise keep words of deleted mail. The
tokenizer is `unicode61 remove_diacritics 2` with five invisible bidi
controls (U+061C, U+2066–U+2069) declared as separators.

**Blob files** (attachments, outbox MIME) are one file per blob, named only
by the random `BlobId`: `"PLSB" ‖ version ‖ nonce ‖ ciphertext`, sealed with
XChaCha20-Poly1305 under the blob key (random 24-byte nonce per blob). The
associated data is `"PLSB" ‖ version ‖ blob id`, so a file renamed to
another blob's name fails to open. Writes are atomic: a new temporary file
(mode 0600, `create_new`, so a planted symlink is refused), `fsync`, rename,
then `fsync` of the directory. The directory is created with mode 0700,
loose permissions are tightened, a symlink or non-directory is refused, and
temporary files left by a crash are removed on open.

**Passphrase files** (`PLSP`, for encrypted export and a future keychain
fallback) use Argon2id and XChaCha20-Poly1305. The header (magic, version,
KDF parameters, salt) is the associated data, so parameters cannot be
downgraded. KDF parameters are checked against fixed bounds on seal *and*
open (19–256 MiB, 2–8 passes, 1–16 lanes; default 64 MiB × 3), so a
hostile file cannot make us spend unbounded memory or time.

## Alternatives considered

- **`bundled-sqlcipher-vendored-openssl`**: no system dependency anywhere,
  but slower builds and an OpenSSL copy that only updates when we bump it.
  Kept as the fallback for Windows.
- **A separate search index** (for example a Tantivy directory): better
  language support, but a second set of files to encrypt and keep in step
  with the database. FTS5 inside SQLCipher gets both for free.
- **SQLCipher's own passphrase KDF**: pointless for a key that is already
  32 random bytes, and slower on every open.

## Consequences

- One database file (plus its WAL) and one blob directory to back up; one
  key to protect.
- The first build compiles SQLCipher, which takes noticeably longer than a
  normal build.
- Linux contributors and CI install the OpenSSL development package.
- `sqlcipher-src`'s licenses (MIT, BSD-3-Clause, blessing, WTFPL) are allowed in
  `deny.toml`.
- Whole blobs are held in memory while sealing and opening. Streaming large
  attachments needs a chunked AEAD as blob format version 2.
- `Database::open_in_memory` is unencrypted and exists for tests only.
- Changing a key label, the blob format or the fallback Message-ID format
  needs a migration plan, because existing data depends on them.

## Update (M2.4): startup order and key errors

- **Order:** lock the data directory (`pulse.lock`; another Pulse is
  `AlreadyRunning`), read the master key from the keychain, open the
  database. If the keychain refuses, nothing but the directory and its
  lock file exists.
- **A key is made only when there is no data**, and stored in the
  keychain before the database is created with it. A database whose key
  is gone is `MasterKeyMissing`: Pulse never replaces the key, which
  would make the data unreadable. A key that does not open the database
  is `WrongKey`, distinct from other storage errors, and a keychain item
  that is not a 32-byte key is `MasterKeyDamaged`, so the UI can explain
  each.
- **Two connections:** the writer, and a read-only reader
  (`query_only`, `temp_store = MEMORY`, the search fold registered), both
  keyed. WAL lets reads see the last commit while a long write runs.
