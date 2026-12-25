# pulse-search

Full-text search (FR-05, spec §2.1) with SQLite FTS5. The index is a table
inside the encrypted `pulse-storage` database, kept in step by triggers, so
search never writes plaintext anywhere.

- `to_match_expression` — free text → safe FTS5 query (quoted prefix terms,
  all must match; user input cannot inject FTS5 operators). The result is
  always bound as a SQL parameter, never spliced into SQL.
- `FtsSearch` — implements `pulse_core::ports::SearchIndex`.

The filters (account, conversation, author, dates, files) are conditions on
the message next to `MATCH`; `FtsSearch::senders` lists who wrote what a
query finds, for the filter by author.

Queries are bounded: only the first `MAX_TERMS` words count, each cut to
`MAX_WORD_CHARS` characters, and at most `MAX_RESULTS` hits come back, to
bound the work a single query can cause.

Behaviour to know about:

- Latin diacritics are ignored (`cafe` finds `café`), and so are `ё`/`е`
  and Greek accents (`отчет` finds `Отчёт`, `ωρα` finds `Ώρα`). The index
  holds text folded by `pulse_core::rules::fold_for_search` (see
  `pulse-storage`, ADR 0005); queries are folded the same way, and
  snippets are mapped back to the message's own spelling. Other marks
  (Arabic harakat, Hebrew niqqud) still match only as written.
- Bidi isolate characters (U+2066-U+2069, U+061C) around words are ignored;
  the migration declares them as tokenizer separators.
- CJK and Thai text matches only at the start of a run of characters (the
  tokenizer does not segment words); a trigram tokenizer would fix that.
- Snippets are plain text from the message and untrusted: render them as
  text, never as HTML. Highlighting, when added, will come as match ranges.
- Each query holds the store's single connection, so the runtime should
  debounce type-ahead searches.

`SearchQuery::newest_per_chat` gives one hit, the newest, per conversation
(the list of chats); a search inside a chat wants them all.

Scope: a search covers every account in the database unless
`SearchQuery::in_account` limits it; every hit names its account. Snippets
come only from the matched message.

May depend on: `pulse-core`, `pulse-storage` (allowed edge, see
`docs/ENGINEERING.md` §1), `rusqlite`.

Test: `cargo test -p pulse-search`. `tests/contract.rs` runs the shared
search contract from `pulse-core` (the in-memory store runs it too), on
an in-memory database and on an encrypted file (where search uses the
reader connection). How fast search is on 10 000 messages is timed
through the facade: `cargo xtask bench`.
