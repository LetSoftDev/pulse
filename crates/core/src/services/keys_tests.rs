//! Tests of [`KeyService`] over the fakes.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use super::*;
use crate::model::{FiledMessage, KeyState};
use crate::ports::{AccountRepo, KeyRepo, OutboxRepo, QueuedSend};
use crate::testing::FakeOpenPgp;
use crate::testing::fixtures::{OWNER, incoming};
use crate::testing::server_fixture::ServerFixture;
use crate::{BlobId, CoreError};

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

/// The old key reads the mail written to it, but nobody is to write to it.
#[tokio::test]
async fn a_replaced_key_stays_to_read() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let old = f.store.own_key(f.account.id).await.unwrap().unwrap();
    f.clock.advance(Duration::from_secs(60));

    f.keys.replace(f.account.id).await.unwrap();

    let new = f.store.own_key(f.account.id).await.unwrap().unwrap();
    assert_ne!(new.public.fingerprint, old.public.fingerprint);
    assert_eq!(new.created_at, f.clock.now());
    let file = f.keys.public_file(f.account.id).await.unwrap();
    let keys = FakeOpenPgp::default().read_keys(file, f.clock.now()).await;
    let keys: Vec<_> = keys
        .unwrap()
        .into_iter()
        .map(|key| (key.public.fingerprint, key.state))
        .collect();
    let expected = [
        (new.public.fingerprint, KeyState::Usable),
        (old.public.fingerprint, KeyState::Revoked),
    ];
    assert_eq!(keys, expected);
}

/// If the store does not take the new key, the old one works as before.
#[tokio::test]
async fn a_key_that_is_not_replaced_stays_as_it_was() {
    let f = ServerFixture::new().await;
    let without = f.keys.replace(f.account.id).await;
    assert!(
        matches!(without, Err(CoreError::NotFound(_))),
        "{without:?}"
    );
    assert_eq!(f.keys.secret(f.account.id).await.unwrap(), None);
    assert_eq!(
        f.keys.public_file(f.account.id).await,
        Err(EncryptionError::OwnKeyMissing.into())
    );

    f.keys.enable(f.account.id).await.unwrap();
    let secret = f.keys.secret(f.account.id).await.unwrap();
    f.store.fail_own_key_saves(true);

    let refused = f.keys.replace(f.account.id).await;

    assert!(matches!(refused, Err(CoreError::Storage(_))), "{refused:?}");
    assert_eq!(f.keys.secret(f.account.id).await.unwrap(), secret);
}

/// Nothing would ever delete the secret of an account that is gone.
#[tokio::test]
async fn an_account_on_its_way_out_leaves_no_secret_behind() {
    let f = ServerFixture::new().await;
    let id = f.account.id;
    f.keys.enable(id).await.unwrap();
    f.store.begin_account_deletion(id).await.unwrap();

    let late = f.keys.replace(id).await;

    assert!(matches!(late, Err(CoreError::NotFound(_))), "{late:?}");
    let left = f.secrets.get(&SecretRef::for_encryption(id)).await;
    assert_eq!(left.unwrap(), None);
}

/// Without the secret half the old key is of no use to anybody.
#[tokio::test]
async fn a_key_the_keychain_lost_can_be_replaced() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    f.keys.forget(f.account.id).await.unwrap();

    f.keys.replace(f.account.id).await.unwrap();

    let own = f.store.own_key(f.account.id).await.unwrap().unwrap();
    let secret = f.keys.secret(f.account.id).await.unwrap().unwrap();
    let pair = FakeOpenPgp::default().key_pair(secret).await.unwrap();
    assert_eq!(pair.public, own.public);
}

/// A message on its way carries the old key: whoever reads it after the
/// first one with the new key would take the old one for the newer.
#[tokio::test]
async fn a_key_is_not_replaced_while_mail_waits() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let before = f.store.own_key(f.account.id).await.unwrap();
    let send = QueuedSend {
        account_id: f.account.id,
        message: FiledMessage::new(
            &f.account.own_addresses(),
            incoming("s1@pulse.example", OWNER, &["anna@pulse.example"], 1),
        ),
        mime_blob: BlobId::new(),
        now: f.clock.now(),
        due: f.clock.now(),
        send_at: None,
        clears_draft: None,
        typed: None,
    };
    let mut job = f.store.enqueue(&send).await.unwrap();
    let refused = Err(EncryptionError::UnsentMail.into());
    let mut before_change = job.state;
    for state in [
        OutboxState::Failed,
        OutboxState::Queued,
        OutboxState::Sending,
        OutboxState::Uncertain,
    ] {
        job.state = state;
        f.store.save_job(&job, before_change).await.unwrap();
        before_change = state;
        assert_eq!(f.keys.replace(f.account.id).await, refused, "{state:?}");
    }
    assert_eq!(f.store.own_key(f.account.id).await.unwrap(), before);

    job.state = OutboxState::Accepted;
    f.store.save_job(&job, before_change).await.unwrap();
    f.keys.replace(f.account.id).await.unwrap();
    assert_ne!(f.store.own_key(f.account.id).await.unwrap(), before);
}
