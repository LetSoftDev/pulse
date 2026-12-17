//! Safe attachment file names (ENGINEERING §5). A name comes from the
//! sender, so it may try to escape a directory, hide its real extension
//! or be a name Windows refuses.

/// Longest name in UTF-8 bytes: the limit of common file systems.
pub const MAX_FILE_NAME_BYTES: usize = 255;

/// Names Windows reserves for devices, whatever the extension. The
/// superscript digits count as digits there.
const WINDOWS_DEVICES: &[&str] = &[
    "con", "prn", "aux", "nul", "conin$", "conout$", "com0", "com1", "com2", "com3", "com4",
    "com5", "com6", "com7", "com8", "com9", "com¹", "com²", "com³", "lpt0", "lpt1", "lpt2", "lpt3",
    "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9", "lpt¹", "lpt²", "lpt³",
];

/// A file name that is safe to show and to save under: the last path
/// component of `raw`, without control, bidi, zero-width or other
/// invisible characters (which can make `fdp.exe` look like `exe.pdf`, or
/// two names look the same), without characters Windows forbids, not
/// hidden, not a device name and at most [`MAX_FILE_NAME_BYTES`] long.
/// `fallback` when nothing usable is left.
#[must_use]
pub fn safe_file_name(raw: Option<&str>, fallback: &str) -> String {
    let raw = raw.unwrap_or_default();
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .filter(|c| !is_invisible(*c))
        .map(|c| if is_forbidden(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    // Windows ignores spaces and dots at the end of the part before the
    // extension, so `CON .txt` is the console too.
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let name = if WINDOWS_DEVICES.contains(&stem.to_lowercase().as_str()) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    };
    truncate_keeping_extension(&name)
}

/// Control characters and every invisible format character (Unicode
/// category Cf): bidi controls reorder what is shown, zero-width ones hide
/// differences. Zero-width joiners go too, so a few Persian and Indic names
/// and emoji sequences are shown slightly differently; a name that cannot
/// lie is worth more.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061C}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{0890}'..='\u{0891}'
                | '\u{08E2}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{110BD}'
                | '\u{110CD}'
                | '\u{13430}'..='\u{1343F}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0001}'
                | '\u{E0020}'..='\u{E007F}'
        )
}

/// Characters no Windows file name may contain.
fn is_forbidden(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')
}

/// Cuts the part before the extension so the whole name fits; the
/// extension decides how the file opens, so it is kept.
fn truncate_keeping_extension(name: &str) -> String {
    if name.len() <= MAX_FILE_NAME_BYTES {
        return name.to_owned();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if extension.len() < 16 && !stem.is_empty() => {
            (stem, Some(extension))
        }
        _ => (name, None),
    };
    let room = MAX_FILE_NAME_BYTES - extension.map_or(0, |extension| extension.len() + 1);
    let mut end = room.min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    match extension {
        Some(extension) => format!("{}.{extension}", &stem[..end]),
        None => stem[..end].to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn safe(raw: &str) -> String {
        safe_file_name(Some(raw), "attachment")
    }

    #[test]
    fn paths_are_cut_to_the_last_component() {
        assert_eq!(safe("../../etc/passwd"), "passwd");
        assert_eq!(safe("C:\\Users\\anna\\report.pdf"), "report.pdf");
        assert_eq!(safe("reports/"), "attachment");
        assert_eq!(safe(".."), "attachment");
    }

    #[test]
    fn hidden_extensions_and_control_characters_are_removed() {
        assert_eq!(safe("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(safe("a\u{2067}b\u{200F}.txt"), "ab.txt");
        assert_eq!(safe("line\r\nbreak\0.txt"), "linebreak.txt");
    }

    #[test]
    fn windows_rules_are_respected() {
        assert_eq!(
            safe("what?: \"plan\" <v2>|*.txt"),
            "what__ _plan_ _v2___.txt"
        );
        assert_eq!(safe("CON.txt"), "_CON.txt");
        assert_eq!(safe("lpt1"), "_lpt1");
        assert_eq!(safe("console.txt"), "console.txt");
        assert_eq!(safe("  .profile. "), "profile");
    }

    /// Windows also reserves `COM0`/`LPT0`, the superscript digits and the
    /// console names, and ignores spaces before the extension.
    #[test]
    fn every_windows_device_name_is_defused() {
        for device in [
            "COM0.txt",
            "lpt0",
            "COM¹.log",
            "lpt³",
            "CONIN$",
            "conout$.txt",
        ] {
            assert_eq!(safe(device), format!("_{device}"), "{device}");
        }
        assert_eq!(safe("CON .txt"), "_CON .txt");
        assert_eq!(safe("nul. .tar.gz"), "_nul. .tar.gz");
        assert_eq!(safe("COM10.txt"), "COM10.txt");
    }

    /// Zero-width and other invisible format characters can make two
    /// different names look the same.
    #[test]
    fn zero_width_and_format_characters_are_removed() {
        assert_eq!(
            safe("re\u{200B}port\u{2060}.p\u{FEFF}df\u{00AD}"),
            "report.pdf"
        );
        assert_eq!(safe("a\u{200C}b\u{200D}c\u{E0041}.txt"), "abc.txt");
        assert_eq!(safe("\u{200B}\u{FEFF}"), "attachment");
    }

    #[test]
    fn missing_or_empty_names_use_the_fallback() {
        assert_eq!(safe_file_name(None, "message.eml"), "message.eml");
        assert_eq!(safe(""), "attachment");
        assert_eq!(safe(" \u{202E} "), "attachment");
    }

    #[test]
    fn unicode_names_are_kept() {
        assert_eq!(safe("Отчёт за 2025 год.pdf"), "Отчёт за 2025 год.pdf");
        assert_eq!(safe("東京の写真.jpg"), "東京の写真.jpg");
    }

    #[test]
    fn long_names_keep_their_extension() {
        let long = format!("{}.pdf", "я".repeat(300));
        let safe = safe(&long);
        assert!(safe.len() <= MAX_FILE_NAME_BYTES, "{}", safe.len());
        assert!(safe.ends_with("я.pdf"), "{safe}");
        let no_extension = "x".repeat(400);
        assert_eq!(
            super::safe_file_name(Some(&no_extension), "a").len(),
            MAX_FILE_NAME_BYTES
        );
    }
}
