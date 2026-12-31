# pulse-storage

The encrypted local store (spec §2.2, §6).

- `lock_data_dir` then `open_data_dir` — the entry point for
  applications: the first makes the data directory private (0700, no
  symlinks) and takes its single-instance lock (`pulse.lock`); the second
  opens `pulse.db` and `blobs/` inside it with keys derived from the
  master key. The store and blob handles keep the lock, so the directory
  is released only when the last of them (and any work still running) is
  gone. `has_database` tells a first start from a start with a lost key.
- `delete_data_dir` — the wipe: deletes exactly Pulse's own files
  (`pulse.db` and its WAL/SHM, `pulse.lock`, `blobs/*.blob`, `blobs/*.tmp`,
  `blobs/`), then the directory if it is empty. Nothing is deleted
  recursively and no symlink is followed, so a user's own files next to
  Pulse's stay.
- `Database` — two SQLCipher connections (raw 256-bit key from
  `pulse-crypto`): the writer (`call`: WAL mode, foreign keys on,
  migrations in `migrations/` tracked by `PRAGMA user_version`) and the
  reader (`read`: `query_only`, so queries never wait for a long write
  and never write). Temp data stays in memory on both. Store methods
  that only read use `read`; anything that writes, or reads to decide a
  write in the same transaction, uses `call`. An in-memory database
  (tests) has one connection for both.
- `SqliteStore` — implements every store port of `pulse-core`, the
  outbox (`OutboxRepo`) and the export rows (`ArchiveRepo`) included.
  Categories, pins and mutes an import restored for conversations not
  synced yet wait in `conversation_choices`; `store/choices.rs` is the
  one place a new conversation is made, and it takes them. Blocked senders
  are in `blocked_senders`; `store/blocked_senders.rs` keeps their mail in
  the archive (ADR 0034). Addresses joined to one person are in
  `joined_addresses`: look up a direct conversation by the main address
  (`store/joined_addresses.rs`, ADR 0036). New addresses the user said are
  fine are in `confirmed_senders` (ADR 0039). The texts the user keeps to
  insert into messages are in `templates`, which belong to no account. An emoji on a message is a
  message with `reaction` set; `store/reactions.rs` says on which one it
  stands, and every query that shows or counts messages has to ask
  (ADR 0038). Public keys of
  end-to-end encryption are in `own_keys`, `peer_keys` and `offered_keys`
  (`store/keys.rs`);
  the secret halves are in the keychain, never here.
- `FileBlobStore` — encrypted files for attachments and outbox MIME.
- `PassphraseArchiveCodec` — export files (ADR 0013): the archive as
  versioned JSON (`archive_file/format.rs`, apart from the domain types)
  inside `pulse-crypto`'s passphrase envelope. The passphrase is
  NFC-normalised; files over 256 MiB are neither written nor read.

May depend on: `pulse-core`, `pulse-crypto` (its `MasterKey` is
re-exported for `open_data_dir` callers), `rusqlite`, `tokio`
(`rt`, `fs`), and for export files `serde`, `serde_json`, `base64` and
`icu_normalizer`. Must not depend on other adapters, do network I/O, or log
mail content.

Accounts are deleted in batches: `begin_account_deletion` sets
`accounts.deleting` (the account leaves the account list, chat lists and
search at once), then each `delete_account_batch` deletes some messages in
its own short transaction and returns the blob ids their rows referred to
(downloaded attachments, outbox MIME; draft files with the last step). The
caller deletes those files after the transaction, so a crash leaves orphan
files, never dangling rows; a deletion a crash interrupted is listed by
`accounts_being_deleted` and finished at the next start.

Downloaded attachments are a cache (spec §6): each records its decoded
size (`blob_bytes`) and when it was last used (`blob_used_at`);
`evict_attachments` forgets the least recently used past the limit and
returns their blobs. Outbox MIME and draft files are not attachment rows,
so they are never evicted. `blobs_in_use` and `FileBlobStore::ids` (the
`<uuid>.blob` files only) let the runtime delete orphan files at start.

An outbox job goes with its message: deleting the message, its
conversation or its account deletes the job (`ON DELETE CASCADE`, pinned
by `schema_tests::deleting_a_message_deletes_its_outbox_job`). Code that
deletes messages must refuse while the job is `sending` or `uncertain`,
or the only record that the mail may be out is lost (M2.3);
`delete_messages` (`store/deletion.rs`) does, inside its transaction, and
recomputes the conversations' counters from what is left.

Schema changes: add a new `migrations/NNNN_name.sql` and list it in
`src/migrations.rs`. Never edit a released migration. Migration files must
not contain `BEGIN`/`COMMIT` (the runner wraps each in a transaction), and
`PRAGMA foreign_keys` cannot be changed inside that transaction.
Adding a variant to a `pulse-core` string enum needs a pulse-storage
migration: the column has a CHECK list.

The full-text index reads messages through the `messages_search` view,
which calls `pulse_fold` (`src/search_fold.rs`), a SQL function registered
on every connection by the migration runner (ADR 0005). A connection
without it, such as the `sqlcipher` shell, can still read every table,
change columns the index does not hold (a message's status, say) and
match words in `messages_fts`. Everything that reads the view fails with
an SQL error: storing or deleting messages, changing a subject or body,
deleting an account that has messages, snippets, and the index's
`rebuild` and `integrity-check`.
`fts_schema_tests::without_pulse_fold_reads_work_and_index_writes_fail`
pins this.

Changing `pulse_core::rules::SEARCH_FOLDS` needs a migration that rebuilds
the index. A migration that rebuilds the `messages` table (to widen a CHECK
list, for example) must recreate the `messages_search` view and the four
triggers `messages_fts_insert`, `messages_fts_delete`,
`messages_fts_update_old` and `messages_fts_update_new` exactly as
`0002_mail_data.sql` defines them, then rebuild the index: SQLite drops a
table's triggers with it, and the index would silently stop following
`messages`.

`open_data_dir`, `Database::open` and `FileBlobStore::open` block (file
I/O and migrations): call them through `spawn_blocking` from async code.

Test: `cargo test -p pulse-storage`. The store passes the same contract
suite as the in-memory fake in `pulse-core` (`tests/contract.rs`), in
memory and on an encrypted file (to run every query on the reader).
