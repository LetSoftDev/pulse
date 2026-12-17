//! Spec §11: mail content, addresses and blobs never appear in plaintext on
//! disk, and the database refuses a wrong key. `secure_delete` is checked in
//! `database::tests`; durability cannot be tested here.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use pulse_core::CoreError;
use pulse_core::ports::{AccountRepo, BlobStore, MessageRepo};
use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
use pulse_crypto::{KeyPurpose, MasterKey};
use pulse_storage::{FileBlobStore, SqliteStore, StorageError};

const MARKER: &str = "PULSE-MARKER-7f3a9c";
const PEER: &str = "anna.marker@pulse.example";

fn file_contains(path: &Path, needle: &str) -> bool {
    std::fs::read(path)
        .map(|bytes| {
            bytes
                .windows(needle.len())
                .any(|window| window == needle.as_bytes())
        })
        .unwrap_or(false)
}

/// Scans every file under `dir` (recursively, so WAL, SHM and blob files
/// are included) for the plaintext markers.
fn assert_no_plaintext(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_no_plaintext(&path);
        } else {
            assert!(
                !file_contains(&path, MARKER),
                "marker found in {}",
                path.display()
            );
            assert!(
                !file_contains(&path, PEER),
                "address found in {}",
                path.display()
            );
        }
    }
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn database_files_never_contain_mail_content() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pulse.db");
    let master = MasterKey::generate().unwrap();
    {
        let store = SqliteStore::open(&path, &master.derive(KeyPurpose::Database)).unwrap();
        let account = account();
        store.insert_account(&account).await.unwrap();
        let mut message = incoming("m1@pulse.example", PEER, &[OWNER], 1_000);
        message.subject = Some(MARKER.into());
        message.body_text = format!("The code is {MARKER}");
        store
            .ingest(&batch(&account, vec![message], None))
            .await
            .unwrap();
        assert_no_plaintext(dir.path()); // while the WAL is live
    }
    assert_no_plaintext(dir.path()); // after close and checkpoint

    let wrong = MasterKey::generate().unwrap().derive(KeyPurpose::Database);
    assert!(matches!(
        SqliteStore::open(&path, &wrong),
        Err(StorageError::WrongKey)
    ));
    assert!(SqliteStore::open(&path, &master.derive(KeyPurpose::Database)).is_ok());
}

#[tokio::test]
async fn blobs_are_encrypted_and_tamper_evident() {
    let dir = tempfile::tempdir().unwrap();
    let key = MasterKey::generate().unwrap().derive(KeyPurpose::Blob);
    let store = FileBlobStore::open(dir.path(), key).unwrap();
    let first = store
        .put(format!("attachment {MARKER} {PEER}").as_bytes())
        .await
        .unwrap();
    let second = store.put(b"another attachment").await.unwrap();
    assert_no_plaintext(dir.path());
    // Only `<uuid>.blob` files: no names derived from content, no leftovers.
    assert_eq!(file_names(dir.path()), {
        let mut expected = vec![format!("{first}.blob"), format!("{second}.blob")];
        expected.sort();
        expected
    });

    // Flipping a byte is detected.
    let first_path = dir.path().join(format!("{first}.blob"));
    let original = std::fs::read(&first_path).unwrap();
    let mut bytes = original.clone();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&first_path, &bytes).unwrap();
    assert!(matches!(store.get(first).await, Err(CoreError::Storage(_))));

    // A blob copied under another id is detected (the id is authenticated).
    let second_path = dir.path().join(format!("{second}.blob"));
    let second_bytes = std::fs::read(&second_path).unwrap();
    std::fs::write(&first_path, &second_bytes).unwrap();
    assert!(matches!(store.get(first).await, Err(CoreError::Storage(_))));

    // Swapping two valid files (renaming one to the other's id) fails both ways.
    std::fs::write(&first_path, &original).unwrap();
    assert!(store.get(first).await.is_ok());
    std::fs::write(&first_path, &second_bytes).unwrap();
    std::fs::write(&second_path, &original).unwrap();
    assert!(matches!(store.get(first).await, Err(CoreError::Storage(_))));
    assert!(matches!(
        store.get(second).await,
        Err(CoreError::Storage(_))
    ));
}

#[tokio::test]
async fn malformed_blob_files_are_errors_not_panics() {
    let dir = tempfile::tempdir().unwrap();
    let key = MasterKey::generate().unwrap().derive(KeyPurpose::Blob);
    let store = FileBlobStore::open(dir.path(), key).unwrap();
    let id = store.put(b"payload").await.unwrap();
    let path = dir.path().join(format!("{id}.blob"));
    let valid = std::fs::read(&path).unwrap();

    let mut wrong_magic = valid.clone();
    wrong_magic[0] ^= 0xff;
    let mut wrong_version = valid.clone();
    wrong_version[4] = 99;
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("magic only", valid[..4].to_vec()),
        ("header only", valid[..5].to_vec()),
        ("truncated nonce", valid[..20].to_vec()),
        ("nonce only", valid[..5 + 24].to_vec()),
        ("truncated tag", valid[..valid.len() - 1].to_vec()),
        ("wrong magic", wrong_magic),
        ("wrong version", wrong_version),
    ];
    for (name, bytes) in cases {
        std::fs::write(&path, bytes).unwrap();
        assert!(
            matches!(store.get(id).await, Err(CoreError::Storage(_))),
            "{name} must be a storage error"
        );
    }
}

#[tokio::test]
async fn the_blob_key_purpose_is_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let wrong = MasterKey::generate().unwrap().derive(KeyPurpose::Database);
    assert!(matches!(
        FileBlobStore::open(dir.path(), wrong),
        Err(StorageError::WrongKeyPurpose)
    ));
}
