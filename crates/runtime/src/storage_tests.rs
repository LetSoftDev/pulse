//! Tests of [`open_storage`](super::open_storage).

use std::path::Path;

use pulse_core::Secret;
use pulse_core::model::SecretRef;
use pulse_core::ports::{AccountRepo, BlobStore, SecretStore};
use pulse_core::testing::InMemorySecretStore;
use pulse_core::testing::fixtures::account;
use pulse_storage::MasterKey;

use super::*;

async fn stored_key(secrets: &InMemorySecretStore) -> Option<Secret> {
    secrets.get(&SecretRef::master_key()).await.unwrap()
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_first_start_makes_a_key_and_the_next_reuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = InMemorySecretStore::new();
    let first = open_storage(dir.path(), &secrets).await.unwrap();
    assert!(
        stored_key(&secrets).await.is_some(),
        "the key is in the keychain"
    );
    let anna = account();
    first.store.insert_account(&anna).await.unwrap();
    drop(first);

    let second = open_storage(dir.path(), &secrets).await.unwrap();
    assert_eq!(second.store.accounts().await.unwrap(), [anna]);
}

#[tokio::test]
async fn a_refused_keychain_creates_no_data() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let secrets = InMemorySecretStore::new();
    secrets.set_denied(true);
    let result = open_storage(&data, &secrets).await;
    assert!(
        matches!(result, Err(StartError::KeychainUnavailable(_))),
        "{result:?}"
    );
    assert_eq!(names_in(&data), ["pulse.lock"]);
    secrets.set_denied(false);
    assert!(stored_key(&secrets).await.is_none());
}

#[tokio::test]
async fn a_lost_key_never_replaces_existing_data() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = InMemorySecretStore::new();
    drop(open_storage(dir.path(), &secrets).await.unwrap());
    let database = dir.path().join("pulse.db");
    let before = std::fs::read(&database).unwrap();
    secrets.delete(&SecretRef::master_key()).await.unwrap();

    let result = open_storage(dir.path(), &secrets).await;
    assert!(
        matches!(result, Err(StartError::MasterKeyMissing)),
        "{result:?}"
    );
    assert!(stored_key(&secrets).await.is_none(), "no new key was made");
    assert_eq!(std::fs::read(&database).unwrap(), before);
}

/// With the key gone too, a fresh start would look right: the files say
/// that it is not one.
#[tokio::test]
async fn a_lost_database_is_reported_before_a_key_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = InMemorySecretStore::new();
    let data = open_storage(dir.path(), &secrets).await.unwrap();
    data.blobs.put(b"attachment").await.unwrap();
    drop(data);
    secrets.delete(&SecretRef::master_key()).await.unwrap();
    std::fs::remove_file(dir.path().join("pulse.db")).unwrap();

    let result = open_storage(dir.path(), &secrets).await;
    assert!(
        matches!(result, Err(StartError::DatabaseLost)),
        "{result:?}"
    );
    assert!(stored_key(&secrets).await.is_none(), "no new key was made");
}

#[tokio::test]
async fn another_key_is_reported_as_wrong_key() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = InMemorySecretStore::new();
    drop(open_storage(dir.path(), &secrets).await.unwrap());
    let other = MasterKey::generate().unwrap();
    secrets
        .put(
            &SecretRef::master_key(),
            &Secret::new(other.expose_bytes().to_vec()),
        )
        .await
        .unwrap();
    let result = open_storage(dir.path(), &secrets).await;
    assert!(matches!(result, Err(StartError::WrongKey)), "{result:?}");
}

#[tokio::test]
async fn a_damaged_key_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = InMemorySecretStore::new();
    secrets
        .put(&SecretRef::master_key(), &Secret::new(vec![1, 2, 3, 4, 5]))
        .await
        .unwrap();
    let result = open_storage(dir.path(), &secrets).await;
    assert!(
        matches!(result, Err(StartError::MasterKeyDamaged)),
        "{result:?}"
    );
    assert!(!dir.path().join("pulse.db").exists());
}

#[tokio::test]
async fn a_second_open_of_the_same_dir_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = InMemorySecretStore::new();
    let first = open_storage(dir.path(), &secrets).await.unwrap();
    let result = open_storage(dir.path(), &secrets).await;
    assert!(
        matches!(result, Err(StartError::AlreadyRunning)),
        "{result:?}"
    );
    drop(first);
    open_storage(dir.path(), &secrets).await.unwrap();
}

/// The master key is one per OS user: an empty second data directory is
/// encrypted with the stored key, never given a new one that would make
/// the first directory unreadable.
#[tokio::test]
async fn a_second_data_dir_reuses_the_key_and_never_replaces_it() {
    let parent = tempfile::tempdir().unwrap();
    let (first_dir, second_dir) = (parent.path().join("one"), parent.path().join("two"));
    let secrets = InMemorySecretStore::new();
    let first = open_storage(&first_dir, &secrets).await.unwrap();
    let anna = account();
    first.store.insert_account(&anna).await.unwrap();
    drop(first);
    let key = stored_key(&secrets).await.unwrap().expose().to_vec();

    drop(open_storage(&second_dir, &secrets).await.unwrap());
    let kept = stored_key(&secrets).await.unwrap().expose().to_vec();
    assert_eq!(kept, key, "the key is kept");
    let again = open_storage(&first_dir, &secrets).await.unwrap();
    assert_eq!(again.store.accounts().await.unwrap(), [anna]);
}
