//! Adding and removing accounts (spec §2.3; M2.4 plan, decisions 3, 4);
//! changing one: `change`.

mod change;

use std::sync::Arc;

use tokio::sync::watch;

use crate::events::{CoreEvent, EventBus};
use crate::facade::{NewAccount, SignIn};
use crate::model::{Account, AuthMethod, Credentials, ProviderKind, SecretRef, UnreadableReason};
use crate::ports::{BlobStore, Clock, MailTransport, Notifier, Store, WorkerControl};
use crate::services::cancel::unless;
use crate::services::credentials::FreshSignIn;
use crate::services::{CredentialService, KeyService};
use crate::views::AccountView;
use crate::{AccountId, CoreError, CoreResult, EmailAddress, Secret};

pub(super) use change::other_addresses;

/// Messages deleted per transaction when an account is removed: keeps
/// each write short, so sync of the other accounts and the UI's writes
/// are not held up behind a large account.
pub const DELETION_BATCH: u32 = 500;

/// What [`AccountService`] is built from.
pub struct AccountPorts {
    /// Every store port.
    pub store: Arc<dyn Store>,
    /// Files to delete with an account.
    pub blobs: Arc<dyn BlobStore>,
    /// For the sign-in check.
    pub transport: Arc<dyn MailTransport>,
    /// The keychain secrets; shared with the sync workers.
    pub credentials: Arc<CredentialService>,
    /// The keys of encrypted mail.
    pub keys: Arc<KeyService>,
    /// Starts and stops the account's workers.
    pub workers: Arc<dyn WorkerControl>,
    /// "Now", for `created_at`.
    pub clock: Arc<dyn Clock>,
    /// Where changes are announced.
    pub events: EventBus,
    /// Shows the notices a removed account leaves behind.
    pub notifier: Arc<dyn Notifier>,
}

/// Account use cases: add, remove, sign in again, list.
pub struct AccountService {
    ports: AccountPorts,
    /// Changes whenever the accounts being added are given up.
    cancels: watch::Sender<()>,
}

impl AccountService {
    /// A service over `ports`.
    #[must_use]
    pub fn new(ports: AccountPorts) -> Self {
        Self {
            ports,
            cancels: watch::Sender::new(()),
        }
    }

    /// See [`Pulse::add_account`](crate::facade::Pulse::add_account).
    pub async fn add(&self, new: NewAccount) -> CoreResult<AccountId> {
        let mut cancels = self.cancels.subscribe();
        let account = self.build(&new).await?;
        let ports = &self.ports;
        let sign_in = match &new.sign_in {
            SignIn::Password(password) => FreshSignIn::with_password(&account, password)?,
            SignIn::OAuth => {
                let cancelled = changed(&mut cancels);
                ports.credentials.sign_in(&account, cancelled).await?
            }
        };
        self.check_sign_in(&account, sign_in.credentials(), changed(&mut cancels))
            .await?;
        // A cancel in the moment the check ended counts too.
        if !matches!(cancels.has_changed(), Ok(false)) {
            return Err(cancelled_error());
        }
        // The account first, then its secret: if Pulse stops in between, the
        // account asks to sign in again. The other way round the keychain
        // would keep a secret that no account names, and nothing finds it.
        ports.store.insert_account(&account).await?;
        if let Err(error) = ports.credentials.store(&account, &sign_in).await {
            self.take_back(account.id).await;
            return Err(error);
        }
        // The account is saved: a worker that does not start now (Pulse
        // shutting down) is started by the next start, so this is no
        // reason to report the account as not added.
        let _ = ports.workers.start_account(account.id).await;
        self.announce(account.id);
        Ok(account.id)
    }

    /// See [`Pulse::cancel_add_account`](crate::facade::Pulse::cancel_add_account).
    pub fn cancel_add(&self) {
        self.cancels.send_replace(());
    }

    /// See [`Pulse::signs_in_in_browser`](crate::facade::Pulse::signs_in_in_browser).
    #[must_use]
    pub fn signs_in_in_browser(&self, provider: ProviderKind) -> bool {
        self.ports.credentials.supports_oauth(provider)
    }

