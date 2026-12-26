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

    async fn add_peer_key(&self, key: &PeerKey) -> CoreResult<()> {
        let mut state = self.lock();
        state.require_account(key.account_id)?;
        let known = state
            .peer_keys
            .iter()
            .any(|known| known.account_id == key.account_id && known.address == key.address);
        if !known {
            state.peer_keys.push(key.clone());
        }
        Ok(())
    }

    async fn set_peer_asks(&self, account: AccountId, address: &EmailAddress) -> CoreResult<()> {
        let mut state = self.lock();
        let mut keys = state.peer_keys.iter_mut();
        if let Some(key) = keys.find(|key| key.account_id == account && key.address == *address) {
            key.asks = true;
        }
        Ok(())
    }
}
