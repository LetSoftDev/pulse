//! [`ContactRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::to_usize;
use crate::CoreResult;
use crate::model::Contact;
use crate::ports::ContactRepo;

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
}
