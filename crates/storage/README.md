# pulse-storage

The encrypted local store (spec §2.2, §6).

- `open_data_dir` — the entry point for applications: makes the data
  directory private (0700, no symlinks) and opens `pulse.db` and `blobs/`
  inside it with keys derived from the master key.
- `Database` — one SQLCipher connection (raw 256-bit key from
  `pulse-crypto`), WAL mode, foreign keys on, temp data in memory,
  migrations in `migrations/` tracked by `PRAGMA user_version`.
- `SqliteStore` — implements every store port of `pulse-core`.
- `FileBlobStore` — encrypted files for attachments and outbox MIME.

May depend on: `pulse-core`, `pulse-crypto`, `rusqlite`, `tokio`
(`rt`, `fs`). Must not depend on other adapters, do network I/O, or log
mail content.

Schema changes: add a new `migrations/NNNN_name.sql` and list it in
`src/migrations.rs`. Never edit a released migration. Migration files must
not contain `BEGIN`/`COMMIT` (the runner wraps each in a transaction), and
`PRAGMA foreign_keys` cannot be changed inside that transaction.
Adding a variant to a `pulse-core` string enum needs a pulse-storage
migration: the column has a CHECK list.

The full-text index reads messages through the `messages_search` view,
which calls `pulse_fold` (`src/search_fold.rs`), a SQL function registered
on every connection by the migration runner. Tools that open the database
without Pulse (the `sqlcipher` shell) can read every table but cannot write
`messages` or build snippets. Changing
`pulse_core::rules::SEARCH_FOLDS` needs a migration that rebuilds the index
(ADR 0005).

`open_data_dir`, `Database::open` and `FileBlobStore::open` block (file
I/O and migrations): call them through `spawn_blocking` from async code.

Test: `cargo test -p pulse-storage`. The store passes the same contract
suite as the in-memory fake in `pulse-core` (`tests/contract.rs`).
