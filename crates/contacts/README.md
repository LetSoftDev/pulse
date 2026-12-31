# pulse-contacts

The user's address book: the `AddressBook` port of `pulse-core` (ADR 0037).

- **What it does:** `SystemAddressBook` reads the names, email addresses and small photos of
  the contacts on this Mac, from every account the user added to macOS Contacts. Cards
  without a usable address are left out. macOS asks the user the first time; `None` means
  that they said no.
- **What it does not decide:** whether the user wants this and where the names show. The
  setting is in the core (`AddressBookService`), and it is off by default.
- **May depend on:** `pulse-core`, `async-trait`; on macOS the `objc2` bindings (`objc2`,
  `objc2-foundation`, `block2`) and `tokio` (its blocking pool and a one-shot channel).
- **Must not:** write to the address book, read other fields of a card, keep or log what it
  read, use the network, or use `unsafe` outside `src/macos/framework.rs`. That file declares
  the few methods of the Contacts framework that Pulse calls. It is one of the three exceptions
  in the workspace; `crates/notifications/tests/unsafe_stays_here.rs` fails on any other.
- **Only in the app bundle:** macOS ends a program that asks for the contacts without
  `NSContactsUsageDescription` in its `Info.plist`. Outside the bundle (`cargo run`, tests)
  nothing is asked and there are no contacts.
- **Other systems:** there is no address book yet (`src/other.rs`).
- **Tests:** `cargo test -p pulse-contacts`. They never touch the contacts of the Mac they
  run on. The question of macOS and real cards need the app bundle and are checked by hand
  (`apps/client/README.md`).
