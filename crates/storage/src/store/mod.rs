//! [`SqliteStore`]: every store port of `pulse-core` on top of [`Database`].
//! One file per port; `rows.rs` holds the SQL ↔ domain mapping they share.

mod accounts;
mod archive;
mod blob_refs;
mod blocked_senders;
mod choices;
mod codec;
mod confirmed_senders;
mod contacts;
mod conversations;
mod deletion;
mod drafts;
mod files;
mod image_senders;
mod ingest;
mod join_chats;
mod joined_addresses;
mod keys;
mod mark_sql;
mod marks;
mod messages;
mod outbox;
mod outbox_rows;
mod reactions;
mod refile;
mod rows;
mod settings;
mod sync_state;
mod templates;

use std::path::Path;

use pulse_crypto::PurposeKey;

use crate::{Database, StorageError};

/// The SQLite implementation of [`pulse_core::ports::Store`].
#[derive(Clone, Debug)]
pub struct SqliteStore {
    db: Database,
}

impl SqliteStore {
    /// Wraps an open database.
    #[must_use]
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Opens the encrypted database at `path` (see [`Database::open`]).
    pub fn open(path: &Path, key: &PurposeKey) -> Result<Self, StorageError> {
        Database::open(path, key).map(Self::new)
    }

    /// An in-memory store for tests.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        Database::open_in_memory().map(Self::new)
    }

    /// The same store, holding the data directory's lock.
    pub(crate) fn holding(self, lock: std::sync::Arc<crate::DataDirLock>) -> Self {
        Self::new(self.db.holding(lock))
    }

    /// The underlying database, e.g. to share with `pulse-search`.
    #[must_use]
    pub fn database(&self) -> &Database {
        &self.db
    }
}
