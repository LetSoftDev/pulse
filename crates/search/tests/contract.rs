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
