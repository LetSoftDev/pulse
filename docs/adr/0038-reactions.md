# 0038. Reactions to messages

- Status: Accepted (approved by the project owner, 2026-12-31)
- Date: 2026-12-31

## Context

Gmail and Fastmail let people put an emoji on a message. By mail that is a message of its
own, so in Pulse it came as "Anna reacted via Gmail": a bubble, an unread count and an
archived chat back in the list, for a thumb. Users asked to see such emoji where they belong,
and to put their own.

There are two formats. Gmail's is a small JSON part in a `multipart/alternative`
(`text/vnd.google.email-reaction+json`). RFC 9078 is a text part with
`Content-Disposition: reaction`. Both name the message in `In-Reply-To`. Outlook has a third
one that works only between Exchange users.

## Decision

### A reaction is a message

It is stored like any other, with its emoji in a column of its own (migration 0025). On which
message it is shown is **not stored**: it is looked up whenever something is read. It is
*attached* if the message it names is in the same account and conversation and is no reaction
itself. Otherwise it is shown as an ordinary message. So the order of arrival does not matter,
nothing is lost when the other message is missing, and a deleted, moved or joined chat needs
no repair. Whoever adds a query that shows or counts messages has to say what it does with
reactions (`store/reactions.rs`; the store contract has the cases).

### What it does to a chat

It moves the chat up the list, whose line says "👍 on “See you on Friday”". It is never
unread, brings no chat back from the archive, does not count as an answer for a reminder, is
not the first message of the user that gets a signature, and is not found by the search. In a thread the address stands
beside each name, as over the bubbles. The usual rules decide about a notification. Deleting a message deletes what was put on it; one of
the user's that did not go out yet stays, as a message. Once
the message it is on was looked at, a reaction is marked as read on the server like the rest.

### What is read as one

Only what is certain: a part of the known type and version with emoji and nothing else, and no
files. That part has to be the whole mail or one version of it (`multipart/alternative`), also
in Gmail's form. The other versions, which are for programs that know no reactions, are then
not shown; if one has more than 1 000 characters, somebody wrote it, and the mail stays as
it is, like all other mail. One person puts each emoji on a message once, and at most 20; more are not shown.

There is no taking back in Gmail's format. The rule of some chat programs, that a new
reaction replaces the older one, is not in RFC 9078 and is not followed.

### Encrypted messages

What stands under a message has no mark that says how it came. The mail server could write a
plain "👍" of Anna's under an encrypted question. So **only a reaction signed with the key
known for its sender stands on an encrypted message** (`rules::may_stand_on`). Every other one
is shown as a message, with the mark it has. The user's own on an encrypted message goes out
encrypted, or not at all, whatever the lock says.

### Sending

`Pulse::react` sends a mail to everybody the message is between, by the composer's rules for
the lock and the address, with both formats in one `multipart/alternative` and the emoji as
HTML for all other programs. It can be undone for as long as any message. It is
offered for messages between people only: not in newsletters, not with more than 20 readers,
not if the user is in neither `To` nor `Cc`. The menu offers six emoji; what others put may be
any.

### Alternatives

1. **A table of reactions, filled when mail comes in**: a second place for the same facts,
   to be kept right through deleting, joining, blocking, decrypting and importing.
2. **Only showing**: smaller, but a thumb is what people want to send, too.
3. **Only RFC 9078 when sending**: Gmail would show it as a mail.

## Consequences

- People whose program knows no reactions get a mail with one emoji for each.
- In a thread, an emoji is no writing either: one that only a blocked sender wrote in stays out
  of sight ([0034](0034-blocking-a-sender.md)).
- One that stands alone looks like an answer, so the chat says no "No reply" after it. Its
  reminder still comes.
- If a message is deleted right after the user put an emoji on it, the copy in *Sent* may be found
  only then, and comes as a message of its own.
- Mail that came before migration 0025 stays as it was shown: its parts are not kept.
- `From` is not proven: a forged mail can put an emoji on a message that is not encrypted, as
  it can write one.
- If the sender's program writes no header inside an encrypted reaction, the server can move
  it to another message of the chat (`docs/encryption-threats.md`). Pulse writes one.
- Whether Gmail shows Pulse's reactions can only be checked with a real account
  (`apps/client/README.md`).
