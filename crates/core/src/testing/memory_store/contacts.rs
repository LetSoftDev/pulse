//! [`ContactRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::to_usize;
use crate::model::{Contact, Message};
use crate::ports::ContactRepo;
use crate::rules::main_address;
use crate::views::{Correspondence, SharedFile};
use crate::{CoreResult, EmailAddress};

#[async_trait]
impl ContactRepo for InMemoryStore {
    async fn contacts(&self, query: &str, limit: u32) -> CoreResult<Vec<Contact>> {
        let mut contacts: Vec<Contact> = self
            .lock()
            .contacts
            .iter()
            .filter(|contact| contact.matches(query))
            .cloned()
            .collect();
        contacts.sort_by_key(Contact::sort_key);
        contacts.truncate(to_usize(limit));
        Ok(contacts)
    }

    async fn correspondence(
        &self,
        address: &EmailAddress,
        files: u32,
    ) -> CoreResult<Correspondence> {
        let state = self.lock();
        let address = main_address(&state.joined, address);
        let with_them = |id| {
            state.conversations.iter().any(|c| {
                c.id == id
                    && c.key.peer() == Some(address)
                    && !state.deleting.contains(&c.account_id)
            })
        };
        let mut messages: Vec<&Message> = state
            .messages
            .iter()
            .filter(|message| with_them(message.conversation_id))
            .collect();
        // Stable: messages of one date stay in storage order.
        messages.sort_by_key(|message| message.date);
        Ok(Correspondence {
            first_message_at: messages.first().map(|message| message.date),
            files: messages
                .iter()
                .rev()
                .flat_map(|message| {
                    message.attachments.iter().map(|file| SharedFile {
                        id: file.id,
                        meta: file.meta.clone(),
                        date: message.date,
                    })
                })
                .take(to_usize(files))
                .collect(),
        })
    }
}
