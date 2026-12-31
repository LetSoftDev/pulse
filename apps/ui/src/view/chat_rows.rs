//! A chat-list row as the list shows it.

use jiff::tz::TimeZone;
use pulse_core::model::{BookPhoto, Direction, MessageStatus, PeopleBook, Reminder};
use pulse_core::views::{ChatListItem, LastReaction};
use pulse_core::{ConversationId, EmailAddress, Timestamp};

use crate::i18n::Strings;
use crate::view::format::{list_time, moment};

/// The color of an avatar; stable per conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvatarTone {
    /// The accent color.
    Accent,
    /// Ink (black in light, white in dark).
    Ink,
    /// The soft surface with an ink letter.
    Soft,
}

impl AvatarTone {
    /// The CSS class suffix.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::Accent => "accent",
            Self::Ink => "ink",
            Self::Soft => "soft",
        }
    }
}

/// How the preview line reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewTone {
    /// Ink: a row with unread messages.
    Normal,
    /// Muted: read rows, the user's own messages, empty chats.
    Muted,
    /// Danger: a send that failed or whose result is unknown.
    Danger,
}

/// The unread badge: the count and its spoken label ("2 new").
#[derive(Clone, PartialEq, Eq)]
pub struct UnreadBadge {
    /// The number shown.
    pub count: String,
    /// The `aria-label`.
    pub label: String,
}

/// One row of the chat list. No `Debug`: it holds the title and preview.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatRowView {
    /// The conversation.
    pub id: ConversationId,
    /// The title (the subject, or the "no subject" word).
    pub title: String,
    /// The peer's addresses, unless the title says it; `None` for a thread. The
    /// title is a name the peer chose: this says who it really is.
    pub address: Option<String>,
    /// The avatar letter.
    pub initial: String,
    /// The avatar color.
    pub tone: AvatarTone,
    /// The photo in its place, from the user's address book.
    pub photo: Option<BookPhoto>,
    /// The time of the last message (empty for an empty chat), or until
    /// when the chat is put away.
    pub time: String,
    /// What is special about it: somebody writes from a new address under a
    /// known name, or why it stands above newer chats: its reminder came.
    pub tag: Option<&'static str>,
    /// The preview line.
    pub preview: String,
    /// How the preview reads.
    pub preview_tone: PreviewTone,
    /// The unread badge, if any.
    pub unread: Option<UnreadBadge>,
    /// Listed before the others (a pin says why).
    pub pinned: bool,
    /// Without notices (a crossed bell, and the badge is grey).
    pub muted: bool,
    /// A chat with a blocked person: the mark says so, and there is no
    /// composer.
    pub blocked: bool,
}

/// Every address of the person the chat is with, the main one first; none for
/// a thread.
fn addresses(item: &ChatListItem) -> impl Iterator<Item = &EmailAddress> {
    item.peer.iter().chain(&item.joined)
}

/// What `item` is called: the name of the person in the `book`, else the name
/// from mail or the subject; `None` without any.
#[must_use]
pub fn title_of(item: &ChatListItem, book: &PeopleBook) -> Option<String> {
    let title = item.title.as_deref().map(str::trim);
    let title = title.filter(|title| !title.is_empty());
    let name = item.peer.as_ref().and_then(|peer| book.name(peer));
    name.or(title).map(str::to_owned)
}

