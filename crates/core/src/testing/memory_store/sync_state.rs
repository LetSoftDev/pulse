//! [`SyncStateRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::{Folder, FolderCursor};
use crate::ports::SyncStateRepo;
use crate::{AccountId, CoreResult};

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
        Ok(())
    }

    // [plan:folders-fake]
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
    // [/plan:folders-fake]
}
