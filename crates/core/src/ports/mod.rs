//! Ports: the traits adapters implement (`docs/ENGINEERING.md` §1).
//!
//! The store ports, [`BlobStore`] and [`SearchIndex`] have an in-memory fake
//! in `pulse_core::testing` and a contract suite that the fake and every
//! real adapter run, so they behave the same. [`Clock`] has the test
//! `FixedClock` and no suite. [`MimeCodec`] has one implementation,
//! `pulse-mime`, tested with `.eml` fixtures; its fake arrives with the
//! first core service that uses it. [`SecretStore`] and [`MailTransport`]
//! have a fake and a contract suite; [`Authenticator`] has a scripted fake
//! (its only real implementation needs a browser).

mod auth;
mod blobs;
mod clock;
mod mime;
mod notifier;
mod outbox;
mod search;
mod secrets;
mod store;
mod transport;
mod workers;

pub use auth::Authenticator;
pub use blobs::BlobStore;
pub use clock::{Clock, SystemClock};
pub use mime::MimeCodec;
pub use notifier::Notifier;
pub use outbox::{OutboxRepo, QueuedSend};
pub use search::{SearchHit, SearchIndex, SearchQuery};
pub use secrets::SecretStore;
pub use store::{
    AccountRepo, ContactRepo, ConversationRepo, DraftRepo, MessageRepo, SettingsRepo, Store,
    SyncStateRepo,
};
pub use transport::{MAX_IDLE_WAIT, MailSession, MailTransport};
pub use workers::WorkerControl;
