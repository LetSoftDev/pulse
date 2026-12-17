//! Test support shared by every crate (feature `testing`): fixtures,
//! in-memory fakes of the ports and the contract suites every adapter must
//! pass (`docs/ENGINEERING.md` §6). Not part of the production API.

// Test support code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

mod clock;
pub mod contract;
pub mod fixtures;
mod memory_blobs;
mod memory_store;

pub use clock::FixedClock;
pub use memory_blobs::InMemoryBlobStore;
pub use memory_store::InMemoryStore;
