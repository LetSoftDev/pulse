//! [`PassphraseArchiveCodec`]: the `pulse-core` [`ArchiveCodec`] port.
//!
//! The passphrase is NFC-normalised first (as `pulse-crypto` asks), so the
//! same text typed on another keyboard or platform opens the file.
//!
//! Zeroized when dropped: the normalised copy of the passphrase, and the
//! plaintext JSON buffer, sized once so no reallocation leaves a copy
//! behind. Not zeroized: the archive's own values (texts, addresses,
//! file contents) and, when a file is opened, each file's base64 text
//! while it is decoded; they are ordinary heap memory, like the same data
//! in the rest of the app.

use std::io;

use async_trait::async_trait;
use icu_normalizer::ComposingNormalizerBorrowed;
use pulse_core::model::Archive;
use pulse_core::ports::{
    ArchiveCodec, ExportFileError, MAX_EXPORT_FILE_BYTES, MIN_PASSPHRASE_CHARS,
};
use pulse_core::{CoreError, CoreResult, Secret};
use pulse_crypto::{CryptoError, KdfParams, open_with_passphrase, seal_with_passphrase};
use zeroize::Zeroizing;

use super::format::{ExportFileV1, FORMAT, Header, VERSIONS};
use crate::StorageError;

/// What the `PLSP` envelope adds to the JSON: a 33-byte header, a 24-byte
/// nonce and a 16-byte tag, rounded up.
const ENVELOPE_BYTES: u64 = 128;

/// Seals archives as export files and opens them again.
#[derive(Clone, Copy, Debug)]
pub struct PassphraseArchiveCodec {
    params: KdfParams,
    limit: u64,
}

impl PassphraseArchiveCodec {
    /// A codec deriving keys with `params` (tests use the cheapest).
    #[must_use]
    pub const fn new(params: KdfParams) -> Self {
        Self {
            params,
            limit: MAX_EXPORT_FILE_BYTES,
        }
    }

    /// The same codec refusing files over `limit` bytes, so the size
    /// checks are tested without a 256 MiB file.
    #[cfg(test)]
    pub(super) const fn with_limit(self, limit: u64) -> Self {
        Self { limit, ..self }
    }
}

impl Default for PassphraseArchiveCodec {
    /// [`KdfParams::default`]: 64 MiB, 3 passes.
    fn default() -> Self {
        Self::new(KdfParams::default())
    }
}

#[async_trait]
impl ArchiveCodec for PassphraseArchiveCodec {
    async fn seal(&self, archive: Archive, passphrase: Secret) -> CoreResult<Vec<u8>> {
        let passphrase = normalized(&passphrase)?;
        let Self { params, limit } = *self;
        blocking(move || {
            let file = ExportFileV1::from_archive(archive);
            let json = to_json(&file, limit)?;
            seal_with_passphrase(&passphrase, &json, params).map_err(seal_error)
        })
        .await
    }

    async fn open(&self, file: Vec<u8>, passphrase: Secret) -> CoreResult<Archive> {
        if u64::try_from(file.len()).map_or(true, |length| length > self.limit) {
            return Err(ExportFileError::TooLarge.into());
        }
        let passphrase = normalized(&passphrase)?;
        blocking(move || {
            let json = open_with_passphrase(&passphrase, &file).map_err(open_error)?;
            Ok(parse(&json)?)
        })
        .await
    }
}

/// The NFC form of `passphrase`, if it has enough characters.
fn normalized(passphrase: &Secret) -> CoreResult<Zeroizing<String>> {
    let text = passphrase.expose_text()?;
    let nfc = Zeroizing::new(
        ComposingNormalizerBorrowed::new_nfc()
            .normalize(text)
            .into_owned(),
    );
    if nfc.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(ExportFileError::ShortPassphrase.into());
    }
    Ok(nfc)
}

/// Key derivation takes about half a second: off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> CoreResult<T> + Send + 'static,
) -> CoreResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| CoreError::from(StorageError::TaskFailed))?
}

/// `file` as JSON in a buffer of exactly its size; measured first, so a
/// file over `limit` is refused before the buffer is made.
fn to_json(file: &ExportFileV1, limit: u64) -> CoreResult<Zeroizing<Vec<u8>>> {
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, file).map_err(|_| json_error())?;
    if counter.0.saturating_add(ENVELOPE_BYTES) > limit {
        return Err(ExportFileError::TooLarge.into());
    }
    let length = usize::try_from(counter.0).map_err(|_| ExportFileError::TooLarge)?;
    let mut json = Zeroizing::new(Vec::with_capacity(length));
    serde_json::to_writer(&mut *json, file).map_err(|_| json_error())?;
    Ok(json)
}

/// Counts the bytes written to it.
struct Counter(u64);

impl io::Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len() as u64);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The archive in decrypted `json`. Its error text is never passed on:
/// `serde_json` quotes the input in it.
fn parse(json: &[u8]) -> Result<Archive, ExportFileError> {
    let header: Header = serde_json::from_slice(json).map_err(|_| ExportFileError::Damaged)?;
    if header.format != FORMAT {
        return Err(ExportFileError::NotAnExport);
    }
    if header.version > *VERSIONS.end() {
        return Err(ExportFileError::Newer);
    }
    if header.version < *VERSIONS.start() {
        return Err(ExportFileError::Damaged);
    }
    let file: ExportFileV1 = serde_json::from_slice(json).map_err(|_| ExportFileError::Damaged)?;
    file.into_archive()
}

fn json_error() -> CoreError {
    CoreError::Storage("the export could not be written".into())
}

fn seal_error(error: CryptoError) -> CoreError {
    match error {
        CryptoError::EmptyPassphrase => ExportFileError::ShortPassphrase.into(),
        other => StorageError::Crypto(other).into(),
    }
}

/// A tampered cost parameter fails as a wrong passphrase does (I7): both
/// mean the file is not the one sealed with this passphrase.
fn open_error(error: CryptoError) -> CoreError {
    match error {
        CryptoError::Format => ExportFileError::NotAnExport.into(),
        CryptoError::Decrypt | CryptoError::KdfParams => ExportFileError::WrongPassphrase.into(),
        CryptoError::EmptyPassphrase => ExportFileError::ShortPassphrase.into(),
        other => StorageError::Crypto(other).into(),
    }
}
