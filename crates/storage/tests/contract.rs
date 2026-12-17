//! The shared store contract from `pulse-core`, run against SQLite.

use std::sync::Arc;

use pulse_storage::SqliteStore;

mod store {
    use super::*;

    pulse_core::store_contract_tests!(Arc::new(SqliteStore::open_in_memory().unwrap()));
}
