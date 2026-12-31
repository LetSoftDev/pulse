//! [`ArchiveRepo`] of the in-memory store.

use async_trait::async_trait;

use super::InMemoryStore;
use super::blocked_senders::unblock_own;
use super::joined_addresses::separate_own;
use super::state::State;
use crate::model::{Account, ArchivedContact, Contact, Draft, PendingChoice};
use crate::ports::{ArchiveRepo, ArchiveRows, DraftRow, RestoreRows};
use crate::{AccountId, ContactId, CoreError, CoreResult, Timestamp};

#[async_trait]
impl ArchiveRepo for InMemoryStore {
    async fn archive_rows(&self) -> CoreResult<ArchiveRows> {
        let state = self.lock();
        let live = |id: AccountId| {
            state.accounts.iter().any(|account| account.id == id) && !state.deleting.contains(&id)
        };
        let mut accounts: Vec<Account> = state
            .accounts
            .iter()
            .filter(|account| live(account.id))
            .cloned()
            .collect();
        accounts.sort_by_key(|account| account.created_at);
        let mut contacts = state.contacts.clone();
        contacts.sort_by_key(Contact::sort_key);
        let set = state
            .conversations
            .iter()
            .filter(|c| live(c.account_id))
            .filter_map(PendingChoice::of);
        let pending = state
            .pending_choices
            .iter()
            .filter(|choice| live(choice.account_id))
            .cloned();
        let drafts = state
            .drafts
            .iter()
            .filter(|draft| live(draft.account_id))
            .map(|draft| {
                let conversation = state.conversation(draft.conversation_id)?;
                Ok(DraftRow {
                    key: conversation.key.clone(),
                    title: conversation.title.clone(),
                    draft: draft.clone(),
                })
            })
            .collect::<CoreResult<_>>()?;
        Ok(ArchiveRows {
            settings: state.settings.unwrap_or_default(),
            accounts,
            contacts,
            choices: set.chain(pending).collect(),
            drafts,
            blocked: state.blocked.iter().cloned().collect(),
            confirmed: state.confirmed.iter().cloned().collect(),
            templates: state.templates.values().cloned().collect(),
            joined: state.joined.clone(),
        })
    }

    async fn restore(&self, rows: &RestoreRows, now: Timestamp) -> CoreResult<()> {
        let mut state = self.lock();
        if !state.accounts.is_empty() {
            return Err(CoreError::Validation(
                "an export can only be imported while Pulse has no account".into(),
            ));
        }
        rows.check()?;
        state.settings = Some(rows.settings);
        state.blocked.extend(rows.blocked.iter().cloned());
        state.confirmed.extend(rows.confirmed.iter().cloned());
        for template in &rows.templates {
            let stored = state.templates.entry(template.id);
            stored.or_insert_with(|| template.clone());
        }
        state.joined.clone_from(&rows.joined);
        for account in &rows.accounts {
            separate_own(&mut state, account)?;
            state.accounts.push(account.clone());
            unblock_own(&mut state, account)?;
        }
        state.own_keys.extend(rows.keys.iter().cloned());
        for contact in &rows.contacts {
            insert_contact(&mut state, contact);
        }
        for choice in &rows.choices {
            state
                .pending_choices
                .retain(|c| !(c.account_id == choice.account_id && c.key == choice.key));
            state.pending_choices.push(choice.clone());
        }
        for restored in &rows.drafts {
            let mut draft = Draft {
                conversation_id: crate::ConversationId::new(),
                account_id: restored.account_id,
                body_text: restored.body_text.clone(),
                reply_to: None,
                bcc: restored.bcc.clone(),
                attachments: restored.attachments.clone(),
                updated_at: now,
                from: None,
                to: None,
                unsigned: false,
            };
            if draft.is_empty() {
                continue;
            }
            let index = state.conversation_index(
                restored.account_id,
                &restored.key,
                restored.title.clone(),
                now,
            );
            draft.conversation_id = state.conversations[index].id;
            state.drafts.push(draft);
        }
        Ok(())
    }
}

/// Inserts `contact`; an address already there keeps its name, or takes
/// this one if it has none.
fn insert_contact(state: &mut State, contact: &ArchivedContact) {
    match state
        .contacts
        .iter_mut()
        .find(|stored| stored.address == contact.address)
    {
        Some(stored) => {
            if stored.name.is_none() {
                stored.name.clone_from(&contact.name);
            }
        }
        None => state.contacts.push(Contact {
            id: ContactId::new(),
            address: contact.address.clone(),
            name: contact.name.clone(),
        }),
    }
}
