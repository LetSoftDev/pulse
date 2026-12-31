//! [`SyncStateRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::{Folder, FolderCursor, Mark, MessageLocation, UnreadableMessage};
use crate::ports::SyncStateRepo;
use crate::{AccountId, CoreResult, MessageId, Timestamp};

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
            .pending_marks
            .retain(|(a, location, _)| !(*a == account && location.folder == folder));
        Ok(())
    }

    async fn located_in(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
    ) -> CoreResult<Vec<(u32, MessageId)>> {
        let state = self.lock();
        let mut found: Vec<(u32, MessageId)> = state
            .locations
            .iter()
            .filter(|(owner, at, _)| {
                *owner == account && at.folder == folder && at.uidvalidity == uidvalidity
            })
            .map(|(_, at, id)| (at.uid, *id))
            .collect();
        found.sort_unstable_by_key(|(uid, _)| *uid);
        Ok(found)
    }

    async fn move_location(
        &self,
        account: AccountId,
        from: &MessageLocation,
        to: Option<&MessageLocation>,
    ) -> CoreResult<()> {
        let mut state = self.lock();
        let is = |at: &MessageLocation, owner: AccountId, place: &MessageLocation| {
            owner == account && at == place
        };
        let to = to.filter(|to| !state.locations.iter().any(|(o, at, _)| is(at, *o, to)));
        let Some(to) = to else {
            state.locations.retain(|(o, at, _)| !is(at, *o, from));
            state.pending_marks.retain(|(o, at, _)| !is(at, *o, from));
            state.server_marks.retain(|(o, at, _), _| !is(at, *o, from));
            return Ok(());
        };
        for mark in Mark::ALL {
            // What the server last said goes along.
            if let Some(set) = state.server_marks.remove(&(account, from.clone(), mark)) {
                state.server_marks.insert((account, to.clone(), mark), set);
            }
        }
        for (owner, at, _) in &mut state.locations {
            if is(at, *owner, from) {
                *at = to.clone();
            }
        }
        for (owner, at, _) in &mut state.pending_marks {
            if is(at, *owner, from) {
                *at = to.clone();
            }
        }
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
}
