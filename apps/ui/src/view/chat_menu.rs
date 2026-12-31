//! The chat menu in the conversation header (plan U39): what it offers
//! for a chat.

use pulse_core::model::Category;
use pulse_core::views::ChatListItem;

use crate::i18n::Strings;

/// The three categories in the order the chat list switches them.
pub const CATEGORIES: [Category; 3] = [Category::Chat, Category::OtherMail, Category::Newsletter];

/// An action of the chat menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAction {
    /// Mark every message read (one was marked unread elsewhere while the
    /// chat was open).
    MarkRead,
    /// Mark the newest incoming message unread and close the chat.
    MarkUnread,
    /// List the chat before the others.
    Pin,
    /// List it by its time again.
    Unpin,
    /// Stop the notices about its new mail.
    Mute,
    /// Show them again.
    Unmute,
    /// Leave the newsletter (asks first).
    Unsubscribe,
    /// Put the chat away until later (asks when).
    Remind,
    /// The same for a chat already put away.
    RemindAgain,
    /// Take the mark of a reminder that came off the chat.
    ClearReminder,
    /// Hide the chat in the archive.
    Archive,
    /// Bring it back from the archive.
    Unarchive,
    /// Move it to another category by hand.
    MoveTo(Category),
    /// Let Pulse choose the category again.
    SortAutomatically,
    /// Join it with the chat of another address of the same person (asks
    /// which).
    Join,
    /// Block the person the chat is with (asks first).
    Block,
    /// Take it back.
    Unblock,
    /// Move the chat's mail to Trash on the server and delete it here
    /// (asks first).
    Delete,
}

impl ChatAction {
    /// The menu item's text.
    #[must_use]
    pub const fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::MarkRead => s.mark_read,
            Self::MarkUnread => s.mark_unread,
            Self::Pin => s.pin,
            Self::Unpin => s.unpin,
            Self::Mute => s.mute,
            Self::Unmute => s.unmute,
            Self::Unsubscribe => s.unsubscribe,
            Self::Remind => s.remind,
            Self::RemindAgain => s.remind_again,
            Self::ClearReminder => s.remind_clear,
            Self::Archive => s.archive,
            Self::Unarchive => s.unarchive,
            Self::MoveTo(Category::Chat) => s.move_to_chats,
            Self::MoveTo(Category::OtherMail) => s.move_to_other,
            Self::MoveTo(Category::Newsletter) => s.move_to_newsletters,
            Self::SortAutomatically => s.sort_automatically,
            Self::Join => s.join_with,
            Self::Block => s.block,
            Self::Unblock => s.unblock,
            Self::Delete => s.delete_chat,
        }
    }

    /// Whether it deletes something (the menu colours it).
    #[must_use]
    pub const fn is_danger(self) -> bool {
        matches!(self, Self::Delete)
    }
}

