//! Tests of the wipe's keychain step over the core's in-memory store and
//! keychain.

use pulse_core::ports::AccountRepo;
use pulse_core::testing::fixtures::account_at;
use pulse_core::testing::{InMemorySecretStore, InMemoryStore};
use pulse_core::{AccountId, Secret};

use super::*;

/// Anna's account, and Ben's whose removal Pulse quit in, each with a
/// keychain entry, plus the master key.
async fn two_accounts() -> (InMemoryStore, InMemorySecretStore, [AccountId; 2]) {
    let store = InMemoryStore::new();
    let secrets = InMemorySecretStore::new();
    let anna = account_at("anna@pulse.example");
    let ben = account_at("ben@pulse.example");
    for account in [&anna, &ben] {
        store.insert_account(account).await.unwrap();
        let secret = Secret::from("pw".to_owned());
        secrets.put(account.auth.secret(), &secret).await.unwrap();
    }
    store.begin_account_deletion(ben.id).await.unwrap();
    let key = Secret::new(vec![7; 32]);
    secrets.put(&SecretRef::master_key(), &key).await.unwrap();
    (store, secrets, [anna.id, ben.id])
}

#[tokio::test]
async fn every_account_secret_and_the_master_key_are_deleted() {
    let (store, secrets, _) = two_accounts().await;

    let failures = delete_secrets(&store, &secrets, WipeScope::WithMasterKey).await;

    assert_eq!(failures, 0);
    assert!(secrets.is_empty());
}

#[tokio::test]
async fn the_master_key_can_be_kept() {
    let (store, secrets, accounts) = two_accounts().await;

    let failures = delete_secrets(&store, &secrets, WipeScope::KeepMasterKey).await;

    assert_eq!(failures, 0);
    for account in accounts {
        let name = SecretRef::for_account(account);
        assert!(secrets.get(&name).await.unwrap().is_none());
    }
    let key = secrets.get(&SecretRef::master_key()).await.unwrap();
    assert!(key.is_some());
}

#[tokio::test]
async fn every_failed_deletion_is_counted() {
    let (store, secrets, _) = two_accounts().await;
    secrets.set_denied(true);

    let failures = delete_secrets(&store, &secrets, WipeScope::WithMasterKey).await;

    assert_eq!(failures, 3, "two accounts and the master key");
}
