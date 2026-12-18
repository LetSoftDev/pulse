//! The shared store contract from `pulse-core`, run against SQLite.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use pulse_storage::SqliteStore;

mod store {
    use super::*;

    pulse_core::store_contract_tests!(Arc::new(SqliteStore::open_in_memory().unwrap()));
}

mod archive {
    use super::*;

    pulse_core::archive_contract_tests!(Arc::new(SqliteStore::open_in_memory().unwrap()));
}

/// The same contract on an encrypted file, where reads go through their
/// own connection (`query_only`, its own `pulse_fold`): an in-memory
/// database shares one connection and would hide a read that writes.
mod on_disk {
    use pulse_storage::{DataDir, MasterKey, lock_data_dir, open_data_dir};

    /// Keeps the temporary directory alive as long as the store.
    struct OnDisk {
        _dir: tempfile::TempDir,
        data: DataDir,
    }

    impl std::ops::Deref for OnDisk {
        type Target = pulse_storage::SqliteStore;

        fn deref(&self) -> &Self::Target {
            &self.data.store
        }
    }

    fn on_disk() -> OnDisk {
        let dir = tempfile::tempdir().unwrap();
        let data = open_data_dir(
            lock_data_dir(&dir.path().join("data")).unwrap(),
            &MasterKey::generate().unwrap(),
        )
        .unwrap();
        OnDisk { _dir: dir, data }
    }

    pulse_core::store_contract_tests!(on_disk());

    mod archive {
        use super::on_disk;

        pulse_core::archive_contract_tests!(on_disk());
    }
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
