# 0003. Conversations keyed by peer or thread root, never by subject

- Status: Accepted
- Date: 2026-12-17

## Context

Pulse shows mail as chats. Subjects are unreliable ("Re: Re: hi", reused
subjects such as "Invoice"), so grouping by subject merges unrelated mail
(TZ §06). The same message can also arrive more than once (Gmail's All Mail
and INBOX, a resync after a restart) and must be stored once.

## Decision

Each message first gets a **kind** from its own headers:

- `Bulk`: mailing-list or automated mail, recognised by list and
  auto-submission headers or a no-reply sender. Bulk signals win over
  participant counting, so a newsletter sent to many people still lands
  under its sender.
- `Multi`: more than one participant besides the account owner.
- `Direct`: otherwise.

The exact header and sender rules live in the rustdoc of `classify_kind`
([`crates/core/src/rules/kind.rs`](../../crates/core/src/rules/kind.rs)).

Then it is **filed** (`file_message` in
[`crates/core/src/rules/filing.rs`](../../crates/core/src/rules/filing.rs)):

- `Direct` and `Bulk` go into `Direct { peer }`, keyed by the other person's
  address: the sender of incoming mail, the first other recipient of
  outgoing mail. One chat per person, whatever the subject.
- `Multi` goes into `Thread { root }`, where `root` is the first
  `References` id, else `In-Reply-To`, else the message's own Message-ID.
  The subject is never used.
- Mail with no other participant (a note to yourself, a Bcc-only copy in
  Sent) is a direct conversation with your own address.

A conversation is unique per `(account, key)`. Its **category** is recomputed
on each new message (`auto_category`, same file): threads are *Other mail*; a
direct conversation is a *Newsletter* if it has messages, none of them is
`Direct` and the user never sent one; otherwise it is a *Chat* (including an
empty conversation opened with "New chat"). A category chosen by the user is
sticky until the user resets it.

**Deduplication** is by `(account, Message-ID)`, so the same message seen
in several folders or synced again is stored once. A message without a
Message-ID gets a stable stand-in, `pulse-fallback-<sha256>@local`, hashed
from its sender, date, subject, recipients and body with an unambiguous,
versioned encoding (`pulse-fallback-v1`). Stored ids depend on that
encoding, so it is pinned by a golden test; its byte layout is documented
on `fallback_message_id`
([`crates/core/src/rules/message_id.rs`](../../crates/core/src/rules/message_id.rs)).

## Alternatives considered

- **Group by subject** (strip `Re:`/`Fwd:` and match). This is what users
  expect from some clients, but it merges unrelated mail with common
  subjects ("Invoice", "Hello") and splits a conversation when someone edits
  the subject. TZ §06 rules it out.
- **Thread ids only** (`References` / `In-Reply-To` for everything, no
  per-person chats). Accurate for threads, but every new message without
  reply headers would start a new conversation, so a person would appear as
  many "chats". Pulse's chat view needs one conversation per person.

## Consequences

- Adding a CC to a one-to-one conversation starts a separate thread: the
  next message has two other participants. This is intentional (the new
  audience sees a new conversation) and will be explained to users.
- A newsletter sender the user writes to becomes a Chat.
- Filing is a set of pure functions in `crates/core/src/rules/`, easy to
  test and to change in one place.
- Contacts are global across accounts (one row per address): the same
  person writing to two of your accounts is one contact with two
  conversations.
- Two genuinely different messages without a Message-ID collide only if
  sender, date, subject, recipients and body are all equal.
