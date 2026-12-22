//! [`ImageSenderRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::State;
use crate::model::ImageSender;
use crate::ports::ImageSenderRepo;
use crate::{CoreError, CoreResult};

#[async_trait]
impl ImageSenderRepo for InMemoryStore {
    async fn image_senders(&self) -> CoreResult<Vec<ImageSender>> {
        let state = self.lock();
        working(&state)?;
        let mut senders: Vec<ImageSender> = state
            .image_senders
            .iter()
            .filter(|sender| !state.deleting.contains(&sender.account_id))
            .cloned()
            .collect();
        senders.sort_by(|a, b| a.address.cmp(&b.address));
        Ok(senders)
    }

    async fn loads_images_from(&self, sender: &ImageSender) -> CoreResult<bool> {
        let state = self.lock();
        working(&state)?;
        Ok(state.image_senders.contains(sender))
    }

    async fn set_loads_images_from(&self, sender: &ImageSender, load: bool) -> CoreResult<()> {
        let mut state = self.lock();
        working(&state)?;
        state.require_account(sender.account_id)?;
        state.image_senders.retain(|other| other != sender);
        if load {
            state.image_senders.push(sender.clone());
        }
        Ok(())
    }
}

/// See [`InMemoryStore::fail_image_senders`].
fn working(state: &State) -> CoreResult<()> {
    if state.image_senders_fail {
        return Err(CoreError::Storage("the disk is full".into()));
    }
    Ok(())
}
