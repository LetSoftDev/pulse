# 0023. Search filters and the Files tab

Status: accepted, 2026-12-25.

## Context

Search found words, but not "that file Anna sent last month". Users want to
narrow a search, and to find a file without knowing its chat.

## Decision

- **Filters are fields of `SearchQuery`,** plain conditions on the message next
  to `MATCH`. There are no query words like `from:anna`: they would have to be
  known. The UI turns days into moments; only it knows the time zone.
- **The authors on offer are those of the hits** (`SearchIndex::senders`), so no
  choice is empty and no name has to be typed.
- **One row a chat** (`newest_per_chat`), counted in the index. Taking the
  newest 50 messages and then their chats lost chats to a busy one.
- **File names are not in the full-text index.** They live in a tab of their
  own, which reads the rows the messages already have (`FileRepo`). In the index
  they would need a new column and a rebuild of it for everyone, and would
  bring up messages whose text says nothing about the query.
- **Names are compared in Rust** (`FileQuery::matches`): SQLite's `lower()` knows
  ASCII only, and Macs write `й` in a file name as two characters. Letters are
  taken apart and lose their accents, so both spellings, `ё` and `е`, `é` and
  `e` match (`icu_normalizer` was in the tree already).
- **No index on the date.** Listing and searching the files of 10 000 messages
  takes about 60 ms (`cargo xtask bench`), an eighth of the limit.
- **Only what has arrived or gone out.** A file of a waiting or failed message
  is still part of writing it.

- **A jump goes 1000 messages back at a time.** A message further back than that
  is said to be; choosing it again goes on.

## Consequences

- Only the mail loaded on this computer is searched; the empty result says so.
- Words inside a file are not found: every file would have to be downloaded.
- Every search of the files reads all their rows. With many times more mail a
  date index (a migration) comes first.
