# 0001. Ports and adapters with a facade for the UI

- Status: Accepted
- Date: 2026-12-17

## Context

Pulse is open source and must stay easy for new contributors to change. Mail
protocols, storage, cryptography and the UI change for different reasons and
at different speeds. Commercial modules (Business, AI gateway) must plug in
without forking the client, and the open client must build and run without
them. Domain rules such as "which conversation does this message belong to"
must be testable without a mail server, a database or a keychain.

## Decision

- `pulse-core` holds the domain: entities, pure rules, services, events and
  the **ports** (traits) that adapters implement. It does no I/O: no
  network, filesystem, SQL or UI, and it never spawns tasks or reads timers.
  It may use `tokio` only with the `sync` feature (channels, locks).
- Adapters implement the ports in their own crates and depend on `core`,
  never on each other. The only allowed adapter-to-adapter edges are
  `storage → crypto` (key types for SQLCipher and blob encryption) and
  `search → storage` (the FTS5 index lives inside the encrypted database).
- Only `runtime` (milestone 2) wires adapters together and owns background
  tasks. The UI (milestone 3) talks to the core only through the `Pulse`
  facade: commands, queries that return view DTOs, and a `CoreEvent` stream.
- A port with more than one implementation gets an in-memory fake and a
  **contract suite** in `pulse-core` behind the `testing` feature. The fake
  and the real adapter run the same suite, so they cannot drift apart.

In milestone 1 the ports are the store repositories (`AccountRepo`,
`ContactRepo`, `ConversationRepo`, `MessageRepo`, `SyncStateRepo`, combined
as `Store`), `BlobStore`, `SearchIndex` and `Clock`. The store and
`BlobStore` have fakes and contract suites (`InMemoryStore` /
`SqliteStore`, `InMemoryBlobStore` / `FileBlobStore`). `SearchIndex` has no
fake and no suite: its only implementation, `FtsSearch`, is tested against a
real SQLite database in `crates/search/tests/`. `Clock` has `SystemClock`
and a test `FixedClock`, but no suite, because it has no behaviour to pin.
The remaining ports (mail transport, MIME, secrets, workers,
notifications) arrive in milestone 2.

## Alternatives considered

- **A single `pulse` crate with layered modules.** Less boilerplate, but
  nothing would stop the UI or a rule from reaching into SQL or IMAP code,
  it contradicts the workspace split of TZ §03, and commercial modules
  could not plug in through narrow interfaces.
- **An actor-style shared context** (as Delta Chat does). It blurs module
  boundaries and makes domain rules hard to test in isolation. Actors may
  still be used *inside* `sync-engine` for per-account workers (spec §2).

## Consequences

- Core logic is tested without I/O and runs in milliseconds; adapters are
  tested against the same contract as the fakes.
- A contract case is added once, in `pulse-core`, and every implementation
  must pass it. When the contract and an adapter disagree, the contract wins.
- A new edge between workspace crates needs a change to
  `docs/ENGINEERING.md` §1 in the same pull request.
- There is more boilerplate (traits, fakes, macros for the contract suites)
  than a single crate would need. We accept it for testability and clear
  boundaries.
