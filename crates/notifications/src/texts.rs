//! The words of a notice.

use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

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
    /// The title of a reminder.
    pub reminder: String,
    /// The title of a reminder about a message nobody answered.
    pub no_reply: String,
    /// The title of a summary of `count` reminders.
    pub reminders: fn(u32) -> String,
    /// The title when a message was not sent.
    pub not_sent: String,
    /// The title when a message may not have been sent.
    pub maybe_not_sent: String,
    /// The button that opens a field for an answer.
    pub reply: String,
    /// The same button where several people get the answer.
    pub reply_to_all: String,
    /// What that field says while it is empty.
    pub reply_placeholder: String,
    /// The button that sends the answer.
    pub send: String,
    /// The button that marks the conversation read.
    pub mark_read: String,
    /// The button that archives the conversation.
    pub archive: String,
}

impl NoticeTexts {
    /// English words.
    #[must_use]
    pub fn english() -> Self {
        Self {
            new_message: "New message".into(),
            new_messages: |count| format!("{count} new messages"),
            reminder: "Reminder".into(),
            no_reply: "No reply".into(),
            reminders: |count| format!("{count} reminders"),
            not_sent: "Not sent".into(),
            maybe_not_sent: "May not have been sent".into(),
            reply: "Reply".into(),
            reply_to_all: "Reply to all".into(),
            reply_placeholder: "Message".into(),
            send: "Send".into(),
            mark_read: "Mark as read".into(),
            archive: "Archive".into(),
        }
    }
}

/// The notice words in use, shared between the notifier and the app:
/// the app [`set`](Self::set)s the table of the user's language whenever
/// it changes, and the notifier reads the [`current`](Self::current) one
/// for each notice, so a language switch applies to the next notice
/// without a restart. Clones share the same words.
#[derive(Clone, Debug)]
pub struct SharedNoticeTexts(pub(crate) Arc<RwLock<NoticeTexts>>);

impl SharedNoticeTexts {
    /// Shares `texts` until the first [`set`](Self::set).
    #[must_use]
    pub fn new(texts: NoticeTexts) -> Self {
        Self(Arc::new(RwLock::new(texts)))
    }

    /// Words every later notice with `texts`.
    pub fn set(&self, texts: NoticeTexts) {
        // A panic while the words were replaced leaves a whole table
        // (the assignment is one move), so a poisoned lock is still good.
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = texts;
    }

    /// The words in use now.
    #[must_use]
    pub fn current(&self) -> NoticeTexts {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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
        // As Pulse says it while it is locked.
        Notice::NewMessages { count: 1 } => (texts.new_message.clone(), String::new()),
        Notice::NewMessages { count } => ((texts.new_messages)(*count), String::new()),
        Notice::Reminder {
            no_reply,
            person,
            text,
            ..
        } => {
            let title = if *no_reply {
                &texts.no_reply
            } else {
                &texts.reminder
            };
            (title.clone(), quoted(person.as_ref(), text.as_ref()))
        }
        Notice::Reminders { count } => ((texts.reminders)(*count), String::new()),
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
            (title.clone(), quoted(recipient.as_ref(), text.as_ref()))
        }
    };
    Rendered {
        title: shorten(&title, MAX_TITLE_CHARS),
        body: shorten(&body, MAX_BODY_CHARS),
    }
}

/// `Anna: the text`, or what there is of it.
fn quoted(person: Option<&String>, text: Option<&String>) -> String {
    match (person, text) {
        (Some(person), Some(text)) => format!("{person}: {text}"),
        (Some(only), None) | (None, Some(only)) => only.clone(),
        (None, None) => String::new(),
    }
}

/// `text` on one line of at most `max` characters, `…` marking a cut.
///
/// Control characters (line breaks, tabs), line and paragraph separators
/// and invisible format characters become spaces: a name from a mail
/// header must not break the line, hide words or reorder the words around
/// it (a spoofing trick).
fn shorten(text: &str, max: usize) -> String {
    let mut chars = text.chars().map(|c| {
        if c.is_control() || is_separator_or_format(c) {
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

/// Unicode general categories Zl and Zp (the line and paragraph
/// separators) and Cf (format characters: soft hyphen, zero-width and
/// joiner characters, bidirectional marks, overrides and isolates,
/// invisible operators, the byte-order mark, annotation and tag
/// characters), as of Unicode 15.1. `char::is_control` covers only Cc.
/// An explicit list, because `std` has no category lookup and a table
/// crate is not worth a dependency here; a newly assigned Cf character is
/// at worst shown, never a break of the line (that needs Zl or Zp).
fn is_separator_or_format(c: char) -> bool {
    matches!(
        c,
        '\u{2028}' | '\u{2029}'
            | '\u{00ad}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061c}'
            | '\u{06dd}'
            | '\u{070f}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08e2}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{110bd}'
            | '\u{110cd}'
            | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}'
    )
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;
