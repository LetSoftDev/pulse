//! An [`ArchiveCodec`] that keeps archives in memory, so export and import
//! are tested without key derivation.

use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;

use crate::model::Archive;
use crate::ports::{ArchiveCodec, ExportFileError, MAX_EXPORT_FILE_BYTES, MIN_PASSPHRASE_CHARS};
use crate::{CoreResult, Secret};

/// What every "file" of [`FakeArchiveCodec`] starts with.
const MAGIC: &[u8] = b"FAKE-PULSE-EXPORT-";

/// "Seals" an archive by keeping it with its passphrase and returning a
/// short token as the file; "opens" a token sealed by the same codec.
/// Errors are those of the real codec: a passphrase under 8 characters
/// (counted without NFC normalisation), a file over 256 MiB, bytes it
/// did not seal, a wrong passphrase. Share one between two cores to
/// export from one and import into the other.
#[derive(Debug, Default)]
pub struct FakeArchiveCodec {
    sealed: Mutex<Vec<(Secret, Archive)>>,
}

impl FakeArchiveCodec {
    /// Nothing sealed yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every archive sealed so far, oldest first: what the exports held.
    #[must_use]
    pub fn sealed(&self) -> Vec<Archive> {
        self.lock()
            .iter()
            .map(|(_, archive)| archive.clone())
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(Secret, Archive)>> {
        self.sealed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `ShortPassphrase` unless `passphrase` has enough characters.
fn check(passphrase: &Secret) -> CoreResult<()> {
    if passphrase.expose_text()?.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(ExportFileError::ShortPassphrase.into());
    }
    Ok(())
}

#[async_trait]
impl ArchiveCodec for FakeArchiveCodec {
    async fn seal(&self, archive: Archive, passphrase: Secret) -> CoreResult<Vec<u8>> {
        check(&passphrase)?;
        let mut sealed = self.lock();
        let token = [MAGIC, sealed.len().to_string().as_bytes()].concat();
        sealed.push((passphrase, archive));
        Ok(token)
    }

    async fn open(&self, file: Vec<u8>, passphrase: Secret) -> CoreResult<Archive> {
        if file.len() as u64 > MAX_EXPORT_FILE_BYTES {
            return Err(ExportFileError::TooLarge.into());
        }
        check(&passphrase)?;
        let index = file
            .strip_prefix(MAGIC)
            .and_then(|rest| std::str::from_utf8(rest).ok())
            .and_then(|rest| rest.parse::<usize>().ok());
        let sealed = self.lock();
        let Some((key, archive)) = index.and_then(|index| sealed.get(index)) else {
            return Err(ExportFileError::NotAnExport.into());
        };
        if key.expose() != passphrase.expose() {
            return Err(ExportFileError::WrongPassphrase.into());
        }
        Ok(archive.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CoreError;
    use crate::model::Settings;

    fn empty() -> Archive {
        Archive {
            settings: Settings::default(),
            accounts: Vec::new(),
            contacts: Vec::new(),
            conversations: Vec::new(),
            drafts: Vec::new(),
            blocked: Vec::new(),
            confirmed: Vec::new(),
            templates: Vec::new(),
            joined: Vec::new(),
        }
    }

    fn secret(text: &str) -> Secret {
        Secret::from(text.to_owned())
    }

    #[tokio::test]
    async fn the_fake_codec_answers_as_the_real_one() {
        let codec = FakeArchiveCodec::new();
        let file = codec.seal(empty(), secret("correct horse")).await.unwrap();
        assert!(
            codec
                .open(file.clone(), secret("correct horse"))
                .await
                .unwrap()
                == empty()
        );
        let error = |e: ExportFileError| Err::<Archive, _>(CoreError::from(e));
        assert_eq!(
            codec.open(file.clone(), secret("battery staple")).await,
            error(ExportFileError::WrongPassphrase)
        );
        assert_eq!(
            codec.open(b"%PDF".to_vec(), secret("correct horse")).await,
            error(ExportFileError::NotAnExport)
        );
        assert_eq!(
            codec.open(file, secret("short")).await,
            error(ExportFileError::ShortPassphrase)
        );
        assert!(codec.seal(empty(), secret("short")).await.is_err());
        assert_eq!(codec.sealed().len(), 1);
    }
}
