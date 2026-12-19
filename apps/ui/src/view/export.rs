//! The export and import forms (plan U26–U29): the passphrase rules,
//! the export file's name and the size an import reads at most.

use jiff::tz::TimeZone;
use pulse_core::Timestamp;
use pulse_core::ports::{MAX_EXPORT_FILE_BYTES, MIN_PASSPHRASE_CHARS};

use super::format::local;
use crate::i18n::Strings;

/// Why a typed passphrase is not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassphraseProblem {
    /// Fewer than [`MIN_PASSPHRASE_CHARS`] characters.
    TooShort,
    /// The second copy differs from the first.
    Different,
}

impl PassphraseProblem {
    /// What the form says.
    #[must_use]
    pub const fn text(self, s: &Strings) -> &'static str {
        match self {
            Self::TooShort => s.passphrase_too_short,
            Self::Different => s.passphrases_differ,
        }
    }
}

/// The problem with the passphrase `first`, typed again as `second`
/// (U28). Characters are counted before NFC normalisation, which the
/// codec does: a rare decomposed passphrase that passes here can still
/// be refused there, with the same words.
#[must_use]
pub fn passphrase_problem(first: &str, second: &str) -> Option<PassphraseProblem> {
    if first.chars().count() < MIN_PASSPHRASE_CHARS {
        Some(PassphraseProblem::TooShort)
    } else if first != second {
        Some(PassphraseProblem::Different)
    } else {
        None
    }
}

/// The export file's name on the day `now` in `tz` (U29):
/// `Pulse export 2026-12-19.pulse`.
#[must_use]
pub fn export_name(now: Timestamp, tz: &TimeZone) -> String {
    format!("Pulse export {}.pulse", local(now, tz).date())
}

/// Whether a picked file of `size` bytes is refused before it is read
/// (U29): no export is larger.
#[must_use]
pub const fn file_too_large(size: u64) -> bool {
    size > MAX_EXPORT_FILE_BYTES
}

/// The export form in Settings. No `Debug`: it holds the passphrase.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ExportForm {
    /// Whether the form is shown.
    pub open: bool,
    /// The passphrase as typed.
    pub passphrase: String,
    /// The passphrase typed again.
    pub again: String,
    /// While the export runs.
    pub busy: bool,
    /// What is wrong with the typed passphrases.
    pub problem: Option<PassphraseProblem>,
    /// Why the last export failed.
    pub error: Option<String>,
    /// "Saved to Downloads as …" after an export.
    pub saved: Option<String>,
}

impl ExportForm {
    /// Takes both passphrases out of the form, which keeps neither
    /// whatever the outcome: the passphrase when the two pass the rules.
    pub fn take_passphrase(&mut self) -> Result<String, PassphraseProblem> {
        let (passphrase, again) = (
            std::mem::take(&mut self.passphrase),
            std::mem::take(&mut self.again),
        );
        passphrase_problem(&passphrase, &again).map_or(Ok(passphrase), Err)
    }
}

/// The import form on the welcome screen. No `Debug`: it holds the
/// passphrase.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ImportForm {
    /// Whether the form is shown.
    pub open: bool,
    /// The passphrase as typed.
    pub passphrase: String,
    /// While the file is read and imported.
    pub busy: bool,
    /// What is wrong with the typed passphrase.
    pub problem: Option<PassphraseProblem>,
    /// Why the file cannot be imported.
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, RU};

    #[test]
    fn passphrases_must_match_and_be_long_enough() {
        assert_eq!(
            passphrase_problem("", ""),
            Some(PassphraseProblem::TooShort)
        );
        assert_eq!(
            passphrase_problem("seven77", "seven77"),
            Some(PassphraseProblem::TooShort)
        );
        assert_eq!(
            passphrase_problem("correct horse", "correct horsE"),
            Some(PassphraseProblem::Different)
        );
        assert_eq!(passphrase_problem("eight888", "eight888"), None);
        // Characters, not bytes: eight Cyrillic letters are enough.
        assert_eq!(passphrase_problem("пароль12", "пароль12"), None);
        assert_ne!(
            PassphraseProblem::TooShort.text(&RU),
            PassphraseProblem::TooShort.text(&EN)
        );
    }

    #[test]
    fn export_file_name() {
        // 2026-12-19 23:30 UTC is already the 20th in Moscow.
        let now = Timestamp::from_millis(1_797_723_000_000);
        assert_eq!(
            export_name(now, &TimeZone::UTC),
            "Pulse export 2026-12-19.pulse"
        );
        let moscow = TimeZone::fixed(jiff::tz::Offset::constant(3));
        assert_eq!(export_name(now, &moscow), "Pulse export 2026-12-20.pulse");
    }

    #[test]
    fn files_over_the_limit_are_not_read() {
        assert!(!file_too_large(0));
        assert!(!file_too_large(MAX_EXPORT_FILE_BYTES));
        assert!(file_too_large(MAX_EXPORT_FILE_BYTES + 1));
    }

    #[test]
    fn taking_the_passphrase_leaves_none_in_the_form() {
        let mut form = ExportForm {
            passphrase: "correct horse".into(),
            again: "correct horse".into(),
            ..ExportForm::default()
        };
        assert_eq!(form.take_passphrase().as_deref(), Ok("correct horse"));
        assert!(form.passphrase.is_empty() && form.again.is_empty());
        form.passphrase = "correct horse".into();
        form.again = "battery staple".into();
        assert_eq!(form.take_passphrase(), Err(PassphraseProblem::Different));
        assert!(form.passphrase.is_empty() && form.again.is_empty());
    }
}
