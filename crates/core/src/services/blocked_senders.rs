//! Blocking senders (ADR 0034): their mail stays, out of the user's sight.

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::ports::Store;
use crate::{CoreError, CoreResult, EmailAddress};

/// Blocks senders and takes it back.
pub struct BlockService {
    store: Arc<dyn Store>,
    events: EventBus,
}

impl BlockService {
    /// Creates the service.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, events: EventBus) -> Self {
        Self { store, events }
    }

    /// See [`Pulse::blocked_senders`](crate::facade::Pulse::blocked_senders).
    pub async fn blocked(&self) -> CoreResult<Vec<EmailAddress>> {
        self.store.blocked_senders().await
    }

    /// See [`Pulse::block_sender`](crate::facade::Pulse::block_sender).
    pub async fn block(&self, address: &EmailAddress) -> CoreResult<()> {
        let accounts = self.store.accounts().await?;
        if accounts.iter().any(|account| account.is_own(address)) {
            return Err(CoreError::Validation(
                "one of the user's own addresses cannot be blocked".into(),
            ));
        }
        self.store.block_sender(address).await?;
        self.announce().await
    }

    /// See [`Pulse::unblock_sender`](crate::facade::Pulse::unblock_sender).
    pub async fn unblock(&self, address: &EmailAddress) -> CoreResult<()> {
        self.store.unblock_sender(address).await?;
        self.announce().await
    }

    /// Conversations moved in or out of the archive, on any account.
    async fn announce(&self) -> CoreResult<()> {
        for account in self.store.accounts().await? {
            self.events.publish(CoreEvent::ConversationsChanged {
                account: account.id,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "blocked_senders_tests.rs"]
mod tests;
