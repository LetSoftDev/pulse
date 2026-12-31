//! [`SettingsRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::CoreResult;
use crate::model::{AutoLock, Settings};
use crate::ports::SettingsRepo;

#[async_trait]
impl SettingsRepo for InMemoryStore {
    async fn settings(&self) -> CoreResult<Settings> {
        let settings = self.lock().settings.unwrap_or_default();
        if self.yields_settings_reads() {
            tokio::task::yield_now().await;
        }
        Ok(settings)
    }

    async fn save_settings(&self, settings: &Settings) -> CoreResult<()> {
        self.lock().settings = Some(*settings);
        Ok(())
    }

    async fn auto_lock(&self) -> CoreResult<AutoLock> {
        Ok(self.lock().auto_lock)
    }

    async fn save_auto_lock(&self, auto: AutoLock) -> CoreResult<()> {
        self.lock().auto_lock = auto;
        Ok(())
    }
}
