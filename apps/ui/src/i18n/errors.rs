//! A [`CoreError`] as the user reads it (plan decision 9).

use pulse_core::{CoreError, EncryptionError, ExportFileError};

use super::Strings;

/// What an error screen or line shows: a sentence for the error's
/// category and, for `Validation` and `NotFound`, the core's own detail.
/// The detail is English and never holds mail content (spec §7); it is
/// the useful part of "this address is already added". An export file
/// error and one of encrypted mail have a sentence of their own in the
/// user's language instead.
#[derive(Clone, PartialEq, Eq)]
pub struct ErrorText {
    /// The localized sentence.
    pub headline: &'static str,
    /// The core's detail, shown muted under the headline.
    pub detail: Option<String>,
}

/// The text for `error`.
#[must_use]
pub fn error_text(s: &Strings, error: &CoreError) -> ErrorText {
    let own_text = ExportFileError::of(error)
        .map(|case| export_file_text(s, case))
        .or_else(|| EncryptionError::of(error).map(|case| encryption_text(s, case)));
    if let Some(headline) = own_text {
        return ErrorText {
            headline,
            detail: None,
        };
    }
    if error.is_from_outgoing_server() {
        let headline = match error {
            CoreError::Network(_) => s.error_outgoing_network,
            CoreError::Auth(_) => s.error_outgoing_auth,
            _ => s.error_outgoing_protocol,
        };
        return ErrorText {
            headline,
            detail: None,
        };
    }
    let (headline, detail) = match error {
        CoreError::Network(_) => (s.error_network, None),
        CoreError::Auth(_) => (s.error_auth, None),
        CoreError::Storage(_) => (s.error_storage, None),
        CoreError::Protocol(_) => (s.error_protocol, None),
        CoreError::Validation(detail) => (s.error_validation, Some(detail.clone())),
        CoreError::NotFound(detail) => (s.error_not_found, Some(detail.clone())),
    };
    ErrorText { headline, detail }
}

/// What the export and import forms say for `case`.
const fn export_file_text(s: &Strings, case: ExportFileError) -> &'static str {
    match case {
        ExportFileError::ShortPassphrase => s.passphrase_too_short,
        ExportFileError::NotAnExport => s.export_error_not_an_export,
        ExportFileError::Newer => s.export_error_newer,
        ExportFileError::WrongPassphrase => s.export_error_wrong_passphrase,
        ExportFileError::Damaged => s.export_error_damaged,
        ExportFileError::TooLarge => s.export_error_too_large,
    }
}

/// What is said when encrypted mail cannot be sent or read again, or a key
/// not be taken.
const fn encryption_text(s: &Strings, case: EncryptionError) -> &'static str {
    match case {
        EncryptionError::NotForEverybody => s.error_not_for_everybody,
        EncryptionError::LockClosed => s.error_lock_closed,
        EncryptionError::OwnKeyMissing => s.error_own_key_missing,
        EncryptionError::NotReadBack => s.error_not_read_back,
        EncryptionError::KeyChanged => s.error_key_changed,
        EncryptionError::NotAKeyFile => s.error_not_a_key_file,
        EncryptionError::NotTheirKey => s.error_not_their_key,
        EncryptionError::KeyNotUsable => s.error_key_not_usable,
        EncryptionError::OtherAddress => s.error_other_address,
        EncryptionError::UnsentMail => s.error_unsent_mail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, RU};

    #[test]
    fn each_category_has_a_sentence() {
        let errors = [
            CoreError::Network("x".into()),
            CoreError::Auth("x".into()),
            CoreError::Storage("x".into()),
            CoreError::Protocol("x".into()),
            CoreError::Validation("x".into()),
            CoreError::NotFound("x".into()),
        ];
        let headlines: Vec<_> = errors.iter().map(|e| error_text(&EN, e).headline).collect();
        let mut unique = headlines.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), errors.len(), "{headlines:?}");
    }

    #[test]
    fn errors_with_a_text_of_their_own_are_worded_in_the_language() {
        for strings in [&EN, &RU] {
            let files = ExportFileError::ALL.map(CoreError::from);
            let encryption = EncryptionError::ALL.map(CoreError::from);
            let headlines: Vec<_> = files
                .into_iter()
                .chain(encryption)
                .map(|case| {
                    let text = error_text(strings, &case);
                    assert_eq!(text.detail, None, "{case:?}: no English detail");
                    assert_ne!(text.headline, strings.error_validation, "{case:?}");
                    text.headline
                })
                .collect();
            let mut unique = headlines.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), headlines.len(), "{headlines:?}");
        }
        let short = CoreError::from(ExportFileError::ShortPassphrase);
        assert_eq!(error_text(&RU, &short).headline, RU.passphrase_too_short);
    }

    #[test]
    fn validation_keeps_the_core_detail() {
        let text = error_text(&RU, &CoreError::Validation("x".into()));
        assert_eq!(text.headline, RU.error_validation);
        assert_eq!(text.detail.as_deref(), Some("x"));
        let network = error_text(&RU, &CoreError::Network("host".into()));
        assert_eq!(network.detail, None, "network details may name hosts");
    }
}
