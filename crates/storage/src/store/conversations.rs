//! [`ConversationRepo`] on SQLite.

use async_trait::async_trait;
use pulse_core::model::{
    Category, CategorySource, Conversation, ConversationKey, Direction, Encryption, Lock,
    MessageStatus, Reminder,
};
use pulse_core::ports::ConversationRepo;
use pulse_core::views::{ChatListItem, ChatListQuery, LastReaction, preview_of};
use pulse_core::{AccountId, BlobId, ConversationId, CoreResult, Mailbox, Timestamp};
use rusqlite::{Row, params};

use super::SqliteStore;
use super::accounts::require_account;
use super::choices::{lock_of, new_conversation};
use super::codec::{decode_addresses, enum_value, first_row, limit, parse, text};
use super::contacts::upsert_contact;
use super::deletion::delete_empty_conversation;
use super::reactions::{is_target, stands_alone};
use super::rows::{
    CONVERSATION_COLUMNS, conversation_from_row, find_conversation, load_conversation,
    save_conversation,
};
use crate::StorageError;

/// A row of the chat list. The newest message of the conversation is `n`; if
/// it is a reaction shown on another one, that is `t`. The preview is of `m`,
/// the newest one that is shown on its own.
macro_rules! chat_row_sql {
    ($which:literal) => {
        concat!("
    SELECT c.id, c.account_id, c.title, c.category, c.last_message_at, c.unread_count,
           m.body_text, m.direction, m.status, c.archived, c.category_source,
           c.key_kind, c.key_value, c.pinned, c.muted, c.remind_at,
           m.encryption,
           c.key_kind = 'direct' AND c.key_value IN (SELECT address FROM blocked_senders),
           CASE c.key_kind WHEN 'direct' THEN (
               SELECT group_concat(address, char(10)) FROM (
                   SELECT address FROM joined_addresses
                   WHERE main = c.key_value ORDER BY rowid)) END,
           m.date, t.body_text, n.body_text, n.direction, n.status
    FROM conversations c
    LEFT JOIN messages n ON n.seq = (
        SELECT seq FROM messages WHERE conversation_id = c.id ORDER BY date DESC, seq DESC LIMIT 1)
    LEFT JOIN messages t ON ", is_target!("t", "n"), "
    LEFT JOIN messages m ON m.seq = CASE WHEN t.seq IS NULL THEN n.seq ELSE (
        SELECT seq FROM messages WHERE conversation_id = c.id AND ", stands_alone!(), "
        ORDER BY date DESC, seq DESC LIMIT 1) END
    WHERE c.account_id IN (SELECT id FROM accounts WHERE deleting = 0) AND ", $which)
    };
}

const CHAT_ROW_SQL: &str = chat_row_sql!("c.id = ?1");

/// Pinned first, then newest activity (as `conversations_by_list` has it).
const CHAT_LIST_SQL: &str = chat_row_sql!(
    "
    c.category = ?1 AND c.archived = ?2 AND (?3 IS NULL OR c.account_id = ?3)
    ORDER BY c.pinned DESC,
        max(coalesce(c.last_message_at, c.created_at),
            coalesce(c.remind_came_at, c.remind_at, c.last_message_at, c.created_at)) DESC
    LIMIT ?4"
);

/// The messages are only read of threads, and only while somebody is blocked:
/// a chat with one person is blocked as a whole.
const UNREAD_IN_CHATS_SQL: &str = "
    SELECT COALESCE(SUM(CASE
        WHEN c.key_kind = 'thread' AND EXISTS (SELECT 1 FROM blocked_senders) THEN (
            SELECT count(*) FROM messages m
            WHERE m.conversation_id = c.id AND m.direction = 'in' AND m.seen = 0
              AND m.reaction IS NULL
              AND m.from_address NOT IN (SELECT address FROM blocked_senders))
        ELSE c.unread_count END), 0)
    FROM conversations c
    WHERE c.category = ?1 AND c.archived = 0 AND c.muted = 0 AND c.unread_count > 0
      AND NOT (c.key_kind = 'direct'
               AND c.key_value IN (SELECT address FROM blocked_senders))
      AND c.account_id IN (SELECT id FROM accounts WHERE deleting = 0)";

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

    async fn direct_conversations(&self) -> CoreResult<Vec<Conversation>> {
        Ok(self
            .db
            .read(|conn| {
                let sql = format!(
                    "SELECT {CONVERSATION_COLUMNS} FROM conversations
                     WHERE key_kind = 'direct'
                       AND account_id IN (SELECT id FROM accounts WHERE deleting = 0)"
                );
                conn.prepare_cached(&sql)?
                    .query_and_then([], conversation_from_row)?
                    .collect()
            })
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

    async fn chat_row(&self, id: ConversationId) -> CoreResult<ChatListItem> {
        Ok(self
            .db
            .read(move |conn| {
                let mut statement = conn.prepare_cached(CHAT_ROW_SQL)?;
                first_row(&mut statement, [id.to_string()], chat_list_item)?
                    .ok_or(StorageError::NotFound("conversation"))
            })
            .await?)
    }

    async fn unread_in_chats(&self) -> CoreResult<u32> {
        Ok(self
            .db
            .read(|conn| {
                Ok(conn
                    .prepare_cached(UNREAD_IN_CHATS_SQL)?
                    .query_row([Category::Chat.as_str()], |row| row.get(0))?)
            })
            .await?)
    }

    async fn set_archived(&self, id: ConversationId, archived: bool) -> CoreResult<()> {
        self.change(id, move |chat| chat.set_archived(archived))
            .await
    }

    async fn set_pinned(&self, id: ConversationId, pinned: bool) -> CoreResult<()> {
        self.change(id, move |chat| chat.set_pinned(pinned)).await
    }

    async fn set_muted(&self, id: ConversationId, muted: bool) -> CoreResult<()> {
        self.change(id, move |chat| chat.muted = muted).await
    }

    async fn set_lock(&self, id: ConversationId, lock: Lock) -> CoreResult<()> {
        self.change(id, move |chat| chat.lock = Some(lock)).await
    }

    async fn lock_of(&self, account: AccountId, key: &ConversationKey) -> CoreResult<Option<Lock>> {
        let key = key.clone();
        Ok(self
            .db
            .read(move |conn| lock_of(conn, account, &key))
            .await?)
    }

    async fn set_reminder(&self, id: ConversationId, reminder: Reminder) -> CoreResult<()> {
        self.change(id, move |chat| chat.set_reminder(reminder))
            .await
    }

    async fn bring_back_due(&self, now: Timestamp) -> CoreResult<Vec<Conversation>> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let sql = format!(
                    "SELECT {CONVERSATION_COLUMNS} FROM conversations
                     WHERE archived = 1 AND remind_at <= ?1
                       AND account_id IN (SELECT id FROM accounts WHERE deleting = 0)
                     ORDER BY remind_at"
                );
                let mut due: Vec<Conversation> = transaction
                    .prepare_cached(&sql)?
                    .query_and_then([now.as_millis()], conversation_from_row)?
                    .collect::<Result<_, _>>()?;
                for chat in &mut due {
                    chat.bring_back(now);
                    save_conversation(&transaction, chat)?;
                }
                transaction.commit()?;
                Ok(due)
            })
            .await?)
    }

    async fn set_category(&self, id: ConversationId, category: Option<Category>) -> CoreResult<()> {
        self.change(id, move |chat| chat.set_manual_category(category))
            .await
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
}

