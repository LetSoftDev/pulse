//! Pulse core: the domain model, rules, ports and use cases of the Pulse
//! email messenger.
//!
//! This crate performs no I/O. Adapters (storage, mail transport, keychain…)
//! implement the traits in [`ports`] and are wired together by the runtime.
//! See `docs/architecture.md` and `docs/ENGINEERING.md` §1.

#[macro_use]
mod macros;

pub mod address;
pub mod error;
pub mod events;
pub mod facade;
pub mod ids;
pub mod model;
pub mod ports;
mod pulse_core;
pub mod redact;
pub mod rules;
mod secret;
pub mod services;
pub mod time;
pub mod views;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use address::{AddressError, EmailAddress, Mailbox};
pub use error::{CoreError, CoreResult, EncryptionError, ExportFileError};
pub use ids::{
    AccountId, AttachmentId, BlobId, ContactId, ConversationId, MessageId, OutboxJobId, TemplateId,
};
pub use pulse_core::{CorePorts, PulseCore};
pub use redact::Redacted;
pub use secret::Secret;
pub use time::Timestamp;
