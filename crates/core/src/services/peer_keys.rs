//! The keys of the people the user writes with (ADR 0028): learnt from their
//! mail or from a file, and what the user decides when one changes. The other
//! half of [`KeyService`].

use super::KeyService;
use super::keys::ReaderKeys;
use crate::model::{Account, FoundKey, KeyDecision, KeyState, PeerKey, SentKey};
use crate::rules::{Readers, Recipients};
use crate::views::{KnownKeyView, LoadedKey, PersonKeys};
use crate::{AccountId, CoreError, CoreResult, EmailAddress, EncryptionError, Timestamp};

/// The largest key taken from mail. A program sends one without other
/// people's signatures; reading a larger one with every message costs time.
/// From a file it may be larger.
const MAX_MAILED_KEY_BYTES: usize = 64 * 1024;

impl KeyService {
    /// Remembers the key a message from `sender`, dated `date`, brought, and
    /// whether they ask for encrypted mail. A key that differs from the known
    /// one is only offered ([`PeerKey`]).
    pub(crate) async fn learn(
        &self,
        account: &Account,
        sender: &EmailAddress,
        sent: &SentKey,
        date: Timestamp,
    ) -> CoreResult<()> {
        // The own mail in Sent carries the own key.
        if *sender == account.address || sent.key.len() > MAX_MAILED_KEY_BYTES {
            return Ok(());
        }
        let now = self.clock.now();
        // Nobody has mail from the future; a date there would outdo every
        // later message.
        let at = date.min(now);
        let says_nothing_new = |known: &PeerKey| {
            let old = at <= known.since || sent.key == known.public.bytes;
            old && (known.asks || !sent.asks)
        };
        let known = self.store.peer_key(account.id, sender).await?;
        if known.as_ref().is_some_and(says_nothing_new) {
            return Ok(());
        }
        let Some(found) = self.single_key(sent.key.clone(), now).await? else {
            return Ok(());
        };
        let _changing = self.changing.lock().await;
        let before = self.store.peer_key(account.id, sender).await?;
        let mut key = match before.clone() {
            Some(known) => known,
            None if found.state == KeyState::Usable => {
                let (id, sender) = (account.id, sender.clone());
                PeerKey::first(id, sender, found.public.clone(), (now, at))
            }
            None => return Ok(()),
        };
        self.update(&mut key, &found).await?;
        if key.public.fingerprint == found.public.fingerprint {
            key.asks |= sent.asks;
        } else if found.state == KeyState::Usable {
            key.heard_another(found.public, at);
        }
        if before.as_ref() != Some(&key) {
            self.store.save_peer_key(&key).await?;
        }
        Ok(())
    }

    /// See [`Pulse::load_key`](crate::facade::Pulse::load_key).
    pub async fn load(
        &self,
        id: AccountId,
        address: &EmailAddress,
        file: Vec<u8>,
    ) -> CoreResult<LoadedKey> {
        let account = self.store.account(id).await?;
        if self.store.own_key(id).await?.is_none() {
            return Err(EncryptionError::OwnKeyMissing.into());
        }
        if *address == account.address {
            return Err(EncryptionError::NotTheirKey.into());
        }
        let now = self.clock.now();
        let keys = self.keys_in_file(address, file, now).await?;
        let _changing = self.changing.lock().await;
        let mut known = self.store.peer_key(id, address).await?;
        if let Some(known) = &mut known {
            // Even if the file brings nothing else, a revocation counts.
            for copy in &keys {
                self.update(known, copy).await?;
            }
            self.store.save_peer_key(known).await?;
        }
        let (same, others): (Vec<_>, Vec<_>) = keys.into_iter().partition(|key| {
            known
                .as_ref()
                .is_some_and(|known| known.public.fingerprint == key.public.fingerprint)
        });
        // A file with the key in use brings the ones made or changed after it.
        let is_newer = |key: &FoundKey| {
            let mut in_use = same.iter().filter(|key| key.state == KeyState::Usable);
            in_use.all(|same| key.said_at > same.said_at)
        };
        let new = others
            .into_iter()
            .filter(|key| key.state == KeyState::Usable && is_newer(key))
            .max_by_key(|key| key.said_at);
        let (key, loaded) = match (known, new) {
            (None, None) => return Err(EncryptionError::KeyNotUsable.into()),
            (None, Some(new)) => {
                let key = PeerKey::first(id, address.clone(), new.public, (now, now));
                (key, LoadedKey::Stored)
            }
            (Some(mut known), new) => {
                if new.is_none() && same.is_empty() {
                    return Err(EncryptionError::KeyNotUsable.into());
                }
                let loaded = match new {
                    Some(new) => {
                        known.ask_about(new.public);
                        LoadedKey::Offered
                    }
                    None => LoadedKey::Known,
                };
                (known, loaded)
            }
        };
        self.store.save_peer_key(&key).await?;
        Ok(loaded)
    }

