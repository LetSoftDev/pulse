# pulse-search

Full-text search (FR-05, spec §2.1) with SQLite FTS5. The index is a table
inside the encrypted `pulse-storage` database, kept in step by triggers, so
search never writes plaintext anywhere.

- `to_match_expression` — free text → safe FTS5 query (quoted prefix terms,
  all must match; user input cannot inject FTS5 operators). The result is
  always bound as a SQL parameter, never spliced into SQL.
- `FtsSearch` — implements `pulse_core::ports::SearchIndex`.

Queries are bounded: only the first 32 words count (`MAX_TERMS`), each cut to
64 characters (`MAX_WORD_CHARS`); longer queries would exceed FTS5's
expression limits.

Scope: a search covers every account in the database. Account-scoped search
is planned for milestone 2. Snippets come only from the matched message.

May depend on: `pulse-core`, `pulse-storage` (allowed edge, see
`docs/ENGINEERING.md` §1), `rusqlite`.

Test: `cargo test -p pulse-search`. Performance check (10 000 messages,
< 500 ms): `cargo test -p pulse-search --release -- --ignored`.
