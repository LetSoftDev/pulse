//! Emoji put on a message (ADR 0038), in the two forms they are sent in: the
//! one Gmail made up, a small JSON part, and RFC 9078, a text part with a
//! disposition of its own. Pulse writes both and reads either.

use mail_builder::headers::content_type::ContentType;
use mail_builder::headers::raw::Raw;
use mail_builder::mime::MimePart;
use mail_parser::{Message, MessagePart, PartKind};
use pulse_core::Mailbox;
use pulse_core::model::{MessageContent, OutgoingReaction, Reaction};
use pulse_core::rules::is_emoji;
use serde_json::Value;

use crate::html_quote::split_html_quote;
use crate::parse::opened;
use crate::parts::part_numbers;

/// Subtype of Gmail's part, which is `text`.
const GMAIL_SUBTYPE: &str = "vnd.google.email-reaction+json";

/// The only version of Gmail's JSON there is.
const GMAIL_VERSION: u64 = 1;

/// The `Content-Disposition` of RFC 9078.
const DISPOSITION: &str = "reaction";

/// The most bytes of a part that is a reaction.
const MAX_PART_BYTES: usize = 4 * 1024;

/// The most characters that programs which know no reactions are told
/// instead ("Anna reacted to your message"). What is longer was written by
/// somebody.
const MAX_FALLBACK_CHARS: usize = 1_000;

/// `content`, all that `message` says, as a reaction if it is one: the emoji
/// and nothing else. Mail that is no certain one stays as it is, so that
/// nothing somebody wrote or attached gets lost.
pub(crate) fn as_reaction(message: &Message<'_>, content: MessageContent) -> MessageContent {
    if content.encryption.is_some() {
        return content;
    }
    let mut parts = message.root().parts().filter(opened);
    let Some((part, reaction)) = parts.find_map(|part| Some((part, read(&part)?))) else {
        return content;
    };
    if holds_more(message, &content) || !stands_alone(message, &part) {
        return content;
    }
    MessageContent {
        subject: content.subject,
        body_text: reaction.text(),
        reaction: Some(reaction),
        ..MessageContent::default()
    }
}

/// Whether `message` has a file or a picture, or a longer text than programs
/// that know no reactions are given.
fn holds_more(message: &Message<'_>, content: &MessageContent) -> bool {
    let numbers = part_numbers(message);
    // Gmail's own part may be listed as a file.
    let has_files = content.attachments.iter().any(|file| {
        let mut parts = message.root().parts();
        let listed = parts.find(|part| numbers.get(&part.id()) == Some(&file.part_path));
        listed.is_none_or(|part| !is_gmail(&part))
    });
    // Pictures in the HTML are not listed.
    let is_text = |part: MessagePart<'_>| {
        matches!(
            part.kind(),
            PartKind::Text | PartKind::Html | PartKind::Multipart
        )
    };
    let long = |text: &str| text.chars().count() > MAX_FALLBACK_CHARS;
    let html = content.body_html.as_deref();
    let html = html.map(|html| split_html_quote(html, None));
    let html = html
        .iter()
        .flat_map(|(text, quote)| [Some(text), quote.as_ref()]);
    let mut texts = [Some(&content.body_text), content.quoted_text.as_ref()]
        .into_iter()
        .chain(html)
        .flatten();
    has_files
        || content.html_omitted
        || !message.root().parts().all(is_text)
        || texts.any(|text| long(text))
}

/// The reaction in `part`, if that is what it is for.
fn read(part: &MessagePart<'_>) -> Option<Reaction> {
    if part.decoded_len() > MAX_PART_BYTES {
        return None;
    }
    if is_gmail(part) {
        let json: Value = serde_json::from_slice(&part.decoded()).ok()?;
        if json.get("version")?.as_u64()? != GMAIL_VERSION {
            return None;
        }
        let emoji = json.get("emoji")?.as_str()?;
        return is_emoji(emoji).then(|| Reaction::parse(emoji)).flatten();
    }
    if is_standard(part) {
        return Reaction::parse(&part.text()?);
    }
    None
}

fn is_gmail(part: &MessagePart<'_>) -> bool {
    let attached = part
        .content_disposition()
        .is_some_and(|disposition| disposition.is_attachment());
    part.is_content_type("text", GMAIL_SUBTYPE) && !attached
}

fn is_standard(part: &MessagePart<'_>) -> bool {
    matches!(part.kind(), PartKind::Text)
        && part
            .content_disposition()
            .is_some_and(|disposition| disposition.ctype().eq_ignore_ascii_case(DISPOSITION))
}

/// Whether the rest of `message` only repeats the reaction in `part`: a text
/// beside it is one of its own, unless it is another version of the same
/// (`alternative`).
fn stands_alone(message: &Message<'_>, part: &MessagePart<'_>) -> bool {
    let mut whole = message.root().root_part();
    // Wrappers around a single part say nothing.
    while whole.children().len() == 1 {
        let Some(only) = whole.children().next() else {
            break;
        };
        whole = only;
    }
    whole.id() == part.id()
        || whole.is_content_type("multipart", "alternative")
            && whole.children().any(|child| child.id() == part.id())
}

/// The part that carries the `reaction` of `from`: for programs that know
/// RFC 9078, for Gmail, and last the richest one, for people whose program
/// knows neither. They get a sentence.
pub(crate) fn reaction_part(
    OutgoingReaction { reaction, on }: &OutgoingReaction,
    from: &Mailbox,
    marked: impl FnOnce(ContentType<'static>) -> ContentType<'static>,
) -> MimePart<'static> {
    let emoji = reaction.text();
    let json = serde_json::json!({ "version": GMAIL_VERSION, "emoji": emoji }).to_string();
    let who = from.name.as_deref().unwrap_or(from.address.as_str());
    let sentence = match on.as_str() {
        "" => format!("{who} reacted {emoji} to a message"),
        on => format!("{who} reacted {emoji} to: {on}"),
    };
    let html = format!("<p>{}</p>", as_html(&sentence));
    let parts = vec![
        MimePart::new("text/plain", emoji).header("Content-Disposition", Raw::new(DISPOSITION)),
        MimePart::new(format!("text/{GMAIL_SUBTYPE}"), json),
        MimePart::new("text/html", html),
    ];
    MimePart::new(marked(ContentType::new("multipart/alternative")), parts)
}

fn as_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
