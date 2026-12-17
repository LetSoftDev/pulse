//! [`SyncStateRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::FolderCursor;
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
}