    /// The keys in `file` that name `address`, one at least.
    async fn keys_in_file(
        &self,
        address: &EmailAddress,
        file: Vec<u8>,
        now: Timestamp,
    ) -> CoreResult<Vec<FoundKey>> {
        let mut keys = match self.openpgp.read_keys(file, now).await {
            Ok(keys) => keys,
            Err(CoreError::Validation(_) | CoreError::Protocol(_)) => {
                return Err(EncryptionError::NotAKeyFile.into());
            }
            Err(error) => return Err(error),
        };
        keys.retain(|key| key.addresses.contains(address));
        if keys.is_empty() {
            return Err(EncryptionError::NotTheirKey.into());
        }
        Ok(keys)
    }

    /// See [`Pulse::decide_key`](crate::facade::Pulse::decide_key).
    pub async fn decide(
        &self,
        account: AccountId,
        address: &EmailAddress,
        decision: &KeyDecision,
    ) -> CoreResult<()> {
        let _changing = self.changing.lock().await;
        let known = self.store.peer_key(account, address).await?;
        let mut key = known.ok_or_else(|| CoreError::NotFound("key".into()))?;
        if !key.decide(decision, self.clock.now()) {
            return Err(EncryptionError::KeyChanged.into());
        }
        self.store.save_peer_key(&key).await
    }

    /// See [`Pulse::person_keys`](crate::facade::Pulse::person_keys).
    pub async fn of_person(&self, address: &EmailAddress) -> CoreResult<Vec<PersonKeys>> {
        let now = self.clock.now();
        let mut all = Vec::new();
        for account in self.store.accounts().await? {
            let Some(own) = self.store.own_key(account.id).await? else {
                continue;
            };
            if *address == account.address {
                continue;
            }
            let key = self.store.peer_key(account.id, address).await?;
            let known = match &key {
                Some(key) => {
                    let found = self.single_key(key.public.bytes.clone(), now).await?;
                    Some(KnownKeyView {
                        fingerprint: key.public.fingerprint.clone(),
                        verified: key.verified,
                        state: found.map_or(KeyState::Unusable, |found| found.state),
                    })
                }
                None => None,
            };
            all.push(PersonKeys {
                account: account.id,
                account_address: account.address,
                own: own.public.fingerprint,
                known,
                offered: key
                    .and_then(|key| key.offered.into_iter().next())
                    .map(|offered| offered.fingerprint),
            });
        }
        Ok(all)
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
        let mut keys = Vec::new();
        let (mut without_key, mut changed) = (Vec::new(), Vec::new());
        let (mut others, mut asking) = (0, 0);
        for person in to.to.iter().chain(&to.cc) {
            let address = &person.address;
            if *address == account.address {
                continue;
            }
            others += 1;
            let Some(key) = self.store.peer_key(account.id, address).await? else {
                without_key.push(address.clone());
                continue;
            };
            asking += usize::from(key.asks);
            if !key.offered.is_empty() {
                changed.push(address.clone());
                continue;
            }
            match self.openpgp.public_key(key.public.bytes, at).await {
                Ok(key) => keys.push(key),
                Err(CoreError::Validation(_) | CoreError::Protocol(_)) => {
                    without_key.push(address.clone());
                }
                Err(error) => return Err(error),
            }
        }
        let readers = Readers {
            all_ask: others > 0 && asking == others,
            without_key,
            changed,
            hidden: !to.bcc.is_empty(),
        };
        Ok(ReaderKeys { keys, readers })
    }

    /// The key in `bytes`. `None` if they are not exactly one: as if none
    /// came.
    async fn single_key(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<Option<FoundKey>> {
        match self.openpgp.read_keys(bytes, now).await {
            Ok(keys) => Ok(<[FoundKey; 1]>::try_from(keys).ok().map(|[key]| key)),
            Err(CoreError::Validation(_) | CoreError::Protocol(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Adds to a key in `key` what its owner says in `copy` of it. An offered
    /// one they revoked is not in question any more.
    async fn update(&self, key: &mut PeerKey, copy: &FoundKey) -> CoreResult<()> {
        let number = &copy.public.fingerprint;
        if copy.state == KeyState::Revoked && key.public.fingerprint != *number {
            key.withdraw(number);
        }
        let mut all = std::iter::once(&mut key.public).chain(&mut key.offered);
        let Some(known) = all.find(|known| known.fingerprint == *number) else {
            return Ok(());
        };
        if known.bytes != copy.public.bytes {
            let copy = copy.public.clone();
            match self.openpgp.merge(known.clone(), copy).await {
                Ok(merged) => *known = merged,
                // Nothing to learn from it, and mail must not wait for that.
                Err(CoreError::Validation(_) | CoreError::Protocol(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "peer_keys_tests.rs"]
mod tests;
