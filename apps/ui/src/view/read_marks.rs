//! When the open conversation marks its messages read (plan U11, I5).

use std::collections::HashSet;

use pulse_core::MessageId;
use pulse_core::model::Direction;
use pulse_core::views::{ChatListItem, MessageView};

/// What one visit to a conversation has shown as read, from opening it to
/// leaving it. A message that was read and is unread again was marked
/// unread by the user, here or in another client: while the conversation
/// stays open it is left alone, or Pulse would undo that at once. New mail
/// ends that: a conversation is marked read as a whole. Unread messages
/// older than the loaded ones, found while it is open, wait for the next
/// visit or for *Mark as read*.
#[derive(Debug, Default)]
pub struct Visit {
    /// The unread messages the conversation was opened with are dealt
    /// with (or there were none).
    started: bool,
    /// Messages seen as read during the visit.
    read: HashSet<MessageId>,
}

impl Visit {
    /// Whether to mark the conversation read now: its `row` shows unread
    /// messages, the window has focus (a message that arrives while the
    /// user is elsewhere stays unread), and there is something to mark
    /// that was not read before in this visit. `messages` are the loaded
    /// ones.
    pub fn should_mark_read(
        &mut self,
        row: &ChatListItem,
        messages: &[MessageView],
        window_focused: bool,
    ) -> bool {
        let mut new = false;
        for message in messages.iter().map(|view| &view.message) {
            if message.seen {
                self.read.insert(message.id);
            } else if message.direction == Direction::Incoming {
                new |= !self.read.contains(&message.id);
            }
        }
        if row.unread_count == 0 {
            self.started = true;
            return false;
        }
        if !window_focused || (self.started && !new) {
            return false;
        }
        self.started = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::model::{Category, Message};
    use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
    use pulse_core::{AccountId, ConversationId};

    use super::*;

    fn row(unread_count: u32) -> ChatListItem {
        ChatListItem {
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            title: None,
            peer: None,
            joined: Vec::new(),
            blocked: false,
            category: Category::Chat,
            last_message_at: None,
            unread_count,
            preview: None,
            last_direction: None,
            last_status: None,
            last_encryption: None,
            archived: false,
            pinned: false,
            muted: false,
            remind_at: None,
            manual_category: false,
        }
    }

    fn message(seen: bool) -> MessageView {
        let account = account();
        let mail = incoming("m@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        let filed = batch(&account, vec![mail], None).messages.remove(0);
        let mut message = Message::from_filed(&filed, account.id, ConversationId::new());
        message.seen = seen;
        MessageView {
            message,
            outbox: None,
        }
    }

    #[test]
    fn unread_mail_is_marked_when_opened_with_the_window_in_front() {
        let mut visit = Visit::default();
        let unread = [message(false)];
        assert!(!visit.should_mark_read(&row(1), &unread, false));
        assert!(visit.should_mark_read(&row(1), &unread, true));
        // Older unread messages may not be loaded.
        assert!(Visit::default().should_mark_read(&row(3), &[], true));
        assert!(!Visit::default().should_mark_read(&row(0), &[message(true)], true));
    }

    #[test]
    fn mail_that_arrives_while_open_is_marked() {
        let mut visit = Visit::default();
        let mut messages = vec![message(true)];
        assert!(!visit.should_mark_read(&row(0), &messages, true));
        messages.push(message(false));
        assert!(!visit.should_mark_read(&row(1), &messages, false));
        assert!(visit.should_mark_read(&row(1), &messages, true));
    }

    #[test]
    fn a_message_marked_unread_during_the_visit_stays_unread() {
        let mut visit = Visit::default();
        let mut messages = vec![message(false)];
        assert!(visit.should_mark_read(&row(1), &messages, true));
        messages[0].message.seen = true;
        assert!(!visit.should_mark_read(&row(0), &messages, true));

        messages[0].message.seen = false;
        assert!(!visit.should_mark_read(&row(1), &messages, true));
        // Its list row may be read again before the messages are.
        assert!(!visit.should_mark_read(&row(1), &[], true));

        messages.push(message(false));
        assert!(visit.should_mark_read(&row(2), &messages, true));
    }
}
