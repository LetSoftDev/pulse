# pulse-e2e

End-to-end tests: the real adapters (`pulse-email`, `pulse-mime`,
`pulse-storage`) wired to `pulse-sync` the way the runtime wires them, run
against a GreenMail container (ADR 0007).

- **May depend on:** any workspace crate. It is the one non-adapter crate
  allowed to (ENGINEERING §1), so adapters never depend on each other, not
  even for tests.
- **Must not:** hold library code (`src/lib.rs` is empty) or be
  depended on.
- **Test:** `cargo xtask test-integration` (Docker). The tests are
  `#[ignore]`d, so `cargo test` on a fresh clone skips them.
