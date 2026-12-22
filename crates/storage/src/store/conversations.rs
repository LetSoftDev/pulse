//! [`ConversationRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::{
    Category, CategorySource, Conversation, ConversationKey, Direction, MessageStatus,
};
use pulse_core::ports::ConversationRepo;
use pulse_core::views::{ChatListItem, ChatListQuery, preview_of};
use pulse_core::{AccountId, BlobId, ConversationId, CoreResult, Mailbox, MessageId, Timestamp};
use rusqlite::{Row, params};

use super::SqliteStore;
use super::accounts::require_account;
use super::choices::new_conversation;
use super::codec::{enum_value, limit, parse, text};
use super::contacts::upsert_contact;
use super::deletion::delete_empty_conversation;
use super::rows::{find_conversation, load_conversation, save_conversation};
use crate::StorageError;

/// Newest activity first; the newest message (by date, then storage order)
/// gives the preview.
const CHAT_LIST_SQL: &str = "
    SELECT c.id, c.account_id, c.title, c.category, c.last_message_at, c.unread_count,
           m.body_text, m.direction, m.status, c.archived, c.category_source
    FROM conversations c
    LEFT JOIN messages m ON m.seq = (
        SELECT seq FROM messages WHERE conversation_id = c.id ORDER BY date DESC, seq DESC LIMIT 1)
    WHERE c.category = ?1 AND c.archived = ?2 AND (?3 IS NULL OR c.account_id = ?3)
      AND c.account_id IN (SELECT id FROM accounts WHERE deleting = 0)
    ORDER BY COALESCE(c.last_message_at, c.created_at) DESC
    LIMIT ?4";

/// Unread incoming messages, oldest first. `?2` is the incoming direction.
const SELECT_UNREAD_SQL: &str = "\
    SELECT id FROM messages
    WHERE conversation_id = ?1 AND direction = ?2 AND seen = 0
    ORDER BY date, seq";

/// Queues `\Seen` for the server on the locations of the messages
/// `MARK_SEEN_SQL` is about to mark; runs first, while they are unread.
const QUEUE_SEEN_SQL: &str = "\
    UPDATE message_locations SET seen_pending = 1
    WHERE message_seq IN (
        SELECT seq FROM messages
        WHERE conversation_id = ?1 AND direction = ?2 AND seen = 0)";

const MARK_SEEN_SQL: &str = "\
    UPDATE messages SET seen = 1
    WHERE conversation_id = ?1 AND direction = ?2 AND seen = 0";

const RESET_UNREAD_SQL: &str = "UPDATE conversations SET unread_count = 0 WHERE id = ?1";

#[async_trait]
impl ConversationRepo for SqliteStore {
    async fn open_direct(
        &self,
        account: AccountId,
        peer: &Mailbox,
        now: Timestamp,
    ) -> CoreResult<Conversation> {
        let peer = peer.clone();
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                require_account(&transaction, account)?;
                upsert_contact(&transaction, &peer)?;
                let key = ConversationKey::Direct {
                    peer: peer.address.clone(),
                };
                let mut conversation = match find_conversation(&transaction, account, &key)? {
                    Some(existing) => existing,
                    None => {
                        let title = Some(peer.display_name().to_owned());
                        new_conversation(&transaction, account, key, title, now)?
                    }
                };
                conversation.update_title_from_peer(&peer);
                save_conversation(&transaction, &conversation)?;
                transaction.commit()?;
                Ok(conversation)
            })
            .await?)
    }

    async fn conversation(&self, id: ConversationId) -> CoreResult<Conversation> {
        Ok(self
            .db
            .read(move |conn| load_conversation(conn, id))
            .await?)
    }

    async fn chat_list(&self, query: &ChatListQuery) -> CoreResult<Vec<ChatListItem>> {
        let query = query.clone();
        Ok(self
            .db
            .read(move |conn| {
                conn.prepare_cached(CHAT_LIST_SQL)?
                    .query_and_then(
                        params![
                            query.category.as_str(),
                            query.archived,
                            query.account.map(|account| account.to_string()),
                            limit(query.limit),
                        ],
                        chat_list_item,
                    )?
                    .collect()
            })
            .await?)
    }

    async fn set_archived(&self, id: ConversationId, archived: bool) -> CoreResult<()> {
        Ok(self
            .db
            .call(move |conn| {
                let changed = conn.execute(
                    "UPDATE conversations SET archived = ?2 WHERE id = ?1",
                    params![id.to_string(), archived],
                )?;
                if changed == 0 {
                    Err(StorageError::NotFound("conversation"))
                } else {
                    Ok(())
                }
            })
            .await?)
    }

    async fn set_category(&self, id: ConversationId, category: Option<Category>) -> CoreResult<()> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let mut conversation = load_conversation(&transaction, id)?;
                conversation.set_manual_category(category);
                save_conversation(&transaction, &conversation)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn delete_empty_conversation(
        &self,
        id: ConversationId,
    ) -> CoreResult<Option<Vec<BlobId>>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let blobs = delete_empty_conversation(&transaction, id)?;
                transaction.commit()?;
                Ok(blobs)
            })
            .await?)
    }

    async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                load_conversation(&transaction, id)?;
                let (id_text, incoming) = (id.to_string(), Direction::Incoming.as_str());
                let unread: Vec<MessageId> = transaction
                    .prepare_cached(SELECT_UNREAD_SQL)?
                    .query_and_then(params![id_text, incoming], |row| {
                        parse(&text(row, 0)?, "message id")
                    })?
                    .collect::<Result<_, StorageError>>()?;
                transaction.execute(QUEUE_SEEN_SQL, params![id_text, incoming])?;
                transaction.execute(MARK_SEEN_SQL, params![id_text, incoming])?;
                transaction.execute(RESET_UNREAD_SQL, [&id_text])?;
                transaction.commit()?;
                Ok(unread)
            })
            .await?)
    }
}

fn chat_list_item(row: &Row<'_>) -> Result<ChatListItem, StorageError> {
    let body: Option<String> = row.get(6)?;
    let direction: Option<String> = row.get(7)?;
    let status: Option<String> = row.get(8)?;
    Ok(ChatListItem {
        conversation_id: parse(&text(row, 0)?, "conversation id")?,
        account_id: parse(&text(row, 1)?, "account id")?,
        title: row.get(2)?,
        category: enum_value(&text(row, 3)?, Category::parse, "category")?,
        last_message_at: row.get::<_, Option<i64>>(4)?.map(Timestamp::from_millis),
        unread_count: row.get(5)?,
        preview: body.as_deref().map(preview_of),
        last_direction: direction
            .map(|value| enum_value(&value, Direction::parse, "direction"))
            .transpose()?,
        last_status: status
            .map(|value| enum_value(&value, MessageStatus::parse, "message status"))
            .transpose()?,
        archived: row.get(9)?,
        manual_category: enum_value(&text(row, 10)?, CategorySource::parse, "category source")?
            == CategorySource::Manual,
    })
}
