//! What an export gives.

use std::fmt;

/// The file of an export, for the UI to write.
#[derive(Clone, PartialEq, Eq)]
pub struct ExportFile {
    /// Its bytes, encrypted under the passphrase.
    pub bytes: Vec<u8>,
    /// Whether the key of an account's encrypted mail is not in it, because
    /// the keychain lost it: the user counts on the file as its copy.
    pub key_missing: bool,
}

impl fmt::Debug for ExportFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExportFile")
            .field("len", &self.bytes.len())
            .field("key_missing", &self.key_missing)
            .finish()
    }
}
