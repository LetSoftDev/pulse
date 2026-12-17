//! Directories and files only the OS user can read. Shared by the data
//! directory ([`open_data_dir`](crate::open_data_dir)) and the blob store.

use std::io::ErrorKind;
use std::path::Path;

use crate::StorageError;

/// Creates `dir` (and missing parents) with mode 0700, or tightens an
/// existing one to 0700. Refuses a symlink or a non-directory, so a planted
/// link cannot redirect our files elsewhere.
pub(crate) fn prepare_private_dir(dir: &Path) -> Result<(), StorageError> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(dir) {
        // An existing non-directory (or symlink) is judged below.
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        other => other?,
    }
    // Judge the path itself, not what a symlink points to.
    let metadata = std::fs::symlink_metadata(dir)?;
    if metadata.file_type().is_symlink() {
        return Err(StorageError::UnsafeDirectory("path is a symlink"));
    }
    if !metadata.is_dir() {
        return Err(StorageError::UnsafeDirectory("path is not a directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    // Makes the directory entry durable too (see `blobs::write_atomically`).
    sync_dir(dir)?;
    Ok(())
}

/// Sets an existing file to mode 0600; a missing file is skipped. No-op off
/// unix.
///
/// For files that a library creates under the process umask (SQLite's
/// database, WAL and shared-memory files are often 0644).
pub(crate) fn make_file_private(path: &Path) -> Result<(), StorageError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            other => other?,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// Flushes directory entries (creation, rename) to disk. No-op off unix,
/// where directories cannot be opened for syncing.
pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}
