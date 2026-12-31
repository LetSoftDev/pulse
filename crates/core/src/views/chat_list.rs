//! The chat list: its query and rows, and message previews.

use std::fmt;

use crate::model::{Category, Direction, Encryption, MessageStatus};
use crate::{AccountId, ConversationId, EmailAddress, Timestamp};

/// Maximum characters of a chat-list preview.
pub const PREVIEW_CHARS: usize = 120;

/// Which conversations a chat list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatListQuery {
    /// Only this account; `None` for all accounts.
    pub account: Option<AccountId>,
    /// Which list.
    pub category: Category,
    /// The archive instead of the main list.
    pub archived: bool,
    /// Maximum number of rows; `ConversationService::chat_list` caps it at
    /// [`ChatListQuery::MAX_LIMIT`].
    pub limit: u32,
}

impl ChatListQuery {
    /// Default maximum number of rows.
    pub const DEFAULT_LIMIT: u32 = 200;

    /// The most rows one query returns, so one call cannot load every
    /// conversation into memory.
    pub const MAX_LIMIT: u32 = 500;

    /// The main (non-archived) list of `category` across all accounts.
    #[must_use]
    pub const fn new(category: Category) -> Self {
        Self {
            account: None,
            category,
            archived: false,
            limit: Self::DEFAULT_LIMIT,
        }
    }

    /// The same query for the archive.
    #[must_use]
    pub const fn archived(mut self) -> Self {
        self.archived = true;
        self
    }
}

/// One row of the chat list (screen P09).
#[derive(Clone, PartialEq, Eq)]
pub struct ChatListItem {
    /// The conversation.
    pub conversation_id: ConversationId,
    /// Its account.
    pub account_id: AccountId,
    /// Peer name or thread subject.
    pub title: Option<String>,
    /// Whom the chat is with; `None` for a thread. The title is a name the
    /// peer chose, so this is what tells two people apart.
    pub peer: Option<EmailAddress>,
    /// The other addresses of the same person, whose mail is in this chat
    /// too (ADR 0036).
    pub joined: Vec<EmailAddress>,
    /// Whether [`Self::peer`] is blocked.
    pub blocked: bool,
    /// Under which address the user knows a person with the name
    /// [`Self::peer`] goes by, while they never wrote to `peer` and did not
    /// say it is fine (ADR 0039). The core fills it in
    /// ([`Pulse::chat_list`](crate::facade::Pulse::chat_list),
    /// [`Pulse::chat`](crate::facade::Pulse::chat)); a store leaves it out.
    pub namesake: Option<EmailAddress>,
    /// Its category.
    pub category: Category,
    /// Date of the newest message, or of the newest reaction if that is later.
    pub last_message_at: Option<Timestamp>,
    /// Unread incoming messages.
    pub unread_count: u32,
    /// [`preview_of`] the newest message; `None` for an empty conversation.
    pub preview: Option<String>,
    /// Direction of the newest message.
    pub last_direction: Option<Direction>,
    /// Status of the newest message (shows "Not sent" in the list).
    pub last_status: Option<MessageStatus>,
    /// How the newest message was read if it was encrypted: one that was not
    /// has nothing for the preview.
    pub last_encryption: Option<Encryption>,
    /// Date of the newest message.
    pub last_written_at: Option<Timestamp>,
    /// The newest reaction, if nothing was written since. It changes nothing
    /// in what the row says of the newest message: a reaction is no answer.
    pub last_reaction: Option<LastReaction>,
    /// Whether it is in the archive (the chat menu offers *Unarchive*).
    pub archived: bool,
    /// Whether it is listed before the others.
    pub pinned: bool,
    /// Whether its new mail shows no notices.
    pub muted: bool,
    /// When its reminder brings it back, or did (then it is not archived).
    pub remind_at: Option<Timestamp>,
    /// Whether the user chose its category by hand (the chat menu offers
    /// *Sort automatically*).
    pub manual_category: bool,
}

/// The reaction a row of the chat list shows instead of the newest message.
///
/// `Debug` shows neither the emoji nor the text.
#[derive(Clone, PartialEq, Eq)]
pub struct LastReaction {
    /// The emoji, as [`Reaction::text`](crate::model::Reaction::text) has them.
    pub emoji: String,
    /// [`preview_of`] the message they were put on.
    pub on: String,
    /// Whether the user put them there.
    pub direction: Direction,
    /// Whether they went out, if so.
    pub status: MessageStatus,
}

impl fmt::Debug for LastReaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LastReaction")
            .field("direction", &self.direction)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ChatListItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatListItem")
            .field("conversation_id", &self.conversation_id)
            .field("blocked", &self.blocked)
            .field("has_namesake", &self.namesake.is_some())
            .field("category", &self.category)
            .field("unread_count", &self.unread_count)
            .field("archived", &self.archived)
            .field("pinned", &self.pinned)
            .field("muted", &self.muted)
            .field("remind_at", &self.remind_at)
            .field("manual_category", &self.manual_category)
            .finish_non_exhaustive()
    }
}

/// The first non-blank line of `body` with runs of whitespace collapsed to
/// one space, at most [`PREVIEW_CHARS`] characters, with `…` when cut. It
/// cuts on Unicode scalar values, so a combining sequence may be split.
#[must_use]
pub fn preview_of(body: &str) -> String {
    let Some(line) = body.lines().find(|line| !line.trim().is_empty()) else {
        return String::new();
    };
    let mut preview = String::new();
    let mut chars = 0;
    for word in line.split_whitespace() {
        if chars > 0 {
            // The separator counts, and stops us before a trailing space.
            if chars + 1 >= PREVIEW_CHARS {
                preview.push('…');
                return preview;
            }
            preview.push(' ');
            chars += 1;
        }
        for c in word.chars() {
            if chars == PREVIEW_CHARS {
                preview.push('…');
                return preview;
            }
            preview.push(c);
            chars += 1;
        }
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_is_the_first_non_blank_line() {
        assert_eq!(
            preview_of("\n  \n  Shall I say 10?  \nsecond line"),
            "Shall I say 10?"
        );
        assert_eq!(preview_of(""), "");
    }

    #[test]
    fn crlf_line_endings_and_inner_whitespace_are_normalized() {
        assert_eq!(
            preview_of("\r\n\r\nHello\t  there  \r\nnext"),
            "Hello there"
        );
    }

    #[test]
    fn a_whitespace_only_body_has_an_empty_preview() {
        assert_eq!(preview_of(" \n\t\r\n  "), "");
    }

    #[test]
    fn exactly_preview_chars_is_not_cut() {
        let exact = "ж".repeat(PREVIEW_CHARS);
        assert_eq!(preview_of(&exact), exact);
    }

    #[test]
    fn the_ellipsis_never_follows_a_space() {
        let text = format!("{} tail", "a".repeat(PREVIEW_CHARS - 1));
        let preview = preview_of(&text);
        assert!(preview.ends_with("a…"), "{preview}");
    }

    #[test]
    fn long_previews_are_cut_with_an_ellipsis() {
        let long = "ж".repeat(PREVIEW_CHARS + 5);
        let preview = preview_of(&long);
        assert_eq!(preview.chars().count(), PREVIEW_CHARS + 1);
        assert!(preview.ends_with('…'));
    }
}
