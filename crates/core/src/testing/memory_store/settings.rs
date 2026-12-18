//! [`SettingsRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::CoreResult;
use crate::model::Settings;
use crate::ports::SettingsRepo;

#[async_trait]
impl SettingsRepo for InMemoryStore {
    async fn settings(&self) -> CoreResult<Settings> {
        Ok(self.lock().settings.unwrap_or_default())
    }

    async fn save_settings(&self, settings: &Settings) -> CoreResult<()> {
        self.lock().settings = Some(*settings);
        Ok(())
    }
}
