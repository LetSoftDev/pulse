//! A [`ServerFinder`] that knows what tests announce.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::EmailAddress;
use crate::model::{Endpoint, MailServers, Security};
use crate::ports::ServerFinder;

/// `imap.<host>` and `smtp.<host>` on ports a guess would not give (143
/// and 587, STARTTLS).
#[must_use]
pub fn mail_servers(host: &str) -> MailServers {
    let endpoint = |name: &str, port| Endpoint {
        host: format!("{name}.{host}"),
        port,
        security: Security::StartTls,
    };
    MailServers {
        imap: endpoint("imap", 143),
        smtp: endpoint("smtp", 587),
        login: None,
    }
}

/// Finds the servers given to [`announce`](Self::announce).
#[derive(Debug, Default)]
pub struct FakeServerFinder {
    state: Mutex<State>,
    released: Notify,
}

#[derive(Debug, Default)]
struct State {
    servers: HashMap<String, MailServers>,
    asked: u32,
    held: bool,
}

impl FakeServerFinder {
    /// Finds nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `domain` has `servers` from now on.
    pub fn announce(&self, domain: &str, servers: MailServers) {
        self.state().servers.insert(domain.to_owned(), servers);
    }

    /// How many searches there were.
    pub fn asked(&self) -> u32 {
        self.state().asked
    }

    /// While `held`, searches wait.
    pub fn hold(&self, held: bool) {
        self.state().held = held;
        self.released.notify_waiters();
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ServerFinder for FakeServerFinder {
    async fn find(&self, address: &EmailAddress) -> Option<MailServers> {
        self.state().asked += 1;
        loop {
            // Created before the check, so a release in between is seen.
            let released = self.released.notified();
            if !self.state().held {
                break;
            }
            released.await;
        }
        self.state().servers.get(address.domain()).cloned()
    }
}