    /// See [`Pulse::remove_account`](crate::facade::Pulse::remove_account).
    pub async fn remove(&self, id: AccountId) -> CoreResult<()> {
        let ports = &self.ports;
        let account = ports.store.account(id).await?;
        ports.workers.stop_account(id).await?;
        let resumed = ports.store.accounts_being_deleted().await?.contains(&id);
        let total = match ports.store.begin_account_deletion(id).await {
            Ok(total) => total,
            // Another `remove` (a resumed one) finished it meanwhile.
            Err(CoreError::NotFound(_)) if resumed => return Ok(()),
            Err(error) => {
                // A send still running (or a storage error): the account
                // stays, so it must keep syncing, unless an earlier
                // removal already hid it. If even that fails (Pulse is
                // shutting down), the next start starts it.
                if !resumed {
                    let _ = ports.workers.start_account(id).await;
                }
                return Err(error);
            }
        };
        self.announce(id);
        // Notices quote mail, and a summary may be of several accounts, so
        // all of them go. One that stays is the system's to clear.
        let _ = ports.notifier.withdraw_all().await;
        // The secret goes first, while the hidden account still names it:
        // the last batch deletes the row, and after a crash past that point
        // nothing would find the secret again. A hidden account never
        // syncs, and the batches need no credentials. If the keychain
        // refuses, the account stays hidden and the next start (or
        // `remove`) tries again; forgetting an absent secret is no error.
        let forgotten = match ports.keys.forget(id).await {
            Ok(()) => ports.credentials.forget(&account).await,
            refused => refused,
        };
        forgotten.map_err(|_| {
            CoreError::Storage(
                "the account's password could not be deleted from the keychain; \
                 its removal finishes at the next start"
                    .into(),
            )
        })?;
        self.delete_in_batches(id, total).await?;
        self.announce(id);
        Ok(())
    }

    /// Runs the deletion's batches, deleting their files and reporting
    /// progress. An error leaves the account hidden; the next start (or
    /// `remove`) finishes it.
    async fn delete_in_batches(&self, id: AccountId, total: u32) -> CoreResult<()> {
        let ports = &self.ports;
        loop {
            let step = match ports.store.delete_account_batch(id, DELETION_BATCH).await {
                Ok(step) => step,
                // Another `remove` finished it meanwhile.
                Err(CoreError::NotFound(_)) => return Ok(()),
                Err(error) => return Err(error),
            };
            for blob in step.blobs {
                // A file left behind is encrypted and unreferenced; the
                // orphan GC collects it at the next start.
                let _ = ports.blobs.delete(blob).await;
            }
            ports.events.publish(CoreEvent::AccountDeletion {
                account: id,
                deleted: total.saturating_sub(step.remaining),
                total,
            });
            if step.done {
                return Ok(());
            }
        }
    }

