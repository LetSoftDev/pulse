//! What becomes of conversations when their mail is filed again, because
//! the user's own addresses changed (ADR 0031).

use crate::Timestamp;
use crate::model::{
    Conversation, ConversationStats, Direction, Lock, Message, MessageKind, Reminder,
};

/// What a conversation counts of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counted {
    /// Sent or received.
    pub direction: Direction,
    /// Its kind.
    pub kind: MessageKind,
    /// Whether it was read, or never counts as unread
    /// ([`Message::is_unread`]).
    pub seen: bool,
    /// Its date.
    pub date: Timestamp,
}

impl From<&Message> for Counted {
    fn from(message: &Message) -> Self {
        Self {
            direction: message.direction,
            kind: message.kind,
            seen: !message.is_unread(),
            date: message.date,
        }
    }
}

impl Conversation {
    /// Counts afresh from all `messages` it holds now. The user's own choices
    /// and the archive stay.
    pub fn recount(&mut self, messages: impl IntoIterator<Item = Counted>) {
        self.stats = ConversationStats::default();
        self.unread_count = 0;
        self.last_message_at = None;
        for message in messages {
            self.stats.record(message.direction, message.kind);
            let unread = message.direction == Direction::Incoming && !message.seen;
            self.unread_count = self.unread_count.saturating_add(u32::from(unread));
            self.last_message_at = self.last_message_at.max(Some(message.date));
        }
        self.recompute_category();
    }

    /// Takes over what the user set for `left`, whose messages all went to
    /// other conversations, the last one here. `is_new` if this conversation
    /// was made for them.
    ///
    /// Nothing gets hidden or silent that was not: it is archived or muted
    /// only if both were, and a pinned one stays pinned. A closed lock wins.
    /// A category chosen for `left` was meant for another kind of
    /// conversation and is dropped.
    pub fn absorb(&mut self, left: &Self, is_new: bool) {
        if is_new {
            self.archived |= left.archived;
            self.muted |= left.muted;
        }
        self.pinned |= left.pinned;
        self.muted &= left.muted;
        // Put away until a time the user chose, it stays there.
        self.archived &= !self.pinned && (left.archived || self.reminder.is_some());
        let archived = self.archived;
        let fits = |reminder: &Reminder| reminder.came_at.is_none() == archived;
        self.reminder = self.reminder.or(left.reminder).filter(fits);
        self.lock = match (self.lock, left.lock) {
            (Some(Lock::Closed), _) | (_, Some(Lock::Closed)) => Some(Lock::Closed),
            (ours, theirs) => ours.or(theirs),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, ConversationKey};
    use crate::testing::fixtures::addr;
    use crate::{AccountId, EmailAddress};

    const NOW: Timestamp = Timestamp::from_millis(1_000);

    fn chat() -> Conversation {
        let peer: EmailAddress = addr("anna@pulse.example");
        Conversation::new(
            AccountId::new(),
            ConversationKey::Direct { peer },
            None,
            NOW,
        )
    }

    fn with(change: impl FnOnce(&mut Conversation)) -> Conversation {
        let mut chat = chat();
        change(&mut chat);
        chat
    }

    fn absorbed(mut chat: Conversation, left: &Conversation, is_new: bool) -> Conversation {
        chat.absorb(left, is_new);
        chat
    }

    fn until(at: i64) -> Reminder {
        Reminder {
            at: Timestamp::from_millis(at),
            set_at: NOW,
            came_at: None,
        }
    }

    #[test]
    fn counting_afresh_forgets_what_left() {
        let mut chat = with(|chat| {
            chat.record_message(Direction::Outgoing, MessageKind::Direct, true, NOW);
            chat.archived = true;
        });
        let newsletter = |seen, date| Counted {
            direction: Direction::Incoming,
            kind: MessageKind::Bulk,
            seen,
            date: Timestamp::from_millis(date),
        };
        chat.recount([newsletter(false, 7), newsletter(true, 5)]);
        assert_eq!((chat.stats.message_count, chat.unread_count), (2, 1));
        assert_eq!(chat.last_message_at, Some(Timestamp::from_millis(7)));
        assert_eq!(chat.category, Category::Newsletter);
        assert!(chat.archived, "not new mail");
    }

    #[test]
    fn a_conversation_is_hidden_or_silent_only_if_both_were() {
        let quiet = with(|chat| {
            chat.set_archived(true);
            chat.muted = true;
        });
        for (ours, theirs, is_new, expected) in [
            (chat(), &quiet, false, false),
            (quiet.clone(), &chat(), false, false),
            (quiet.clone(), &quiet, false, true),
            (chat(), &quiet, true, true),
            (chat(), &chat(), true, false),
        ] {
            let chat = absorbed(ours, theirs, is_new);
            assert_eq!((chat.archived, chat.muted), (expected, expected));
        }
    }

    #[test]
    fn a_pin_and_a_closed_lock_win() {
        let left = with(|chat| {
            chat.set_pinned(true);
            chat.lock = Some(Lock::Closed);
        });
        let put_away = with(|chat| {
            chat.set_archived(true);
            chat.lock = Some(Lock::Open);
        });
        let chat = absorbed(put_away, &left, false);
        assert!(chat.pinned && !chat.archived);
        assert_eq!(chat.lock, Some(Lock::Closed));
    }

    #[test]
    fn a_reminder_stays_where_it_can_come() {
        let waiting = with(|chat| chat.set_reminder(until(5_000)));
        let other = with(|chat| chat.set_reminder(until(9_000)));
        let kept = absorbed(waiting.clone(), &other, false);
        assert_eq!(kept.reminder, Some(until(5_000)));
        assert!(kept.archived);
        let kept = absorbed(waiting.clone(), &chat(), false);
        assert!(
            kept.archived && kept.reminder.is_some(),
            "the user put it away"
        );
        let shown = absorbed(chat(), &waiting, false);
        assert!(!shown.archived && shown.reminder.is_none());
        let made = absorbed(chat(), &waiting, true);
        assert!(made.archived && made.reminder == Some(until(5_000)));
        let came = with(|chat| {
            chat.set_reminder(until(5_000));
            chat.bring_back(Timestamp::from_millis(5_001));
        });
        assert!(absorbed(chat(), &came, false).reminder.is_some());
    }

    #[test]
    fn a_category_chosen_for_a_group_does_not_come_along() {
        let left = with(|chat| chat.set_manual_category(Some(Category::Newsletter)));
        assert_eq!(absorbed(chat(), &left, true).category, Category::Chat);
    }
}
