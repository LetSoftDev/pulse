//! What a [`CoreEvent`] makes the UI fetch again (plan decision 5:
//! events are refetch hints; no view state is rebuilt from them).

use pulse_core::ConversationId;
use pulse_core::events::CoreEvent;
use pulse_core::views::ChatListItem;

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
        CoreEvent::Resynced => Refresh::ALL,
    }
}

/// Whether to mark the open conversation read (plan U11, I5): it is open,
/// its row shows unread messages, and the window has focus (a message
/// that arrives while the user is elsewhere stays unread).
#[must_use]
pub fn should_mark_read(
    open: Option<ConversationId>,
    row: &ChatListItem,
    window_focused: bool,
) -> bool {
    window_focused && open == Some(row.conversation_id) && row.unread_count > 0
}

#[cfg(test)]
mod tests {
    use pulse_core::model::Category;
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

    #[test]
    fn mark_read_only_when_open_unread_and_focused() {
        let row = ChatListItem {
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            title: None,
            category: Category::Chat,
            last_message_at: None,
            unread_count: 1,
            preview: None,
            last_direction: None,
            last_status: None,
            archived: false,
            manual_category: false,
        };
        let open = Some(row.conversation_id);
        assert!(should_mark_read(open, &row, true));
        assert!(
            !should_mark_read(open, &row, false),
            "window in the background"
        );
        assert!(!should_mark_read(None, &row, true));
        assert!(!should_mark_read(Some(ConversationId::new()), &row, true));
        let read = ChatListItem {
            unread_count: 0,
            ..row
        };
        assert!(!should_mark_read(open, &read, true));
    }
}
