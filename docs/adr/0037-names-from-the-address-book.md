# 0037. Names and photos from the address book

- Status: Accepted (the second `unsafe` file was approved by the project owner, 2026-12-31)
- Date: 2026-12-31

Builds on [0015](0015-notification-click-delegate.md) and
[0036](0036-one-person-several-addresses.md).

## Context

Pulse calls people what their mail calls them: "A. Weber", "work", or only an address. The
user has better names, and photos, in macOS Contacts.

## Decision

### Only to be shown

The names and photos are read, kept in memory and drawn over what mail says. Pulse never
stores them: not in the database, the search index, the export file or the log. A notice
holds the name, and macOS keeps notices in a database of its own, as it does with names from
mail ([0010](0010-desktop-notifications.md)).

- `PeopleBook` in the core is what was read last. `AddressBookService` holds it;
  `Pulse::address_book` gives it out and `AddressBookChanged` says that it differs.
- The views of the facade keep the names from mail. The UI asks the book for a name while it
  draws. A name from the book therefore cannot get into `To`, a draft or the database: what
  sends mail never sees one. Notices and the order of *People* are made in the core,
  which asks the same book.
- Turned off, the book is empty and every name from mail is back at once.

A person is found by address only. Addresses the user joined share what the book says about
one of them, unless it says something about each (`PeopleBook::join`); the service does that
once, so nothing that shows a name has to know. The address stays next to the name. Somebody who writes under a known name from another address gets neither
the name nor the photo of the book. `From` is not proven, so mail with a **forged address** of
a contact shows their name and photo, as it shows in their chat today.

*New chat* also finds people who never wrote; *People* does not list them. Search in messages
knows only the names in mail.

### When it is read

Off by default. macOS asks when the user turns it on, never at the first start. Pulse reads
the book when it starts and when the user comes back to its window, at most once a minute
by itself, and at every return after a refusal. If macOS refuses, the switch stays on and says
where to allow it. The export file leaves the switch out, and an import leaves it as it is:
the permission belongs to one Mac, and an import must not have macOS ask.

### The second `unsafe` file

Contacts is an Objective-C framework. Calling it takes declarations that the compiler cannot
check, as in ADR 0015.

1. **The generated bindings, `objc2-contacts`**: one more dependency, and most of its methods
   are `unsafe` to call, so there would be `unsafe` blocks in our code all the same.
2. **A helper program or AppleScript**: starts a program, asks for a wider permission
   (control of another app) and is slow.
3. **Declaring the few methods Pulse calls** (chosen): all in
   `crates/contacts/src/macos/framework.rs`, with a `SAFETY` comment each. There are no
   `unsafe` blocks: the cards are walked with an enumerator, not a block that gets raw
   pointers. The enumerator reports errors by an Objective-C exception, which would end
   Pulse; `objc2::exception::catch` makes an error of it. The workspace keeps `unsafe_code = "forbid"`, and
   `crates/notifications/tests/unsafe_stays_here.rs` names exactly two files (three since [0041](0041-app-lock.md)).

The adapter is its own crate, `pulse-contacts`, which depends only on `pulse-core`.

## Consequences

- A new permission. Pulse asks for four things of a card: the name, the email addresses,
  the small photo and what the name is made of. It never writes.
- macOS ties the permission to the app's signature. An ad-hoc signed build may ask again
  after each build.
- The question and real contacts cannot be tested without a person; tests use
  `FakeAddressBook`, and `apps/client/README.md` lists the checks by hand.
- Google or CardDAV contacts come through macOS, if the user added the account there.
- Any other `unsafe` file still needs its own ADR and a change to that test.
