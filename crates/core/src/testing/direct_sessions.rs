//! A [`MailSessions`] that connects for each task, for services' tests.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;

use crate::ports::{MailSessions, MailTransport, SessionTask, Store};
use crate::services::CredentialService;
use crate::{AccountId, CoreError, CoreResult};

/// Runs each task on a new session: loads the account, connects with its
/// credentials, runs the task, logs out. No queue, no time limit: the
/// supervisor's behaviour is tested in `pulse-sync`.
pub struct DirectSessions {
    store: Arc<dyn Store>,
    transport: Arc<dyn MailTransport>,
    credentials: Arc<CredentialService>,
    stopped: Mutex<HashSet<AccountId>>,
    runs: AtomicUsize,
    held: Mutex<bool>,
    /// Signalled when tasks are released ([`Self::hold`]).
    released: tokio::sync::Notify,
}

impl DirectSessions {
    /// Sessions of the accounts in `store`, on `transport`.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        transport: Arc<dyn MailTransport>,
        credentials: Arc<CredentialService>,
    ) -> Self {
        Self {
            store,
            transport,
            credentials,
            stopped: Mutex::new(HashSet::new()),
            runs: AtomicUsize::new(0),
            held: Mutex::new(false),
            released: tokio::sync::Notify::new(),
        }
    }

    /// While `held`, every task waits before it connects, as behind a slow
    /// server; releasing lets the waiting tasks go on. For tests of two
    /// requests in flight at once.
    pub fn hold(&self, held: bool) {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = held;
        self.released.notify_waiters();
    }

    async fn wait_while_held(&self) {
        loop {
            // Created before the check, so a release in between is seen.
            let released = self.released.notified();
            if !*self.held.lock().unwrap_or_else(PoisonError::into_inner) {
                return;
            }
            released.await;
        }
    }

    /// From now on, tasks of `account` are refused with `Validation`, as
    /// the supervisor refuses those of a stopped account.
    pub fn stop(&self, account: AccountId) {
        self.stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account);
    }

    /// How many tasks ran (were handed a session).
    #[must_use]
    pub fn runs(&self) -> usize {
        self.runs.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl MailSessions for DirectSessions {
    async fn run(&self, account: AccountId, task: SessionTask) -> CoreResult<()> {
        if self
            .stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&account)
        {
            return Err(CoreError::Validation("the account is not running".into()));
        }
        self.wait_while_held().await;
        let account = self.store.account(account).await?;
        let credentials = self.credentials.credentials(&account).await?;
        let mut session = self.transport.connect(&account, &credentials).await?;
        self.runs.fetch_add(1, Ordering::SeqCst);
        let result = task(session.as_mut()).await;
        // A failed logout does not change what the task did.
        let _ = session.logout().await;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Secret;
    use crate::model::{FetchLimits, SecretRef};
    use crate::ports::{AccountRepo, SecretStore, on_session};
    use crate::testing::{
        FakeAuthenticator, FixedClock, InMemoryMailServer, InMemorySecretStore, InMemoryStore,
        fixtures,
    };

    const PASSWORD: &str = "anna-pw";

    struct World {
        server: Arc<InMemoryMailServer>,
        sessions: DirectSessions,
        account: AccountId,
        login: String,
    }

    async fn world() -> World {
        let store = Arc::new(InMemoryStore::new());
        let mut account = fixtures::account();
        account.auth = crate::model::AuthMethod::Password(SecretRef::for_account(account.id));
        store.insert_account(&account).await.unwrap();
        let secrets = Arc::new(InMemorySecretStore::new());
        secrets
            .put(
                &SecretRef::for_account(account.id),
                &Secret::from(PASSWORD.to_owned()),
            )
            .await
            .unwrap();
        let server = Arc::new(InMemoryMailServer::new());
        let login = account.login_name().to_owned();
        server.add_user(&login, &Secret::from(PASSWORD.to_owned()));
        let credentials = Arc::new(CredentialService::new(
            secrets,
            Arc::new(FakeAuthenticator::new()),
            Arc::new(FixedClock::new(crate::Timestamp::from_millis(0))),
        ));
        World {
            sessions: DirectSessions::new(store, server.clone(), credentials),
            server,
            account: account.id,
            login,
        }
    }

    #[tokio::test]
    async fn a_task_returns_its_value() {
        let world = world().await;
        world
            .server
            .deliver(&world.login, "INBOX", b"Subject: hi\r\n\r\nhello\r\n", None)
            .unwrap();
        let count = on_session(&world.sessions, world.account, |session| {
            Box::pin(async move {
                let batch = session
                    .fetch_messages("INBOX", 1..=u32::MAX, FetchLimits::per_message(1024))
                    .await?;
                Ok(batch.messages.len())
            })
        })
        .await
        .unwrap();
        assert_eq!(count, 1);
        assert_eq!(world.sessions.runs(), 1);
    }

    #[tokio::test]
    async fn a_task_error_comes_back() {
        let world = world().await;
        let result = on_session(&world.sessions, world.account, |session| {
            Box::pin(async move { session.fetch_part("INBOX", 1, 9, "1").await })
        })
        .await;
        assert!(matches!(result, Err(CoreError::NotFound(_))), "{result:?}");
    }

    #[tokio::test]
    async fn a_stopped_account_runs_nothing() {
        let world = world().await;
        world.sessions.stop(world.account);
        let result = on_session(&world.sessions, world.account, |_| {
            Box::pin(async move { Ok(()) })
        })
        .await;
        assert!(
            matches!(result, Err(CoreError::Validation(_))),
            "{result:?}"
        );
        assert_eq!(world.server.connections(), 0);
        assert_eq!(world.sessions.runs(), 0);
    }
}
