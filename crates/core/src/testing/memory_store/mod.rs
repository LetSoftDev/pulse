//! An in-memory [`Store`](crate::ports::Store). It must behave exactly like
//! `pulse-storage`; the contract suite checks both. One file per port, like
//! `pulse-storage`'s `store/`; `state.rs` holds the data they share.

mod accounts;
mod contacts;
mod conversations;
mod messages;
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
}
