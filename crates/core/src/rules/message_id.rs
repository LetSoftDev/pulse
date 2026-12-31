//! Message-ID normalization and the fallback id for messages without one.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use crate::model::IncomingMessage;

/// What every fallback id starts with; see [`fallback_message_id`].
const FALLBACK_PREFIX: &str = "pulse-fallback-";

/// What every fallback id ends with; `local` is not a real mail domain.
const FALLBACK_SUFFIX: &str = "@local";

/// How many hex digits of SHA-256 a fallback id carries.
const FALLBACK_HASH_LEN: usize = 64;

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
/// SHA-256 of sender, date, subject, recipients and body. The same message
/// seen twice gets the same id, so it is not duplicated; messages that differ
/// in any of those fields (including recipients) get different ids.
///
/// The output is `pulse-fallback-<64 hex digits>@local`. The hash input is,
/// in order:
///
/// 1. the version tag `pulse-fallback-v1`, length-prefixed;
/// 2. the sender address, length-prefixed;
/// 3. the date as fixed-width milliseconds (`i64`, big-endian);
/// 4. a presence byte for the subject (`0` none, `1` present), then the
///    length-prefixed subject if present, so "no subject" and an empty
///    subject differ;
/// 5. the To list, then the Cc list, each as a count (`u64`, big-endian)
///    followed by its length-prefixed addresses;
/// 6. the body text, length-prefixed.
///
/// Every length prefix is a `u64`, big-endian, so no shifting of bytes
/// between fields can produce the same input. The output is a storage
/// format (ADR 0003): see the golden test, and change the tag if the layout
/// ever changes.
#[must_use]
pub fn fallback_message_id(message: &IncomingMessage) -> String {
    let mut hasher = Sha256::new();
    put(&mut hasher, b"pulse-fallback-v1");
    put(&mut hasher, message.from.address.as_str().as_bytes());
    hasher.update(message.date.as_millis().to_be_bytes());
    match &message.subject {
        None => hasher.update([0]),
        Some(subject) => {
            hasher.update([1]);
            put(&mut hasher, subject.as_bytes());
        }
    }
    for list in [&message.to, &message.cc] {
        hasher.update((list.len() as u64).to_be_bytes());
        for mailbox in list {
            put(&mut hasher, mailbox.address.as_str().as_bytes());
        }
    }
    put(&mut hasher, message.body_text.as_bytes());
    let mut hex = String::with_capacity(FALLBACK_HASH_LEN);
    for byte in hasher.finalize() {
        let _ = write!(hex, "{byte:02x}");
    }
    format!("{FALLBACK_PREFIX}{hex}{FALLBACK_SUFFIX}")
}

/// Whether a server can find a message by `id`: Pulse did not make it up,
/// and it fits in a search command.
#[must_use]
pub fn is_searchable_message_id(id: &str) -> bool {
    !is_fallback_message_id(id) && id.chars().all(|c| c.is_ascii_graphic())
}

/// Whether `id` is a [`fallback_message_id`] rather than a Message-ID the
/// sender chose. A fallback id is Pulse's own dedup key: it means nothing
/// to other clients and is a hash of the content, so it must never leave
/// the device (for example in a reply's `In-Reply-To` or `References`).
#[must_use]
pub fn is_fallback_message_id(id: &str) -> bool {
    id.strip_prefix(FALLBACK_PREFIX)
        .and_then(|rest| rest.strip_suffix(FALLBACK_SUFFIX))
        .is_some_and(|hash| {
            hash.len() == FALLBACK_HASH_LEN
                && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Feeds `bytes` to the hasher preceded by their length.
fn put(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_be_bytes());
    hasher.update(bytes);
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
            bcc: Vec::new(),
            date: Timestamp::from_millis(42),
            subject: Some("Hi".into()),
            body_text: body.into(),
            quoted_text: None,
            reaction: None,
            body_html: None,
            html_omitted: false,
            partial: false,
            encryption: None,
            content_digest: None,
            quotable: false,
            headers: HeaderFacts::default(),
            seen: false,
            starred: false,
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

    #[test]
    fn only_fallback_ids_are_recognised_as_fallback() {
        assert!(is_fallback_message_id(&fallback_message_id(&message(
            None, "x"
        ))));
        let hash = "0".repeat(64);
        assert!(is_fallback_message_id(&format!(
            "pulse-fallback-{hash}@local"
        )));
        for real in [
            "x@pulse.example",
            "pulse-fallback-abc@local",
            &format!("pulse-fallback-{hash}@pulse.example"),
            &format!("pulse-fallback-{}@local", "G".repeat(64)),
            &format!("other-{hash}@local"),
        ] {
            assert!(!is_fallback_message_id(real), "{real}");
        }
    }

    fn with_subject(subject: Option<&str>, body: &str) -> IncomingMessage {
        let mut msg = message(None, body);
        msg.subject = subject.map(str::to_owned);
        msg
    }

    #[test]
    fn fallback_fields_cannot_be_shuffled_into_a_collision() {
        let a = with_subject(Some("a\0b"), "c");
        let b = with_subject(Some("a"), "b\0c");
        assert_ne!(fallback_message_id(&a), fallback_message_id(&b));
    }

    #[test]
    fn fallback_distinguishes_missing_and_empty_subject() {
        let none = with_subject(None, "x");
        let empty = with_subject(Some(""), "x");
        assert_ne!(fallback_message_id(&none), fallback_message_id(&empty));
    }

    #[test]
    fn fallback_depends_on_recipients() {
        let mut a = message(None, "same");
        let mut b = message(None, "same");
        a.to = vec![Mailbox::new(
            EmailAddress::parse("x@pulse.example").unwrap(),
            None,
        )];
        b.to = vec![Mailbox::new(
            EmailAddress::parse("y@pulse.example").unwrap(),
            None,
        )];
        assert_ne!(fallback_message_id(&a), fallback_message_id(&b));
        // To vs Cc with the same address must differ too.
        let mut c = message(None, "same");
        c.cc = a.to.clone();
        assert_ne!(fallback_message_id(&a), fallback_message_id(&c));
    }

    /// Pins the exact output. Stored messages are deduplicated by this id, so
    /// changing the hash input breaks dedup of already-synced messages: if
    /// this test fails, bump the version tag and plan a migration instead of
    /// editing the expected value.
    #[test]
    fn fallback_golden_value() {
        let mut msg = message(None, "Hello");
        msg.to = vec![Mailbox::new(
            EmailAddress::parse("me@pulse.example").unwrap(),
            None,
        )];
        msg.cc = vec![Mailbox::new(
            EmailAddress::parse("bob@pulse.example").unwrap(),
            None,
        )];
        assert_eq!(
            fallback_message_id(&msg),
            "pulse-fallback-8652b09280fea84543848660825870cf35f751b9458f03ea60b575b5519eb291@local"
        );
    }
}
