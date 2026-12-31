# 0013. Export files: versioned JSON inside the `PLSP` passphrase envelope

- Status: Accepted
- Date: 2026-12-19

## Context

The spec (§6) and the product requirements (TZ §06: settings move to a
new device through an encrypted export) ask for one archive holding the
settings, the accounts without their secrets, contacts, categories and
drafts. It is encrypted with a passphrase (Argon2id, random salt and
parameters in the header, XChaCha20-Poly1305). Import restores it on a
fresh install: mail syncs again from the provider and secrets are typed
again.

The file leaves Pulse's encrypted storage and its keychain key: it is
copied to other disks, mailed to oneself, kept in cloud folders. Whoever
holds it can guess passphrases offline. A file from an attacker can be
handed to *Import*, so opening one is a parser of hostile input.

`pulse-crypto` already has the passphrase envelope the spec describes
(`seal_with_passphrase` / `open_with_passphrase`, magic `PLSP`, M1). The
core has no file system: the facade cannot take a path.

## Options

1. **A copy of the SQLite database** (or a second SQLCipher file with the
   chosen rows). It leaks the schema version into the file format, keeps
   freed pages, and a restore must map an old schema onto a new one.
2. **A custom binary layout.** Compact, but a second hand-written format
   with its own parser of hostile input and its own versioning.
3. **JSON inside the existing `PLSP` envelope.** No new primitive and no
   new format at the crypto level; the JSON is a small, versioned set of
   DTOs, separate from the domain types, read with `serde_json`.

## Decision

Option 3.

- **Facade.** `Pulse::export(passphrase) -> Vec<u8>` and
  `Pulse::import(file: Vec<u8>, passphrase) -> ImportReport` (the spec's
  `(passphrase, path)` takes bytes: the core has no file system). The UI
  saves the export to `~/Downloads/Pulse export YYYY-MM-DD.pulse` (never
  overwriting) and reads the file picked on the welcome screen.
- **Ports.** The core's `ExportService` gathers the archive through the
  store port `ArchiveRepo` (`archive_rows`, `restore`) and the blob store,
  and seals and opens it through the `ArchiveCodec` port
  (`crates/core/src/ports/archive_codec.rs`). The adapter is
  `pulse_storage::PassphraseArchiveCodec`
  (`crates/storage/src/archive_file/`), which uses `pulse-crypto` over the
  existing `storage → crypto` edge. No new crate edge.
- **Encryption.** The `PLSP` envelope: Argon2id with
  `KdfParams::default()` (64 MiB, 3 passes, 1 lane), a random 16-byte salt
  and a random 24-byte nonce, XChaCha20-Poly1305; the magic, version, cost
  parameters and salt are authenticated as associated data, and
  parameters outside fixed bounds are refused before any work
  (`crates/crypto/src/passphrase.rs`). Key derivation runs on the blocking
  pool.
- **Passphrase.** NFC-normalised with `icu_normalizer` before key
  derivation, so the same text typed on another keyboard or platform
  opens the file; at least 8 characters (`MIN_PASSPHRASE_CHARS`, Unicode
  scalar values after NFC); typed twice for export. The normalised copy
  and the plaintext JSON are `Zeroizing`; the JSON is measured first and
  written into a buffer of exactly its size, so no reallocation leaves a
  copy behind.
- **Inside.** UTF-8 JSON `{"format":"pulse-export","version":1, settings,
  accounts, contacts, conversations, drafts}`
  (`archive_file/format.rs`). Enums are their stored `as_str` strings,
  conversation keys their kind and value, draft file contents base64
  (standard alphabet, padded; `serde_json` would write bytes as a number
  array). The DTOs derive no `Debug`.
- **What it holds**: settings; accounts (address, name,
  provider, IMAP and SMTP endpoints, login, sign-in kind, history
  window); contacts; the user's templates (an import leaves those that are there already as they are); manual categories, pins and mutes; drafts (text, Bcc, files, the
  conversation's key and title). **No secrets**: no passwords, OAuth
  tokens or master key. Not mail, downloaded attachments, the search
  index or a draft's reply target (that message is not there after an
  import). Accounts being removed are left out.