    /// Finishes every deletion that a quit or crash interrupted
    /// ([`AccountRepo::accounts_being_deleted`](crate::ports::AccountRepo::accounts_being_deleted)).
    /// Each is tried; the first error is returned after the others.
    ///
    /// # Errors
    ///
    /// As [`Self::remove`].
    pub async fn resume_deletions(&self) -> CoreResult<()> {
        let mut first_error = None;
        for id in self.ports.store.accounts_being_deleted().await? {
            if let Err(error) = self.remove(id).await {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// See [`Pulse::set_password`](crate::facade::Pulse::set_password).
    pub async fn set_password(&self, id: AccountId, password: Secret) -> CoreResult<()> {
        let account = self.ports.store.account(id).await?;
        self.ports
            .credentials
            .save_password(&account, &password)
            .await?;
        self.wake(id);
        Ok(())
    }

    /// See [`Pulse::start_oauth`](crate::facade::Pulse::start_oauth).
    pub async fn sign_in_again(&self, id: AccountId) -> CoreResult<()> {
        let account = self.ports.store.account(id).await?;
        self.ports
            .credentials
            .authorize(&account, std::future::pending())
            .await?;
        self.wake(id);
        Ok(())
    }

    /// See [`Pulse::accounts`](crate::facade::Pulse::accounts).
    pub async fn views(&self) -> CoreResult<Vec<AccountView>> {
        let accounts = self.ports.store.accounts().await?;
        let mut views = Vec::with_capacity(accounts.len());
        for account in accounts {
            let unreadable = self.ports.store.unreadable_messages(account.id).await?;
            let blamed = unreadable
                .iter()
                .filter(|message| message.reason != UnreadableReason::Unavailable);
            let key = self.ports.store.own_key(account.id).await?;
            views.push(AccountView {
                activity: self.ports.workers.activity(account.id),
                sending: self.ports.workers.sending(account.id),
                unreadable: u32::try_from(blamed.count()).unwrap_or(u32::MAX),
                encryption_key: key.map(|key| key.public.fingerprint),
                account,
            });
        }
        Ok(views)
    }

    /// The account `new` describes, with the provider's servers where it
    /// gives none. `Validation` for a bad or known address, or missing
    /// servers: checked before any sign-in, so the browser never opens
    /// for an account that cannot be added.
    async fn build(&self, new: &NewAccount) -> CoreResult<Account> {
        let address = EmailAddress::parse(new.address.trim())?;
        let known = self.ports.store.accounts().await?;
        if known.iter().any(|account| account.address == address) {
            return Err(CoreError::Validation(
                "this account is already added".into(),
            ));
        }
        if known.iter().any(|account| account.is_own(&address)) {
            return Err(CoreError::Validation(
                "this is another address of a connected account; remove it there first".into(),
            ));
        }
        // An interrupted removal is hidden but still owns the address
        // until the next start finishes it. One that finished since the
        // list was read owns nothing.
        for id in self.ports.store.accounts_being_deleted().await? {
            let removing = match self.ports.store.account(id).await {
                Ok(removing) => removing,
                Err(CoreError::NotFound(_)) => continue,
                Err(error) => return Err(error),
            };
            if removing.address == address {
                return Err(CoreError::Validation(
                    "this account is still being removed; try again in a moment".into(),
                ));
            }
        }
        let preset = new.provider.preset();
        let imap = new
            .imap
            .clone()
            .or_else(|| preset.as_ref().map(|p| p.imap.clone()));
        let smtp = new.smtp.clone().or_else(|| preset.map(|p| p.smtp));
        let (Some(imap), Some(smtp)) = (imap, smtp) else {
            return Err(CoreError::Validation(
                "enter the IMAP and SMTP servers".into(),
            ));
        };
        let id = AccountId::new();
        let secret = SecretRef::for_account(id);
        Ok(Account {
            id,
            address,
            display_name: new.display_name.clone(),
            provider: new.provider,
            imap,
            smtp,
            auth: match new.sign_in {
                SignIn::Password(_) => AuthMethod::Password(secret),
                SignIn::OAuth => AuthMethod::OAuth2(secret),
            },
            history_days: new.history_days,
            created_at: self.ports.clock.now(),
            login: new.login.clone(),
            aliases: Vec::new(),
            signature: None,
        })
    }

    /// One IMAP and one SMTP login with `credentials`: wrong credentials or
    /// servers are found before anything is saved. An account that reads
    /// but cannot send would only show it with the first message; the error
    /// says so (`CoreError::is_from_outgoing_server`). A server that does
    /// not answer is left as soon as `cancelled` finishes (`Auth`): its
    /// timeouts are minutes long.
    async fn check_sign_in(
        &self,
        account: &Account,
        credentials: &Credentials,
        cancelled: impl Future<Output = ()> + Send,
    ) -> CoreResult<()> {
        let login = async {
            let transport = &self.ports.transport;
            let mut session = transport.connect(account, credentials).await?;
            // The login worked; a failing goodbye changes nothing.
            let _ = session.logout().await;
            transport
                .check_sending(account, credentials)
                .await
                .map_err(CoreError::from_outgoing_server)
        };
        unless(cancelled, login)
            .await
            .unwrap_or_else(|| Err(cancelled_error()))
    }

    /// Deletes the row of an account whose secret could not be stored. If
    /// that fails too, the account stays hidden and the next start removes
    /// it; the keychain's error is the one to report.
    async fn take_back(&self, id: AccountId) {
        if let Ok(total) = self.ports.store.begin_account_deletion(id).await {
            let _ = self.delete_in_batches(id, total).await;
        }
    }

    fn wake(&self, id: AccountId) {
        self.ports.workers.sync_now(Some(id));
        self.ports.workers.wake_outbox();
    }

    fn announce(&self, account: AccountId) {
        self.ports
            .events
            .publish(CoreEvent::AccountStateChanged { account });
        self.ports
            .events
            .publish(CoreEvent::ConversationsChanged { account });
    }
}

/// Finishes when the accounts being added are given up (or the service is
/// gone).
async fn changed(cancels: &mut watch::Receiver<()>) {
    let _ = cancels.changed().await;
}

fn cancelled_error() -> CoreError {
    CoreError::Auth("the sign-in was cancelled".into())
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "accounts_removal_tests.rs"]
mod removal_tests;
