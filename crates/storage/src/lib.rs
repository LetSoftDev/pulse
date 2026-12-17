//! Pulse local storage (spec §2.2, §6): the SQLCipher database that
//! implements the store ports of `pulse-core`, and the encrypted blob
//! directory for attachments and outbox MIME.
//!
//! Everything on disk is encrypted with keys from `pulse-crypto`. SQLite
//! work runs on tokio's blocking pool through [`Database::call`], so async
//! callers never block.

mod blobs;
mod database;
mod error;
mod migrations;
#[cfg(test)]
mod schema_tests;
mod store;

pub use blobs::FileBlobStore;
pub use database::Database;
pub use error::StorageError;
pub use store::SqliteStore;