/// The row of `item`, with the names of `book`.
#[must_use]
pub fn row(
    item: &ChatListItem,
    book: &PeopleBook,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> ChatRowView {
    let title = title_of(item, book).unwrap_or_else(|| s.no_subject.to_owned());
    let address: Vec<_> = addresses(item).map(EmailAddress::as_str).collect();
    let address = (!address.is_empty()).then(|| address.join(", "));
    let unread = (item.unread_count > 0).then(|| UnreadBadge {
        count: item.unread_count.to_string(),
        label: (s.unread)(item.unread_count),
    });
    let (preview, preview_tone) = preview(item, s);
    ChatRowView {
        id: item.conversation_id,
        address: address.filter(|address| *address != title),
        initial: initial(&title),
        tone: tone_of(item.conversation_id),
        photo: item
            .peer
            .as_ref()
            .and_then(|peer| book.photo(peer))
            .cloned(),
        time: time(item, now, tz, s),
        tag: new_address(item, s).or_else(|| reminder(item, s)),
        preview,
        preview_tone,
        title,
        unread,
        pinned: item.pinned,
        muted: item.muted,
        blocked: item.blocked,
    }
}

/// The time of the last message; for a chat put away, when it comes back.
fn time(item: &ChatListItem, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    match (item.remind_at, item.last_message_at) {
        (Some(at), _) if item.archived => (s.remind_until)(&moment(at, now, tz, s)),
        (_, Some(at)) => list_time(at, now, tz, s),
        (_, None) => String::new(),
    }
}

/// The mark of a chat with somebody who writes from a new address under the
/// name of a person the user knows (ADR 0039).
pub(super) fn new_address(item: &ChatListItem, s: &Strings) -> Option<&'static str> {
    item.namesake.as_ref().map(|_| s.new_address)
}

/// The mark of a chat whose reminder came: nobody answered the user's last
/// message, or just that.
fn reminder(item: &ChatListItem, s: &Strings) -> Option<&'static str> {
    let at = item.remind_at.filter(|_| !item.archived)?;
    // A reaction is no answer.
    let last = item.last_status.zip(item.last_written_at);
    if last.is_some_and(|(status, date)| Reminder::finds_no_reply(at, status, date)) {
        Some(s.no_reply)
    } else {
        Some(s.reminder)
    }
}

fn preview(item: &ChatListItem, s: &Strings) -> (String, PreviewTone) {
    match item.last_status {
        Some(MessageStatus::Failed) => return (s.not_sent.to_owned(), PreviewTone::Danger),
        Some(MessageStatus::Uncertain) => {
            return (s.status_unknown.to_owned(), PreviewTone::Danger);
        }
        _ => {}
    }
    if let Some(reaction) = &item.last_reaction {
        return reaction_preview(reaction, item.unread_count > 0, s);
    }
    let Some(text) = item.preview.as_deref() else {
        return (s.no_messages.to_owned(), PreviewTone::Muted);
    };
    let locked = item.last_encryption.is_some_and(|last| !last.is_read());
    let text = if locked { s.encrypted_message } else { text };
    if item.last_direction == Some(Direction::Outgoing) {
        (format!("{}{text}", s.you_prefix), PreviewTone::Muted)
    } else if item.unread_count > 0 {
        (text.to_owned(), PreviewTone::Normal)
    } else {
        (text.to_owned(), PreviewTone::Muted)
    }
}

/// `👍 on “See you on Friday”`.
fn reaction_preview(reaction: &LastReaction, unread: bool, s: &Strings) -> (String, PreviewTone) {
    let text = match reaction.on.as_str() {
        "" => reaction.emoji.clone(),
        on => (s.reaction_on)(&reaction.emoji, on),
    };
    match (reaction.direction, reaction.status) {
        (_, MessageStatus::Failed) => ((s.reaction_not_sent)(&reaction.emoji), PreviewTone::Danger),
        (_, MessageStatus::Uncertain) => {
            ((s.reaction_unknown)(&reaction.emoji), PreviewTone::Danger)
        }
        (Direction::Outgoing, _) => (format!("{}{text}", s.you_prefix), PreviewTone::Muted),
        (Direction::Incoming, _) if unread => (text, PreviewTone::Normal),
        (Direction::Incoming, _) => (text, PreviewTone::Muted),
    }
}

/// The first letter or digit of `title`, upper-cased; `?` if it has none.
#[must_use]
pub fn initial(title: &str) -> String {
    title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}

/// A tone that stays the same for a conversation across runs.
#[must_use]
pub fn tone_of(id: ConversationId) -> AvatarTone {
    tone_for(&id.to_string())
}

