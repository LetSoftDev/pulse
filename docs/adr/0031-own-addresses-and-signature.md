# 0031. The user's other addresses, and a signature

Status: accepted, 2026-12-29. Builds on [0022](0022-sending-later.md),
[0027](0027-sending-encrypted-mail.md) and [0028](0028-trusting-keys.md).

## Context

Mail for several addresses often arrives in one mailbox. Pulse knew one address for
each: it answered from that one, whichever had been written to, and took the others
for one more person, so that a message to one of them became a group of three.

A chat in which every message is signed is hard to read. A first message to somebody
new still needs to say who writes.

## Decision

### Which addresses are the user's

An account has `aliases` besides its address. Every rule that asks "is this the user?"
asks `Account::is_own`: direction, kind of chat, reply to all, other people's keys,
"Notes to self". An address belongs to one account only; the address of another account
or one of its aliases is refused, both when an alias is added and when an account is.

The user types them in. Pulse does not check that the mail service accepts them: there
is no common way to ask. The form says what to do first.

### Old mail

Where a message belongs is a function of the message and the user's addresses. When the
aliases change, `AccountRepo::update_account` files the messages from or to the
addresses that came or went again, in the same transaction and with the account's
worker stopped. Taking an address off undoes adding it.

A chat that loses all its messages this way is deleted. What the user set for it goes
where its newest message went (`Conversation::absorb`): pinned and a closed lock win,
muted and archived only if both were, drafts are joined. A category chosen for a false
group does not come along.

### Which one a message goes out from

`rules::sender`: the one the user chose, else the one the answered or newest message
came to (or, if it is their own, went out from), else the main one. A forward follows
the message that is forwarded.

The composer shows the address if there is a choice, and `SendRequest::from` says which
one the user saw. If it is no longer theirs, sending fails; Pulse never puts another in
its place. The composer sends only when the core has answered for the message as it is
addressed now. A choice lasts for one message, then the rule above finds the same address.

### The signature

One plain text for each account, none until the user writes it. It goes under the
user's first message in a chat, after `-- ` (RFC 3676, section 4.3) and before the
quoted text; not into "Notes to self" or a forward. The composer shows it, with a
button to send without it.

### Encryption

The key names the main address ([0025](0025-reading-encrypted-mail.md)), and other
people's programs look for a key by address. So a message from another address is not
encrypted and does not carry the key. A closed lock, also one that is closed because
everybody asks for encryption, holds such a message back and says why. Pulse changes
neither the address nor the lock by itself, and choosing an address opens no lock.

## Alternatives

- **An address for each account, added as a second account:** the same mail twice.
- **Finding addresses in old mail:** a mailing list or a colleague in copy looks the
  same; a wrong guess would move other people's messages to the user's side.
- **Filing only new mail with the new addresses:** the false groups would stay beside
  the right chats for good.
- **Working out direction and chat when reading** instead of storing them: every list
  and counter would pay for a rare change.
- **A signature on every message, or several to choose from:** noise in a chat, and one
  more thing to set.
- **A key for every address:** needs the user to manage several keys and others to get
  each of them. It can follow without changing what is decided here.

## Consequences

- Adding an address to a large mailbox rewrites many messages in one transaction. It is
  rare, and the user waits for it on the form (under three seconds for 10 000 messages
  in an unoptimised build).
- *New chat* cannot know yet from where a chat that exists already goes on: until the
  user picks an address there, the composer may open with another one than the list
  showed. The composer is right.
- An open chat can disappear while its account is changed; it then shows like one that
  was deleted.
- A mail service that does not know an address may refuse the message or, like Gmail,
  replace it with the main one. The user sees the first as *not sent*; the second only
  when the copy from *Sent* arrives.
- The export file has the addresses and the signature, but not which address was chosen
  in a draft: after an import the rule decides, and the composer shows it.
- Addresses with a plus sign and "any address of my domain" have to be added one by one.
