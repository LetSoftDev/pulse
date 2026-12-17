//! Pulse core: the domain model, rules, ports and use cases of the Pulse
//! email messenger.
//!
//! This crate performs no I/O. Adapters (storage, mail transport, keychain…)
//! implement the traits in [`ports`] and are wired together by the runtime.
//! See `docs/architecture.md` and `docs/ENGINEERING.md` §1.
