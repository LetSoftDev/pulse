//! Change notifications from the core to the UI (spec §2.3).

use tokio::sync::broadcast::{self, error::TryRecvError};

use crate::{AccountId, ConversationId, OutboxJobId};

/// Something the UI may need to refetch.
///
/// Events are refetch hints, never state: the UI re-reads what it shows and
/// must not rebuild its view from events. Subscribers get no history, only
/// events published after they subscribed. The enum is deliberately not
/// `#[non_exhaustive]`: a new variant should break the UI's `match`.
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
    /// An outbox job changed state (spec §5), or was removed.
    OutboxStatusChanged {
        /// The job.
        job: OutboxJobId,
    },
    /// `sent` of `total` bytes of the message `job` sends are on their
    /// way. They are equal only once the send can no longer be stopped.
    OutboxProgress {
        /// The job.
        job: OutboxJobId,
        /// Bytes sent so far.
        sent: u64,
        /// The size of the message as it is sent.
        total: u64,
    },
    /// A sync step of the account finished: new mail, a folder caught up,
    /// or backfill moved on.
    SyncProgress {
        /// The account.
        account: AccountId,
    },
    /// The account's connection state changed (online, offline, needs
    /// sign-in, error): re-read it from the account list.
    AccountStateChanged {
        /// The account.
        account: AccountId,
    },
    /// An account is being deleted: `deleted` of `total` messages are
    /// gone. Sent after each batch; the last has `deleted == total`, then
    /// `AccountStateChanged` and `ConversationsChanged` follow.
    AccountDeletion {
        /// The account.
        account: AccountId,
        /// Messages deleted so far.
        deleted: u32,
        /// Messages it had when the deletion began.
        total: u32,
    },
    /// The settings were stored, by the user or from an export file.
    SettingsChanged,
    /// The names and photos of the user's address book are other ones now, or
    /// gone ([`Pulse::address_book`](crate::facade::Pulse::address_book)).
    AddressBookChanged,
    /// Pulse was locked or unlocked, or the user changed when it locks
    /// ([`Pulse::app_lock`](crate::facade::Pulse::app_lock)).
    AppLockChanged,
    /// Some events were missed (the subscriber fell behind); refetch
    /// everything on screen.
    Resynced,
}

/// Broadcasts [`CoreEvent`]s to any number of subscribers. Cheap to clone.
#[derive(Clone, Debug)]
pub struct EventBus {
    sender: broadcast::Sender<CoreEvent>,
}

impl EventBus {
    /// Events kept for a slow subscriber before it starts missing them.
    pub const DEFAULT_CAPACITY: usize = 256;

    /// A bus that buffers `capacity` events per subscriber (at least 1:
    /// tokio panics on a zero-capacity channel, so 0 is raised to 1).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity.max(1));
        Self { sender }
    }

    /// Sends `event` to current subscribers. Having none is not an error.
    pub fn publish(&self, event: CoreEvent) {
        // `send` only fails when nobody listens, which is fine.
        let _ = self.sender.send(event);
    }

    /// A new subscription receiving events published from now on.
    #[must_use]
    pub fn subscribe(&self) -> EventStream {
        EventStream {
            receiver: self.sender.subscribe(),
        }
    }
}

/// One subscription to an [`EventBus`]. A subscriber that falls behind gets
/// [`CoreEvent::Resynced`] instead of an error.
#[derive(Debug)]
pub struct EventStream {
    receiver: broadcast::Receiver<CoreEvent>,
}

impl EventStream {
    /// Waits for the next event. `None` once the bus is gone.
    pub async fn recv(&mut self) -> Option<CoreEvent> {
        match self.receiver.recv().await {
            Ok(event) => Some(event),
            Err(broadcast::error::RecvError::Lagged(_)) => Some(CoreEvent::Resynced),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }

    /// The next event if one is ready; `None` when there is none or the bus
    /// is gone.
    pub fn try_recv(&mut self) -> Option<CoreEvent> {
        match self.receiver.try_recv() {
            Ok(event) => Some(event),
            Err(TryRecvError::Lagged(_)) => Some(CoreEvent::Resynced),
            Err(TryRecvError::Empty | TryRecvError::Closed) => None,
        }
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
    fn a_slow_subscriber_is_told_to_resync() {
        let bus = EventBus::new(1);
        let mut stream = bus.subscribe();
        let account = AccountId::new();
        for _ in 0..3 {
            bus.publish(CoreEvent::ConversationsChanged { account });
        }
        assert_eq!(stream.try_recv(), Some(CoreEvent::Resynced));
        assert_eq!(
            stream.try_recv(),
            Some(CoreEvent::ConversationsChanged { account })
        );
        assert_eq!(stream.try_recv(), None);
    }

    #[test]
    fn late_subscribers_get_no_history() {
        let bus = EventBus::default();
        bus.publish(CoreEvent::ConversationsChanged {
            account: AccountId::new(),
        });
        assert_eq!(bus.subscribe().try_recv(), None);
    }

    #[test]
    fn zero_capacity_does_not_panic() {
        let _ = EventBus::new(0);
    }

    #[tokio::test]
    async fn recv_returns_none_once_the_bus_is_gone() {
        let bus = EventBus::default();
        let mut stream = bus.subscribe();
        drop(bus);
        assert_eq!(stream.recv().await, None);
    }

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
            receiver.try_recv(),
            Some(CoreEvent::ConversationsChanged { account })
        );
    }
}
