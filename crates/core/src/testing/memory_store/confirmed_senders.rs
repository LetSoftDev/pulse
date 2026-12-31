//! [`ConfirmedSenderRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::State;
use crate::ports::ConfirmedSenderRepo;
use crate::{CoreResult, EmailAddress};

#[async_trait]
impl ConfirmedSenderRepo for InMemoryStore {
    async fn confirmed_senders(&self) -> CoreResult<Vec<EmailAddress>> {
        Ok(self.lock().confirmed.iter().cloned().collect())
    }

    async fn confirm_sender(&self, address: &EmailAddress) -> CoreResult<()> {
        self.lock().confirmed.insert(address.clone());
        Ok(())
    }
}

/// Forgets the confirmed addresses once there is no account left.
pub(super) fn prune_confirmed(state: &mut State) {
    if state.accounts.is_empty() {
        state.confirmed.clear();
    }
}
