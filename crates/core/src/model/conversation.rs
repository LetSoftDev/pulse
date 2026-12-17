//! Conversations: the chats and threads shown in the chat list (spec §3.1).

use std::fmt;

use crate::{AccountId, ConversationId, EmailAddress, Timestamp};

string_enum! {
    /// Which list a conversation appears in.
    pub enum Category {
        /// One-to-one conversation with a person.
        Chat => "chat",
        /// Multi-party threads and other mail.
        OtherMail => "other_mail",
        /// Mailing lists, newsletters, automated senders.
        Newsletter => "newsletter",
    }
}

string_enum! {
    /// Who decided a conversation's category.
    pub enum CategorySource {
        /// Computed by the rules; recomputed on every new message.
        Auto => "auto",
        /// Chosen by the user; sticky until the user resets it.
        Manual => "manual",
    }
}

/// What makes a conversation unique within an account (spec §3.1).
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ConversationKey {
    /// One-to-one conversation with `peer`.
    Direct {
        /// The other person.
        peer: EmailAddress,
    },
    /// Multi-party thread identified by the Message-ID of its first message.
    Thread {
        /// Message-ID of the thread root (without angle brackets).
        root: String,
    },
}

/// Peer addresses and Message-IDs can identify people, so the value never
/// reaches logs (`docs/ENGINEERING.md` §2).
impl fmt::Debug for ConversationKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direct { .. } => f.write_str("Direct([redacted])"),
            Self::Thread { .. } => f.write_str("Thread([redacted])"),
        }
    }
}

impl ConversationKey {
    /// Stable name of the key kind, for storage.
    #[must_use]
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::Direct { .. } => "direct",
            Self::Thread { .. } => "thread",
        }
    }

    /// The key value: the peer address or the thread root.
    #[must_use]
    pub fn value(&self) -> &str {
        match self {
            Self::Direct { peer } => peer.as_str(),
            Self::Thread { root } => root,
        }
    }

    /// Rebuilds a key from [`Self::kind_str`] and [`Self::value`].
    #[must_use]
    pub fn from_parts(kind: &str, value: &str) -> Option<Self> {
        match kind {
            "direct" => EmailAddress::parse(value)
                .ok()
                .map(|peer| Self::Direct { peer }),
            "thread" => Some(Self::Thread {
                root: value.to_owned(),
            }),
            _ => None,
        }
    }
}

/// Counters the automatic category is computed from (spec §3.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConversationStats {
    /// Number of stored messages.
    pub message_count: u32,
    /// Whether any message is of kind `Direct`.
    pub has_direct: bool,
    /// Whether the user has sent any message in this conversation.
    pub user_sent: bool,
}

/// A chat (with one person) or a thread (several people).
#[derive(Clone, PartialEq, Eq)]
pub struct Conversation {
    /// Identifier.
    pub id: ConversationId,
    /// Owning account.
    pub account_id: AccountId,
    /// Unique key within the account.
    pub key: ConversationKey,
    /// Peer name or thread subject; `None` lets the UI show a fallback.
    pub title: Option<String>,
    /// Current category.
    pub category: Category,
    /// Whether the category was chosen by the user.
    pub category_source: CategorySource,
    /// Hidden from the main lists (local only, spec §2.3).
    pub archived: bool,
    /// When Pulse created the conversation.
    pub created_at: Timestamp,
    /// Date of the newest message.
    pub last_message_at: Option<Timestamp>,
    /// Unread incoming messages.
    pub unread_count: u32,
    /// Counters for the category rules.
    pub stats: ConversationStats,
}

impl fmt::Debug for Conversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conversation")
            .field("id", &self.id)
            .field("category", &self.category)
            .field("category_source", &self.category_source)
            .field("archived", &self.archived)
            .field("unread_count", &self.unread_count)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_roundtrips_through_parts() {
        let direct = ConversationKey::Direct {
            peer: EmailAddress::parse("anna@pulse.example").unwrap(),
        };
        let thread = ConversationKey::Thread {
            root: "root@pulse.example".into(),
        };
        for key in [direct, thread] {
            assert_eq!(
                ConversationKey::from_parts(key.kind_str(), key.value()),
                Some(key)
            );
        }
        assert_eq!(ConversationKey::from_parts("group", "x"), None);
    }

    #[test]
    fn key_debug_hides_the_value() {
        let direct = ConversationKey::Direct {
            peer: EmailAddress::parse("anna@pulse.example").unwrap(),
        };
        let thread = ConversationKey::Thread {
            root: "root@pulse.example".into(),
        };
        assert_eq!(format!("{direct:?}"), "Direct([redacted])");
        assert_eq!(format!("{thread:?}"), "Thread([redacted])");
    }
}
