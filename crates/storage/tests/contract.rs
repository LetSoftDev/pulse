//! The shared store contract from `pulse-core`, run against SQLite.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use pulse_storage::SqliteStore;

mod store {
    use super::*;

    pulse_core::store_contract_tests!(Arc::new(SqliteStore::open_in_memory().unwrap()));
}

mod blobs {
    use pulse_crypto::{KeyPurpose, MasterKey};
    use pulse_storage::FileBlobStore;

    /// Keeps the temporary directory alive as long as the store.
    struct Fixture {
        _dir: tempfile::TempDir,
        store: FileBlobStore,
    }

    impl std::ops::Deref for Fixture {
        type Target = FileBlobStore;

        fn deref(&self) -> &FileBlobStore {
            &self.store
        }
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let key = MasterKey::generate().unwrap().derive(KeyPurpose::Blob);
        let store = FileBlobStore::open(dir.path().join("blobs"), key).unwrap();
        Fixture { _dir: dir, store }
    }

    pulse_core::blob_store_contract_tests!(fixture());
}
