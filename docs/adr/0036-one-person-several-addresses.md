# 0036. One person with several addresses

Status: accepted, 2026-12-31. Builds on [0003](0003-conversation-keying.md),
[0013](0013-export-file-format.md), [0028](0028-trusting-keys.md),
[0031](0031-own-addresses-and-signature.md) and [0034](0034-blocking-a-sender.md).

## Context

Pulse has one chat for each address. People write from work and from home, or change their
address, and the conversation with one person is then in several chats.

## Decision

### Who is one person

Only the user says so: *Merge with…* in the menu of a chat with one person, or on a card in
*People*. The user picks the other person from a list that always shows the address, then sees
every address in a question and agrees. Pulse suggests nothing: anybody can write under a name
that is known to the user.

It counts on every account. `joined_addresses` maps an address to the **main** one of the
person, which is never joined itself (`rules/person.rs`). An address of the user's own is
never joined; the store separates one that becomes theirs.

### The chat

The key of a direct chat ([0003](0003-conversation-keying.md)) is the main address,
for mail that is stored already and for mail to come. So there is one real chat, and lists,
counters, search, paging and reminders know nothing about addresses. The messages keep their
own `From` and `To`, which is all that separating needs.

Joining moves the messages, their unfinished sends and the draft in one transaction. The chat
the user started from stays, with its name. Pinned and a closed lock win; muted and archived
only if both were; drafts are joined. If one of the two is blocked, the block ends, and the
question says so.

Notices about the chats that changed are taken back: *Reply* in one would answer in a chat
that is gone, or another address.

*Separate* on the person's card gives an address its chat back, with the messages from and to
it. It asks nothing, as joining again undoes it. Both chats go on with what the user had set.

A line in the chat shows the address where it changes. Threads are not touched, and neither is
the mail server. An export carries the list; an older Pulse opens the file and leaves the list
out. As with its sender, the address picked for a draft is not in the export. The list is what
the user decided, so it outlives the chats, and goes only with the last account.

### Where an answer goes

`rules::receiver`: the address the user picked, else the one of the message that is answered,
else the one of the newest message, else the main one. *Reply* in a notification answers the
newest message by its date, which for mail that was delayed need not be the one in the notice.
The composer shows *To* if the person has several addresses, and `SendRequest::to` says which
one the user saw; sending fails if it is no longer the person's.
A pick lasts for one message, and *Reply* ends it, since that names an address of its own.

### Encryption

A key belongs to an address, not to a person ([0028](0028-trusting-keys.md)). The lock looks
at the key of the address the message goes to. If the lock is closed and there is no key for
that address, nothing goes out and Pulse says why; it takes neither another key nor another
address. The card lists the keys of each address.

### What acts on the whole person

Blocking, unblocking and deleting the chat go for every address. The question before a block
or a deletion lists them.

## Alternatives considered

- **One chat put together when reading**, with a stored chat for each address: every list,
  counter, page and draft would have to merge, for something few people have.
- **Suggesting people with the same name.** A stranger could get into a chat the user trusts.
- **Contacts with several addresses**, as in an address book: more to manage before anything
  is gained. It can grow out of this list.
- **Joining across the user's own accounts.** A chat belongs to one account: its server, its
  sender address and its removal. That is a change of its own.

## Consequences

- Whoever adds a way to look up or file into a direct chat must ask for the main address: use
  the helpers in `store/joined_addresses.rs`. The contract tests run on both stores.
- `ChatListItem::peer` is the main address only; a question about the person needs `joined` too.
- `From` is not proven. A forged message from a joined address appears in the person's chat, as
  one from a single address did before; the line with the address changes nothing about that.
- Joining and separating are rare and may take a moment for a chat with very many messages.
