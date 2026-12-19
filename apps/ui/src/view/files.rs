//! Attachments: type badges, MIME types of picked files, the size limit,
//! and which files may be opened in another app.

use jiff::tz::TimeZone;
use pulse_core::Timestamp;

use crate::i18n::Strings;
use crate::view::format::local;

/// The largest file the composer accepts (plan U7): 25 MiB, the common
/// provider limit. Larger files are refused before they are read.
pub const MAX_ATTACHMENT_BYTES: u64 = 25 * 1024 * 1024;

/// A file over [`MAX_ATTACHMENT_BYTES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// The short type on a file's tile: the extension upper-cased (`PDF`,
/// `DOCX`), or the "file" word when there is none or it is longer than
/// four characters.
#[must_use]
pub fn type_badge(file_name: &str, s: &Strings) -> String {
    match extension(file_name) {
        Some(ext) if ext.chars().count() <= 4 && ext.chars().all(char::is_alphanumeric) => {
            ext.to_uppercase()
        }
        _ => s.file_badge_fallback.to_owned(),
    }
}

/// The MIME type of a file the user attaches, from its extension; the
/// generic binary type for anything not in the short list.
#[must_use]
pub fn mime_for(file_name: &str) -> &'static str {
    let ext = extension(file_name).map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("heic") => "image/heic",
        Some("webp") => "image/webp",
        Some("txt") => "text/plain",
        Some("csv") => "text/csv",
        Some("html" | "htm") => "text/html",
        Some("doc") => "application/msword",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xls") => "application/vnd.ms-excel",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("ppt") => "application/vnd.ms-powerpoint",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        Some("zip") => "application/zip",
        Some("eml") => "message/rfc822",
        _ => "application/octet-stream",
    }
}

/// The extensions *Open* is offered for (plan C4, U48): documents and
/// media only. Pulse's files carry no Gatekeeper check of their own, so
/// `open` would run a script or a launcher (`.command`, `.terminal`,
/// `.app`, `.pkg`…); legacy Office formats can carry macros and `.key`
/// is also a private-key extension, so they are left out too, as are
/// the OpenDocument formats (`.odt`, `.ods`, `.odp`): they can carry
/// macros, and LibreOffice ignores the quarantine tag.
const OPENS_SAFELY: [&str; 22] = [
    "pdf", "png", "jpg", "jpeg", "gif", "heic", "webp", "tiff", "bmp", "txt", "csv", "rtf", "docx",
    "xlsx", "pptx", "pages", "numbers", "mp3", "m4a", "wav", "mp4", "mov",
];

/// Whether *Open* is offered for a file: its last extension, in any
/// case, is on the documents-and-media allow-list. Every other file
/// (archives, HTML, SVG, anything executable or unknown) is only
/// downloaded. The client checks this again before it writes the file.
#[must_use]
pub fn opens_safely(file_name: &str) -> bool {
    extension(file_name).is_some_and(|ext| {
        OPENS_SAFELY
            .iter()
            .any(|allowed| ext.eq_ignore_ascii_case(allowed))
    })
}

/// Refuses a file over the limit.
///
/// # Errors
///
/// [`TooLarge`] when `bytes` is over [`MAX_ATTACHMENT_BYTES`].
pub const fn check_attach_size(bytes: u64) -> Result<(), TooLarge> {
    if bytes > MAX_ATTACHMENT_BYTES {
        Err(TooLarge)
    } else {
        Ok(())
    }
}

/// The file name of a saved original message (plan U6): built by Pulse
/// from the message's local date, never from its subject (untrusted).
#[must_use]
pub fn eml_name(date: Timestamp, tz: &TimeZone) -> String {
    let at = local(date, tz);
    format!(
        "Pulse message {:04}-{:02}-{:02} {:02}{:02}.eml",
        at.year(),
        at.month(),
        at.day(),
        at.hour(),
        at.minute()
    )
}

/// The extension after the last dot, if the name has one that is not the
/// whole name (`.profile` has none).
fn extension(file_name: &str) -> Option<&str> {
    let (stem, ext) = file_name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, RU};

    #[test]
    fn badges() {
        assert_eq!(type_badge("Contract.pdf", &EN), "PDF");
        assert_eq!(type_badge("plan.v2.docx", &EN), "DOCX");
        assert_eq!(type_badge("photo.jpg", &EN), "JPG");
        assert_eq!(type_badge("README", &EN), "FILE");
        assert_eq!(type_badge(".profile", &EN), "FILE");
        assert_eq!(type_badge("archive.tar.gz", &EN), "GZ");
        assert_eq!(type_badge("data.sqlite3", &RU), "ФАЙЛ");
        assert_eq!(type_badge("odd.p f", &EN), "FILE");
    }

    #[test]
    fn mime_types() {
        assert_eq!(mime_for("a.PDF"), "application/pdf");
        assert_eq!(mime_for("a.jpeg"), "image/jpeg");
        assert_eq!(mime_for("note.eml"), "message/rfc822");
        assert_eq!(mime_for("noext"), "application/octet-stream");
        assert_eq!(mime_for("a.exe"), "application/octet-stream");
    }

    #[test]
    fn only_documents_and_media_open() {
        let cases = [
            ("Contract.pdf", true),
            ("Contract.PDF", true),
            ("photo.jpeg", true),
            ("Budget.xlsx", true),
            ("clip.mov", true),
            ("run.command", false),
            ("shell.terminal", false),
            ("Tool.app.zip", false),
            ("page.html", false),
            ("logo.svg", false),
            ("bundle.zip", false),
            ("old.doc", false),
            ("old.xls", false),
            ("old.ppt", false),
            ("slides.key", false),
            ("letter.odt", false),
            ("sheet.ods", false),
            ("talk.odp", false),
            ("README", false),
            (".pdf", false),
            ("x.pdf.command", false),
            ("x.command.pdf", true),
        ];
        for (name, opens) in cases {
            assert_eq!(opens_safely(name), opens, "{name}");
        }
    }

    #[test]
    fn original_messages_are_named_by_their_date() {
        let date = Timestamp::from_millis(1_797_433_920_000);
        assert_eq!(
            eml_name(date, &TimeZone::UTC),
            "Pulse message 2026-12-16 1512.eml"
        );
    }

    #[test]
    fn files_over_25_mib_are_refused() {
        assert_eq!(check_attach_size(MAX_ATTACHMENT_BYTES), Ok(()));
        assert_eq!(check_attach_size(MAX_ATTACHMENT_BYTES + 1), Err(TooLarge));
        assert_eq!(check_attach_size(0), Ok(()));
    }
}
