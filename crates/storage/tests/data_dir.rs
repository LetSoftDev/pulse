//! `open_data_dir`: the one entry point that lays out and opens the data
//! directory (database plus blob files) from the master key.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use pulse_core::ports::{AccountRepo, BlobStore};
use pulse_core::testing::fixtures::account;
use pulse_crypto::MasterKey;
use pulse_storage::{DataDir, StorageError, has_database, lock_data_dir, open_data_dir};

#[test]
fn a_fresh_directory_gets_the_database_and_the_blob_directory() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    open_data_dir(
        lock_data_dir(&dir).unwrap(),
        &MasterKey::generate().unwrap(),
    )
    .unwrap();
    assert!(dir.join("pulse.db").is_file());
    assert!(dir.join("blobs").is_dir());
}

#[tokio::test]
async fn reopening_with_the_same_master_key_reads_the_data_back() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    let master = MasterKey::generate().unwrap();
    let account = account();
    let blob = {
        let data = open_data_dir(lock_data_dir(&dir).unwrap(), &master).unwrap();
        data.store.insert_account(&account).await.unwrap();
        data.blobs.put(b"attachment").await.unwrap()
    };

    let data = open_data_dir(lock_data_dir(&dir).unwrap(), &master).unwrap();
    assert_eq!(data.store.account(account.id).await.unwrap(), account);
    assert_eq!(data.blobs.get(blob).await.unwrap(), b"attachment");
}

#[test]
fn another_master_key_is_refused() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    drop(
        open_data_dir(
            lock_data_dir(&dir).unwrap(),
            &MasterKey::generate().unwrap(),
        )
        .unwrap(),
    );
    assert!(matches!(
        open_data_dir(
            lock_data_dir(&dir).unwrap(),
            &MasterKey::generate().unwrap()
        ),
        Err(StorageError::WrongKey)
    ));
}

/// An emptied or deleted database must not become a new, empty one: the
/// cleanup at start would then delete every file the old one had stored
/// (audit 2026-12-23, item 7).
#[tokio::test]
async fn a_lost_database_is_never_replaced() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    let master = MasterKey::generate().unwrap();
    let blob = {
        let data = open_data_dir(lock_data_dir(&dir).unwrap(), &master).unwrap();
        data.blobs.put(b"attachment").await.unwrap()
    };
    let database = dir.join("pulse.db");
    let kept = std::fs::read(&database).unwrap();
    for side in ["pulse.db-wal", "pulse.db-shm"] {
        let _ = std::fs::remove_file(dir.join(side));
    }

    std::fs::write(&database, b"").unwrap();
    let emptied = open_data_dir(lock_data_dir(&dir).unwrap(), &master);
    assert!(matches!(emptied, Err(StorageError::DatabaseLost)));
    assert_eq!(std::fs::metadata(&database).unwrap().len(), 0, "untouched");

    std::fs::remove_file(&database).unwrap();
    let missing = open_data_dir(lock_data_dir(&dir).unwrap(), &master);
    assert!(matches!(missing, Err(StorageError::DatabaseLost)));
    assert!(!database.exists(), "no new database");

    // Restored from a backup, it opens with its files.
    std::fs::write(&database, kept).unwrap();
    let data = open_data_dir(lock_data_dir(&dir).unwrap(), &master).unwrap();
    assert_eq!(data.blobs.get(blob).await.unwrap(), b"attachment");
}

/// Pulse stopped before the first database had a page: nothing was lost.
#[test]
fn a_first_start_cut_short_begins_again() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    let lock = lock_data_dir(&dir).unwrap();
    std::fs::write(dir.join("pulse.db"), b"").unwrap();
    open_data_dir(lock, &MasterKey::generate().unwrap()).unwrap();
}

/// A long write (an ingest batch) must not hold up the chat list: reads
/// use their own connection and see the last commit (WAL).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reads_do_not_wait_for_a_write_in_progress() {
    let parent = tempfile::tempdir().unwrap();
    let data = open_data_dir(
        lock_data_dir(&parent.path().join("data")).unwrap(),
        &MasterKey::generate().unwrap(),
    )
    .unwrap();
    data.store.insert_account(&account()).await.unwrap();
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let db = data.store.database().clone();
    let writer = tokio::spawn(async move {
        db.call(move |conn| {
            let tx = conn.transaction()?;
            tx.execute("UPDATE accounts SET display_name = 'x'", [])?;
            entered_tx.send(()).unwrap();
            released.recv().unwrap();
            tx.commit()?;
            Ok(())
        })
        .await
    });
    tokio::task::spawn_blocking(move || entered.recv().unwrap())
        .await
        .unwrap();
    let read = tokio::time::timeout(Duration::from_secs(2), data.store.accounts()).await;
    release.send(()).unwrap();
    writer.await.unwrap().unwrap();
    assert_eq!(
        read.expect("the read waited for the writer").unwrap().len(),
        1
    );
}

