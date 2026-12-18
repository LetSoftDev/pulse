//! The words of a notice.

use std::fmt;

use pulse_core::model::{Notice, SendProblem};

/// The longest notice title, in characters.
pub const MAX_TITLE_CHARS: usize = 100;
/// The longest notice body, in characters.
pub const MAX_BODY_CHARS: usize = 200;

/// The fixed words of notices, in the user's language. The app passes
/// the localized table (M3); [`NoticeTexts::english`] is the default.
#[derive(Clone, Debug)]
pub struct NoticeTexts {
    /// The title when the sender is hidden.
    pub new_message: String,
    /// The title of a summary of `count` messages (plural rules differ
    /// by language, hence a function).
    pub new_messages: fn(u32) -> String,
    /// The title when a message was not sent.
    pub not_sent: String,
    /// The title when a message may not have been sent.
    pub maybe_not_sent: String,
}

impl NoticeTexts {
    /// English words.
    #[must_use]
    pub fn english() -> Self {
        Self {
            new_message: "New message".into(),
            new_messages: |count| format!("{count} new messages"),
            not_sent: "Not sent".into(),
            maybe_not_sent: "May not have been sent".into(),
        }
    }
}

/// A notice as the system shows it.
///
/// `Debug` shows only the lengths: the title and body hold names and mail
/// text.
#[derive(Clone, PartialEq, Eq)]
pub struct Rendered {
    /// The first line.
    pub title: String,
    /// The text under it; may be empty.
    pub body: String,
}

impl fmt::Debug for Rendered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rendered")
            .field("title_chars", &self.title.chars().count())
            .field("body_chars", &self.body.chars().count())
            .finish()
    }
}

/// The words of `notice`. Fields the core left out (`None`) are never
/// filled in: the title falls back to a fixed word, the body to nothing.
#[must_use]
pub fn render(notice: &Notice, texts: &NoticeTexts) -> Rendered {
    let (title, body) = match notice {
        Notice::NewMessage { sender, text, .. } => (
            sender.clone().unwrap_or_else(|| texts.new_message.clone()),
            text.clone().unwrap_or_default(),
        ),
        Notice::NewMessages { count } => ((texts.new_messages)(*count), String::new()),
        Notice::SendProblem {
            problem,
            recipient,
            text,
            ..
        } => {
            let title = match problem {
                SendProblem::Failed => &texts.not_sent,
                SendProblem::Uncertain => &texts.maybe_not_sent,
            };
            let body = match (recipient, text) {
                (Some(recipient), Some(text)) => format!("{recipient}: {text}"),
                (Some(only), None) | (None, Some(only)) => only.clone(),
                (None, None) => String::new(),
            };
            (title.clone(), body)
        }
    };
    Rendered {
        title: shorten(&title, MAX_TITLE_CHARS),
        body: shorten(&body, MAX_BODY_CHARS),
    }
}

/// `text` on one line of at most `max` characters, `…` marking a cut.
///
/// Control characters (line breaks, tabs) and the bidirectional controls
/// become spaces: a name from a mail header must not break the layout or
/// reorder the words around it (a spoofing trick).
fn shorten(text: &str, max: usize) -> String {
    let mut chars = text.chars().map(|c| {
        if c.is_control() || is_bidi_control(c) {
            ' '
        } else {
            c
        }
    });
    let mut kept: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        kept.pop();
        kept.push('…');
    }
    kept
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;
