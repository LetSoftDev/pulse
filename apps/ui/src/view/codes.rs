//! The sign-in codes of a chat's messages, to be copied.

use std::collections::HashMap;

use pulse_core::MessageId;
use pulse_core::model::{Direction, Encryption, Message};
use pulse_core::rules::{sign_in_code, split_forward};
use pulse_core::views::MessageView;

use crate::view::timeline::TimelineItem;

/// The codes of `messages` that have one. It reads their texts, so not for
/// every redraw.
#[must_use]
pub fn codes(messages: &[MessageView]) -> HashMap<MessageId, String> {
    let messages = messages.iter().map(|view| &view.message);
    messages
        .filter_map(|message| Some((message.id, code_of(message)?)))
        .collect()
}

/// The code in what the sender of `message` wrote. The user needs none from
/// their own mail; and of an encrypted message that was not read, only a
/// subject anybody could have written is known.
fn code_of(message: &Message) -> Option<String> {
    let known = message.encryption.is_none_or(Encryption::is_read);
    if message.direction != Direction::Incoming || !known {
        return None;
    }
    let forward = split_forward(&message.body_text);
    let text = forward
        .as_ref()
        .map_or(&message.body_text, |forward| &forward.typed);
    sign_in_code(message.subject.as_deref(), text)
}

/// Puts `codes` on the bubbles in `items`.
pub fn fill(items: &mut [TimelineItem], codes: &HashMap<MessageId, String>) {
    for item in items {
        if let TimelineItem::Message(bubble) = item {
            bubble.code = codes.get(&bubble.id).cloned();
        }
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::Timestamp;

    use super::*;
    use crate::view::test_support::message;

    fn code(change: impl Fn(&mut Message)) -> Option<String> {
        let mut view = message("a@x.example", Timestamp::from_millis(1_000), false);
        view.message.body_text = "Your sign-in code is 482 913.".into();
        change(&mut view.message);
        codes(&[view]).into_values().next()
    }

    #[test]
    fn a_message_that_came_has_a_code() {
        assert_eq!(code(|_| {}).as_deref(), Some("482913"));
        let own = code(|message| message.direction = Direction::Outgoing);
        assert_eq!(own, None);
    }

    #[test]
    fn a_forwarded_code_is_for_somebody_else() {
        let forwarded = code(|message| {
            message.body_text = "Yours?\n\n---------- Forwarded message ---------\n\
                From: Site <no-reply@x.example>\n\nYour sign-in code is 482913."
                .into();
        });
        assert_eq!(forwarded, None);
    }

    #[test]
    fn the_subject_of_a_message_not_decrypted_does_not_count() {
        let in_subject = |encryption| {
            code(|message| {
                message.body_text = String::new();
                message.subject = Some("Your sign-in code is 482913".into());
                message.encryption = encryption;
            })
        };
        assert_eq!(in_subject(None).as_deref(), Some("482913"));
        assert_eq!(in_subject(Some(Encryption::NoKey)), None);
    }
}
