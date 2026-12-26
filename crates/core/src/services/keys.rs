//! The keys of end-to-end encryption (ADR 0025): making the user's own,
//! finding it in the keychain, and learning other people's from their mail.

use std::sync::Arc;

use crate::model::{Account, KeyPair, OwnKey, PeerKey, PublicKey, SecretRef, SentKey};
use crate::ports::{Clock, OpenPgp, SecretStore, Store};
use crate::rules::{Readers, Recipients};
use crate::{AccountId, CoreError, CoreResult, EmailAddress, Secret, Timestamp};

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
    /// one and can be used, and whether they ask for encrypted mail.
    pub(crate) async fn learn(
        &self,
        account: &Account,
        sender: &EmailAddress,
        sent: &SentKey,
    ) -> CoreResult<()> {
        // The own mail in Sent carries the own key.
        if *sender == account.address {
            return Ok(());
        }
        let known = self.store.peer_key(account.id, sender).await?;
        // Nothing new, as with nearly all mail.
        if known.as_ref().is_some_and(|known| known.asks || !sent.asks) {
            return Ok(());
        }
        let now = self.clock.now();
        let public = match self.openpgp.public_key(sent.key.clone(), now).await {
            Ok(public) => public,
            // Not a key, or one that must not be used: as if none came.
            Err(CoreError::Validation(_) | CoreError::Protocol(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        if let Some(known) = known {
            // Somebody else's key asks for nothing in this one's name.
            if known.public.fingerprint == public.fingerprint {
                self.store.set_peer_asks(account.id, sender).await?;
            }
            return Ok(());
        }
        let key = PeerKey {
            account_id: account.id,
            address: sender.clone(),
            public,
            first_seen: now,
            asks: sent.asks,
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

    /// The keys of everybody in `to` but the user, whose mail is always
    /// encrypted for themselves too. A key that must not be used `at` that time
    /// (it expired, say) counts as none.
    pub(super) async fn of_readers(
        &self,
        account: &Account,
        to: &Recipients,
        at: Timestamp,
    ) -> CoreResult<ReaderKeys> {
        let (mut keys, mut without_key, mut asking) = (Vec::new(), Vec::new(), 0);
        for person in to.to.iter().chain(&to.cc) {
            let address = &person.address;
            if *address == account.address {
                continue;
            }
            let Some(known) = self.store.peer_key(account.id, address).await? else {
                without_key.push(address.clone());
                continue;
            };
            match self.openpgp.public_key(known.public.bytes, at).await {
                Ok(key) => {
                    keys.push(key);
                    asking += usize::from(known.asks);
                }
                Err(CoreError::Validation(_) | CoreError::Protocol(_)) => {
                    without_key.push(address.clone());
                }
                Err(error) => return Err(error),
            }
        }
        let readers = Readers {
            all_ask: !keys.is_empty() && without_key.is_empty() && asking == keys.len(),
            without_key,
            hidden: !to.bcc.is_empty(),
        };
        Ok(ReaderKeys { keys, readers })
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
