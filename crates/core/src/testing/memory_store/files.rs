//! [`FileRepo`] of the in-memory store.

use std::cmp::Reverse;

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::to_usize;
use crate::CoreResult;
use crate::model::{Direction, MessageStatus};
use crate::ports::FileRepo;
use crate::views::{FileItem, FileQuery, SharedFile};

#[async_trait]
impl FileRepo for InMemoryStore {
    async fn files(&self, query: &FileQuery) -> CoreResult<Vec<FileItem>> {
        let state = self.lock();
        let mut messages: Vec<_> = state
            .messages
            .iter()
            .enumerate()
            .filter(|(_, message)| !state.deleting.contains(&message.account_id))
            .filter(|(_, message)| {
                message.direction == Direction::Incoming || message.status == MessageStatus::Sent
            })
            .collect();
        // Newest first; storage order breaks ties, like `seq` in SQLite.
        messages.sort_by_key(|(index, message)| Reverse((message.date, *index)));
        Ok(messages
            .into_iter()
            .flat_map(|(_, message)| {
                message.attachments.iter().map(|file| FileItem {
                    file: SharedFile {
                        id: file.id,
                        meta: file.meta.clone(),
                        date: message.date,
                    },
                    message_id: message.id,
                    conversation_id: message.conversation_id,
                    direction: message.direction,
                    from: message.from.clone(),
                })
            })
            .filter(|item| query.matches(&item.file.meta, &item.from))
            .take(to_usize(query.limit))
            .collect())
    }
}
