//! Search inside a chat (plan U42): the hits as the list under the search
//! field shows them.

use jiff::tz::TimeZone;
use pulse_core::ports::SearchHit;
use pulse_core::{MessageId, Timestamp};

use crate::i18n::Strings;
use crate::view::format::list_time;
use crate::view::search::hit_text;

/// The search inside the open chat, as the pane shows it. No `Debug`: it
/// holds what the user typed and mail text.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ChatSearchView {
    /// What the user typed.
    pub text: String,
    /// Only starred messages are looked for.
    pub starred: bool,
    /// The hits, newest first.
    pub hits: Vec<HitRow>,
    /// The search ran and found nothing.
    pub no_results: bool,
    /// Each change moves the keyboard focus to the field.
    pub focus: u64,
}

/// The message a chat scrolls to and marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlight {
    /// The message.
    pub message: MessageId,
    /// Differs each time a message is chosen: choosing the same one again
    /// scrolls to it again.
    pub turn: u64,
}

/// One hit under the search field. No `Debug`: it holds mail text.
#[derive(Clone, PartialEq, Eq)]
pub struct HitRow {
    /// The message found.
    pub id: MessageId,
    /// Text around the match, on one line; untrusted, shown as text.
    pub snippet: String,
    /// When the message was written, as on a chat-list row.
    pub date: String,
}

/// What the user does with the search inside a chat. No `Debug`: `Text`
/// holds what the user typed.
#[derive(Clone, PartialEq, Eq)]
pub enum ChatSearchEvent {
    /// The header's search button: show the field.
    Open,
    /// The field's text changed.
    Text(String),
    /// Look for starred messages only, or for all.
    Starred(bool),
    /// A hit was chosen: show that message.
    Choose(MessageId),
    /// Close the search and drop the highlight.
    Close,
}

/// The hits as rows, in the order the core gave them.
#[must_use]
pub fn hit_rows(hits: &[SearchHit], now: Timestamp, tz: &TimeZone, s: &Strings) -> Vec<HitRow> {
    hits.iter()
        .map(|hit| HitRow {
            id: hit.message_id,
            snippet: hit_text(hit, s),
            date: list_time(hit.date, now, tz, s),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use pulse_core::{AccountId, ConversationId};

    use super::*;
    use crate::i18n::EN;
    use crate::preview::fixtures::{at, zone};

    fn hit(snippet: &str, date: Timestamp) -> SearchHit {
        SearchHit {
            message_id: MessageId::new(),
            conversation_id: ConversationId::new(),
            account_id: AccountId::new(),
            snippet: snippet.to_owned(),
            date,
        }
    }

    #[test]
    fn hits_show_snippet_and_date() {
        let today = hit("Lunch  at\nnoon?", at(0, 12, 5));
        let monday = hit("Lunch on Monday", at(-2, 9, 0));
        let rows = hit_rows(&[today.clone(), monday], at(0, 14, 55), &zone(), &EN);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, today.message_id);
        assert_eq!(rows[0].snippet, "Lunch at noon?");
        assert_eq!(rows[0].date, "12:05");
        assert_eq!(rows[1].snippet, "Lunch on Monday");
        assert_eq!(rows[1].date, "Mon");
        let photo = hit_rows(&[hit("", at(0, 9, 0))], at(0, 14, 55), &zone(), &EN);
        assert_eq!(photo[0].snippet, EN.found_no_text);
    }
}
