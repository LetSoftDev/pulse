//! *Decrypt* on a message that could not be read when it came: its key was
//! not there yet, or it was too large to be fetched with the rest.

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{Account, Encryption, IncomingMessage, Message, MessageContent};
use crate::ports::{BlobStore, MailSessions, Store, on_session};
use crate::rules::{is_fallback_message_id, resolve_message_id};
use crate::services::MailReader;
use crate::services::server_fetch::fetch_whole;
use crate::{CoreError, CoreResult, MessageId};

/// The largest encrypted message that is fetched: what the parser takes
/// (32 MiB, [`MimeCodec::parse`](crate::ports::MimeCodec::parse)).
const MAX_ENCRYPTED_BYTES: u32 = 32 * 1024 * 1024;

/// Reads stored encrypted messages again.
pub struct DecryptService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    sessions: Arc<dyn MailSessions>,
    reader: Arc<MailReader>,
    events: EventBus,
}

impl DecryptService {
    /// Creates the service.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        sessions: Arc<dyn MailSessions>,
        reader: Arc<MailReader>,
        events: EventBus,
    ) -> Self {
        Self {
            store,
            blobs,
            sessions,
            reader,
            events,
        }
    }

    /// See [`Pulse::decrypt_message`](crate::facade::Pulse::decrypt_message).
    pub async fn decrypt(&self, id: MessageId) -> CoreResult<Option<Encryption>> {
        let message = self.store.message(id).await?;
        let before = message
            .encryption
            .ok_or_else(|| CoreError::Validation("the message is not encrypted".into()))?;
        // It was read meanwhile (a second click).
        if before.is_read() {
            return Ok(Some(before));
        }
        let account = self.store.account(message.account_id).await?;
        // Without a key nothing is downloaded.
        if self.store.own_key(account.id).await?.is_none() {
            return Ok(Some(Encryption::NoKey));
        }
        let content = match self.fetch(&message).await? {
            Some(raw) => self.read(&account, &message, raw).await?,
            None => damaged(&message),
        };
        for blob in self.store.set_message_content(id, &content).await? {
            // One left behind is an orphan the next start collects.
            let _ = self.blobs.delete(blob).await;
        }
        self.events.publish(CoreEvent::MessagesChanged {
            conversation: message.conversation_id,
        });
        self.events.publish(CoreEvent::ConversationsChanged {
            account: account.id,
        });
        Ok(content.encryption)
    }

    /// The whole message, or `None` if it is too large to be read, which no
    /// later try changes.
    async fn fetch(&self, message: &Message) -> CoreResult<Option<Vec<u8>>> {
        let locations = self.store.message_locations(message.id).await?;
        on_session(&*self.sessions, message.account_id, move |session| {
            Box::pin(async move {
                match fetch_whole(session, &locations, MAX_ENCRYPTED_BYTES).await {
                    Ok(raw) => Ok(Some(raw)),
                    Err(CoreError::Validation(_)) => Ok(None),
                    Err(error) => Err(error),
                }
            })
        })
        .await
    }

    async fn read(
        &self,
        account: &Account,
        message: &Message,
        raw: Vec<u8>,
    ) -> CoreResult<MessageContent> {
        let read = match self.reader.read_again(account, raw, message).await {
            Ok(read) => read,
            // The parser gave up on these bytes and would again.
            Err(CoreError::Protocol(_)) => return Ok(damaged(message)),
            Err(error) => return Err(error),
        };
        // The stored sender and place stay, so the text and its signature
        // must be theirs: a server could send somebody else's message.
        if !is_same(message, &read) {
            return Err(CoreError::Protocol(
                "the server sent another message than before".into(),
            ));
        }
        Ok(MessageContent::from(read))
    }
}

/// `message` as one that cannot be read, now or later.
fn damaged(message: &Message) -> MessageContent {
    MessageContent {
        subject: message.subject.clone(),
        encryption: Some(Encryption::Damaged),
        ..MessageContent::default()
    }
}

/// Whether `read` is the stored `message`, going by its sender and its id. A
/// made-up id says nothing: it depends on the text, which is new, and mail
/// whose own id was taken has one too ([`apart_from`](crate::rules::apart_from)).
fn is_same(message: &Message, read: &IncomingMessage) -> bool {
    let stored = &message.message_id_header;
    read.from.address == message.from.address
        && (is_fallback_message_id(stored) || resolve_message_id(read) == *stored)
}

#[cfg(test)]
#[path = "decrypt_tests.rs"]
mod tests;