- **One exception since 2026-12-26: end-to-end encryption keys** (ADR 0025).
  A password can be typed again; a lost key makes its mail unreadable for
  ever, so its secret half is in the file, under the passphrase. An account
  without one looks as before. A key missing from the keychain is left out, and
  the form says so (`ExportFile::key_missing`); a keychain that refuses fails
  the export.
- **Limit.** 256 MiB both ways (`MAX_EXPORT_FILE_BYTES`). Export refuses
  before reading any draft file when the files as base64 plus a 64 KiB
  margin would pass it, and the codec checks the exact JSON length before
  sealing; import refuses a larger file before decrypting it (the UI
  checks the picked file's size before reading it).
- **Import only into an empty Pulse**: refused with `Validation`
  while any account exists, also one being removed; checked before the
  slow key derivation and again inside the restore's `BEGIN IMMEDIATE`
  transaction. Everything is restored in that one transaction; draft
  files are stored first and deleted again if the restore fails (one
  that cannot be deleted is an orphan collected at the next start).
  Imported accounts get new ids and no stored secret: their workers start
  and show *needs sign-in*.
- **Manual categories as pending choices.** Migration
  `0011_pending_choices.sql` adds `conversation_choices` (account, key,
  category; cascade on account delete). Restore writes the categories
  there and creates conversations only for drafts. Every path that
  creates a conversation (ingest and the outbox's local copy, *New chat*,
  restore; `store/choices.rs::new_conversation` in SQLite, the same in
  the in-memory store) takes the pending choice for its key as a manual
  category before the first message is applied, and deletes it. An
  export lists manual categories of existing conversations and the
  pending choices not yet applied. Since 2026-12-25 (migration 0014) a
  choice may also hold a pin and a mute, with or without a category.
- **Later fields.** `undo_send`, `pinned` and `muted` are optional when read.
  Chats pinned or muted without a category of their own are in a list
  apart, `marked`: an older Pulse requires a category in `conversations`
  and skips lists it does not know, so the version stays 1.
- **Archived flags are not kept.** Re-synced history is incoming mail,
  and an incoming message un-archives its conversation (spec §2.3), so a
  restored archived flag would be undone by the first sync, or leave an
  empty archived chat behind.
- **Version 2** is written only when the file holds such a key, so an older
  Pulse says "made by a newer Pulse" instead of dropping it silently. Both
  versions are read by the same types: the key is one more optional field.
- **Versions.** The `format` and `version` fields are read first: another
  `format` is "not a Pulse export file", a version above 2 is
  `ExportFileError::Newer` ("made by a newer Pulse"), a lower one or JSON
  that does not parse is "damaged". `serde_json`'s error text is never
  passed on (it quotes the input).
- **Errors.** `ExportFileError` (next to `CoreError`, re-exported from
  `ports`): `ShortPassphrase`, `NotAnExport`, `Newer`, `WrongPassphrase`,
  `Damaged`, `TooLarge`, each a `CoreError::Validation` with a fixed text
  that `ExportFileError::of` reads back so the UI words it in the user's
  language. The envelope's format error is `NotAnExport`; a decryption
  failure and a tampered cost parameter are both `WrongPassphrase`
  ("wrong passphrase, or the file is damaged").

## Consequences

- After an import the user signs in to every account again (password or
  OAuth) and the mail syncs again; categories reappear as the
  conversations come back. *Import* is offered only on the welcome
  screen; Settings says to remove the accounts first.
- An export is as strong as its passphrase: Argon2id slows each offline
  guess but does not stop a weak passphrase (threat model).
- A wrong passphrase and a damaged file cannot be told apart, by design
  of the AEAD.
- Draft files make the bulk of a file and are held in memory whole,
  in more than one copy at peak (the files, their base64 in the JSON,
  the sealed bytes), which is one reason for the limit.
- **A version 2** gets its own DTOs next to `ExportFileV1`: the reader
  dispatches on the `version` it read from the header, so a newer build
  keeps reading version 1. An older build says "made by a newer Pulse"
  instead of "damaged". Changing what an existing version means is not
  allowed.
- `pulse-storage` gains `serde`, `serde_json`, `base64` and
  `icu_normalizer` (third-party crates, MPL-compatible licences).