impl SqliteStore {
    /// Loads the conversation, applies `change` and saves it, in one
    /// transaction.
    async fn change(
        &self,
        id: ConversationId,
        change: impl FnOnce(&mut Conversation) + Send + 'static,
    ) -> CoreResult<()> {
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                let mut conversation = load_conversation(&transaction, id)?;
                change(&mut conversation);
                save_conversation(&transaction, &conversation)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }
}

/// The reaction that is the newest thing in the chat, if one is.
fn last_reaction(row: &Row<'_>) -> Result<Option<LastReaction>, StorageError> {
    let on: Option<String> = row.get(20)?;
    on.map(|on| {
        Ok(LastReaction {
            emoji: row.get(21)?,
            on: preview_of(&on),
            direction: enum_value(&text(row, 22)?, Direction::parse, "direction")?,
            status: enum_value(&text(row, 23)?, MessageStatus::parse, "message status")?,
        })
    })
    .transpose()
}

fn chat_list_item(row: &Row<'_>) -> Result<ChatListItem, StorageError> {
    let body: Option<String> = row.get(6)?;
    let direction: Option<String> = row.get(7)?;
    let status: Option<String> = row.get(8)?;
    let encryption: Option<String> = row.get(16)?;
    let joined: Option<String> = row.get(18)?;
    Ok(ChatListItem {
        conversation_id: parse(&text(row, 0)?, "conversation id")?,
        account_id: parse(&text(row, 1)?, "account id")?,
        title: row.get(2)?,
        peer: ConversationKey::from_parts(&text(row, 11)?, &text(row, 12)?)
            .and_then(|key| key.peer().cloned()),
        joined: decode_addresses(joined.as_deref().unwrap_or_default())?,
        blocked: row.get(17)?,
        namesake: None,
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
        last_encryption: encryption
            .map(|value| enum_value(&value, Encryption::parse, "encryption"))
            .transpose()?,
        last_written_at: row.get::<_, Option<i64>>(19)?.map(Timestamp::from_millis),
        last_reaction: last_reaction(row)?,
        archived: row.get(9)?,
        pinned: row.get(13)?,
        muted: row.get(14)?,
        remind_at: row.get::<_, Option<i64>>(15)?.map(Timestamp::from_millis),
        manual_category: enum_value(&text(row, 10)?, CategorySource::parse, "category source")?
            == CategorySource::Manual,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    /// The chat list walks its index instead of sorting every chat: the two
    /// must name the same expression.
    #[tokio::test]
    async fn the_chat_list_needs_no_sorting() {
        let db = Database::open_in_memory().unwrap();
        let steps: Vec<String> = db
            .call(|conn| {
                let sql = format!("EXPLAIN QUERY PLAN {CHAT_LIST_SQL}");
                let mut statement = conn.prepare(&sql)?;
                let steps =
                    statement.query_map(("chat", false, None::<String>, 10), |row| row.get(3))?;
                Ok(steps.collect::<Result<_, _>>()?)
            })
            .await
            .unwrap();
        assert!(
            !steps.iter().any(|step| step.contains("ORDER BY")),
            "{steps:?}"
        );
    }
}
