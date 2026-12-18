//! `delete_data_dir`: the wipe deletes Pulse's own files and nothing a
//! user may have put next to them.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use pulse_core::ports::BlobStore;
use pulse_crypto::MasterKey;
use pulse_storage::{StorageError, delete_data_dir, lock_data_dir, open_data_dir};

/// A data directory with a database, a blob file and the lock file, as
/// a Pulse that ran once leaves it.
async fn used_data_dir(dir: &Path) {
    let data = open_data_dir(lock_data_dir(dir).unwrap(), &MasterKey::generate().unwrap()).unwrap();
    data.blobs.put(b"attachment").await.unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn delete_data_dir_removes_the_directory_holding_only_pulse_files() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    used_data_dir(&dir).await;

    delete_data_dir(&dir).unwrap();

    assert!(!dir.exists());
    delete_data_dir(&dir).unwrap();
}

#[tokio::test]
async fn delete_data_dir_removes_only_pulse_files() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    used_data_dir(&dir).await;
    std::fs::write(dir.join("notes.txt"), b"mine").unwrap();
    std::fs::write(dir.join("blobs").join("photo.jpg"), b"mine too").unwrap();

    delete_data_dir(&dir).unwrap();

    assert_eq!(names(&dir), ["blobs", "notes.txt"]);
    assert_eq!(names(&dir.join("blobs")), ["photo.jpg"]);
}

#[cfg(unix)]
#[tokio::test]
async fn delete_data_dir_refuses_a_symlink() {
    let parent = tempfile::tempdir().unwrap();
    let target = parent.path().join("data");
    used_data_dir(&target).await;
    let link = parent.path().join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let refused = delete_data_dir(&link);

    assert!(
        matches!(refused, Err(StorageError::UnsafeDirectory(_))),
        "{refused:?}"
    );
    assert!(target.join("pulse.db").is_file());
    assert!(link.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn delete_data_dir_does_not_follow_a_symlink_inside() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    used_data_dir(&dir).await;
    let elsewhere = parent.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("kept.blob"), b"not Pulse's").unwrap();
    std::fs::remove_dir_all(dir.join("blobs")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.join("blobs")).unwrap();

    delete_data_dir(&dir).unwrap();

    assert_eq!(names(&dir), ["blobs"]);
    assert_eq!(names(&elsewhere), ["kept.blob"]);
}
