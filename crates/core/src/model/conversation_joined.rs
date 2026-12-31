//! What the user set for two chats when they become one, or one becomes two
//! (ADR 0036).

use crate::model::{Category, CategorySource, Conversation, Lock, PendingChoice, Reminder};

impl Conversation {
    /// Takes over what the user set for `left`, the chat with another address
    /// of the same person, whose messages all came here. `is_new` if this one
    /// was made for them.
    ///
    /// As [`Self::absorb`]; and a category the user chose here stays, else
    /// one they chose there counts, unless it would put a chat out of sight.
    pub fn join(&mut self, left: &Self, is_new: bool) {
        self.absorb(left, is_new);
        let chosen = |chat: &Self| chat.category_source == CategorySource::Manual;
        let shows = left.category == Category::Chat;
        if !chosen(self) && chosen(left) && (is_new || shows) {
            self.set_manual_category(Some(left.category));
        }
    }

    /// Takes over what the user set for `joined`, which this new chat with
    /// one of its addresses was a part of: both go on as the one did.
    pub fn split_from(&mut self, joined: &Self) {
        self.archived = joined.archived;
        self.pinned = joined.pinned;
        self.muted = joined.muted;
        self.reminder = joined.reminder;
        self.lock = joined.lock;
        if joined.category_source == CategorySource::Manual {
            self.set_manual_category(Some(joined.category));
        }
    }
}

impl PendingChoice {
    /// Adds what waited for the chat with another address of the same person
    /// to `chat`, which is there already. Only what must not get lost: a
    /// closed lock, and a pin.
    pub fn join_into(&self, chat: &mut Conversation) {
        if self.pinned {
            chat.set_pinned(true);
        }
        if self.lock == Some(Lock::Closed) {
            chat.lock = self.lock;
        }
    }

    /// `self` and what waited for the chat with another address of the same
    /// person as one, by the rules of [`Conversation::join`].
    #[must_use]
    pub fn joined_with(mut self, other: &Self) -> Self {
        let shows = |category: &Category| *category == Category::Chat;
        self.category = self.category.or(other.category.filter(shows));
        self.pinned |= other.pinned;
        self.muted &= other.muted;
        let came = |reminder: &Reminder| reminder.came_at.is_some();
        // One that waits would put the other chat out of sight.
        self.reminder = self.reminder.or(other.reminder.filter(came));
        if other.lock == Some(Lock::Closed) || self.lock.is_none() {
            self.lock = other.lock;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ConversationKey;
    use crate::testing::fixtures::addr;
    use crate::{AccountId, Timestamp};

    const NOW: Timestamp = Timestamp::from_millis(1_000);

    fn chat() -> Conversation {
        let peer = addr("anna@pulse.example");
        let key = ConversationKey::Direct { peer };
        Conversation::new(AccountId::new(), key, None, NOW)
    }

    fn with(change: impl FnOnce(&mut Conversation)) -> Conversation {
        let mut chat = chat();
        change(&mut chat);
        chat
    }

    fn sorted(category: Category) -> Conversation {
        with(|chat| chat.set_manual_category(Some(category)))
    }

    fn choice(change: impl FnOnce(&mut Conversation)) -> PendingChoice {
        PendingChoice::of(&with(change)).unwrap()
    }

    #[test]
    fn a_chosen_category_never_hides_a_chat() {
        for (ours, theirs, is_new, expected) in [
            (chat(), Category::Newsletter, false, Category::Chat),
            (chat(), Category::Newsletter, true, Category::Newsletter),
            (
                sorted(Category::Newsletter),
                Category::Chat,
                false,
                Category::Newsletter,
            ),
        ] {
            let mut joined = ours;
            joined.join(&sorted(theirs), is_new);
            assert_eq!(joined.category, expected);
        }
        let mut news = chat();
        news.category = Category::Newsletter;
        news.join(&sorted(Category::Chat), false);
        assert_eq!(news.category, Category::Chat);
    }

    #[test]
    fn both_halves_go_on_as_the_whole_did() {
        let joined = with(|chat| {
            chat.set_archived(true);
            chat.muted = true;
            chat.lock = Some(Lock::Closed);
            chat.set_manual_category(Some(Category::OtherMail));
        });
        let mut half = chat();
        half.split_from(&joined);
        assert!(half.archived && half.muted);
        assert_eq!(half.lock, Some(Lock::Closed));
        assert_eq!(half.category, Category::OtherMail);
    }

    #[test]
    fn a_closed_lock_that_waits_is_not_lost() {
        let closed = choice(|chat| chat.lock = Some(Lock::Closed));
        let open = choice(|chat| chat.lock = Some(Lock::Open));
        let mut there = with(|chat| chat.muted = true);
        there.lock = Some(Lock::Open);
        closed.join_into(&mut there);
        assert_eq!((there.lock, there.muted), (Some(Lock::Closed), true));
        for (ours, theirs) in [(&closed, &open), (&open, &closed)] {
            let joined = ours.clone().joined_with(theirs);
            assert_eq!(joined.lock, Some(Lock::Closed));
        }
    }

    #[test]
    fn what_waited_is_silent_only_if_both_were() {
        let muted = choice(|chat| chat.muted = true);
        let pinned = choice(|chat| chat.set_pinned(true));
        let joined = muted.clone().joined_with(&pinned);
        assert!(joined.pinned && !joined.muted);
        assert!(muted.clone().joined_with(&muted).muted);
        let waiting = choice(|chat| {
            chat.set_reminder(Reminder::new(Timestamp::from_millis(9_000), NOW));
        });
        assert_eq!(pinned.joined_with(&waiting).reminder, None);
    }
}
