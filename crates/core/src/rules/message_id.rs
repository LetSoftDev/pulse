//! Message-ID normalization and the fallback id for messages without one.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use crate::model::IncomingMessage;

/// Normalizes a Message-ID value: trims whitespace and angle brackets.
/// Returns `None` for an empty id.
#[must_use]
pub fn normalize_message_id(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// A stable stand-in id for a message without `Message-ID` (spec §3): the
/// SHA-256 of sender, date, subject and body. The same message synced twice
/// gets the same id, so it is not duplicated.
#[must_use]
pub fn fallback_message_id(message: &IncomingMessage) -> String {
    let mut hasher = Sha256::new();
    hasher.update(message.from.address.as_str().as_bytes());
    hasher.update([0]);
    hasher.update(message.date.as_millis().to_be_bytes());
    hasher.update(message.subject.as_deref().unwrap_or_default().as_bytes());
    hasher.update([0]);
    hasher.update(message.body_text.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(hex, "{byte:02x}");
    }
    format!("pulse-fallback-{hex}@local")
}

/// The id used to deduplicate `message`: its normalized `Message-ID`, or the
/// fallback.
#[must_use]
pub fn resolve_message_id(message: &IncomingMessage) -> String {
    message
        .message_id
        .as_deref()
        .and_then(normalize_message_id)
        .unwrap_or_else(|| fallback_message_id(message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HeaderFacts;
    use crate::{EmailAddress, Mailbox, Timestamp};

    fn message(message_id: Option<&str>, body: &str) -> IncomingMessage {
        IncomingMessage {
            message_id: message_id.map(str::to_owned),
            in_reply_to: None,
            references: Vec::new(),
            from: Mailbox::new(EmailAddress::parse("anna@pulse.example").unwrap(), None),
            to: Vec::new(),
            cc: Vec::new(),
            date: Timestamp::from_millis(42),
            subject: Some("Hi".into()),
            body_text: body.into(),
            quoted_text: None,
            body_html: None,
            headers: HeaderFacts::default(),
            seen: false,
            attachments: Vec::new(),
            location: None,
        }
    }

    #[test]
    fn normalize_strips_brackets_and_whitespace() {
        assert_eq!(
            normalize_message_id(" <abc@pulse.example> ").as_deref(),
            Some("abc@pulse.example")
        );
        assert_eq!(normalize_message_id("<>"), None);
        assert_eq!(normalize_message_id("   "), None);
    }

    #[test]
    fn resolve_prefers_the_header() {
        assert_eq!(
            resolve_message_id(&message(Some("<x@pulse.example>"), "a")),
            "x@pulse.example"
        );
    }

    #[test]
    fn fallback_is_stable_and_content_dependent() {
        let first = resolve_message_id(&message(None, "same"));
        assert_eq!(first, resolve_message_id(&message(None, "same")));
        assert_ne!(first, resolve_message_id(&message(None, "different")));
        assert!(first.starts_with("pulse-fallback-") && first.ends_with("@local"));
    }
}
