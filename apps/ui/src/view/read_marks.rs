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
    /// ones. A reaction is no unread message, but it is marked for the other
    /// clients once the message it is on is shown.
    pub fn should_mark_read(
        &mut self,
        row: &ChatListItem,
        messages: &[MessageView],
        window_focused: bool,
    ) -> bool {
        let mut new = false;
        let mut reactions = Vec::new();
        for view in messages {
            let message = &view.message;
            if message.seen {
                self.read.insert(message.id);
            } else if message.is_unread() {
                new |= !self.read.contains(&message.id);
            } else if message.direction == Direction::Incoming {
                reactions.push(message.id);
            }
            reactions.extend(&view.unseen_reactions);
        }
        reactions.retain(|id| !self.read.contains(id));
        if row.unread_count == 0 {
            self.started = true;
            if !window_focused || reactions.is_empty() {
                return false;
            }
        } else if !window_focused || (self.started && !new) {
            return false;
        }
        self.started = true;
        self.read.extend(reactions);
        true
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::model::{Category, Message, Reaction};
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
            namesake: None,
            category: Category::Chat,
            last_message_at: None,
            unread_count,
            preview: None,
            last_direction: None,
            last_status: None,
            last_encryption: None,
            last_written_at: None,
            last_reaction: None,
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
            reactions: Vec::new(),
            unseen_reactions: Vec::new(),
            can_react: true,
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

    /// Once, also with nothing unread: a mark that the server refuses would
    /// otherwise be tried for ever.
    #[test]
    fn a_reaction_is_marked_once_it_is_shown() {
        let mut visit = Visit::default();
        let mut messages = vec![message(true)];
        assert!(!visit.should_mark_read(&row(0), &messages, true));
        messages[0].unseen_reactions = vec![MessageId::new()];
        assert!(!visit.should_mark_read(&row(0), &messages, false));
        assert!(visit.should_mark_read(&row(0), &messages, true));
        assert!(!visit.should_mark_read(&row(0), &messages, true));

        // One about a message that is not here.
        let mut alone = message(false);
        alone.message.reaction = Reaction::parse("👍");
        messages.push(alone);
        assert!(visit.should_mark_read(&row(0), &messages, true));
        assert!(!visit.should_mark_read(&row(0), &messages, true));
    }

    /// It would mark the message too.
    #[test]
    fn a_reaction_does_not_undo_mark_as_unread() {
        let mut visit = Visit::default();
        let mut messages = vec![message(true)];
        assert!(!visit.should_mark_read(&row(0), &messages, true));
        messages[0].message.seen = false;
        messages[0].unseen_reactions = vec![MessageId::new()];
        assert!(!visit.should_mark_read(&row(1), &messages, true));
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
