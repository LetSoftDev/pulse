# 0009. Drafts live in their own table, one per conversation

- Status: Accepted
- Date: 2026-12-18

## Context

The specification (§2.3) has `save_draft` for the composer and
`cancel_outbox` for a queued message: a cancelled message must come back
into the composer, so its text is never lost. The M2.1 carry-over left
two ways to store a draft: as a message with a new `draft` status, or in
a table of its own.

## Decision

- **A draft is not a message.** It has no Message-ID, no status, is never
  searchable and is never shown as a bubble. It lives in `drafts`, one row
  per conversation, with `draft_attachments` and `draft_bcc`
  (migration `0005_drafts.sql`). A draft becomes a message only when it is
  sent.
- **One draft per conversation**: what the composer of that chat holds.
  `DraftRepo::save_draft` replaces it; an empty draft deletes it.
- **Cancel writes the draft in the same transaction** that deletes the
  job and its local message (`OutboxRepo::cancel_job`). A draft already
  there keeps its text and gets the returned one added after a blank line
  (`Draft::merged_with`); a draft that replied to the cancelled message no
  longer does.
- **Sending clears the draft it was made from**, in the enqueue
  transaction, only if the draft was not saved again meanwhile
  (`QueuedSend::clears_draft` holds the revision the send read).
- **Blobs are the caller's to delete.** `save_draft`, `delete_draft`,
  `cancel_job` and `delete_account` return the blobs no row refers to any
  more; the caller deletes the files after the transaction, so a crash
  leaves orphan files (collected later), never rows pointing at deleted
  files.

## Alternatives considered

- **Widen `messages.status` with `draft`**: rejected. It needs the
  riskiest migration in the schema (rebuilding `messages` with its FTS
  view, triggers and cascading children) and puts drafts into every
  message query as a special case.

## Consequences

- The chat list can show "draft" as a flag per row (M3) without touching
  message queries or search.
- Deleting a conversation or account deletes its draft rows by cascade;
  their blobs come back with the account's other blobs.
- Bcc recipients of a draft are kept locally like a sent message's Bcc
  and never reach any header.

## Note (M2.5)

The orphan files are collected at the next start (`collect_orphan_blobs`
in the runtime, before any worker runs): a file attached and never saved
in a draft, and files left by a crash between a transaction and its file
deletes.
