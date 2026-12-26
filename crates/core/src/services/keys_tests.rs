//! Tests of [`KeyService`] over the fakes.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::ports::{AccountRepo, KeyRepo};
use crate::testing::FakeOpenPgp;
use crate::testing::fixtures::addr;
use crate::testing::server_fixture::ServerFixture;

const ANNA: &str = "anna@pulse.example";

#[tokio::test]
async fn enabling_makes_a_key_and_keeps_its_secret_in_the_keychain() {
    let f = ServerFixture::new().await;
    assert_eq!(f.keys.secret(f.account.id).await.unwrap(), None);

    f.keys.enable(f.account.id).await.unwrap();

    let own = f.store.own_key(f.account.id).await.unwrap().unwrap();
    assert_eq!(own.created_at, f.clock.now());
    let secret = f.keys.secret(f.account.id).await.unwrap().unwrap();
    let pair = FakeOpenPgp::default().key_pair(secret).await.unwrap();
    assert_eq!(pair.public, own.public, "the halves belong together");
}

/// A second key would leave the mail written to the first one unreadable.
#[tokio::test]
async fn enabling_again_keeps_the_key() {
    let f = ServerFixture::new().await;
    let (first, second) = tokio::join!(f.keys.enable(f.account.id), f.keys.enable(f.account.id));
    first.unwrap();
    second.unwrap();
    let before = f.store.own_key(f.account.id).await.unwrap().unwrap();
    let secret = f.keys.secret(f.account.id).await.unwrap();

    f.keys.enable(f.account.id).await.unwrap();

    let after = f.store.own_key(f.account.id).await.unwrap().unwrap();
    assert_eq!(after, before);
    assert_eq!(f.keys.secret(f.account.id).await.unwrap(), secret);
}

#[tokio::test]
async fn a_keychain_that_refuses_leaves_encryption_off() {
    let f = ServerFixture::new().await;
    f.secrets.set_denied(true);

    let refused = f.keys.enable(f.account.id).await;

    assert!(matches!(refused, Err(CoreError::Storage(_))), "{refused:?}");
    assert_eq!(f.store.own_key(f.account.id).await.unwrap(), None);
}

#[tokio::test]
async fn an_unknown_account_leaves_nothing_in_the_keychain() {
    let f = ServerFixture::empty();

    let missing = f.keys.enable(f.account.id).await;

    assert!(
        matches!(missing, Err(CoreError::NotFound(_))),
        "{missing:?}"
    );
    assert!(f.secrets.is_empty());
}

#[tokio::test]
async fn a_restored_key_is_the_same_key() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let own = f.store.own_key(f.account.id).await.unwrap().unwrap();
    let secret = f.keys.secret(f.account.id).await.unwrap().unwrap();
    let other = crate::testing::fixtures::account_at("other@pulse.example");
    f.store.insert_account(&other).await.unwrap();

    let restored = f.keys.restore(other.id, secret.clone()).await.unwrap();

    assert_eq!(restored.public, own.public);
    f.store.add_own_key(&restored).await.unwrap();
    assert_eq!(f.keys.secret(other.id).await.unwrap(), Some(secret));
    f.keys.forget(other.id).await.unwrap();
    assert_eq!(f.keys.secret(other.id).await.unwrap(), None);
}

/// The first key of a sender stays: a later one may be somebody else's.
#[tokio::test]
async fn the_first_key_of_a_sender_is_remembered() {
    let f = ServerFixture::new().await;
    let anna = addr(ANNA);
    let first = FakeOpenPgp::key_of(ANNA, 1);
    let second = FakeOpenPgp::key_of(ANNA, 2);

    for bytes in [b"junk".as_slice(), &first.bytes, &second.bytes] {
        f.keys.learn(&f.account, &anna, bytes).await.unwrap();
    }

    let known = f.keys.of_sender(&f.account, &anna).await.unwrap();
    assert_eq!(known, Some(first));
}

/// Mail that says it is from the user must not replace the user's own key.
#[tokio::test]
async fn nobody_can_bring_a_key_for_the_user() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let own = f.store.own_key(f.account.id).await.unwrap().unwrap();
    let me = f.account.address.clone();
    let forged = FakeOpenPgp::key_of(me.as_str(), 9);

    f.keys.learn(&f.account, &me, &forged.bytes).await.unwrap();

    assert_eq!(f.store.peer_key(f.account.id, &me).await.unwrap(), None);
    let known = f.keys.of_sender(&f.account, &me).await.unwrap();
    assert_eq!(known, Some(own.public));
}
