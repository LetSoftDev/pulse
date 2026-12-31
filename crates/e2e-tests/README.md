# pulse-e2e

End-to-end tests against a GreenMail container (ADR 0007):

- `tests/greenmail.rs`: the real adapters (`pulse-email`, `pulse-mime`,
  `pulse-storage`) wired to `pulse-sync` by hand.
- `tests/runtime.rs`: Pulse as the app sees it, started by
  `pulse-runtime` and driven through the `Pulse` facade (add accounts,
  send, receive, notices, restart), with fakes only for the keychain,
  the browser and the system notifications.
- `tests/blocked_sender.rs`: mail from a blocked sender is loaded into the
  archive, without a notification.
- `tests/joined_addresses.rs`: mail from two addresses of one person is one
  chat, the answer reaches the one that wrote last, and separating undoes it.
- `tests/send_later.rs`: *Send later*: nothing leaves before its time,
  and the recipient sees that time as the date.
- `tests/on_demand.rs`: server work outside the sync loop, through the
  facade: attachment downloads (whole message and part alone), the
  original for "Save original (.eml)", read marks reaching the server
  and deleting to Trash.
- `tests/vanished.rs`: mail another program deletes leaves Pulse, filed
  mail stays.
- `tests/forward.rs`: a forwarded message arrives with the original's
  text and file.
- `tests/embedded_images.rs`: *Show original* of a message that carries
  its own picture.
- `tests/support/`: the container's address, certificate pin and raw
  IMAP commands; `support/pulse.rs` (included by the runtime tests with
  `#[path]`) starts Pulse on GreenMail accounts. The GreenMail users are
  shared, so tests find their own messages (by a token) instead of
  counting a mailbox.

- **May depend on:** any workspace crate. It is the one non-adapter crate
  allowed to (ENGINEERING §1), so adapters never depend on each other, not
  even for tests.
- **Must not:** hold library code (`src/lib.rs` is empty) or be
  depended on.
- **Test:** `cargo xtask test-integration` (Docker). The tests are
  `#[ignore]`d, so `cargo test` on a fresh clone skips them.
