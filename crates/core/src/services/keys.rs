//! The keys of end-to-end encryption (ADR 0025 and 0028): making and
//! replacing the user's own and finding it in the keychain. Those of other
//! people are in `peer_keys.rs`.

use std::sync::Arc;

use crate::model::{Account, KeyPair, OutboxState, OwnKey, PublicKey, SecretRef};
use crate::ports::{Clock, OpenPgp, SecretStore, Store};
use crate::rules::Readers;
use crate::{AccountId, CoreError, CoreResult, EmailAddress, EncryptionError, Secret};

/// The keys a message is encrypted for.
#[derive(Default)]
pub(super) struct ReaderKeys {
    /// One for everybody who has one; the user's own is not among them.
    pub keys: Vec<PublicKey>,
    /// What the lock has to know about the people.
    pub readers: Readers,
}

/// The user's keys and those of the people they write with.
pub struct KeyService {
    pub(super) store: Arc<dyn Store>,
    secrets: Arc<dyn SecretStore>,
    pub(super) openpgp: Arc<dyn OpenPgp>,
    pub(super) clock: Arc<dyn Clock>,
    /// One key is made at a time: two would overwrite each other's secret.
    making: tokio::sync::Mutex<()>,
    /// One person's key changes at a time: it is read, changed and stored.
    pub(super) changing: tokio::sync::Mutex<()>,
}

impl KeyService {
    /// Creates the service.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        secrets: Arc<dyn SecretStore>,
        openpgp: Arc<dyn OpenPgp>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            secrets,
            openpgp,
            clock,
            making: tokio::sync::Mutex::default(),
            changing: tokio::sync::Mutex::default(),
        }
    }

    /// See [`Pulse::enable_encryption`](crate::facade::Pulse::enable_encryption).
    pub async fn enable(&self, id: AccountId) -> CoreResult<()> {
        let _making = self.making.lock().await;
        let account = self.store.account(id).await?;
        if self.store.own_key(id).await?.is_some() {
            return Ok(());
        }
        let pair = self.openpgp.generate(account.address).await?;
        // The keychain first: if Pulse stops in between, the next try
        // replaces a key nobody has seen. The other way round there would be
        // a key that reads nothing.
        self.keep_secret(id, &pair.secret).await?;
        let key = self.own_key(id, pair);
        let stored = self.store.add_own_key(&key).await;
        if stored.is_err() {
            let _ = self.forget(id).await;
        }
        stored
    }

    /// See [`Pulse::replace_key`](crate::facade::Pulse::replace_key).
    pub async fn replace(&self, id: AccountId) -> CoreResult<()> {
        let _making = self.making.lock().await;
        let account = self.store.account(id).await?;
        if self.has_unsent_mail(id).await? {
            return Err(EncryptionError::UnsentMail.into());
        }
        // `None` too if the keychain lost it: then only a new key helps.
        let old = self.secret(id).await?;
        let pair = match old.clone() {
            Some(old) => self.openpgp.renew(old, account.address).await?,
            None => self.openpgp.generate(account.address).await?,
        };
        // The keychain first, as in `enable`: nothing it held is lost. If
        // Pulse stops in between, the next try makes another key.
        self.keep_secret(id, &pair.secret).await?;
        let key = self.own_key(id, pair);
        let stored = self.store.replace_own_key(&key).await;
        if let Err(error) = &stored {
            // The account is on its way out: nothing would delete the secret.
            let gone = matches!(error, CoreError::NotFound(_));
            let _ = match old.filter(|_| !gone) {
                Some(old) => self.keep_secret(id, &old).await,
                None => self.forget(id).await,
            };
        }
        stored
    }

    /// Whether a message of `account` is still to be sent, or can be sent
    /// again: it carries the key in use when it was written.
    async fn has_unsent_mail(&self, account: AccountId) -> CoreResult<bool> {
        for state in [
            OutboxState::Queued,
            OutboxState::Sending,
            OutboxState::Failed,
            OutboxState::Uncertain,
        ] {
            let jobs = self.store.jobs_in_state(state).await?;
            if jobs.iter().any(|job| job.account_id == account) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// See [`Pulse::public_key_file`](crate::facade::Pulse::public_key_file).
    pub async fn public_file(&self, id: AccountId) -> CoreResult<Vec<u8>> {
        let own = self.secret(id).await?;
        let own = own.ok_or(EncryptionError::OwnKeyMissing)?;
        self.openpgp.public_file(own).await
    }

    /// The secret half of `account`'s key, and of those it replaced. `None`
    /// if it has none, or the keychain lost it.
    pub async fn secret(&self, account: AccountId) -> CoreResult<Option<Secret>> {
        if self.store.own_key(account).await?.is_none() {
            return Ok(None);
        }
        self.secrets.get(&SecretRef::for_encryption(account)).await
    }

    /// Reads the key an export holds and puts its secret half into the
    /// keychain, for `account`, which is about to be stored with the result.
    pub async fn restore(&self, account: AccountId, secret: Secret) -> CoreResult<OwnKey> {
        let pair = self.openpgp.key_pair(secret).await?;
        self.keep_secret(account, &pair.secret).await?;
        Ok(self.own_key(account, pair))
    }

    /// Deletes the secret half of `account`'s key; one that is not there is
    /// no error.
    pub async fn forget(&self, account: AccountId) -> CoreResult<()> {
        self.secrets
            .delete(&SecretRef::for_encryption(account))
            .await
    }

    /// The key known for `sender`, the user included.
    pub(super) async fn of_sender(
        &self,
        account: &Account,
        sender: &EmailAddress,
    ) -> CoreResult<Option<PublicKey>> {
        if *sender == account.address {
            let own = self.store.own_key(account.id).await?;
            return Ok(own.map(|key| key.public));
        }
        let peer = self.store.peer_key(account.id, sender).await?;
        Ok(peer.map(|key| key.public))
    }

    async fn keep_secret(&self, account: AccountId, secret: &Secret) -> CoreResult<()> {
        self.secrets
            .put(&SecretRef::for_encryption(account), secret)
            .await
    }

    fn own_key(&self, account_id: AccountId, pair: KeyPair) -> OwnKey {
        OwnKey {
            account_id,
            public: pair.public,
            created_at: self.clock.now(),
        }
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
