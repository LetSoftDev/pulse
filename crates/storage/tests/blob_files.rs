//! File-level behaviour of `FileBlobStore` the shared contract cannot
//! express: concurrency, permissions and leftovers.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use pulse_core::ports::BlobStore;
use pulse_crypto::{KeyPurpose, MasterKey, PurposeKey};
use pulse_storage::{FileBlobStore, StorageError};

fn blob_key() -> PurposeKey {
    MasterKey::generate().unwrap().derive(KeyPurpose::Blob)
}

#[test]
fn debug_hides_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileBlobStore::open(dir.path().join("blobs"), blob_key()).unwrap();
    let debug = format!("{store:?}");
    assert_eq!(debug, "FileBlobStore { .. }");
}

#[tokio::test]
async fn usage_bytes_survives_concurrent_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = dir.path().join("blobs");
    let store = Arc::new(FileBlobStore::open(&blobs, blob_key()).unwrap());
    // Files are planted directly (usage only counts sizes): `put` fsyncs and
    // would make this test slow.
    let mut ids = Vec::new();
    for _ in 0..1_000 {
        let id = pulse_core::BlobId::new();
        std::fs::write(blobs.join(format!("{id}.blob")), b"x").unwrap();
        ids.push(id);
    }
    let deleter = {
        let store = Arc::clone(&store);
        tokio::spawn(async move {
            for id in ids {
                store.delete(id).await.unwrap();
            }
        })
    };
    while !deleter.is_finished() {
        store.usage_bytes().await.unwrap();
    }
    deleter.await.unwrap();
    assert_eq!(store.usage_bytes().await.unwrap(), 0);
}

#[test]
fn open_removes_stale_temporary_files() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = dir.path().join("blobs");
    std::fs::create_dir(&blobs).unwrap();
    std::fs::write(blobs.join("left-over.tmp"), b"half").unwrap();
    std::fs::write(blobs.join("keep.blob"), b"kept").unwrap();
    FileBlobStore::open(&blobs, blob_key()).unwrap();
    assert!(!blobs.join("left-over.tmp").exists());
    assert!(blobs.join("keep.blob").exists());
}

#[test]
fn a_directory_named_like_a_temporary_file_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = dir.path().join("blobs");
    std::fs::create_dir_all(blobs.join("weird.tmp")).unwrap();
    FileBlobStore::open(&blobs, blob_key()).unwrap();
    assert!(blobs.join("weird.tmp").is_dir());
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn mode(path: &std::path::Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[tokio::test]
    async fn open_tightens_permissions_and_files_are_private() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = dir.path().join("blobs");
        std::fs::create_dir(&blobs).unwrap();
        std::fs::set_permissions(&blobs, std::fs::Permissions::from_mode(0o755)).unwrap();
        let store = FileBlobStore::open(&blobs, blob_key()).unwrap();
        assert_eq!(mode(&blobs), 0o700);
        let id = store.put(b"secret").await.unwrap();
        assert_eq!(mode(&blobs.join(format!("{id}.blob"))), 0o600);
    }

    #[test]
    fn a_symlinked_directory_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("elsewhere");
        std::fs::create_dir(&target).unwrap();
        let link = dir.path().join("blobs");
        symlink(&target, &link).unwrap();
        assert!(matches!(
            FileBlobStore::open(&link, blob_key()),
            Err(StorageError::UnsafeDirectory(_))
        ));
    }

    #[test]
    fn a_regular_file_instead_of_a_directory_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("blobs");
        std::fs::write(&file, b"").unwrap();
        assert!(matches!(
            FileBlobStore::open(&file, blob_key()),
            Err(StorageError::UnsafeDirectory(_))
        ));
    }
}

/// Only blob files are listed: a temporary file (a write in progress or
/// left by a crash) and a file of another name are not blobs.
#[tokio::test]
async fn ids_skip_temporary_and_foreign_files() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = dir.path().join("blobs");
    let store = FileBlobStore::open(&blobs, blob_key()).unwrap();
    let kept = store.put(b"kept").await.unwrap();
    std::fs::write(
        blobs.join(format!("{}.tmp", pulse_core::BlobId::new())),
        b"x",
    )
    .unwrap();
    std::fs::write(blobs.join("notes.txt"), b"x").unwrap();
    std::fs::write(blobs.join("not-a-uuid.blob"), b"x").unwrap();

    assert_eq!(store.ids().await.unwrap(), vec![kept]);
}
