//! Ports: the traits adapters implement (`docs/ENGINEERING.md` §1).
//!
//! Every port gets an in-memory fake in `pulse_core::testing` and a contract
//! suite that real adapters run, so fakes and adapters behave the same
//! (both arrive in the next tasks).

mod blobs;
mod clock;
mod search;
mod store;

pub use blobs::BlobStore;
pub use clock::{Clock, SystemClock};
pub use search::{SearchHit, SearchIndex};
pub use store::{AccountRepo, ContactRepo, ConversationRepo, MessageRepo, Store, SyncStateRepo};
