//! [`TemplateRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::Template;
use pulse_core::ports::TemplateRepo;
use pulse_core::{CoreResult, TemplateId};
use rusqlite::Connection;

use super::SqliteStore;
use super::codec::{parse, text};
use crate::StorageError;

#[async_trait]
impl TemplateRepo for SqliteStore {
    async fn templates(&self) -> CoreResult<Vec<Template>> {
        Ok(self.db.read(all).await?)
    }

    async fn save_template(&self, template: &Template) -> CoreResult<()> {
        let template = template.clone();
        Ok(self.db.call(move |conn| save(conn, &template)).await?)
    }

    async fn delete_template(&self, id: TemplateId) -> CoreResult<()> {
        Ok(self
            .db
            .call(move |conn| {
                conn.prepare_cached("DELETE FROM templates WHERE id = ?1")?
                    .execute([id.to_string()])?;
                Ok(())
            })
            .await?)
    }
}

/// Every template, in no particular order.
pub(super) fn all(conn: &Connection) -> Result<Vec<Template>, StorageError> {
    conn.prepare_cached("SELECT id, name, text FROM templates")?
        .query_and_then([], |row| {
            Ok(Template {
                id: parse(&text(row, 0)?, "template id")?,
                name: text(row, 1)?,
                text: text(row, 2)?,
            })
        })?
        .collect()
}

/// Adds `template` unless there is one with its id.
pub(super) fn add(conn: &Connection, template: &Template) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO templates (id, name, text) VALUES (?1, ?2, ?3)
         ON CONFLICT (id) DO NOTHING",
    )?
    .execute([&template.id.to_string(), &template.name, &template.text])?;
    Ok(())
}

/// Adds `template`, or puts it in the place of the one with its id.
fn save(conn: &Connection, template: &Template) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO templates (id, name, text) VALUES (?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, text = excluded.text",
    )?
    .execute([&template.id.to_string(), &template.name, &template.text])?;
    Ok(())
}
