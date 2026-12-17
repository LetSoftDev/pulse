//! Ports: the traits adapters implement (`docs/ENGINEERING.md` §1).
//!
//! The store ports, [`BlobStore`] and [`SearchIndex`] have an in-memory fake
//! in `pulse_core::testing` and a contract suite that the fake and every
//! real adapter run, so they behave the same. [`Clock`] has the test
//! `FixedClock` and no suite. [`MimeCodec`] has one implementation,
//! `pulse-mime`, tested with `.eml` fixtures; its fake arrives with the
//! first core service that uses it.

mod blobs;
mod clock;
mod mime;
mod outbox;
mod search;
mod store;

pub use blobs::BlobStore;
pub use clock::{Clock, SystemClock};
pub use mime::MimeCodec;
pub use outbox::{OutboxRepo, QueuedSend};
pub use search::{SearchHit, SearchIndex, SearchQuery};
pub use store::{AccountRepo, ContactRepo, ConversationRepo, MessageRepo, Store, SyncStateRepo};
