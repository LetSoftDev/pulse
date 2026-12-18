//! Pulse local storage (spec §2.2, §6): the SQLCipher database that
//! implements the store ports of `pulse-core`, and the encrypted blob
//! directory for attachments and outbox MIME.
//!
//! Everything on disk is encrypted with keys from `pulse-crypto`. Open it
//! with [`open_data_dir`]. Export files are sealed and opened by
//! [`PassphraseArchiveCodec`]. SQLite work runs on tokio's blocking pool through
//! [`Database::call`], so async callers never block.

mod archive_file;
mod blobs;
mod data_dir;
mod database;
mod error;
#[cfg(test)]
mod fts_schema_tests;
mod lock;
mod migrations;
mod private_dir;
#[cfg(test)]
mod schema_tests;
mod search_fold;
mod store;

pub use archive_file::PassphraseArchiveCodec;
pub use blobs::FileBlobStore;
pub use data_dir::{DataDir, delete_data_dir, open_data_dir};
pub use database::Database;
pub use error::StorageError;
pub use lock::{DataDirLock, has_database, lock_data_dir};
pub use store::SqliteStore;

/// The key [`open_data_dir`] takes, the error of making one (also inside
/// [`StorageError::Crypto`]) and the cost parameters
/// [`PassphraseArchiveCodec::new`] takes, re-exported so callers need no
/// direct `pulse-crypto` dependency.
pub use pulse_crypto::{CryptoError, KdfParams, MasterKey};
