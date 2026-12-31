//! The store port of the user's templates.

use async_trait::async_trait;

use crate::model::Template;
use crate::{CoreResult, TemplateId};

/// The texts the user keeps to insert into messages.
#[async_trait]
pub trait TemplateRepo: Send + Sync {
    /// Every template, in no particular order.
    async fn templates(&self) -> CoreResult<Vec<Template>>;
    /// Adds `template`, or puts it in the place of the one with its id.
    async fn save_template(&self, template: &Template) -> CoreResult<()>;
    /// Deletes the template. Nothing happens if there is none.
    async fn delete_template(&self, id: TemplateId) -> CoreResult<()>;
}
