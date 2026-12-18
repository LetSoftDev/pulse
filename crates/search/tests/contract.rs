//! The shared search contract from `pulse-core`, run against FTS5.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use pulse_search::FtsSearch;
use pulse_storage::SqliteStore;

pulse_core::search_contract_tests!({
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let search = Arc::new(FtsSearch::new(store.database().clone()));
    (store, search)
});

/// The same contract on an encrypted file, where search runs on the
/// reader connection.
mod on_disk {
    use std::sync::Arc;

    use pulse_search::FtsSearch;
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

    fn on_disk() -> (OnDisk, Arc<FtsSearch>) {
        let dir = tempfile::tempdir().unwrap();
        let data = open_data_dir(
            lock_data_dir(&dir.path().join("data")).unwrap(),
            &MasterKey::generate().unwrap(),
        )
        .unwrap();
        let search = Arc::new(FtsSearch::new(data.store.database().clone()));
        (OnDisk { _dir: dir, data }, search)
    }

    pulse_core::search_contract_tests!(on_disk());
}
