//! [`SecretStore`] contract. Every case uses fresh random names and deletes
//! what it stored, so it can run against the real login keychain.

use crate::model::SecretRef;
use crate::ports::SecretStore;
use crate::{AccountId, CoreError, Secret};

fn fresh_name() -> SecretRef {
    SecretRef::for_account(AccountId::new())
}

/// Nothing stored is `None`, not an error.
pub async fn missing_secret_is_none(store: &dyn SecretStore) {
    assert!(store.get(&fresh_name()).await.unwrap().is_none());
}

/// Any bytes come back unchanged, and `put` replaces.
pub async fn put_get_and_replace(store: &dyn SecretStore) {
    let name = fresh_name();
    let binary = Secret::new(vec![0, 1, 0xfe, 0xff, b'\n']);
    store.put(&name, &binary).await.unwrap();
    assert_eq!(
        store.get(&name).await.unwrap().unwrap().expose(),
        binary.expose()
    );
    store
        .put(&name, &Secret::from("пароль".to_owned()))
        .await
        .unwrap();
    assert_eq!(
        store.get(&name).await.unwrap().unwrap().expose(),
        "пароль".as_bytes()
    );
    store.delete(&name).await.unwrap();
}

/// Deleting twice is fine; a deleted secret is gone.
pub async fn delete_is_idempotent(store: &dyn SecretStore) {
    let name = fresh_name();
    store
        .put(&name, &Secret::from("x".to_owned()))
        .await
        .unwrap();
    store.delete(&name).await.unwrap();
    store.delete(&name).await.unwrap();
    assert!(store.get(&name).await.unwrap().is_none());
}

/// Names do not share secrets.
pub async fn names_are_independent(store: &dyn SecretStore) {
    let (first, second) = (fresh_name(), fresh_name());
    store
        .put(&first, &Secret::from("one".to_owned()))
        .await
        .unwrap();
    assert!(store.get(&second).await.unwrap().is_none());
    store.delete(&second).await.unwrap();
    assert_eq!(store.get(&first).await.unwrap().unwrap().expose(), b"one");
    store.delete(&first).await.unwrap();
}

/// After `close`, `put` fails and stores nothing; what was stored can
/// still be read and deleted (the wipe closes, then deletes).
pub async fn a_closed_store_refuses_writes(store: &dyn SecretStore) {
    let name = fresh_name();
    store
        .put(&name, &Secret::from("before".to_owned()))
        .await
        .unwrap();
    store.close();
    let late = store.put(&name, &Secret::from("after".to_owned())).await;
    assert!(matches!(late, Err(CoreError::Storage(_))), "{late:?}");
    assert_eq!(store.get(&name).await.unwrap().unwrap().expose(), b"before");
    store.delete(&name).await.unwrap();
    assert!(store.get(&name).await.unwrap().is_none());
    let other = fresh_name();
    let late = store.put(&other, &Secret::from("after".to_owned())).await;
    assert!(late.is_err());
    assert!(store.get(&other).await.unwrap().is_none());
}
