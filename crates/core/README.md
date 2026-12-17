# pulse-core

The heart of Pulse: entities (`Account`, `Contact`, `Conversation`,
`Message`, `Attachment`, `OutboxJob`), the rules that file mail into
conversations, the outbox state machine, the **ports** (traits) that adapters
implement, and the services the UI calls.

- **May depend on:** small pure crates only (`async-trait`, `thiserror`,
  `uuid`, `sha2`, `tokio` with the `sync` feature).
- **Must not:** do network, filesystem or database I/O, spawn tasks, read the
  clock directly, or log mail content.
- **Tests:** `cargo test -p pulse-core`. The `testing` feature exports
  in-memory fakes and the contract suites (`store_contract_tests!`,
  `blob_store_contract_tests!`) that every adapter runs.
