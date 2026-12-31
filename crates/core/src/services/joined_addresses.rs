//! Joining the addresses of one person into one chat (ADR 0036).

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::ports::{Notifier, Store};
use crate::{ConversationId, CoreError, CoreResult, EmailAddress};

/// Joins addresses and takes it back.
pub struct JoinService {
    store: Arc<dyn Store>,
    events: EventBus,
    notifier: Arc<dyn Notifier>,
}

impl JoinService {
    /// Creates the service.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, events: EventBus, notifier: Arc<dyn Notifier>) -> Self {
        Self {
            store,
            events,
            notifier,
        }
    }

    /// See [`Pulse::join_addresses`](crate::facade::Pulse::join_addresses).
    pub async fn join(&self, address: &EmailAddress, other: &EmailAddress) -> CoreResult<()> {
        let accounts = self.store.accounts().await?;
        if accounts
            .iter()
            .any(|account| account.is_own(address) || account.is_own(other))
        {
            return Err(CoreError::Validation(
                "one of the user's own addresses cannot be joined".into(),
            ));
        }
        let changed = self.store.join_addresses(address, other).await?;
        self.announce(changed).await
    }

    /// See [`Pulse::separate_address`](crate::facade::Pulse::separate_address).
    pub async fn separate(&self, address: &EmailAddress) -> CoreResult<()> {
        let changed = self.store.separate_address(address).await?;
        self.announce(changed).await
    }

    async fn announce(&self, changed: Vec<ConversationId>) -> CoreResult<()> {
        // They would answer the wrong address, or in a chat that is gone. A
        // notice that stays does no harm but that.
        let _ = self.notifier.withdraw(&changed).await;
        for conversation in changed {
            self.events
                .publish(CoreEvent::MessagesChanged { conversation });
        }
        // Also without a chat in it: the list of people changed.
        for account in self.store.accounts().await? {
            self.events.publish(CoreEvent::ConversationsChanged {
                account: account.id,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "joined_addresses_tests.rs"]
mod tests;
