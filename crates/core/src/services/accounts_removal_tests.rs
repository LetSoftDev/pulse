//! Tests of removing accounts in batches: progress, interruption and
//! resuming, the keychain secret, and adding an account while another is
//! being removed ([`AccountService::remove`](super::AccountService::remove)).

use super::tests::{ANNA, fixture, generic};
use crate::events::CoreEvent;
use crate::facade::{NewAccount, SignIn};
use crate::ports::{AccountRepo, MessageRepo};
use crate::testing::WorkerCall;
use crate::testing::fixtures::{batch, incoming};
use crate::{AccountId, CoreError, Secret};

/// Stores `count` messages from Ben to Anna's account.
async fn fill(f: &super::tests::Fixture, id: AccountId, count: usize) {
    let account = f.store.account(id).await.unwrap();
    let messages = (0..count)
        .map(|index| {
            incoming(
                &format!("p{index}@pulse.example"),
                "ben@pulse.example",
                &[ANNA],
                1_000,
            )
        })
        .collect();
    f.store
        .ingest(&batch(&account, messages, None))
        .await
        .unwrap();
}

#[tokio::test]
async fn removing_an_account_reports_progress() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    fill(&f, id, 1_200).await;
    let mut events = f.events.subscribe();

    f.service.remove(id).await.unwrap();

    let published: Vec<CoreEvent> = std::iter::from_fn(|| events.try_recv()).collect();
    let progress = |deleted| CoreEvent::AccountDeletion {
        account: id,
        deleted,
        total: 1_200,
    };
    assert_eq!(
        published,
        vec![
            CoreEvent::AccountStateChanged { account: id },
            CoreEvent::ConversationsChanged { account: id },
            progress(500),
            progress(1_000),
            progress(1_200),
            CoreEvent::AccountStateChanged { account: id },
            CoreEvent::ConversationsChanged { account: id },
        ]
    );
    assert!(f.secret_of(&account).await.is_none());
}

#[tokio::test]
async fn an_interrupted_removal_leaves_the_account_hidden_and_resumable() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    fill(&f, id, 600).await;
    f.store.fail_deletion_batches_after(Some(1));

    let result = f.service.remove(id).await;

    assert!(matches!(result, Err(CoreError::Storage(_))), "{result:?}");
    assert!(f.store.accounts().await.unwrap().is_empty());
    assert_eq!(f.store.accounts_being_deleted().await.unwrap(), vec![id]);
    assert_eq!(
        f.workers.calls(),
        [WorkerCall::Start(id), WorkerCall::Stop(id)],
        "a hidden account is never started again"
    );

    f.store.fail_deletion_batches_after(None);
    f.service.remove(id).await.unwrap();
    assert!(matches!(
        f.store.account(id).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(f.store.accounts_being_deleted().await.unwrap().is_empty());
}

#[tokio::test]
async fn resuming_finishes_every_interrupted_deletion() {
    let f = fixture();
    let mut ids = Vec::new();
    for (address, password) in [
        (ANNA, "anna-pw"),
        ("ben@pulse.example", "ben-pw"),
        ("cleo@pulse.example", "cleo-pw"),
    ] {
        let secret = Secret::from(password.to_owned());
        f.server.add_user(address, &secret);
        let new = NewAccount {
            address: address.into(),
            sign_in: SignIn::Password(secret),
            ..generic(password)
        };
        ids.push(f.service.add(new).await.unwrap());
    }
    let accounts: Vec<_> = {
        let mut accounts = Vec::new();
        for id in &ids {
            accounts.push(f.store.account(*id).await.unwrap());
        }
        accounts
    };
    fill(&f, ids[0], 3).await;
    f.store.begin_account_deletion(ids[0]).await.unwrap();
    f.store.begin_account_deletion(ids[2]).await.unwrap();

    f.service.resume_deletions().await.unwrap();

    for gone in [0, 2] {
        assert!(matches!(
            f.store.account(ids[gone]).await,
            Err(CoreError::NotFound(_))
        ));
        assert!(f.secret_of(&accounts[gone]).await.is_none());
    }
    assert_eq!(f.store.accounts().await.unwrap(), vec![accounts[1].clone()]);
    assert!(f.secret_of(&accounts[1]).await.is_some());
}

/// The secret goes as soon as the account is hidden: a crash before the
/// last batch (which deletes the row, after which nothing would find the
/// secret again) leaves nothing in the keychain.
#[tokio::test]
async fn an_interrupted_removal_already_forgot_the_secret() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    fill(&f, id, 600).await;
    f.store.fail_deletion_batches_after(Some(1));

    let result = f.service.remove(id).await;

    assert!(matches!(result, Err(CoreError::Storage(_))), "{result:?}");
    assert!(f.secret_of(&account).await.is_none());
}