#[test]
fn a_second_lock_on_the_data_dir_is_refused_until_the_first_is_dropped() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    let first = lock_data_dir(&dir).unwrap();
    assert!(matches!(lock_data_dir(&dir), Err(StorageError::Locked)));
    drop(first);
    lock_data_dir(&dir).unwrap();
}

#[test]
fn has_database_is_false_until_the_database_is_created() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    assert!(!has_database(&dir).unwrap());
    let lock = lock_data_dir(&dir).unwrap();
    assert!(
        !has_database(&dir).unwrap(),
        "the lock file is not a database"
    );
    open_data_dir(lock, &MasterKey::generate().unwrap()).unwrap();
    assert!(has_database(&dir).unwrap());
}

/// "Cannot tell" is not "no database": an error other than not-found
/// (here a directory that may not be searched) is reported, so the
/// runtime never makes a new key over data it could not see.
#[cfg(unix)]
#[test]
fn has_database_reports_a_directory_it_cannot_look_into() {
    use std::os::unix::fs::PermissionsExt;
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("probe"), b"").unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o600)).unwrap();
    let as_root = std::fs::symlink_metadata(dir.join("probe")).is_ok();
    let result = has_database(&dir);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    if as_root {
        return; // root may search any directory: nothing to check.
    }
    assert!(matches!(result, Err(StorageError::Io(_))), "{result:?}");
}

/// The lock lives as long as anything that can write to the directory:
/// a store or blob handle kept after the rest is dropped still holds it,
/// so a second open can never race it.
#[tokio::test]
async fn the_lock_is_held_while_any_store_handle_lives() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    let data = open_data_dir(
        lock_data_dir(&dir).unwrap(),
        &MasterKey::generate().unwrap(),
    )
    .unwrap();
    let DataDir { store, blobs } = data;
    drop(store);
    assert!(matches!(lock_data_dir(&dir), Err(StorageError::Locked)));
    drop(blobs);
    lock_data_dir(&dir).unwrap();
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    use super::*;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_fresh_directory_and_its_files_are_private() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("data");
        let data = open_data_dir(
            lock_data_dir(&dir).unwrap(),
            &MasterKey::generate().unwrap(),
        )
        .unwrap();
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("blobs")), 0o700);
        // The WAL and shared-memory files exist while the database is open.
        for file in ["pulse.lock", "pulse.db", "pulse.db-wal", "pulse.db-shm"] {
            let path = dir.join(file);
            assert!(path.exists(), "{file} should exist while open");
            assert_eq!(mode(&path), 0o600, "{file}");
        }
        drop(data);
    }

    /// SQLite deletes `-wal` and `-shm` when the last connection closes
    /// and creates them again on the next open, outside `open_data_dir`'s
    /// chmod. It gives them the database file's mode; this pins that, so
    /// a SQLite or VFS change that breaks it fails here.
    #[tokio::test]
    async fn recreated_wal_and_shm_files_stay_private() {
        use pulse_crypto::KeyPurpose;
        use pulse_storage::SqliteStore;

        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("data");
        let master = MasterKey::generate().unwrap();
        let data = open_data_dir(lock_data_dir(&dir).unwrap(), &master).unwrap();
        data.store.insert_account(&account()).await.unwrap();
        drop(data);
        assert!(!dir.join("pulse.db-wal").exists(), "removed on close");

        let store =
            SqliteStore::open(&dir.join("pulse.db"), &master.derive(KeyPurpose::Database)).unwrap();
        store
            .insert_account(&pulse_core::testing::fixtures::account_at(
                "ben@pulse.example",
            ))
            .await
            .unwrap();
        for file in ["pulse.db-wal", "pulse.db-shm"] {
            let path = dir.join(file);
            assert!(path.exists(), "{file} recreated");
            assert_eq!(mode(&path), 0o600, "{file}");
        }
    }

    #[test]
    fn a_loose_existing_directory_is_tightened() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("data");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        open_data_dir(
            lock_data_dir(&dir).unwrap(),
            &MasterKey::generate().unwrap(),
        )
        .unwrap();
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn a_symlinked_directory_is_refused() {
        let parent = tempfile::tempdir().unwrap();
        let target = parent.path().join("elsewhere");
        std::fs::create_dir(&target).unwrap();
        let link = parent.path().join("data");
        symlink(&target, &link).unwrap();
        assert!(matches!(
            lock_data_dir(&link),
            Err(StorageError::UnsafeDirectory(_))
        ));
        assert!(!target.join("pulse.db").exists());
    }
}
