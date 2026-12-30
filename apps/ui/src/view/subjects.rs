//! The subject line of a chat: over the message where its people begin to
//! write about something else.

use std::collections::HashMap;

use pulse_core::MessageId;
use pulse_core::model::{Encryption, Message};
use pulse_core::rules::{opens_with_topic, same_topic, topic};
use pulse_core::views::MessageView;

use crate::view::timeline::TimelineItem;

/// Puts the subjects of `messages` between their bubbles in `items`: over
/// the first one, and wherever the subject changes. Not where the reader sees
/// it already: in the chat's `title`, or as the first line of the message.
///
/// While the chat's lock is closed (`locked`), only what was encrypted has a
/// say: anybody can write a message in the clear in another's name, and the
/// line would pass for a word of the encrypted chat.
pub fn fill(items: &mut Vec<TimelineItem>, messages: &[MessageView], title: &str, locked: bool) {
    let mut lines = changes(messages, title, locked);
    if lines.is_empty() {
        return;
    }
    let bubbles = std::mem::take(items);
    for item in bubbles {
        if let TimelineItem::Message(bubble) = &item
            && let Some(subject) = lines.remove(&bubble.id)
        {
            items.push(TimelineItem::Subject(subject));
        }
        items.push(item);
    }
}

/// The messages that get a line over them, with its text.
fn changes(messages: &[MessageView], title: &str, locked: bool) -> HashMap<MessageId, String> {
    let mut lines = HashMap::new();
    let mut current = topic(title);
    for message in messages.iter().map(|view| &view.message) {
        // Without a subject it goes on about the same.
        let Some(subject) = subject_of(message, locked) else {
            continue;
        };
        if current
            .as_deref()
            .is_some_and(|it| same_topic(it, &subject))
        {
            continue;
        }
        if !opens_with_topic(&message.body_text, &subject) {
            lines.insert(message.id, subject.clone());
        }
        current = Some(subject);
    }
    lines
}

/// What `message` is about. Unknown while it is encrypted and not read: the
/// subject others see is not the real one.
fn subject_of(message: &Message, locked: bool) -> Option<String> {
    let known = message.encryption.map_or(!locked, Encryption::is_read);
    message.subject.as_deref().filter(|_| known).and_then(topic)
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;
    use pulse_core::Timestamp;

    use super::*;
    use crate::i18n::EN;
    use crate::view::test_support::message;
    use crate::view::timeline::build;

    fn about(subject: Option<&str>) -> MessageView {
        let mut view = message("m@x.example", Timestamp::from_millis(0), false);
        view.message.subject = subject.map(str::to_owned);
        view
    }

    /// The timeline of a chat called `title`, as `Subject` texts and `-` for
    /// a bubble.
    fn shown(messages: &[MessageView], title: &str) -> Vec<String> {
        let now = Timestamp::from_millis(0);
        let mut items = build(messages, None, now, &TimeZone::UTC, &EN);
        fill(&mut items, messages, title, false);
        let lines = items.into_iter().filter_map(|item| match item {
            TimelineItem::Subject(subject) => Some(subject),
            TimelineItem::Message(_) => Some("-".to_owned()),
            TimelineItem::Day(_) | TimelineItem::New => None,
        });
        lines.collect()
    }

    #[test]
    fn a_line_stands_where_the_subject_changes() {
        let messages = [
            about(Some("Invoice")),
            about(Some("Re: invoice")),
            about(None),
            about(Some("Re: Invoice")),
            about(Some("Fwd: Meeting")),
            about(Some("Invoice")),
        ];
        assert_eq!(
            shown(&messages, "Anna"),
            [
                "Invoice", "-", "-", "-", "-", "Meeting", "-", "Invoice", "-"
            ]
        );
    }

    #[test]
    fn the_title_of_the_chat_is_not_repeated() {
        let messages = [
            about(Some("Re: Moving")),
            about(Some("Boxes")),
            about(Some("Moving")),
        ];
        assert_eq!(
            shown(&messages, "Moving"),
            ["-", "Boxes", "-", "Moving", "-"]
        );
    }

    #[test]
    fn a_subject_the_text_opens_with_is_not_repeated() {
        let mut first = about(Some("Lunch?"));
        first.message.body_text = "Lunch?\nAt one".into();
        let messages = [about(Some("Invoice")), first, about(Some("Re: Lunch?"))];
        assert_eq!(shown(&messages, "Anna"), ["Invoice", "-", "-", "-"]);
    }

    #[test]
    fn an_encrypted_message_shows_its_subject_once_read() {
        let mut view = about(Some("Budget"));
        for (encryption, lines) in [
            (Encryption::NoKey, vec!["-"]),
            (Encryption::NotLoaded, vec!["-"]),
            (Encryption::Damaged, vec!["-"]),
            (Encryption::Signed, vec!["Budget", "-"]),
        ] {
            view.message.encryption = Some(encryption);
            assert_eq!(shown(std::slice::from_ref(&view), "Anna"), lines);
        }
    }

    #[test]
    fn behind_a_closed_lock_only_encrypted_mail_has_a_say() {
        let encrypted = || {
            let mut view = about(Some("Budget"));
            view.message.encryption = Some(Encryption::Signed);
            view
        };
        let messages = [encrypted(), about(Some("New bank details")), encrypted()];
        assert_eq!(changes(&messages, "Anna", false).len(), 3);
        let lines = changes(&messages, "Anna", true);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[&messages[0].message.id], "Budget");
    }

    #[test]
    fn the_line_is_next_to_its_message() {
        let messages = [about(Some("Invoice"))];
        let now = Timestamp::from_millis(0);
        let new_from = Some(messages[0].message.id);
        let mut items = build(&messages, new_from, now, &TimeZone::UTC, &EN);
        fill(&mut items, &messages, "Anna", false);
        assert!(matches!(
            items[..],
            [
                TimelineItem::Day(_),
                TimelineItem::New,
                TimelineItem::Subject(_),
                TimelineItem::Message(_)
            ]
        ));
    }
}
