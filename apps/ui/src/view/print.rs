//! A message on paper (ADR 0014, "Printing"): a document of its own, which
//! the client prints from a web view that runs no scripts.
//!
//! The people are named as the message names them, never as the address book
//! does (ADR 0037). Blind copies are left out: paper is given to others.

use std::fmt::Write as _;

use jiff::tz::TimeZone;
use pulse_core::Mailbox;
use pulse_core::model::{Message, RemoteImages};
use pulse_core::views::OriginalView;

use super::format::full_moment;
use super::original::{body, document, escape};
use crate::i18n::Strings;

/// Pictures, table cells and buttons keep their backgrounds: light text on a
/// button would else be on white. Inherited, so it reaches the whole message.
const EXACT: &str = "<style>html{-webkit-print-color-adjust:exact}</style>";

/// Over the message and opaque: its markup cannot be moved onto it. System
/// colours, as the document has no tokens.
const HEAD: &str = "position:relative;z-index:1;background:Canvas;color:CanvasText;\
    font:13px -apple-system,sans-serif;padding-bottom:12px;margin-bottom:16px;\
    border-bottom:1px solid CanvasText";

const TEXT: &str =
    "white-space:pre-wrap;overflow-wrap:anywhere;font:14px/1.45 -apple-system,sans-serif;margin:0";

const QUOTE: &str = "margin-top:12px;padding-left:10px;border-left:2px solid GrayText";

/// `message` as the chat shows it: who, when, the text and the names of its
/// files.
#[must_use]
pub fn message(message: &Message, tz: &TimeZone, s: &Strings) -> String {
    let mut body = head(message, tz, s);
    let _ = write!(
        body,
        "<div dir=\"auto\" style=\"{TEXT}\">{}</div>",
        escape(&message.body_text)
    );
    if let Some(quoted) = &message.quoted_text {
        let _ = write!(
            body,
            "<div dir=\"auto\" style=\"{TEXT};{QUOTE}\">{}</div>",
            escape(quoted)
        );
    }
    document(RemoteImages::Blocked, &title(message, s), &body)
}

/// `message` as its sender laid it out: `original` is what *Show original*
/// shows, with the pictures it shows. `None` if it shows nothing.
#[must_use]
pub fn original(
    message: &Message,
    (original, images): (&OriginalView, RemoteImages),
    tz: &TimeZone,
    s: &Strings,
) -> Option<String> {
    let body = format!("{}{}", head(message, tz, s), body(original)?);
    let extra = format!("{}{EXACT}", title(message, s));
    Some(document(images, &extra, &body))
}

/// macOS offers the title as the name of the PDF.
fn title(message: &Message, s: &Strings) -> String {
    format!("<title>{}</title>", escape(subject(message, s)))
}

fn subject<'a>(message: &'a Message, s: &'a Strings) -> &'a str {
    let subject = message.subject.as_deref().map(str::trim);
    subject
        .filter(|text| !text.is_empty())
        .unwrap_or(s.no_subject)
}

/// The subject, the people, the date and the names of the files.
fn head(message: &Message, tz: &TimeZone, s: &Strings) -> String {
    let files: Vec<_> = message
        .attachments
        .iter()
        .map(|file| file.meta.file_name.as_str())
        .collect();
    let rows = [
        (s.from_address, person(&message.from)),
        (s.to_address, people(&message.to)),
        (s.print_copies, people(&message.cc)),
        (s.print_date, full_moment(message.date, tz, s)),
        (s.files, files.join(", ")),
    ];
    let mut head = format!(
        "<div style=\"{HEAD}\"><div dir=\"auto\" style=\"font-size:20px;font-weight:600;margin-bottom:10px\">{}</div>",
        escape(subject(message, s))
    );
    for (label, text) in rows {
        if !text.is_empty() {
            let _ = write!(
                head,
                "<div style=\"overflow-wrap:anywhere\"><b>{}:</b> <bdi>{}</bdi></div>",
                escape(label),
                escape(&text)
            );
        }
    }
    head.push_str("</div>");
    head
}

fn people(people: &[Mailbox]) -> String {
    people.iter().map(person).collect::<Vec<_>>().join(", ")
}

/// `Anna <anna@pulse.example>`, or the address alone.
fn person(person: &Mailbox) -> String {
    match &person.name {
        Some(name) => format!("{name} <{}>", person.address),
        None => person.address.to_string(),
    }
}

#[cfg(test)]
#[path = "print_tests.rs"]
mod tests;
