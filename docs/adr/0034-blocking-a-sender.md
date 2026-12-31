# 0034. Blocking a sender

Status: accepted, 2026-12-31. Builds on [0013](0013-export-file-format.md) and
[0031](0031-own-addresses-and-signature.md).

## Context

Some mail should stop asking for attention: a person, a shop that ignores *Unsubscribe*, a
program. Muting a chat only stops its notices, and a chat in the archive comes back with the
next message. Mail servers have filters of their own, but each in its own way, and IMAP has
no command for them.

## Decision

### What a block does

The user blocks an exact address, on every account at once. Mail from it is loaded, counted
and found by the search as before, but it is **quiet**: it brings no conversation back from
the archive, makes no notice and does not raise the count in the menu bar. A message in a group
that stays in the list is unread there as any other.

A conversation is quiet, and so in the archive, if

- it is with one person, and that address is blocked; or
- it is a thread that only blocked senders wrote in, and the user did not.

So a group in which somebody else writes stays in the list with the blocked person's
messages in it: without them the others' answers make no sense. Taking a message away (a
cancelled send, a deletion) hides nothing that is in the list. Blocking ends the pin and the
reminder of the conversations it puts away. Unblocking brings back every conversation that was quiet
because of it, also one the user had archived by hand before: Pulse does not keep who put it
there.

Nothing changes on the mail server, and the sender learns nothing.

### Where the rule lives

`BlockedSenderRepo` in the core says when a conversation is quiet, and what each write of the
store does about it. The rule does not depend on the order mail comes in, as old mail is
still loaded while new mail arrives: contract tests store each thread in every order of its
messages, in both stores. What follows for a conversation is in its `archived` flag, so the lists ask
nothing new; only the count in the menu bar leaves the blocked senders' messages out.

### In the app

- *Block…* is in the menu of a chat with one person, and in the menu of each message of a
  thread, as spam to several people is a thread. Both ask first and say what happens.
- A chat with a blocked person has a line with *Unblock* in place of the message field. A
  draft waits there until the block is taken back, and so does the text *Edit* or *Undo* takes
  back from a message not sent yet.
- Settings list the blocked senders.
- An address of the user's own cannot be blocked, and the store unblocks one that becomes theirs:
  the chat with it is "Notes to self". It stays unblocked if adding the account then fails.
- An export carries the list. An older Pulse opens the file and leaves the list out.

## Alternatives considered

- **Moving the mail to Spam or Trash on the server.** It would work on the phone too, but a
  mistake would delete mail elsewhere, and only while Pulse runs.
- **Not loading the mail.** A block could not be taken back without loading everything again,
  and a thread would have holes.
- **Blocking a domain.** One click could silence a whole company or mail provider.
- **Hiding quiet conversations by a query** instead of the archive: every list, count and
  search would need to know about blocks, and the user a second place to look in.

## Consequences

- The sender is what `From` says. Whoever changes the address gets through, and whoever
  forges a blocked one is quiet.
- Other devices and webmail show the mail as before.
- A new way to store a message or to make a conversation must keep the rule: use the helpers
  in `store/blocked_senders.rs`.
- A notice already on the screen stays. *Reply* there still sends: the user means it.
