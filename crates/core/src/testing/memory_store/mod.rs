//! An in-memory [`Store`](crate::ports::Store), which is also the
//! [`SearchIndex`](crate::ports::SearchIndex) over its messages. It must
//! behave exactly like `pulse-storage` and `pulse-search`; the contract
//! suites check both. One file per port, like
//! `pulse-storage`'s `store/`; `state.rs` holds the data they share.

mod accounts;
mod contacts;
mod conversations;
mod messages;
mod outbox;
mod search;
mod state;
mod sync_state;

use std::sync::{Mutex, MutexGuard};

use state::State;

/// Every store port, in memory. For tests only.
#[derive(Default)]
pub struct InMemoryStore {
    state: Mutex<State>,
}

impl InMemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::store_contract_tests!(std::sync::Arc::new(InMemoryStore::new()));

    // [plan:search-run]
    mod search {
        use super::*;

        crate::search_contract_tests!({
            let store = std::sync::Arc::new(InMemoryStore::new());
            (store.clone(), store)
        });
    }
    // [/plan:search-run]
}