/// What the menu offers for `chat`: *Mark as read* while it has unread
/// mail, else *Mark as unread* if it has incoming mail (`has_incoming`);
/// *Pin* (not in the archive) and *Mute*, or their opposites; *Unsubscribe*
/// for the newsletters of one address (a thread belongs to several);
/// *Remind me*, or for a chat put away *Change reminder*, and *Clear
/// reminder* once it came; *Archive* or *Unarchive*, a move to each other category, *Sort
/// automatically* when the category was chosen by hand, *Merge with…* for one
/// person, *Block* if they wrote, and *Delete chat from server* last. A chat with a
/// blocked person stays in the archive, so it offers *Unblock* in place of
/// everything that would list it.
#[must_use]
pub fn chat_actions(chat: &ChatListItem, has_incoming: bool) -> Vec<ChatAction> {
    let mut actions = Vec::new();
    if chat.unread_count > 0 {
        actions.push(ChatAction::MarkRead);
    } else if has_incoming {
        actions.push(ChatAction::MarkUnread);
    }
    let newsletter = chat.category == Category::Newsletter && chat.peer.is_some();
    let unsubscribe = (newsletter && has_incoming).then_some(ChatAction::Unsubscribe);
    if chat.blocked {
        actions.extend(unsubscribe);
        actions.extend([ChatAction::Unblock, ChatAction::Delete]);
        return actions;
    }
    if chat.pinned {
        actions.push(ChatAction::Unpin);
    } else if !chat.archived {
        actions.push(ChatAction::Pin);
    }
    actions.push(if chat.muted {
        ChatAction::Unmute
    } else {
        ChatAction::Mute
    });
    actions.extend(unsubscribe);
    let reminded = chat.remind_at.is_some();
    actions.push(if reminded && chat.archived {
        ChatAction::RemindAgain
    } else {
        ChatAction::Remind
    });
    if reminded && !chat.archived {
        actions.push(ChatAction::ClearReminder);
    }
    actions.push(if chat.archived {
        ChatAction::Unarchive
    } else {
        ChatAction::Archive
    });
    actions.extend(
        CATEGORIES
            .into_iter()
            .filter(|category| *category != chat.category)
            .map(ChatAction::MoveTo),
    );
    if chat.manual_category {
        actions.push(ChatAction::SortAutomatically);
    }
    if chat.peer.is_some() {
        actions.push(ChatAction::Join);
        actions.extend(has_incoming.then_some(ChatAction::Block));
    }
    actions.push(ChatAction::Delete);
    actions
}

#[cfg(test)]
mod tests {
    use pulse_core::{AccountId, ConversationId, EmailAddress};

    use super::*;
    use crate::i18n::{EN, RU};

    fn chat(category: Category, archived: bool, manual_category: bool) -> ChatListItem {
        ChatListItem {
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            title: None,
            peer: None,
            joined: Vec::new(),
            blocked: false,
            namesake: None,
            category,
            last_message_at: None,
            unread_count: 0,
            preview: None,
            last_direction: None,
            last_status: None,
            last_encryption: None,
            last_written_at: None,
            last_reaction: None,
            archived,
            pinned: false,
            muted: false,
            remind_at: None,
            manual_category,
        }
    }

    #[test]
    fn a_sorted_chat_offers_archive_and_the_other_categories() {
        assert_eq!(
            chat_actions(&chat(Category::Chat, false, false), false),
            [
                ChatAction::Pin,
                ChatAction::Mute,
                ChatAction::Remind,
                ChatAction::Archive,
                ChatAction::MoveTo(Category::OtherMail),
                ChatAction::MoveTo(Category::Newsletter),
                ChatAction::Delete,
            ]
        );
    }

    #[test]
    fn an_archived_chat_sorted_by_hand_offers_unarchive_and_sort_automatically() {
        assert_eq!(
            chat_actions(&chat(Category::Newsletter, true, true), false),
            [
                ChatAction::Mute,
                ChatAction::Remind,
                ChatAction::Unarchive,
                ChatAction::MoveTo(Category::Chat),
                ChatAction::MoveTo(Category::OtherMail),
                ChatAction::SortAutomatically,
                ChatAction::Delete,
            ]
        );
    }

    #[test]
    fn a_chat_offers_the_read_mark_it_does_not_have() {
        let read = chat(Category::Chat, false, false);
        assert_eq!(chat_actions(&read, true)[0], ChatAction::MarkUnread);
        assert_eq!(chat_actions(&read, false)[0], ChatAction::Pin);
        let unread = ChatListItem {
            unread_count: 2,
            ..read
        };
        let actions = chat_actions(&unread, true);
        assert_eq!(actions[..2], [ChatAction::MarkRead, ChatAction::Pin]);
    }

    #[test]
    fn a_pinned_and_muted_chat_offers_the_opposites() {
        let set = ChatListItem {
            pinned: true,
            muted: true,
            ..chat(Category::Chat, false, false)
        };
        let actions = chat_actions(&set, false);
        assert_eq!(actions[..2], [ChatAction::Unpin, ChatAction::Unmute]);
    }

