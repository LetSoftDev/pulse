# pulse-search

Full-text search (FR-05, spec §2.1) with SQLite FTS5. The index is a table
inside the encrypted `pulse-storage` database, kept in step by triggers, so
search never writes plaintext anywhere.

- `to_match_expression` — free text → safe FTS5 query (quoted prefix terms,
  all must match; user input cannot inject FTS5 operators). The result is
  always bound as a SQL parameter, never spliced into SQL.
- `FtsSearch` — implements `pulse_core::ports::SearchIndex`.

Queries are bounded: only the first `MAX_TERMS` words count, each cut to
`MAX_WORD_CHARS` characters, and at most `MAX_RESULTS` hits come back, to
bound the work a single query can cause.

Behaviour to know about:

- Latin diacritics are ignored (`cafe` finds `café`); other scripts match as
  written, so `отчет` does not find `Отчёт` (`е` and `ё` are different
  letters to search). Folding inside the triggers would make the index
  disagree with its content table and break FTS5 `rebuild`/`integrity-check`,
  so a proper solution is left for M2.
- Bidi isolate characters (U+2066-U+2069, U+061C) around words are ignored;
  the migration declares them as tokenizer separators.
- CJK and Thai text matches only at the start of a run of characters (the
  tokenizer does not segment words); a trigram tokenizer would fix that.
- Snippets are plain text from the message and untrusted: render them as
  text, never as HTML. Highlighting, when added, will come as match ranges.
- Each query holds the store's single connection, so the runtime should
  debounce type-ahead searches.

Scope: a search covers every account in the database. Account-scoped search
is planned for milestone 2. Snippets come only from the matched message.

May depend on: `pulse-core`, `pulse-storage` (allowed edge, see
`docs/ENGINEERING.md` §1), `rusqlite`.

Test: `cargo test -p pulse-search`. Performance check (10 000 messages of
~300 words, < 500 ms): `cargo test -p pulse-search --release -- --ignored`.
