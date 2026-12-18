//! Deleting messages on the provider: to its Trash, then here (spec §2.3).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{FolderRole, Message, OutboxState};
use crate::ports::{BlobStore, MailSessions, Store, on_session};
use crate::{AccountId, ConversationId, CoreError, CoreResult, MessageId};

/// Moves messages to the provider's Trash and deletes them here.
pub struct DeleteService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    sessions: Arc<dyn MailSessions>,
    events: EventBus,
}

/// The UIDs of one folder (with one UIDVALIDITY) to move, and the
/// messages they belong to.
struct Group {
    folder: String,
    uidvalidity: u32,
    uids: Vec<u32>,
    messages: Vec<MessageId>,
}

impl DeleteService {
    /// The service over these ports.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        sessions: Arc<dyn MailSessions>,
        events: EventBus,
    ) -> Self {
        Self {
            store,
            blobs,
            sessions,
            events,
        }
    }

    /// See [`Pulse::delete_on_provider`](crate::facade::Pulse::delete_on_provider).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn delete_on_provider(&self, ids: &[MessageId]) -> CoreResult<()> {
        let mut unique: Vec<MessageId> = Vec::with_capacity(ids.len());
        for id in ids {
            if !unique.contains(id) {
                unique.push(*id);
            }
        }
        let ids = unique.as_slice();
        let messages = self.store.messages(ids).await?;
        if messages.len() != ids.len() {
            return Err(CoreError::NotFound("a message is no longer stored".into()));
        }
        let Some(account) = one_account(&messages)? else {
            return Ok(());
        };
        self.refuse_sends_in_flight(ids).await?;
        let trash = self.trash(account).await?;
        let groups = self.groups(ids, &trash).await?;
        let (moved, error) = self.move_to(account, &groups, trash).await?;
        // A message is deleted here once all of its locations moved; one
        // already in Trash only has nothing to move.
        let pending: Vec<MessageId> = groups[moved..]
            .iter()
            .flat_map(|group| group.messages.iter().copied())
            .collect();
        let done: Vec<MessageId> = ids
            .iter()
            .copied()
            .filter(|id| !pending.contains(id))
            .collect();
        if !done.is_empty() {
            self.delete_here(account, &messages, &done).await?;
        }
        error.map_or(Ok(()), Err)
    }

    /// `Validation` if a message is being sent or may have been: moving
    /// it would leave the job as the only record (the M2.1 rule).
    ///
    /// This check only spares the server a move in the common case; it is
    /// not re-run after the move. A send that starts during the move is
    /// caught by `delete_messages`, which makes the same check in the
    /// transaction that deletes, so a job is never deleted while it may be
    /// out: the message then stays here (and in Trash on the server) and
    /// the caller gets `Validation`.
    async fn refuse_sends_in_flight(&self, ids: &[MessageId]) -> CoreResult<()> {
        let jobs = self.store.jobs_for_messages(ids).await?;
        if jobs
            .iter()
            .any(|job| matches!(job.state, OutboxState::Sending | OutboxState::Uncertain))
        {
            return Err(CoreError::Validation(
                "a message may already be on its way; it cannot be deleted yet".into(),
            ));
        }
        Ok(())
    }

    /// The account's Trash folder, by SPECIAL-USE or the fallback names
    /// sync stored; `Validation` without one (U6: never a permanent
    /// delete).
    async fn trash(&self, account: AccountId) -> CoreResult<String> {
        self.store
            .folders(account)
            .await?
            .into_iter()
            .find(|folder| folder.role == Some(FolderRole::Trash))
            .map(|folder| folder.name)
            .ok_or_else(|| {
                CoreError::Validation("this account has no Trash folder on the server".into())
            })
    }

    /// The messages' locations outside Trash, grouped by folder and
    /// UIDVALIDITY. `Validation` if a message is not on the server yet.
    async fn groups(&self, ids: &[MessageId], trash: &str) -> CoreResult<Vec<Group>> {
        let mut groups: BTreeMap<(String, u32), Group> = BTreeMap::new();
        for id in ids {
            let locations = self.store.message_locations(*id).await?;
            if locations.is_empty() {
                return Err(CoreError::Validation(
                    "the message is not on the server yet; cancel its send instead".into(),
                ));
            }
            for location in locations.into_iter().filter(|l| l.folder != trash) {
                let key = (location.folder.clone(), location.uidvalidity);
                let group = groups.entry(key).or_insert_with(|| Group {
                    folder: location.folder,
                    uidvalidity: location.uidvalidity,
                    uids: Vec::new(),
                    messages: Vec::new(),
                });
                group.uids.push(location.uid);
                group.messages.push(*id);
            }
        }
        Ok(groups.into_values().collect())
    }

    /// Moves the groups in order on the on-demand session; returns how
    /// many moved and the error that stopped the rest, if any. An error
    /// of the session itself (the account is not running) moves nothing
    /// and is returned as is.
    async fn move_to(
        &self,
        account: AccountId,
        groups: &[Group],
        trash: String,
    ) -> CoreResult<(usize, Option<CoreError>)> {
        if groups.is_empty() {
            return Ok((0, None));
        }
        let work: Vec<(String, u32, Vec<u32>)> = groups
            .iter()
            .map(|group| (group.folder.clone(), group.uidvalidity, group.uids.clone()))
            .collect();
        on_session(&*self.sessions, account, move |session| {
            Box::pin(async move {
                for (moved, (folder, uidvalidity, uids)) in work.iter().enumerate() {
                    let result = session
                        .move_messages(folder, *uidvalidity, uids, &trash)
                        .await;
                    if let Err(error) = result {
                        return Ok((moved, Some(error)));
                    }
                }
                Ok((work.len(), None))
            })
        })
        .await
    }

    /// Deletes `done` here, then their files, and tells the UI.
    async fn delete_here(
        &self,
        account: AccountId,
        messages: &[Message],
        done: &[MessageId],
    ) -> CoreResult<()> {
        let blobs = self.store.delete_messages(done).await?;
        for blob in blobs {
            // A file left behind is collected at the next start.
            let _ = self.blobs.delete(blob).await;
        }
        let mut conversations: Vec<ConversationId> = messages
            .iter()
            .filter(|message| done.contains(&message.id))
            .map(|message| message.conversation_id)
            .collect();
        conversations.sort_unstable();
        conversations.dedup();
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        for conversation in conversations {
            self.events
                .publish(CoreEvent::MessagesChanged { conversation });
        }
        Ok(())
    }
}

/// The account all `messages` belong to; `None` for no messages.
fn one_account(messages: &[Message]) -> CoreResult<Option<AccountId>> {
    let Some(first) = messages.first() else {
        return Ok(None);
    };
    if messages.iter().any(|m| m.account_id != first.account_id) {
        return Err(CoreError::Validation(
            "the messages belong to different accounts".into(),
        ));
    }
    Ok(Some(first.account_id))
}

#[cfg(test)]
#[path = "delete_tests.rs"]
mod tests;
