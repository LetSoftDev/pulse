//! [`SyncStateRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::{Folder, FolderCursor, MessageLocation, UnreadableMessage};
use crate::ports::SyncStateRepo;
use crate::{AccountId, CoreResult, Timestamp};

#[async_trait]
impl SyncStateRepo for InMemoryStore {
    async fn cursor(&self, account: AccountId, folder: &str) -> CoreResult<Option<FolderCursor>> {
        Ok(self
            .lock()
            .cursors
            .iter()
            .find(|c| c.account_id == account && c.folder == folder)
            .cloned())
    }

    async fn reset_folder(&self, account: AccountId, folder: &str) -> CoreResult<()> {
        let mut state = self.lock();
        state
            .cursors
            .retain(|c| !(c.account_id == account && c.folder == folder));
        state
            .locations
            .retain(|(a, location, _)| !(*a == account && location.folder == folder));
        state
            .unreadable
            .retain(|(a, unreadable)| !(*a == account && unreadable.location.folder == folder));
        state
            .seen_pending
            .retain(|(a, location)| !(*a == account && location.folder == folder));
        Ok(())
    }

    async fn save_folders(&self, account: AccountId, folders: &[Folder]) -> CoreResult<()> {
        Folder::check_list(folders)?;
        let mut state = self.lock();
        state.require_account(account)?;
        state.folders.retain(|(owner, _)| *owner != account);
        state
            .folders
            .extend(folders.iter().map(|folder| (account, folder.clone())));
        Ok(())
    }

    async fn folders(&self, account: AccountId) -> CoreResult<Vec<Folder>> {
        let mut folders: Vec<Folder> = self
            .lock()
            .folders
            .iter()
            .filter(|(owner, _)| *owner == account)
            .map(|(_, folder)| folder.clone())
            .collect();
        folders.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(folders)
    }

    async fn unreadable_messages(&self, account: AccountId) -> CoreResult<Vec<UnreadableMessage>> {
        let mut found: Vec<UnreadableMessage> = self
            .lock()
            .unreadable
            .iter()
            .filter(|(owner, _)| *owner == account)
            .map(|(_, unreadable)| unreadable.clone())
            .collect();
        found.sort_by(|a, b| {
            let key = |u: &UnreadableMessage| {
                (
                    u.location.folder.clone(),
                    u.location.uidvalidity,
                    u.location.uid,
                )
            };
            key(a).cmp(&key(b))
        });
        Ok(found)
    }

    async fn unreadable_due(
        &self,
        account: AccountId,
        folder: &str,
        now: Timestamp,
    ) -> CoreResult<Vec<UnreadableMessage>> {
        let mut due: Vec<UnreadableMessage> = self
            .lock()
            .unreadable
            .iter()
            .filter(|(owner, u)| *owner == account && u.location.folder == folder && u.is_due(now))
            .map(|(_, u)| u.clone())
            .collect();
        due.sort_by_key(|u| u.location.uid);
        Ok(due)
    }

    async fn next_unreadable_retry(
        &self,
        account: AccountId,
        folder: &str,
        after: Timestamp,
    ) -> CoreResult<Option<Timestamp>> {
        Ok(self
            .lock()
            .unreadable
            .iter()
            .filter(|(owner, u)| *owner == account && u.location.folder == folder)
            .filter_map(|(_, u)| u.next_retry_at)
            .filter(|at| *at > after)
            .min())
    }

    async fn forget_unreadable(
        &self,
        account: AccountId,
        location: &MessageLocation,
    ) -> CoreResult<()> {
        self.lock()
            .unreadable
            .retain(|(owner, u)| !(*owner == account && u.location == *location));
        Ok(())
    }

    async fn seen_to_push(&self, account: AccountId) -> CoreResult<Vec<MessageLocation>> {
        let state = self.lock();
        let mut queued: Vec<MessageLocation> = state
            .seen_pending
            .iter()
            .filter(|(owner, location)| {
                *owner == account
                    && state
                        .locations
                        .iter()
                        .any(|(a, stored, _)| *a == account && stored == location)
            })
            .map(|(_, location)| location.clone())
            .collect();
        queued.sort_by(|a, b| {
            (&a.folder, a.uidvalidity, a.uid).cmp(&(&b.folder, b.uidvalidity, b.uid))
        });
        Ok(queued)
    }

    async fn seen_pushed(
        &self,
        account: AccountId,
        locations: &[MessageLocation],
    ) -> CoreResult<()> {
        self.lock()
            .seen_pending
            .retain(|(owner, location)| !(*owner == account && locations.contains(location)));
        Ok(())
    }
}