/// A tone that stays the same for `key` (FNV-1a over its bytes): a
/// conversation's id, a person's address.
#[must_use]
pub fn tone_for(key: &str) -> AvatarTone {
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    match hash % 3 {
        0 => AvatarTone::Accent,
        1 => AvatarTone::Ink,
        _ => AvatarTone::Soft,
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::AccountId;
    use pulse_core::model::Category;

    use super::*;
    use crate::i18n::{EN, RU};
    use crate::preview::address_book::book;
    use crate::preview::fixtures::{NOW, address};

    fn item() -> ChatListItem {
        ChatListItem {
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            title: Some("Lunch".into()),
            peer: None,
            joined: Vec::new(),
            blocked: false,
            namesake: None,
            category: Category::Chat,
            last_message_at: Some(Timestamp::from_millis(0)),
            unread_count: 0,
            preview: Some("See you".into()),
            last_direction: Some(Direction::Incoming),
            last_status: Some(MessageStatus::Received),
            last_encryption: None,
            last_written_at: Some(Timestamp::from_millis(0)),
            last_reaction: None,
            archived: false,
            pinned: false,
            muted: false,
            remind_at: None,
            manual_category: false,
        }
    }

    fn render(item: &ChatListItem) -> ChatRowView {
        row(
            item,
            &PeopleBook::default(),
            Timestamp::from_millis(60_000),
            &TimeZone::UTC,
            &EN,
        )
    }

    /// Two people may call themselves the same (audit 2026-12-23, item 2).
    #[test]
    fn a_chat_shows_the_address_behind_the_name() {
        let shown = |title: &str| {
            let mut item = item();
            item.title = Some(title.to_owned());
            item.peer = pulse_core::EmailAddress::parse("anna@pulse.example").ok();
            row(
                &item,
                &PeopleBook::default(),
                Timestamp::from_millis(0),
                &TimeZone::UTC,
                &EN,
            )
            .address
        };
        assert_eq!(shown("Your bank").as_deref(), Some("anna@pulse.example"));
        assert_eq!(shown("anna@pulse.example"), None, "the title says it");
        let mut joined = item();
        joined.peer = pulse_core::EmailAddress::parse("anna@pulse.example").ok();
        joined.joined = pulse_core::EmailAddress::parse("anna@home.example")
            .into_iter()
            .collect();
        let joined = row(
            &joined,
            &PeopleBook::default(),
            Timestamp::from_millis(0),
            &TimeZone::UTC,
            &EN,
        );
        assert_eq!(
            joined.address.as_deref(),
            Some("anna@pulse.example, anna@home.example")
        );
        let thread = row(
            &item(),
            &PeopleBook::default(),
            Timestamp::from_millis(0),
            &TimeZone::UTC,
            &EN,
        );
        assert_eq!(thread.address, None);
    }

    /// The address stays: the name is the user's, the mail may not be.
    #[test]
    fn a_person_has_the_name_and_photo_of_the_address_book() {
        let book = book();
        let shown = |peer: &str| {
            let mut item = item();
            item.title = Some("A. Weber".into());
            item.peer = Some(address(peer));
            row(&item, &book, NOW, &TimeZone::UTC, &EN)
        };
        let anna = shown("anna@pulse.example");
        assert_eq!((anna.title.as_str(), anna.initial.as_str()), ("Mum", "M"));
        assert_eq!(anna.address.as_deref(), Some("anna@pulse.example"));
        assert!(anna.photo.is_some());
        // The same name from another address is another person.
        let forged = shown("anna@other.example");
        assert_eq!(forged.title, "A. Weber");
        assert!(forged.photo.is_none());
    }

    #[test]
    fn a_chat_put_away_says_until_when_and_a_returned_one_why() {
        let mut item = item();
        item.remind_at = Some(Timestamp::from_millis(2 * 86_400_000));
        item.archived = true;
        assert_eq!(render(&item).time, "until 3 Jan, 00:00");
        assert_eq!(render(&item).tag, None);
        item.archived = false;
        assert_eq!(render(&item).time, "00:00");
        assert_eq!(render(&item).tag, Some("Reminder"));
        item.last_direction = Some(Direction::Outgoing);
        item.last_status = Some(MessageStatus::Failed);
        assert_eq!(render(&item).tag, Some("Reminder"), "never went out");
        item.last_status = Some(MessageStatus::Sent);
        assert_eq!(render(&item).tag, Some("No reply"));
        item.last_message_at = Some(Timestamp::from_millis(3 * 86_400_000));
        assert_eq!(render(&item).tag, Some("No reply"), "only a reaction");
        item.remind_at = item.last_written_at;
        assert_eq!(render(&item).tag, Some("Reminder"), "sent just then");
        item.remind_at = None;
        assert_eq!(render(&item).tag, None);
        item.namesake = Some(address("anna@pulse.example"));
        assert_eq!(render(&item).tag, Some("New address"));
    }

    #[test]
    fn outgoing_previews_say_you() {
        let mut item = item();
        item.last_direction = Some(Direction::Outgoing);
        item.last_status = Some(MessageStatus::Sent);
        let row = render(&item);
        assert_eq!(row.preview, "You: See you");
        assert_eq!(row.preview_tone, PreviewTone::Muted);
        assert_eq!(row.time, "00:00");
    }

    #[test]
    fn a_reaction_says_what_it_is_on() {
        let mut item = item();
        let mut shown = |direction, status, on: &str| {
            item.last_reaction = Some(LastReaction {
                emoji: "👍".into(),
                on: on.into(),
                direction,
                status,
            });
            let row = render(&item);
            (row.preview, row.preview_tone)
        };
        let (theirs, own) = (Direction::Incoming, Direction::Outgoing);
        assert_eq!(
            shown(theirs, MessageStatus::Received, "See you"),
            ("👍 on “See you”".into(), PreviewTone::Muted)
        );
        // On a photo without a word.
        assert_eq!(shown(theirs, MessageStatus::Received, "").0, "👍");
        assert_eq!(
            shown(own, MessageStatus::Sending, "See you").0,
            "You: 👍 on “See you”"
        );
        assert_eq!(
            shown(own, MessageStatus::Failed, "See you"),
            ("👍 not sent".into(), PreviewTone::Danger)
        );
    }

    #[test]
    fn failed_and_uncertain_rows_say_so() {
        let mut item = item();
        item.last_direction = Some(Direction::Outgoing);
        item.last_status = Some(MessageStatus::Failed);
        assert_eq!(render(&item).preview, "Not sent");
        assert_eq!(render(&item).preview_tone, PreviewTone::Danger);
        item.last_status = Some(MessageStatus::Uncertain);
        assert_eq!(render(&item).preview, "Status unknown");
        assert_eq!(render(&item).preview_tone, PreviewTone::Danger);
    }

    #[test]
    fn unread_rows_carry_a_badge_and_ink_preview() {
        let mut item = item();
        assert!(render(&item).unread.is_none());
        assert_eq!(render(&item).preview_tone, PreviewTone::Muted);
        item.unread_count = 2;
        let row = render(&item);
        let badge = row.unread.unwrap_or_else(|| panic!("a badge"));
        assert_eq!((badge.count.as_str(), badge.label.as_str()), ("2", "2 new"));
        assert_eq!(row.preview_tone, PreviewTone::Normal);
    }

    #[test]
    fn empty_conversations() {
        let mut item = item();
        item.preview = None;
        item.last_direction = None;
        item.last_status = None;
        item.last_message_at = None;
        item.title = Some("  ".into());
        let row = row(
            &item,
            &PeopleBook::default(),
            Timestamp::from_millis(0),
            &TimeZone::UTC,
            &RU,
        );
        assert_eq!(row.preview, "Сообщений пока нет");
        assert_eq!(row.title, "Без темы");
        assert_eq!(row.time, "");
    }

    #[test]
    fn initials_skip_punctuation_and_handle_cyrillic() {
        assert_eq!(initial("«Ёлка»"), "Ё");
        assert_eq!(initial("lunch"), "L");
        assert_eq!(initial("2026 plan"), "2");
        assert_eq!(initial("…"), "?");
        assert_eq!(initial("ßtraße"), "SS");
    }

    #[test]
    fn tones_are_stable_per_conversation() {
        let id = ConversationId::new();
        assert_eq!(tone_of(id), tone_of(id));
        let parsed: ConversationId = id.to_string().parse().unwrap_or_else(|_| panic!());
        assert_eq!(tone_of(parsed), tone_of(id));
        let tones: std::collections::HashSet<_> = (0..60)
            .map(|_| tone_of(ConversationId::new()).class())
            .collect();
        assert_eq!(tones.len(), 3, "all three tones occur");
    }
}
