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
    /// Hide the chat in the archive.
    Archive,
    /// Bring it back from the archive.
    Unarchive,
    /// Move it to another category by hand.
    MoveTo(Category),
    /// Let Pulse choose the category again.
    SortAutomatically,
    /// Move the chat's mail to Trash on the server and delete it here
    /// (asks first).
    Delete,
}

impl ChatAction {
    /// The menu item's text.
    #[must_use]
    pub const fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Archive => s.archive,
            Self::Unarchive => s.unarchive,
            Self::MoveTo(Category::Chat) => s.move_to_chats,
            Self::MoveTo(Category::OtherMail) => s.move_to_other,
            Self::MoveTo(Category::Newsletter) => s.move_to_newsletters,
            Self::SortAutomatically => s.sort_automatically,
            Self::Delete => s.delete_chat,
        }
    }

    /// Whether it deletes something (the menu colours it).
    #[must_use]
    pub const fn is_danger(self) -> bool {
        matches!(self, Self::Delete)
    }
}

/// What the menu offers for `chat`: *Archive* or *Unarchive*, a move to
/// each other category, *Sort automatically* when the category was chosen
/// by hand, and *Delete chat from server* last.
#[must_use]
pub fn chat_actions(chat: &ChatListItem) -> Vec<ChatAction> {
    let mut actions = vec![if chat.archived {
        ChatAction::Unarchive
    } else {
        ChatAction::Archive
    }];
    actions.extend(
        CATEGORIES
            .into_iter()
            .filter(|category| *category != chat.category)
            .map(ChatAction::MoveTo),
    );
    if chat.manual_category {
        actions.push(ChatAction::SortAutomatically);
    }
    actions.push(ChatAction::Delete);
    actions
}

#[cfg(test)]
mod tests {
    use pulse_core::{AccountId, ConversationId};

    use super::*;
    use crate::i18n::{EN, RU};

    fn chat(category: Category, archived: bool, manual_category: bool) -> ChatListItem {
        ChatListItem {
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            title: None,
            category,
            last_message_at: None,
            unread_count: 0,
            preview: None,
            last_direction: None,
            last_status: None,
            archived,
            manual_category,
        }
    }

    #[test]
    fn a_sorted_chat_offers_archive_and_the_other_categories() {
        assert_eq!(
            chat_actions(&chat(Category::Chat, false, false)),
            [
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
            chat_actions(&chat(Category::Newsletter, true, true)),
            [
                ChatAction::Unarchive,
                ChatAction::MoveTo(Category::Chat),
                ChatAction::MoveTo(Category::OtherMail),
                ChatAction::SortAutomatically,
                ChatAction::Delete,
            ]
        );
    }

    #[test]
    fn every_action_has_a_label_in_both_languages() {
        let all = [
            ChatAction::Archive,
            ChatAction::Unarchive,
            ChatAction::MoveTo(Category::Chat),
            ChatAction::MoveTo(Category::OtherMail),
            ChatAction::MoveTo(Category::Newsletter),
            ChatAction::SortAutomatically,
            ChatAction::Delete,
        ];
        for action in all {
            assert!(!action.label(&EN).is_empty(), "{action:?}");
            assert_ne!(action.label(&EN), action.label(&RU), "{action:?}");
        }
    }
}
