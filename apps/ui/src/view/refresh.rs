//! What a [`CoreEvent`] makes the UI fetch again (plan decision 5:
//! events are refetch hints; no view state is rebuilt from them).

use pulse_core::ConversationId;
use pulse_core::events::CoreEvent;

/// Which views to fetch again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refresh {
    /// The chat list (and the search results).
    pub chats: bool,
    /// The open conversation.
    pub conversation: bool,
    /// The accounts (banners, settings).
    pub accounts: bool,
}

impl Refresh {
    /// Everything.
    pub const ALL: Self = Self {
        chats: true,
        conversation: true,
        accounts: true,
    };
}

/// What `event` makes stale, with `open` the open conversation.
#[must_use]
pub fn refresh_for(event: CoreEvent, open: Option<ConversationId>) -> Refresh {
    let chats = Refresh {
        chats: true,
        ..Refresh::default()
    };
    match event {
        CoreEvent::ConversationsChanged { .. } | CoreEvent::SyncProgress { .. } => chats,
        CoreEvent::MessagesChanged { conversation } => Refresh {
            conversation: open == Some(conversation),
            ..chats
        },
        // The event names the job, not its conversation.
        CoreEvent::OutboxStatusChanged { .. } => Refresh {
            conversation: open.is_some(),
            ..chats
        },
        CoreEvent::AccountStateChanged { .. } | CoreEvent::AccountDeletion { .. } => Refresh {
            accounts: true,
            ..chats
        },
        // Shown as it comes (`view::uploads`).
        CoreEvent::OutboxProgress { .. } => Refresh::default(),
        // The names are read at once (`app::events`); who is known by them is
        // in the chat list.
        CoreEvent::AddressBookChanged => chats,
        // For the client: the UI reads them again when it changes them.
        CoreEvent::SettingsChanged => Refresh::default(),
        // Followed at once (`app::app_lock`); it changes no view.
        CoreEvent::AppLockChanged => Refresh::default(),
        CoreEvent::Resynced => Refresh::ALL,
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::{AccountId, OutboxJobId};

    use super::*;

    #[test]
    fn every_event_refreshes_what_it_names() {
        let open = ConversationId::new();
        let account = AccountId::new();
        let (yes, no) = (true, false);
        let cases = [
            (CoreEvent::ConversationsChanged { account }, (yes, no, no)),
            (
                CoreEvent::MessagesChanged { conversation: open },
                (yes, yes, no),
            ),
            (
                CoreEvent::OutboxStatusChanged {
                    job: OutboxJobId::new(),
                },
                (yes, yes, no),
            ),
            (CoreEvent::SyncProgress { account }, (yes, no, no)),
            (CoreEvent::AccountStateChanged { account }, (yes, no, yes)),
            (
                CoreEvent::AccountDeletion {
                    account,
                    deleted: 1,
                    total: 2,
                },
                (yes, no, yes),
            ),
            (
                CoreEvent::OutboxProgress {
                    job: OutboxJobId::new(),
                    sent: 1,
                    total: 2,
                },
                (no, no, no),
            ),
            (CoreEvent::AddressBookChanged, (yes, no, no)),
            (CoreEvent::SettingsChanged, (no, no, no)),
            (CoreEvent::AppLockChanged, (no, no, no)),
            (CoreEvent::Resynced, (yes, yes, yes)),
        ];
        for (event, (chats, conversation, accounts)) in cases {
            assert_eq!(
                refresh_for(event, Some(open)),
                Refresh {
                    chats,
                    conversation,
                    accounts
                },
                "{event:?}"
            );
        }
    }

    #[test]
    fn messages_of_another_conversation_leave_the_open_one() {
        let event = CoreEvent::MessagesChanged {
            conversation: ConversationId::new(),
        };
        assert!(!refresh_for(event, Some(ConversationId::new())).conversation);
        assert!(!refresh_for(event, None).conversation);
        let outbox = CoreEvent::OutboxStatusChanged {
            job: OutboxJobId::new(),
        };
        assert!(!refresh_for(outbox, None).conversation);
    }
}
