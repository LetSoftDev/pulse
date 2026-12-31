//! Conversations: the chats and threads shown in the chat list (spec §3.1).

use std::fmt;

use crate::model::{Direction, Lock, MessageKind, Reminder};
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
    /// When it comes back, or came back (then it is not archived).
    pub reminder: Option<Reminder>,
    /// Whether its mail goes out encrypted: what the user chose, or closed
    /// by the first encrypted message.
    pub lock: Option<Lock>,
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
            reminder: None,
            lock: None,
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
        self.come_back_for(direction, date);
        self.count_message(direction, kind, seen, date);
    }

    /// [`Self::record_message`] for a reaction: it moves the conversation up
    /// its list, but is nothing to read, and no answer to wait for.
    pub fn record_reaction(&mut self, direction: Direction, kind: MessageKind, date: Timestamp) {
        self.count_message(direction, kind, true, date);
    }

    /// The part of [`Self::record_message`] that never brings the
    /// conversation back.
    pub(super) fn count_message(
        &mut self,
        direction: Direction,
        kind: MessageKind,
        seen: bool,
        date: Timestamp,
    ) {
        self.stats.record(direction, kind);
        if direction == Direction::Incoming && !seen {
            self.unread_count = self.unread_count.saturating_add(1);
        }
        self.last_message_at = Some(self.last_message_at.map_or(date, |last| last.max(date)));
        self.recompute_category();
    }

    /// An incoming message brings the conversation back from the archive.
    /// With a reminder only news does, and it ends the reminder. Called
    /// before `last_message_at` takes the message in.
    fn come_back_for(&mut self, direction: Direction, date: Timestamp) {
        let incoming = direction == Direction::Incoming;
        let news = match self.reminder {
            None => incoming,
            // Newer than what the user saw when asking, read or not. Older
            // mail is history that sync still loads.
            Some(reminder) if incoming => {
                date > reminder.set_at || self.last_message_at.is_some_and(|last| date > last)
            }
            // The user's own message changes nothing while the chat waits:
            // it is what they wait to be answered.
            Some(reminder) => reminder.came_at.is_some() && date > reminder.at,
        };
        if news {
            self.archived = false;
            self.reminder = None;
        }
    }

    /// The user's message written earlier for `date` (*Send later*) went
    /// out: for a reminder that is as if it had been written then.
    pub fn scheduled_message_sent(&mut self, date: Timestamp) {
        self.come_back_for(Direction::Outgoing, date);
    }

    /// Puts the conversation in the archive until `reminder.at`
    /// ([`Self::bring_back`]).
    pub fn set_reminder(&mut self, reminder: Reminder) {
        self.set_archived(true);
        self.reminder = Some(reminder);
    }

    /// The reminder's time has come: back in the list at `now`, still marked
    /// by it.
    pub fn bring_back(&mut self, now: Timestamp) {
        self.archived = false;
        if let Some(reminder) = &mut self.reminder {
            reminder.came_at = Some(now);
        }
    }

    /// Archives or brings back by hand, which ends a reminder; an archived
    /// conversation is not pinned.
    pub fn set_archived(&mut self, archived: bool) {
        self.archived = archived;
        self.pinned &= !archived;
        self.reminder = None;
    }

    /// Pins or unpins; pinning brings it back from the archive.
    pub fn set_pinned(&mut self, pinned: bool) {
        self.pinned = pinned;
        if pinned && self.archived {
            self.set_archived(false);
            self.pinned = true;
        }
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
    /// when the peer has one. Another address joined to it (ADR 0036) names
    /// nothing.
    pub fn update_title_from_peer(&mut self, peer: &Mailbox) {
        if self.key.peer() == Some(&peer.address)
            && let Some(name) = &peer.name
        {
            self.title = Some(name.clone());
        }
    }

    pub(super) fn recompute_category(&mut self) {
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
            .field("reminder", &self.reminder)
            .field("lock", &self.lock)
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

    fn reminded(set_at: i64, at: i64) -> Conversation {
        let mut chat = direct("anna@pulse.example");
        chat.set_pinned(true);
        chat.last_message_at = Some(Timestamp::from_millis(600));
        let millis = Timestamp::from_millis;
        chat.set_reminder(Reminder::new(millis(at), millis(set_at)));
        assert!(chat.archived && !chat.pinned);
        chat
    }

    /// Whether the message leaves the reminder set.
    fn stays(chat: &Conversation, direction: Direction, seen: bool, date: i64) -> bool {
        let mut chat = chat.clone();
        let before = chat.archived;
        let date = Timestamp::from_millis(date);
        chat.record_message(direction, MessageKind::Direct, seen, date);
        assert_eq!(chat.archived, before && chat.reminder.is_some());
        chat.reminder.is_some()
    }

    #[test]
    fn news_ends_a_waiting_reminder() {
        let chat = reminded(1_000, 5_000);
        let (incoming, outgoing) = (Direction::Incoming, Direction::Outgoing);
        assert!(!stays(&chat, incoming, false, 2_000), "a reply");
        assert!(!stays(&chat, incoming, true, 2_000), "read elsewhere");
        assert!(!stays(&chat, incoming, false, 700), "it took a while");
        for seen in [false, true] {
            assert!(stays(&chat, incoming, seen, 500), "history still loading");
        }
        assert!(stays(&chat, outgoing, true, 2_000), "waiting for an answer");
    }

    #[test]
    fn a_reminder_that_came_marks_the_chat_until_something_happens() {
        let mut chat = reminded(1_000, 5_000);
        chat.bring_back(Timestamp::from_millis(9_000));
        let came_at = chat.reminder.unwrap().came_at;
        assert_eq!(came_at, Some(Timestamp::from_millis(9_000)));
        assert!(!chat.archived);
        let (incoming, outgoing) = (Direction::Incoming, Direction::Outgoing);
        assert!(!stays(&chat, incoming, false, 6_000));
        assert!(!stays(&chat, incoming, true, 2_000), "answered before it");
        assert!(stays(&chat, incoming, false, 500), "history still loading");
        assert!(!stays(&chat, outgoing, true, 6_000), "the user answered");
        assert!(stays(&chat, outgoing, true, 2_000), "loaded late");
        chat.set_pinned(true);
        assert!(chat.reminder.is_some(), "pinning says nothing about it");
    }

    #[test]
    fn archiving_unarchiving_and_pinning_end_a_waiting_reminder() {
        for change in [
            |chat: &mut Conversation| chat.set_archived(true),
            |chat: &mut Conversation| chat.set_archived(false),
            |chat: &mut Conversation| chat.set_pinned(true),
        ] {
            let mut chat = reminded(1_000, 5_000);
            change(&mut chat);
            assert_eq!(chat.reminder, None);
        }
    }
}
