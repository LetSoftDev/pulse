//! The files of every chat, as the *Files* tab lists them.

use std::fmt;

use icu_normalizer::DecomposingNormalizerBorrowed;

use super::SharedFile;
use crate::model::{AttachmentMeta, Direction};
use crate::{ConversationId, Mailbox, MessageId};

/// Which files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// Pictures the chat shows ([`AttachmentMeta::is_photo`]).
    Photos,
    /// Everything else.
    Documents,
}

/// Which files to list.
#[derive(Clone, PartialEq, Eq)]
pub struct FileQuery {
    /// What the file name or its sender's name or address contains; blank
    /// for every file.
    pub text: String,
    /// Only files of this kind; `None` for both.
    pub kind: Option<FileKind>,
    /// At most this many, the newest.
    pub limit: u32,
}

impl fmt::Debug for FileQuery {
    /// Redacts the text: a file name, a name or an address.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileQuery")
            .field("kind", &self.kind)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl FileQuery {
    /// Whether a file `from` sent is one of those asked for, but for the
    /// limit. Case and accents do not count (`отчет` finds `Отчёт`).
    #[must_use]
    pub fn matches(&self, file: &AttachmentMeta, from: &Mailbox) -> bool {
        let fits = match self.kind {
            None => true,
            Some(FileKind::Photos) => file.is_photo(),
            Some(FileKind::Documents) => !file.is_photo(),
        };
        let text = fold(self.text.trim());
        let has = |value: &str| fold(value).contains(&text);
        fits && (text.is_empty()
            || has(&file.file_name)
            || has(from.address.as_str())
            || from.name.as_deref().is_some_and(has))
    }
}

/// Lowercase letters without their accents. Macs write `й` in a file name as
/// two characters, a keyboard types one: taken apart, both read the same.
fn fold(text: &str) -> String {
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(text)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// A file someone sent the user, or the user sent.
///
/// `Debug` is safe to log: [`SharedFile`]'s and [`Mailbox`]'s redact the
/// names and the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileItem {
    /// The file and the date of its message.
    pub file: SharedFile,
    /// Its message.
    pub message_id: MessageId,
    /// The chat the message is in.
    pub conversation_id: ConversationId,
    /// Whether the user got it or sent it.
    pub direction: Direction,
    /// Who sent it.
    pub from: Mailbox,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::mailbox;
    use crate::{AttachmentId, Timestamp};

    fn meta(file_name: &str, mime_type: &str) -> AttachmentMeta {
        AttachmentMeta {
            part_path: "2".into(),
            file_name: file_name.into(),
            mime_type: mime_type.into(),
            size: 10,
        }
    }

    fn query(text: &str, kind: Option<FileKind>) -> FileQuery {
        FileQuery {
            text: text.into(),
            kind,
            limit: 10,
        }
    }

    #[test]
    fn a_file_is_found_by_its_name_or_its_sender() {
        let file = meta("Отчёт.pdf", "application/pdf");
        let from = mailbox("anna@pulse.example", Some("Анна"));
        for text in ["", "  ", "отчет", "ОТЧЁТ.pdf", "анна", "ANNA@pulse"] {
            assert!(query(text, None).matches(&file, &from), "{text}");
        }
        assert!(!query("marek", None).matches(&file, &from));
    }

    #[test]
    fn a_name_written_by_a_mac_is_found() {
        let from = mailbox("anna@pulse.example", None);
        let decomposed = meta("Краи\u{306}.pdf", "application/pdf");
        assert!(query("край", None).matches(&decomposed, &from));
        let composed = meta("Край.pdf", "application/pdf");
        assert!(query("краи\u{306}", None).matches(&composed, &from));
        let french = meta("Résumé.pdf", "application/pdf");
        assert!(query("resume", None).matches(&french, &from));
    }

    #[test]
    fn documents_are_all_but_photos() {
        let from = mailbox("anna@pulse.example", None);
        let photo = meta("sofa.jpg", "image/jpeg");
        let document = meta("plan.pdf", "application/pdf");
        let (photos, documents) = (Some(FileKind::Photos), Some(FileKind::Documents));
        assert!(query("", photos).matches(&photo, &from));
        assert!(!query("", photos).matches(&document, &from));
        assert!(!query("", documents).matches(&photo, &from));
        assert!(query("", documents).matches(&document, &from));
        assert!(!query("plan", photos).matches(&document, &from));
    }

    #[test]
    fn debug_shows_no_names() {
        let item = FileItem {
            file: SharedFile {
                id: AttachmentId::new(),
                meta: meta("salary.pdf", "application/pdf"),
                date: Timestamp::from_millis(1),
            },
            message_id: MessageId::new(),
            conversation_id: ConversationId::new(),
            direction: Direction::Incoming,
            from: mailbox("anna@pulse.example", Some("Anna")),
        };
        let debug = format!("{item:?} {:?}", query("salary", None)).to_lowercase();
        assert!(!debug.contains("salary"), "{debug}");
        assert!(!debug.contains("anna"), "{debug}");
    }
}
