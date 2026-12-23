//! Tests of [`AccountService::update`](super::super::AccountService::update).

use crate::facade::AccountChange;
use crate::model::Account;
use crate::ports::AccountRepo;
use crate::services::accounts::tests::{ANNA, Fixture, fixture, generic, gmail};
use crate::testing::{FakeAuthenticator, WorkerCall};
use crate::{CoreError, Secret};

/// Anna's account, added, and the change that changes nothing.
async fn added(f: &Fixture) -> (Account, AccountChange) {
    let id = f.service.add(generic("anna-pw")).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    let change = unchanged(&account);
    (account, change)
}

fn unchanged(account: &Account) -> AccountChange {
    AccountChange {
        account: account.id,
        display_name: account.display_name.clone(),
        imap: account.imap.clone(),
        smtp: account.smtp.clone(),
        login: account.login.clone(),
        history_days: account.history_days,
        password: None,
    }
}

fn secret(text: &str) -> Secret {
    Secret::from(text.to_owned())
}

/// The name needs no server: it can change offline. The worker must take
/// it over, so it starts again.
#[tokio::test]
async fn a_new_name_is_saved_without_a_sign_in() {
    let f = fixture();
    let (account, change) = added(&f).await;
    f.server.set_offline(true);
    let before = f.workers.calls().len();
    f.service
        .update(AccountChange {
            display_name: Some("Anna K".into()),
            history_days: None,
            ..change
        })
        .await
        .unwrap();
    let stored = f.store.account(account.id).await.unwrap();
    assert_eq!(stored.display_name.as_deref(), Some("Anna K"));
    assert_eq!(stored.history_days, None);
    assert_eq!(
        f.workers.calls()[before..before + 2],
        [WorkerCall::Stop(account.id), WorkerCall::Start(account.id)]
    );
}

/// Servers that refuse the account are not saved: mail would stop.
#[tokio::test]
async fn new_servers_are_checked_before_they_are_saved() {
    let f = fixture();
    let (account, change) = added(&f).await;
    let moved = |change: AccountChange| AccountChange {
        login: Some("anna-at-work".into()),
        ..change
    };
    let refused = f.service.update(moved(change)).await;
    assert!(matches!(refused, Err(CoreError::Auth(_))), "{refused:?}");
    assert_eq!(f.store.account(account.id).await.unwrap(), account);

    f.server.add_user("anna-at-work", &secret("anna-pw"));
    f.service.update(moved(unchanged(&account))).await.unwrap();
    let stored = f.store.account(account.id).await.unwrap();
    assert_eq!(stored.login.as_deref(), Some("anna-at-work"));
}

/// A new password is tried, then kept; a wrong one leaves the old.
#[tokio::test]
async fn a_new_password_is_checked_and_stored() {
    let f = fixture();
    let (account, change) = added(&f).await;
    let wrong = AccountChange {
        password: Some(secret("wrong")),
        ..change
    };
    let refused = f.service.update(wrong).await;
    assert!(matches!(refused, Err(CoreError::Auth(_))), "{refused:?}");
    let kept = f.secret_of(&account).await.unwrap();
    assert_eq!(kept.expose(), b"anna-pw");

    f.server.add_user(ANNA, &secret("new-pw"));
    let right = AccountChange {
        password: Some(secret("new-pw")),
        ..unchanged(&account)
    };
    f.service.update(right).await.unwrap();
    let stored = f.secret_of(&account).await.unwrap();
    assert_eq!(stored.expose(), b"new-pw");
}

/// *Cancel* while the new server says nothing keeps everything as it was.
#[tokio::test]
async fn cancelling_the_check_changes_nothing() {
    let f = fixture();
    let (account, change) = added(&f).await;
    f.server.hold_connections(true);
    let moved = AccountChange {
        login: Some("someone".into()),
        ..change
    };
    let (updated, ()) = tokio::join!(f.service.update(moved), async {
        f.server.connection_held().await;
        f.service.cancel_add();
    });
    assert!(matches!(updated, Err(CoreError::Auth(_))), "{updated:?}");
    assert_eq!(f.store.account(account.id).await.unwrap(), account);
}

/// A browser sign-in's token must not go to a server the user typed.
#[tokio::test]
async fn a_browser_accounts_servers_do_not_change() {
    let f = fixture();
    f.auth.push(Ok(FakeAuthenticator::tokens(
        "anna-pw",
        Some("refresh"),
        3_600,
    )));
    let id = f.service.add(gmail()).await.unwrap();
    let account = f.store.account(id).await.unwrap();
    let mut change = unchanged(&account);
    change.imap.host = "imap.elsewhere.example".into();
    let connections = f.server.connections();
    let refused = f.service.update(change).await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
    assert_eq!(f.server.connections(), connections, "nothing was asked");

    let renamed = AccountChange {
        display_name: None,
        ..unchanged(&account)
    };
    f.service.update(renamed).await.unwrap();
    assert_eq!(f.store.account(id).await.unwrap().display_name, None);
}

#[tokio::test]
async fn a_removed_account_cannot_change() {
    let f = fixture();
    let (account, change) = added(&f).await;
    f.service.remove(account.id).await.unwrap();
    let missing = f.service.update(change).await;
    assert!(
        matches!(missing, Err(CoreError::NotFound(_))),
        "{missing:?}"
    );
}
