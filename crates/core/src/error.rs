//! The error type returned by the core's public API and by every port.

use crate::address::AddressError;

/// What went wrong, grouped so the UI can show a clear message and action
/// (spec §7). Messages must never contain mail content or addresses.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// The mail server could not be reached or the connection broke.
    #[error("network error: {0}")]
    Network(String),
    /// The provider rejected the credentials.
    #[error("authentication failed: {0}")]
    Auth(String),
    /// Local storage failed (database, blob files, keychain).
    #[error("storage error: {0}")]
    Storage(String),
    /// The server answered in an unexpected way.
    #[error("protocol error: {0}")]
    Protocol(String),
    /// The request itself is invalid (bad address, impossible state change…).
    #[error("invalid request: {0}")]
    Validation(String),
    /// The requested item does not exist.
    #[error("not found: {0}")]
    NotFound(String),
}

impl CoreError {
    /// Whether the same call may succeed later without anyone acting: only
    /// `Network` (an unreachable server, a dropped connection, a timeout).
    /// Callers retry these with backoff and report the others.
    #[must_use]
    pub const fn is_transient(&self) -> bool {
        matches!(self, Self::Network(_))
    }

    /// The same error, marked as the outgoing (SMTP) server's: an account has
    /// two servers, and the user must know which one to look at. Only the
    /// categories a mail server causes are marked.
    #[must_use]
    pub fn from_outgoing_server(self) -> Self {
        let mark = |detail: String| format!("{OUTGOING_SERVER}{detail}");
        match self {
            Self::Network(detail) => Self::Network(mark(detail)),
            Self::Auth(detail) => Self::Auth(mark(detail)),
            Self::Protocol(detail) => Self::Protocol(mark(detail)),
            other => other,
        }
    }

    /// Whether [`Self::from_outgoing_server`] marked the error. Read back
    /// from the message, as [`ExportFileError::of`] does: the categories are
    /// the facade's contract.
    #[must_use]
    pub fn is_from_outgoing_server(&self) -> bool {
        match self {
            Self::Network(detail) | Self::Auth(detail) | Self::Protocol(detail) => {
                detail.starts_with(OUTGOING_SERVER)
            }
            Self::Storage(_) | Self::Validation(_) | Self::NotFound(_) => false,
        }
    }
}

/// What [`CoreError::from_outgoing_server`] puts before the message.
const OUTGOING_SERVER: &str = "outgoing server: ";

/// Result alias used throughout the core and its ports.
pub type CoreResult<T> = Result<T, CoreError>;

impl From<AddressError> for CoreError {
    fn from(error: AddressError) -> Self {
        Self::Validation(error.to_string())
    }
}

impl From<crate::model::InvalidTransition> for CoreError {
    fn from(error: crate::model::InvalidTransition) -> Self {
        Self::Validation(error.to_string())
    }
}

/// Why an export file cannot be written or read
/// ([`ArchiveCodec`](crate::ports::ArchiveCodec)). Each becomes a
/// [`CoreError::Validation`] with the message below: the user can act on
/// every one (another passphrase, another file). The UI tells them apart
/// with [`ExportFileError::of`] to word each in the user's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExportFileError {
    /// The passphrase is shorter than
    /// [`MIN_PASSPHRASE_CHARS`](crate::ports::MIN_PASSPHRASE_CHARS).
    #[error("the passphrase must have at least 8 characters")]
    ShortPassphrase,
    /// The file is not a Pulse export file.
    #[error("not a Pulse export file")]
    NotAnExport,
    /// The file was written by a newer Pulse.
    #[error("the export file was made by a newer Pulse")]
    Newer,
    /// Decryption failed: the passphrase is wrong or the file was changed.
    #[error("wrong passphrase, or the file is damaged")]
    WrongPassphrase,
    /// The file decrypted but its content is not valid.
    #[error("the export file is damaged")]
    Damaged,
    /// The file is (or would be) over
    /// [`MAX_EXPORT_FILE_BYTES`](crate::ports::MAX_EXPORT_FILE_BYTES).
    #[error("the export is larger than 256 MB")]
    TooLarge,
}

impl ExportFileError {
    /// Every case.
    pub const ALL: [Self; 6] = [
        Self::ShortPassphrase,
        Self::NotAnExport,
        Self::Newer,
        Self::WrongPassphrase,
        Self::Damaged,
        Self::TooLarge,
    ];

    /// The export file error `error` came from, if it came from one.
    /// `CoreError` keeps its six categories (the facade's contract), so
    /// the case is read back from the `Validation` message, which only
    /// [`From<ExportFileError>`](CoreError::from) writes.
    #[must_use]
    pub fn of(error: &CoreError) -> Option<Self> {
        let CoreError::Validation(message) = error else {
            return None;
        };
        Self::ALL
            .into_iter()
            .find(|case| case.to_string() == *message)
    }
}

impl From<ExportFileError> for CoreError {
    fn from(error: ExportFileError) -> Self {
        Self::Validation(error.to_string())
    }
}

