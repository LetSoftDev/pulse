# 0039. A known name on a new address

Status: accepted, 2026-12-31. Builds on [0034](0034-blocking-a-sender.md),
[0036](0036-one-person-several-addresses.md) and
[0037](0037-names-from-the-address-book.md).

## Context

A sender writes any name they like into their mail. "Anna Novak" from an address nobody has
seen looks like Anna in the chat list, and most people read the name before the address. This
is how someone poses as a colleague or a relative and asks for money.

## Decision

Pulse warns if somebody writes from a new address under the name of a person the user knows.

### Who is known

Those the user has written to in a chat of two (a reaction is an answer too), and those in
macOS Contacts if Pulse may show them. Mail *from* somebody makes nobody known, or the first
forged letter would vouch for the second. Neither does a message that was cancelled before it
went out. An address is not new if the user has written to
it, if it is in Contacts, if it is one of the user's own, or if the user said it is fine. The
user's own name warns of nobody: people send mail to themselves from many places.

Names are compared by their words (`rules/namesake.rs`): order, capitals, accents, `ё` and
punctuation do not matter, nor do characters nobody can see. **A single word is not compared**: there are many Annas, and a
warning that is mostly wrong is one people stop reading. So a forger who writes only "Anna"
goes unnoticed. So does "Anna B. Novak", or one with other letters that look alike (`ł` for `l`, Cyrillic `а` for `a`).

### Where it is asked

In chats with one person that hold mail and are neither blocked nor newsletters. Not in
threads, where the address stands beside the name.

It is worked out each time a chat is shown, from the chats there are. So it holds for mail
that came long ago, it ends when the user answers, and nothing has to be kept up to date. Only
*It's fine* is stored (`confirmed_senders`), for every account; the list goes with the last
account and is part of an export.

### What the user sees

- In the chat, a line above the composer with both addresses, and three answers: *It's the
  same person* (merges them after the question of ADR 0036), *It's fine* and *Block…*.
  Nothing is held back: the user can simply write.
- In the chat list and in search, *New address* before the text.
- In the notification, the address, then the name: the notice may be all that is seen, and a
  long name must not push the address out of it.

The words say what Pulse knows, that the name is known and the address is new, not that the
mail is a fraud. People do change their address. For the same reason there is no mark for mail
that passed: it would promise what Pulse cannot know.

## Alternatives considered

- **Asking the user to compare addresses**, which are in the chat's header already: nobody
  does it for each message.
- **Storing the warning with the message** when it arrives: it would miss old mail, and go
  stale with every answer, merge and change in Contacts.
- **Warning of a name that holds another address** ("support@bank.example" from somewhere
  else): Pulse drops such a name when it reads the mail, so the chat shows the real address
  and there is nothing to warn of.
- **`Authentication-Results`, look-alike domains, links that lead elsewhere**: each needs
  care of its own and may come later. The first says whether a domain is genuine, not whether
  the name is.

## Consequences

- A person who has a new address causes one warning, until the user answers it.
- The user may have written to an address only in a thread. It counts as new.
- Which messages are the user's own, Pulse sees by their `From` ([0031](0031-own-addresses-and-signature.md)).
  If the mail provider lets in mail that is forged in the user's own name, such a letter "to"
  the new address counts as an answer and ends the warning.
- The chat list reads the direct chats once more if it shows any chat that could be warned
  of. There are as many as people the user has mail from, not as messages.
- `ChatListItem::namesake` is filled by `ConversationService`; a store leaves it out. Whoever
  adds a list of chats must go through that service; for several known chats at once, `Pulse::chats`.
