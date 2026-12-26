//! The keys of end-to-end encryption (ADR 0025): making the user's own,
//! finding it in the keychain, and learning other people's from their mail.

use std::sync::Arc;

use crate::model::{Account, KeyPair, OwnKey, PeerKey, PublicKey, SecretRef};
use crate::ports::{Clock, OpenPgp, SecretStore, Store};
use crate::{AccountId, CoreError, CoreResult, EmailAddress, Secret};

/// The user's keys and those of the people they write with.
pub struct KeyService {
    store: Arc<dyn Store>,
    secrets: Arc<dyn SecretStore>,
    openpgp: Arc<dyn OpenPgp>,
    clock: Arc<dyn Clock>,
    /// One key is made at a time: two would overwrite each other's secret.
    making: tokio::sync::Mutex<()>,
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

    /// The secret half of `account`'s key. `None` if it has none, or the
    /// keychain lost it.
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

    /// Remembers the key a message from `sender` brought, if it is the first
    /// one and can be used.
    pub(super) async fn learn(
        &self,
        account: &Account,
        sender: &EmailAddress,
        key: &[u8],
    ) -> CoreResult<()> {
        // The own mail in Sent carries the own key.
        if *sender == account.address || self.store.peer_key(account.id, sender).await?.is_some() {
            return Ok(());
        }
        let now = self.clock.now();
        let public = match self.openpgp.public_key(key.to_vec(), now).await {
            Ok(public) => public,
            // Not a key, or one that must not be used: as if none came.
            Err(CoreError::Validation(_) | CoreError::Protocol(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        let key = PeerKey {
            account_id: account.id,
            address: sender.clone(),
            public,
            first_seen: now,
        };
        self.store.add_peer_key(&key).await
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