/// Why encrypted mail cannot be sent or taken back, or a key not be taken. Each becomes a
/// [`CoreError::Validation`] that the UI words with [`EncryptionError::of`],
/// as it does with [`ExportFileError`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EncryptionError {
    /// Somebody the message goes to has no key, or would no longer be
    /// hidden.
    #[error("not everybody can get the message encrypted")]
    NotForEverybody,
    /// The message was not to be encrypted, but the lock is closed by now.
    #[error("the message has to be encrypted")]
    LockClosed,
    /// The account has no key of its own, or the keychain does not give it
    /// out.
    #[error("the encryption key of the account is missing")]
    OwnKeyMissing,
    /// It goes out from another address of the user than the one their key
    /// is for.
    #[error("only mail from the main address can be encrypted")]
    OtherAddress,
    /// What was encrypted could not be decrypted again, as a check: it is
    /// too large, say.
    #[error("the encrypted message could not be read back")]
    NotReadBack,
    /// Somebody's key is not the one it was: another one came and the user
    /// did not decide yet, or the message was encrypted for the one before.
    #[error("the key of a reader changed")]
    KeyChanged,
    /// The file given for someone's key holds none.
    #[error("the file holds no key")]
    NotAKeyFile,
    /// The key in the file is not for this person's address.
    #[error("the key belongs to another address")]
    NotTheirKey,
    /// The key expired, was revoked, or is of a kind Pulse does not accept.
    #[error("the key cannot be used")]
    KeyNotUsable,
    /// The own key cannot be replaced while mail that carries it waits to be
    /// sent.
    #[error("there are messages that were not sent yet")]
    UnsentMail,
}

impl EncryptionError {
    /// Every case.
    pub const ALL: [Self; 10] = [
        Self::NotForEverybody,
        Self::LockClosed,
        Self::OwnKeyMissing,
        Self::OtherAddress,
        Self::NotReadBack,
        Self::KeyChanged,
        Self::NotAKeyFile,
        Self::NotTheirKey,
        Self::KeyNotUsable,
        Self::UnsentMail,
    ];

    /// The case `error` came from, if it came from one; see
    /// [`ExportFileError::of`].
    #[must_use]
    pub fn of(error: &CoreError) -> Option<Self> {
        let CoreError::Validation(message) = error else {
            return None;
        };
        Self::ALL
            .into_iter()
            .find(|case| case.to_string() == *message)
    }
}

impl From<EncryptionError> for CoreError {
    fn from(error: EncryptionError) -> Self {
        Self::Validation(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_network_errors_are_transient() {
        assert!(CoreError::Network("timeout".into()).is_transient());
        for error in [
            CoreError::Auth(String::new()),
            CoreError::Storage(String::new()),
            CoreError::Protocol(String::new()),
            CoreError::Validation(String::new()),
            CoreError::NotFound(String::new()),
        ] {
            assert!(!error.is_transient(), "{error:?}");
        }
    }

    #[test]
    fn errors_of_the_outgoing_server_keep_their_category() {
        for error in [
            CoreError::Network("timeout".into()),
            CoreError::Auth("refused".into()),
            CoreError::Protocol("certificate".into()),
        ] {
            assert!(!error.is_from_outgoing_server(), "{error:?}");
            let marked = error.clone().from_outgoing_server();
            assert!(marked.is_from_outgoing_server(), "{marked:?}");
            assert_eq!(
                std::mem::discriminant(&marked),
                std::mem::discriminant(&error)
            );
        }
        let storage = CoreError::Storage("keychain".into());
        assert_eq!(storage.clone().from_outgoing_server(), storage);
    }

    #[test]
    fn address_errors_become_validation_without_the_input() {
        let error = CoreError::from(AddressError::MissingAt);
        assert!(matches!(error, CoreError::Validation(_)));
        assert!(!error.to_string().contains("anna@pulse.example"));
    }

    #[test]
    fn export_file_errors_are_read_back_from_their_core_errors() {
        for case in ExportFileError::ALL {
            assert_eq!(ExportFileError::of(&CoreError::from(case)), Some(case));
        }
        let unique: std::collections::HashSet<_> = ExportFileError::ALL
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(unique.len(), ExportFileError::ALL.len(), "{unique:?}");
    }

    #[test]
    fn encryption_errors_are_read_back_from_their_core_errors() {
        for case in EncryptionError::ALL {
            let error = CoreError::from(case);
            assert_eq!(EncryptionError::of(&error), Some(case));
            assert_eq!(ExportFileError::of(&error), None);
        }
        let other = CoreError::Validation("this account is already added".into());
        assert_eq!(EncryptionError::of(&other), None);
    }

    #[test]
    fn other_errors_are_not_export_file_errors() {
        for error in [
            CoreError::Validation("this account is already added".into()),
            CoreError::Storage("not a Pulse export file".into()),
            CoreError::NotFound("the export file is damaged".into()),
        ] {
            assert_eq!(ExportFileError::of(&error), None, "{error:?}");
        }
    }
}