    #[test]
    fn a_reminder_can_be_changed_while_it_waits_and_cleared_once_it_came() {
        let about_reminders = |archived| {
            let chat = ChatListItem {
                remind_at: Some(pulse_core::Timestamp::from_millis(1)),
                ..chat(Category::Chat, archived, false)
            };
            let mut actions = chat_actions(&chat, false);
            actions.retain(|action| {
                !matches!(action, ChatAction::MoveTo(_) | ChatAction::Delete)
                    && !matches!(action, ChatAction::Pin | ChatAction::Mute)
            });
            actions
        };
        assert_eq!(
            about_reminders(true),
            [ChatAction::RemindAgain, ChatAction::Unarchive]
        );
        assert_eq!(
            about_reminders(false),
            [
                ChatAction::Remind,
                ChatAction::ClearReminder,
                ChatAction::Archive
            ]
        );
    }

    /// Nobody is blocked in a thread's menu: its messages offer that.
    #[test]
    fn a_person_who_wrote_can_be_blocked_and_unblocked() {
        let anna = ChatListItem {
            peer: EmailAddress::parse("anna@pulse.example").ok(),
            ..chat(Category::Chat, false, false)
        };
        let actions = chat_actions(&anna, true);
        assert_eq!(
            actions[actions.len() - 3..],
            [ChatAction::Join, ChatAction::Block, ChatAction::Delete]
        );
        assert_eq!(
            chat_actions(&anna, false)[actions.len() - 4..],
            [ChatAction::Join, ChatAction::Delete]
        );
        let thread = chat_actions(&chat(Category::OtherMail, false, false), true);
        assert!(!thread.contains(&ChatAction::Block) && !thread.contains(&ChatAction::Join));

        let blocked = ChatListItem {
            blocked: true,
            archived: true,
            category: Category::Newsletter,
            ..anna
        };
        assert_eq!(
            chat_actions(&blocked, true),
            [
                ChatAction::MarkUnread,
                ChatAction::Unsubscribe,
                ChatAction::Unblock,
                ChatAction::Delete,
            ]
        );
    }

    #[test]
    fn only_a_newsletter_of_one_address_offers_to_unsubscribe() {
        let offers = |category, peer: Option<&str>, has_incoming| {
            let chat = ChatListItem {
                peer: peer.map(|peer| EmailAddress::parse(peer).unwrap()),
                ..chat(category, false, false)
            };
            chat_actions(&chat, has_incoming).contains(&ChatAction::Unsubscribe)
        };
        let shop = Some("news@shop.example");
        assert!(offers(Category::Newsletter, shop, true));
        assert!(!offers(Category::Newsletter, None, true), "a thread");
        assert!(!offers(Category::Newsletter, shop, false));
        assert!(!offers(Category::Chat, shop, true));
        assert!(!offers(Category::OtherMail, shop, true));
    }

    #[test]
    fn every_action_has_a_label_in_both_languages() {
        let all = [
            ChatAction::MarkRead,
            ChatAction::MarkUnread,
            ChatAction::Pin,
            ChatAction::Unpin,
            ChatAction::Mute,
            ChatAction::Unmute,
            ChatAction::Unsubscribe,
            ChatAction::Remind,
            ChatAction::RemindAgain,
            ChatAction::ClearReminder,
            ChatAction::Archive,
            ChatAction::Unarchive,
            ChatAction::MoveTo(Category::Chat),
            ChatAction::MoveTo(Category::OtherMail),
            ChatAction::MoveTo(Category::Newsletter),
            ChatAction::SortAutomatically,
            ChatAction::Join,
            ChatAction::Block,
            ChatAction::Unblock,
            ChatAction::Delete,
        ];
        for action in all {
            assert!(!action.label(&EN).is_empty(), "{action:?}");
            assert_ne!(action.label(&EN), action.label(&RU), "{action:?}");
        }
    }
}
