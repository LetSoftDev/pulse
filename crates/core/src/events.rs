//! Change notifications from the core to the UI (spec §2.3).

use tokio::sync::broadcast;

use crate::{AccountId, ConversationId};

/// Something the UI may need to refetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreEvent {
    /// The chat lists of an account changed (new conversation, new message,
    /// unread count, category, archive).
    ConversationsChanged {
        /// The account.
        account: AccountId,
    },
    /// Messages of a conversation changed.
    MessagesChanged {
        /// The conversation.
        conversation: ConversationId,
    },
}

/// Broadcasts [`CoreEvent`]s to any number of subscribers. Cheap to clone.
#[derive(Clone, Debug)]
pub struct EventBus {
    sender: broadcast::Sender<CoreEvent>,
}

impl EventBus {
    /// Events kept for a slow subscriber before it starts missing them.
    pub const DEFAULT_CAPACITY: usize = 256;

    /// A bus that buffers `capacity` events per subscriber.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity);
        Self { sender }
    }

    /// Sends `event` to current subscribers. Having none is not an error.
    pub fn publish(&self, event: CoreEvent) {
        // `send` only fails when nobody listens, which is fine.
        let _ = self.sender.send(event);
    }

    /// A new subscription receiving events published from now on.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.sender.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_without_subscribers_is_fine_and_subscribers_receive_events() {
        let bus = EventBus::default();
        bus.publish(CoreEvent::ConversationsChanged {
            account: AccountId::new(),
        });
        let mut receiver = bus.subscribe();
        let account = AccountId::new();
        bus.publish(CoreEvent::ConversationsChanged { account });
        assert_eq!(
            receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged { account }
        );
    }
}
