//! Pulse background work (spec §4, §5): one sync worker per account, the
//! outbox worker, the on-demand IMAP sessions, and the [`Supervisor`] that
//! runs them and implements `pulse_core::ports::WorkerControl` and
//! `MailSessions`.
//!
//! Uses only `pulse-core` ports; the runtime wires the adapters in
//! (`docs/ENGINEERING.md` §1). The crate directory is
//! `crates/sync-engine`; the package is `pulse-sync`.

mod account_worker;
mod activity;
mod backoff;
mod connection;
mod context;
mod fetch;
mod folder_sync;
mod guard;
mod held_sends;
mod notify;
mod on_demand;
mod outbox_job;
mod outbox_pause;
mod outbox_shared;
mod outbox_submit;
mod outbox_worker;
mod proof;
mod read_marks;
mod reminders;
mod retry;
mod supervisor;
mod vanished;
mod wake_watch;
mod whereabouts;

pub use context::{SyncContext, SyncSettings};
pub use supervisor::Supervisor;
