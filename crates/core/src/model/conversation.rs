//! Conversations: the chats and threads shown in the chat list (spec §3.1).

use std::fmt;

use crate::model::{Direction, MessageKind};
// Rules are pure functions over model types; the model only calls them to
// recompute the automatic category, so this mutual reference is intentional.
use crate::rules::auto_category;
use crate::{AccountId, ConversationId, EmailAddress, Mailbox, Timestamp};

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

    /// The other person of a direct conversation.
    #[must_use]
    pub const fn peer(&self) -> Option<&EmailAddress> {
        match self {
            Self::Direct { peer } => Some(peer),
            Self::Thread { .. } => None,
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

impl ConversationStats {
    /// Whether there is nothing but automatic mail in it.
    #[must_use]
    pub const fn only_bulk(&self) -> bool {
        self.message_count > 0 && !self.has_direct && !self.user_sent
    }

    /// Counts one newly stored message.
    pub fn record(&mut self, direction: Direction, kind: MessageKind) {
        self.message_count = self.message_count.saturating_add(1);
        self.has_direct |= kind == MessageKind::Direct;
        self.user_sent |= direction == Direction::Outgoing;
    }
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
    /// Listed before the others of its category; never while archived.
    pub pinned: bool,
    /// New mail in it shows no notices.
    pub muted: bool,
    /// When Pulse created the conversation.
    pub created_at: Timestamp,
    /// Date of the newest message.
    pub last_message_at: Option<Timestamp>,
    /// Unread incoming messages.
    pub unread_count: u32,
    /// Counters for the category rules.
    pub stats: ConversationStats,
}

impl Conversation {
    /// Whether a program is at the other end: all the mail is automatic,
    /// and the user has not moved the conversation to Chats.
    #[must_use]
    pub fn is_with_a_service(&self) -> bool {
        self.stats.only_bulk() && self.category != Category::Chat
    }

    /// A new, empty conversation with an automatic category.
    #[must_use]
    pub fn new(
        account_id: AccountId,
        key: ConversationKey,
        title: Option<String>,
        now: Timestamp,
    ) -> Self {
        let stats = ConversationStats::default();
        Self {
            id: ConversationId::new(),
            account_id,
            category: auto_category(&key, &stats),
            key,
            title,
            category_source: CategorySource::Auto,
            archived: false,
            pinned: false,
            muted: false,
            created_at: now,
            last_message_at: None,
            unread_count: 0,
            stats,
        }
    }

    /// Updates counters, unread state, archive state and the automatic
    /// category for one newly stored message (spec §2.3, §3.1).
    pub fn record_message(
        &mut self,
        direction: Direction,
        kind: MessageKind,
        seen: bool,
        date: Timestamp,
    ) {
        self.stats.record(direction, kind);
        if direction == Direction::Incoming {
            if !seen {
                self.unread_count = self.unread_count.saturating_add(1);
            }
            self.archived = false;
        }
        self.last_message_at = Some(self.last_message_at.map_or(date, |last| last.max(date)));
        self.recompute_category();
    }

    /// Archives or brings back; an archived conversation is not pinned.
    pub fn set_archived(&mut self, archived: bool) {
        self.archived = archived;
        self.pinned &= !archived;
    }

    /// Pins or unpins; pinning brings it back from the archive.
    pub fn set_pinned(&mut self, pinned: bool) {
        self.pinned = pinned;
        self.archived &= !pinned;
    }

    /// `Some` keeps a category chosen by the user; `None` returns to the
    /// automatic category.
    pub fn set_manual_category(&mut self, category: Option<Category>) {
        match category {
            Some(category) => {
                self.category = category;
                self.category_source = CategorySource::Manual;
            }
            None => {
                self.category_source = CategorySource::Auto;
                self.recompute_category();
            }
        }
    }

    /// Uses the peer's display name as the title of a direct conversation
    /// when the peer has one.
    pub fn update_title_from_peer(&mut self, peer: &Mailbox) {
        if let (ConversationKey::Direct { .. }, Some(name)) = (&self.key, &peer.name) {
            self.title = Some(name.clone());
        }
    }

    fn recompute_category(&mut self) {
        if self.category_source == CategorySource::Auto {
            self.category = auto_category(&self.key, &self.stats);
        }
    }
}

impl fmt::Debug for Conversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conversation")
            .field("id", &self.id)
            .field("category", &self.category)
            .field("category_source", &self.category_source)
            .field("archived", &self.archived)
            .field("pinned", &self.pinned)
            .field("muted", &self.muted)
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

    fn direct(peer: &str) -> Conversation {
        let key = ConversationKey::Direct {
            peer: EmailAddress::parse(peer).unwrap(),
        };
        Conversation::new(
            AccountId::new(),
            key,
            Some(peer.into()),
            Timestamp::from_millis(5),
        )
    }

    #[test]
    fn new_direct_conversation_is_a_chat() {
        let conversation = direct("anna@pulse.example");
        assert_eq!(conversation.category, Category::Chat);
        assert_eq!(conversation.category_source, CategorySource::Auto);
        assert_eq!(conversation.last_message_at, None);
    }

    #[test]
    fn bulk_only_becomes_newsletter_and_a_reply_makes_it_a_chat() {
        let mut conversation = direct("news@shop.example");
        conversation.record_message(
            Direction::Incoming,
            MessageKind::Bulk,
            false,
            Timestamp::from_millis(10),
        );
        assert_eq!(conversation.category, Category::Newsletter);
        assert_eq!(conversation.unread_count, 1);
        conversation.record_message(
            Direction::Outgoing,
            MessageKind::Direct,
            true,
            Timestamp::from_millis(20),
        );
        assert_eq!(conversation.category, Category::Chat);
        assert_eq!(
            conversation.last_message_at,
            Some(Timestamp::from_millis(20))
        );
    }

    #[test]
    fn older_messages_do_not_move_last_message_at_back() {
        let mut conversation = direct("anna@pulse.example");
        conversation.record_message(
            Direction::Incoming,
            MessageKind::Direct,
            true,
            Timestamp::from_millis(20),
        );
        conversation.record_message(
            Direction::Incoming,
            MessageKind::Direct,
            true,
            Timestamp::from_millis(10),
        );
        assert_eq!(
            conversation.last_message_at,
            Some(Timestamp::from_millis(20))
        );
        assert_eq!(conversation.unread_count, 0);
    }

    #[test]
    fn manual_category_is_sticky_until_reset() {
        let mut conversation = direct("news@shop.example");
        conversation.set_manual_category(Some(Category::Chat));
        conversation.record_message(
            Direction::Incoming,
            MessageKind::Bulk,
            false,
            Timestamp::from_millis(10),
        );
        assert_eq!(conversation.category, Category::Chat);
        conversation.set_manual_category(None);
        assert_eq!(conversation.category, Category::Newsletter);
        assert_eq!(conversation.category_source, CategorySource::Auto);
    }

    #[test]
    fn a_conversation_is_never_both_pinned_and_archived() {
        let mut conversation = direct("anna@pulse.example");
        conversation.set_pinned(true);
        conversation.set_archived(true);
        assert!(conversation.archived && !conversation.pinned);
        conversation.set_archived(false);
        assert!(!conversation.pinned, "unarchiving does not pin again");
        conversation.set_archived(true);
        conversation.set_pinned(true);
        assert!(conversation.pinned && !conversation.archived);
    }

    #[test]
    fn incoming_mail_unarchives() {
        let mut conversation = direct("anna@pulse.example");
        conversation.archived = true;
        conversation.record_message(
            Direction::Outgoing,
            MessageKind::Direct,
            true,
            Timestamp::from_millis(10),
        );
        assert!(conversation.archived, "own messages keep it archived");
        conversation.record_message(
            Direction::Incoming,
            MessageKind::Direct,
            false,
            Timestamp::from_millis(11),
        );
        assert!(!conversation.archived);
    }

    #[test]
    fn peer_name_updates_direct_titles_only() {
        let mut conversation = direct("anna@pulse.example");
        let anna = Mailbox::new(
            EmailAddress::parse("anna@pulse.example").unwrap(),
            Some("Anna Nowak".into()),
        );
        conversation.update_title_from_peer(&anna);
        assert_eq!(conversation.title.as_deref(), Some("Anna Nowak"));
        let nameless = Mailbox::new(EmailAddress::parse("anna@pulse.example").unwrap(), None);
        conversation.update_title_from_peer(&nameless);
        assert_eq!(conversation.title.as_deref(), Some("Anna Nowak"));
    }
}
