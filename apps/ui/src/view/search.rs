//! Search over every chat: how a chat that was found looks in the list.

use jiff::tz::TimeZone;
use pulse_core::Timestamp;
use pulse_core::model::PeopleBook;
use pulse_core::ports::SearchHit;
use pulse_core::views::ChatListItem;

use crate::i18n::Strings;
use crate::view::chat_rows::{ChatRowView, PreviewTone, new_address, row};
use crate::view::format::list_time;

/// The row of `item`, found through `hit`: it shows the message that
/// matched and its time instead of the last one, and of the marks only the one
/// about a new address: the others explain a place among the other chats.
#[must_use]
pub fn found_row(
    item: &ChatListItem,
    hit: &SearchHit,
    book: &PeopleBook,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> ChatRowView {
    ChatRowView {
        time: list_time(hit.date, now, tz, s),
        tag: new_address(item, s),
        preview: hit_text(hit, s),
        preview_tone: PreviewTone::Muted,
        ..row(item, book, now, tz, s)
    }
}

/// What a list shows of a hit, on one line. A starred message may be nothing
/// but a photo.
#[must_use]
pub fn hit_text(hit: &SearchHit, s: &Strings) -> String {
    let text = one_line(&hit.snippet);
    if text.is_empty() {
        s.found_no_text.to_owned()
    } else {
        text
    }
}

/// A snippet without its line breaks.
fn one_line(snippet: &str) -> String {
    snippet.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use pulse_core::MessageId;
    use pulse_core::model::{Direction, MessageStatus};

    use super::*;
    use crate::i18n::EN;
    use crate::preview::fixtures::{address, at, item, zone};

    #[test]
    fn a_found_chat_shows_the_message_that_matched() {
        let failed = (Direction::Outgoing, MessageStatus::Failed);
        let mut item = item(1, "Anna", "Shall I say 10?", at(0, 14, 52), 0, failed);
        item.remind_at = Some(at(0, 9, 0));
        let hit = SearchHit {
            message_id: MessageId::new(),
            conversation_id: item.conversation_id,
            account_id: item.account_id,
            snippet: "…the\n  contract…".into(),
            date: at(-2, 9, 0),
        };
        let row = |item: &ChatListItem| {
            let book = PeopleBook::default();
            found_row(item, &hit, &book, at(0, 14, 55), &zone(), &EN)
        };
        item.namesake = Some(address("anna@work.example"));
        assert_eq!(row(&item).tag, Some("New address"));
        item.namesake = None;
        let row = row(&item);
        assert_eq!(row.preview, "…the contract…");
        assert_eq!(row.preview_tone, PreviewTone::Muted);
        assert_eq!(row.time, "Mon");
        assert_eq!(row.tag, None);
        assert_eq!(Some(row.title), item.title);
    }
}
