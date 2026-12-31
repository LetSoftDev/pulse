//! [`TemplateRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use crate::model::Template;
use crate::ports::TemplateRepo;
use crate::{CoreResult, TemplateId};

#[async_trait]
impl TemplateRepo for InMemoryStore {
    async fn templates(&self) -> CoreResult<Vec<Template>> {
        Ok(self.lock().templates.values().cloned().collect())
    }

    async fn save_template(&self, template: &Template) -> CoreResult<()> {
        self.lock().templates.insert(template.id, template.clone());
        Ok(())
    }

    async fn delete_template(&self, id: TemplateId) -> CoreResult<()> {
        self.lock().templates.remove(&id);
        Ok(())
    }
}
