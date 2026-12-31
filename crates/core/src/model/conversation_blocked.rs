//! What mail from a blocked sender does to a conversation (ADR 0034): it is
//! kept and counted, but never brings the conversation to the user's notice.

use crate::Timestamp;
use crate::model::{Conversation, Direction, MessageKind};

impl Conversation {
    /// [`Self::record_message`] for one from a blocked sender: it does not
    /// bring the conversation back from the archive, nor end its reminder.
    pub fn record_blocked_message(&mut self, kind: MessageKind, seen: bool, date: Timestamp) {
        self.count_message(Direction::Incoming, kind, seen, date);
    }

    /// Puts a thread that a blocked sender began into the archive, unless it
    /// waits with something the user set for it (after an import).
    pub fn begun_by_blocked(&mut self) {
        if !self.pinned && self.reminder.is_none() {
            self.set_archived(true);
        }
    }

    /// Brings back from the archive what was there because only blocked
    /// senders wrote in it, now that the user or somebody else did. One that
    /// waits for its reminder stays until then.
    pub fn no_longer_quiet(&mut self) {
        if self.reminder.is_none() {
            self.set_archived(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AccountId;
    use crate::model::{ConversationKey, Reminder};

    const NOW: Timestamp = Timestamp::from_millis(1_000);

    fn thread() -> Conversation {
        let root = "root@pulse.example".into();
        Conversation::new(
            AccountId::new(),
            ConversationKey::Thread { root },
            None,
            NOW,
        )
    }

    fn waiting() -> Reminder {
        Reminder {
            at: Timestamp::from_millis(9_000),
            set_at: NOW,
            came_at: None,
        }
    }

    #[test]
    fn a_blocked_message_counts_but_brings_nothing_back() {
        let mut chat = thread();
        chat.set_reminder(waiting());
        let date = Timestamp::from_millis(2_000);
        chat.record_blocked_message(MessageKind::Multi, false, date);
        assert!(chat.archived);
        assert_eq!(chat.reminder, Some(waiting()));
        assert_eq!((chat.unread_count, chat.stats.message_count), (1, 1));
        assert_eq!(chat.last_message_at, Some(date));
    }

    #[test]
    fn what_the_user_set_for_a_thread_wins() {
        let mut plain = thread();
        plain.begun_by_blocked();
        assert!(plain.archived);
        plain.no_longer_quiet();
        assert!(!plain.archived);

        let mut pinned = thread();
        pinned.set_pinned(true);
        pinned.begun_by_blocked();
        assert!(pinned.pinned && !pinned.archived);

        let mut reminded = thread();
        reminded.set_reminder(waiting());
        reminded.begun_by_blocked();
        reminded.no_longer_quiet();
        assert!(reminded.archived);
        assert_eq!(reminded.reminder, Some(waiting()));
    }
}
