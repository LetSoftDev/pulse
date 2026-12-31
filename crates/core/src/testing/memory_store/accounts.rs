//! [`AccountRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::blocked_senders::unblock_own;
use super::confirmed_senders::prune_confirmed;
use super::deletion::remove_messages;
use super::joined_addresses::{prune_joined, separate_own};
use super::refile::refile_account;
use super::state::{State, to_usize};
use crate::model::{Account, DeletionStep, OutboxState};
use crate::ports::AccountRepo;
use crate::{AccountId, BlobId, CoreError, CoreResult, MessageId};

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
        separate_own(&mut state, account)?;
        state.accounts.push(account.clone());
        unblock_own(&mut state, account)
    }

    async fn account(&self, id: AccountId) -> CoreResult<Account> {
        let state = self.lock();
        if state.lost_accounts.contains(&id) {
            return Err(CoreError::NotFound("account".into()));
        }
        state
            .accounts
            .iter()
            .find(|account| account.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("account".into()))
    }

    async fn accounts(&self) -> CoreResult<Vec<Account>> {
        let state = self.lock();
        let mut accounts: Vec<Account> = state
            .accounts
            .iter()
            .filter(|account| !state.deleting.contains(&account.id))
            .cloned()
            .collect();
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
        let before = stored.aliases.clone();
        let deeper = account.wants_more_history_than(stored);
        *stored = Account {
            created_at: stored.created_at,
            ..account.clone()
        };
        separate_own(&mut state, account)?;
        unblock_own(&mut state, account)?;
        if before != account.aliases {
            refile_account(&mut state, account, &before)?;
        }
        if deeper {
            for cursor in &mut state.cursors {
                if cursor.account_id == account.id {
                    cursor.reopen_backfill();
                }
            }
        }
        Ok(())
    }

    async fn begin_account_deletion(&self, id: AccountId) -> CoreResult<u32> {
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
        if !state.deleting.contains(&id) {
            state.deleting.push(id);
        }
        Ok(message_count(&state, id))
    }

    async fn delete_account_batch(&self, id: AccountId, limit: u32) -> CoreResult<DeletionStep> {
        let mut state = self.lock();
        state.require_account(id)?;
        if !state.deleting.contains(&id) {
            return Err(CoreError::Validation(
                "the account's deletion was not begun".into(),
            ));
        }
        if limit == 0 {
            return Err(CoreError::Validation("a batch needs a limit".into()));
        }
        match &mut state.deletion_batches_left {
            Some(0) => return Err(CoreError::Storage("the disk is full".into())),
            Some(left) => *left -= 1,
            None => {}
        }
        let ids: Vec<MessageId> = state
            .messages
            .iter()
            .filter(|message| message.account_id == id)
            .take(to_usize(limit))
            .map(|message| message.id)
            .collect();
        let mut blobs = remove_messages(&mut state, &ids)?;
        let remaining = message_count(&state, id);
        if remaining == 0 {
            blobs.extend(remove_account(&mut state, id));
        }
        Ok(DeletionStep {
            blobs,
            remaining,
            done: remaining == 0,
        })
    }

    async fn accounts_being_deleted(&self) -> CoreResult<Vec<AccountId>> {
        let state = self.lock();
        let mut accounts: Vec<&Account> = state
            .accounts
            .iter()
            .filter(|account| state.deleting.contains(&account.id))
            .collect();
        accounts.sort_by_key(|account| account.created_at);
        Ok(accounts.into_iter().map(|account| account.id).collect())
    }
}

fn message_count(state: &State, id: AccountId) -> u32 {
    let count = state.messages.iter().filter(|m| m.account_id == id).count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// The last step: everything left of the account; returns its draft files.
fn remove_account(state: &mut State, id: AccountId) -> Vec<BlobId> {
    let drafts = state
        .drafts
        .iter()
        .filter(|draft| draft.account_id == id)
        .flat_map(|draft| draft.attachments.iter().map(|a| a.blob))
        .collect();
    state.accounts.retain(|account| account.id != id);
    state.deleting.retain(|deleting| *deleting != id);
    state
        .conversations
        .retain(|conversation| conversation.account_id != id);
    state.cursors.retain(|cursor| cursor.account_id != id);
    state.folders.retain(|(account, _)| *account != id);
    state.drafts.retain(|draft| draft.account_id != id);
    state.unreadable.retain(|(account, _)| *account != id);
    state.pending_marks.retain(|(account, ..)| *account != id);
    state
        .pending_choices
        .retain(|choice| choice.account_id != id);
    state.image_senders.retain(|sender| sender.account_id != id);
    state.own_keys.retain(|key| key.account_id != id);
    state.peer_keys.retain(|key| key.account_id != id);
    state.prune_contacts();
    prune_joined(state);
    prune_confirmed(state);
    drafts
}
