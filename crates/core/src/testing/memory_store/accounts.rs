//! [`AccountRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::{Account, OutboxState};
use crate::ports::AccountRepo;
use crate::{AccountId, BlobId, CoreError, CoreResult};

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

    async fn delete_account(&self, id: AccountId) -> CoreResult<Vec<BlobId>> {
        let mut state = self.lock();
        state.require_account(id)?;
        if state
            .outbox
            .iter()
            .any(|job| job.account_id == id && job.state == OutboxState::Sending)
        {
            return Err(CoreError::Validation(
                "a message of this account is being sent".into(),
            ));
        }
        let drafts = state
            .drafts
            .iter()
            .filter(|draft| draft.account_id == id)
            .flat_map(|draft| draft.attachments.iter().map(|a| a.blob))
            .collect::<Vec<_>>();
        let attachments = state
            .messages
            .iter()
            .filter(|message| message.account_id == id)
            .flat_map(|message| &message.attachments)
            .filter_map(|attachment| attachment.blob);
        let outbox = state
            .outbox
            .iter()
            .filter(|job| job.account_id == id)
            .map(|job| job.mime_blob);
        let blobs = attachments.chain(outbox).chain(drafts).collect();
        state.accounts.retain(|account| account.id != id);
        state
            .conversations
            .retain(|conversation| conversation.account_id != id);
        state.messages.retain(|message| message.account_id != id);
        state.locations.retain(|(account, _, _)| *account != id);
        state.cursors.retain(|cursor| cursor.account_id != id);
        state.folders.retain(|(account, _)| *account != id);
        state.outbox.retain(|job| job.account_id != id);
        state.drafts.retain(|draft| draft.account_id != id);
        state.unreadable.retain(|(account, _)| *account != id);
        state.prune_contacts();
        Ok(blobs)
    }
}
