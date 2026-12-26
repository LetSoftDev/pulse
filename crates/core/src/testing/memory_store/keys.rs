//! [`KeyRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::{OwnKey, PeerKey};
use crate::ports::KeyRepo;
use crate::{AccountId, CoreError, CoreResult, EmailAddress};

#[async_trait]
impl KeyRepo for InMemoryStore {
    async fn own_key(&self, account: AccountId) -> CoreResult<Option<OwnKey>> {
        let state = self.lock();
        let mut keys = state.own_keys.iter();
        Ok(keys.find(|key| key.account_id == account).cloned())
    }

    async fn add_own_key(&self, key: &OwnKey) -> CoreResult<()> {
        let mut state = self.lock();
        state.require_account(key.account_id)?;
        if state.deleting.contains(&key.account_id) {
            return Err(CoreError::NotFound("account".into()));
        }
        if state
            .own_keys
            .iter()
            .any(|known| known.account_id == key.account_id)
        {
            return Err(CoreError::Validation("the account has a key".into()));
        }
        state.own_keys.push(key.clone());
        let encrypted = state.messages.iter().filter(|m| m.encryption.is_some());
        let mut chats: Vec<_> = encrypted.map(|m| m.conversation_id).collect();
        chats.dedup();
        for chat in chats {
            state.close_lock(chat)?;
        }
        Ok(())
    }

    async fn replace_own_key(&self, key: &OwnKey) -> CoreResult<()> {
        let mut state = self.lock();
        if state.own_key_saves_fail {
            return Err(CoreError::Storage("the disk is full".into()));
        }
        if state.deleting.contains(&key.account_id) {
            return Err(CoreError::NotFound("account".into()));
        }
        let mut keys = state.own_keys.iter_mut();
        let known = keys.find(|known| known.account_id == key.account_id);
        *known.ok_or_else(|| CoreError::NotFound("key".into()))? = key.clone();
        Ok(())
    }

    async fn peer_key(
        &self,
        account: AccountId,
        address: &EmailAddress,
    ) -> CoreResult<Option<PeerKey>> {
        let state = self.lock();
        let mut keys = state.peer_keys.iter();
        Ok(keys
            .find(|key| key.account_id == account && key.address == *address)
            .cloned())
    }

    async fn save_peer_key(&self, key: &PeerKey) -> CoreResult<()> {
        let mut state = self.lock();
        state.require_account(key.account_id)?;
        let keys = &mut state.peer_keys;
        keys.retain(|known| (known.account_id, &known.address) != (key.account_id, &key.address));
        keys.push(key.clone());
        Ok(())
    }
}
