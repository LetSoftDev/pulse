//! The export file port (ADR 0013): an [`Archive`] in and out of the bytes
//! of an encrypted export file. The format and the encryption are the
//! adapter's (`pulse-storage`); the rules every implementation shares are
//! here, so the fake and the real codec answer alike.

use async_trait::async_trait;

use crate::model::Archive;
use crate::{CoreError, CoreResult, Secret};

/// The largest export file Pulse writes or reads: 256 MiB (U29). Draft
/// files are the bulk of an export; past this an import would be refused,
/// so an export that big is refused before it is written.
pub const MAX_EXPORT_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// The fewest characters a passphrase has (U28), counted as Unicode
/// scalar values after NFC normalisation.
pub const MIN_PASSPHRASE_CHARS: usize = 8;

/// Turns an archive into the bytes of an export file and back.
///
/// Both run slow key derivation: implementations do it off the async
/// threads.
#[async_trait]
pub trait ArchiveCodec: Send + Sync {
    /// The export file holding `archive`, encrypted under `passphrase`.
    /// [`ExportFileError::ShortPassphrase`] for a passphrase under
    /// [`MIN_PASSPHRASE_CHARS`], [`ExportFileError::TooLarge`] for a file
    /// over [`MAX_EXPORT_FILE_BYTES`].
    async fn seal(&self, archive: Archive, passphrase: Secret) -> CoreResult<Vec<u8>>;

    /// The archive in `file`. [`ExportFileError`]s for a file that is
    /// too large, not an export, from a newer Pulse, damaged, or
    /// encrypted under another passphrase.
    async fn open(&self, file: Vec<u8>, passphrase: Secret) -> CoreResult<Archive>;
}

/// Why an export file cannot be written or read. Each becomes a
/// [`CoreError::Validation`] with the message below: the user can act on
/// every one (another passphrase, another file).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExportFileError {
    /// The passphrase is shorter than [`MIN_PASSPHRASE_CHARS`].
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
    /// The file is (or would be) over [`MAX_EXPORT_FILE_BYTES`].
    #[error("the export is larger than 256 MB")]
    TooLarge,
}

impl From<ExportFileError> for CoreError {
    fn from(error: ExportFileError) -> Self {
        Self::Validation(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_file_errors_are_validation_errors() {
        assert_eq!(
            CoreError::from(ExportFileError::WrongPassphrase),
            CoreError::Validation("wrong passphrase, or the file is damaged".into())
        );
        assert_eq!(MAX_EXPORT_FILE_BYTES, 256 * 1024 * 1024);
    }
}
