# 0005. Search folds `ё`/`е` and Greek accents through an indexed view

- Status: Accepted
- Date: 2026-12-17

## Context

Russian text often writes `ё` as `е`. Users search for `отчет` and expect to
find `Отчёт`. FTS5's `unicode61` tokenizer with `remove_diacritics 2`
removes Latin accents, but it treats `ё` as a separate letter. It also
keeps the Greek tonos (`ώρα` and `ωρα` are different words). Milestone 1
shipped with this gap and a test that pinned it.

The index is an external-content FTS5 table (ADR 0002). FTS5 rebuilds and
checks such an index by reading its content table again. Whatever the
index holds must therefore be exactly what the content table returns. If
it is not, `rebuild` puts unfolded text back, and `integrity-check` reports
corruption.

## Decision

- One fold table in the core: `pulse_core::rules::SEARCH_FOLDS`, applied by
  `fold_for_search`. Every pair maps one character to another of the same
  UTF-8 length.
- Storage registers it as the SQL function `pulse_fold`
  (`crates/storage/src/search_fold.rs`). The function is deterministic and
  innocuous. The migration runner registers it on every connection, before
  any migration runs.
- Migration `0002` re-creates `messages_fts`. Its content table is now the
  view `messages_search`, which returns `pulse_fold(subject)` and
  `pulse_fold(body_text)`. The triggers read from the view, and the index
  is rebuilt once.
- The query side folds each word the same way (`pulse-search`
  `to_match_expression`), and so does the in-memory fake. All three use
  one table, so they agree.
- Snippets come out of FTS5 folded. `pulse-search` maps them back to the
  original spelling. This works because folding never changes a byte
  offset.

## Alternatives considered

- **Nested `replace()` calls in the view**: no Rust function needed, but
  that is 44 nested calls, and a second copy of the table in SQL that would
  drift from the core's.
- **A custom FTS5 tokenizer**: the cleanest index, but it needs `unsafe`
  FFI (forbidden workspace-wide), and every connection would have to
  register it, the same constraint as here at a much higher cost.
- **Folding the stored text itself**: loses the original spelling, which
  the user sees.
- **A second, folded copy of subject and body in `messages`**: works
  without a SQL function, but doubles the stored text.

## Consequences

- Index and content agree, so `rebuild` and `integrity-check` work.
- Changing `SEARCH_FOLDS` changes what is indexed. It needs a migration
  that runs `INSERT INTO messages_fts(messages_fts) VALUES ('rebuild')`. A
  storage test pins the table as of the last rebuild, so the test fails
  until that migration is written.
- A connection that has not registered `pulse_fold` is any tool that opens
  the database without Pulse, for example the `sqlcipher` shell. On such a
  connection:
  - **still works:** reading every table, changing columns the index does
    not hold (a message's status, an account's settings), and `MATCH`
    queries on `messages_fts`;
  - **fails with an SQL error** (nothing is half-written): inserting,
    deleting or re-texting messages, deleting an account or conversation
    that has messages, `snippet()`, and the index's `rebuild` and
    `integrity-check`, because all of them read the `messages_search`
    view.

  A storage test pins both lists.
- Any migration that rebuilds the `messages` table (SQLite's way to widen
  a CHECK list) drops its triggers with it. It must recreate the
  `messages_search` view and the four triggers (`messages_fts_insert`,
  `messages_fts_delete`, `messages_fts_update_old`,
  `messages_fts_update_new`) exactly as migration `0002` defines them, and
  then rebuild the index. Otherwise the index silently stops following
  `messages`.
- Arabic and Hebrew vowel marks are still matched only as written. They can
  be added to the table later with a rebuild.
