//! [`AccountRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::Account;
use crate::ports::AccountRepo;
use crate::{AccountId, CoreError, CoreResult};

#[async_trait]
impl AccountRepo for InMemoryStore {
    async fn insert_account(&self, account: &Account) -> CoreResult<()> {
        let mut state = self.lock();
        if state
            .accounts
            .iter()
            .any(|existing| existing.address == account.address)
        {
            return Err(CoreError::Validation(
                "an account with this address already exists".into(),
            ));
        }
        state.accounts.push(account.clone());
        Ok(())
    }

    async fn account(&self, id: AccountId) -> CoreResult<Account> {
        self.lock()
            .accounts
            .iter()
            .find(|account| account.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("account".into()))
    }

    async fn accounts(&self) -> CoreResult<Vec<Account>> {
        let mut accounts = self.lock().accounts.clone();
        accounts.sort_by_key(|account| account.created_at);
        Ok(accounts)
    }

    // [plan:update-fake]
    async fn update_account(&self, account: &Account) -> CoreResult<()> {
        let mut state = self.lock();
        let stored = state
            .accounts
            .iter_mut()
            .find(|stored| stored.id == account.id)
            .ok_or_else(|| CoreError::NotFound("account".into()))?;
        if stored.address != account.address {
            return Err(CoreError::Validation(
                "an account's address cannot change".into(),
            ));
        }
        *stored = Account {
            created_at: stored.created_at,
            ..account.clone()
        };
        Ok(())
    }
    // [/plan:update-fake]

    async fn delete_account(&self, id: AccountId) -> CoreResult<()> {
        let mut state = self.lock();
        state.require_account(id)?;
        state.accounts.retain(|account| account.id != id);
        state
            .conversations
            .retain(|conversation| conversation.account_id != id);
        state.messages.retain(|message| message.account_id != id);
        state.locations.retain(|(account, _, _)| *account != id);
        state.cursors.retain(|cursor| cursor.account_id != id);
        state.prune_contacts();
        Ok(())
    }
}