/// A keychain that refuses the delete stops the removal while the account
/// is still known (hidden), so resuming tries the secret again.
#[tokio::test]
async fn a_secret_the_keychain_kept_is_forgotten_on_resume() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    fill(&f, id, 3).await;
    f.secrets.set_denied(true);

    let result = f.service.remove(id).await;

    assert!(matches!(result, Err(CoreError::Storage(_))), "{result:?}");
    assert_eq!(f.store.accounts_being_deleted().await.unwrap(), vec![id]);
    f.secrets.set_denied(false);
    f.service.resume_deletions().await.unwrap();
    assert!(f.secret_of(&account).await.is_none());
    assert!(f.store.accounts_being_deleted().await.unwrap().is_empty());
    assert!(matches!(
        f.store.account(id).await,
        Err(CoreError::NotFound(_))
    ));
}

/// An address whose removal is still running (interrupted, resumed at
/// the next start) is refused before anything is signed in or saved.
#[tokio::test]
async fn an_address_still_being_removed_cannot_be_added_again() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    f.store.begin_account_deletion(id).await.unwrap();
    let connections = f.server.connections();

    let result = f.service.add(generic("anna-pw")).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    assert_eq!(f.server.connections(), connections, "no sign-in");
    assert_eq!(f.store.accounts_being_deleted().await.unwrap(), vec![id]);
}

/// A removal that finishes between listing the accounts being deleted
/// and reading one of them holds up nothing.
#[tokio::test]
async fn a_removal_finished_meanwhile_does_not_stop_an_add() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    f.store.begin_account_deletion(id).await.unwrap();
    f.store.lose_account_reads(id);
    let ben = Secret::from("ben-pw".to_owned());
    f.server.add_user("ben@pulse.example", &ben);

    let result = f
        .service
        .add(NewAccount {
            address: "ben@pulse.example".into(),
            sign_in: SignIn::Password(ben),
            ..generic("ben-pw")
        })
        .await;

    assert!(result.is_ok(), "{result:?}");
}

#[tokio::test]
async fn a_secret_the_keychain_keeps_is_reported_and_the_account_stays_hidden() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let mut events = f.events.subscribe();
    f.secrets.set_denied(true);

    let result = f.service.remove(id).await;
    let Err(CoreError::Storage(message)) = &result else {
        panic!("{result:?}");
    };
    assert!(message.contains("keychain"), "{message}");
    assert!(f.store.accounts().await.unwrap().is_empty(), "hidden");
    assert_eq!(
        f.store.accounts_being_deleted().await.unwrap(),
        vec![id],
        "kept for the next start to forget the secret again"
    );
    let mut seen = Vec::new();
    while let Some(event) = events.try_recv() {
        seen.push(event);
    }
    assert!(seen.contains(&CoreEvent::AccountStateChanged { account: id }));
}

/// The secret half of the encryption key goes as the password does.
#[tokio::test]
async fn a_removed_account_leaves_no_key_in_the_keychain() {
    let f = fixture();
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    f.service.ports.keys.enable(id).await.unwrap();
    let listed = f.service.views().await.unwrap();
    assert!(listed[0].encryption_key.is_some());

    f.service.remove(id).await.unwrap();

    assert!(f.secrets.is_empty());
}
