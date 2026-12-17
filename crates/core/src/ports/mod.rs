//! Ports: the traits adapters implement (`docs/ENGINEERING.md` §1).
//!
//! The store ports and [`BlobStore`] have an in-memory fake in
//! `pulse_core::testing` and a contract suite that the fake and every real
//! adapter run, so they behave the same. [`SearchIndex`] has neither yet
//! (`FtsSearch` is tested against a real database), and [`Clock`] has the
//! test `FixedClock` and no suite.

mod blobs;
mod clock;
mod search;
mod store;

pub use blobs::BlobStore;
pub use clock::{Clock, SystemClock};
pub use search::{SearchHit, SearchIndex};
pub use store::{AccountRepo, ContactRepo, ConversationRepo, MessageRepo, Store, SyncStateRepo};
