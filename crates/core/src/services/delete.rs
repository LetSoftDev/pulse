//! Deleting messages and whole conversations on the provider: to its
//! Trash, then here (spec §2.3).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{
    Account, ConversationDeletion, Direction, Message, MessageLocation, OutboxState,
};
use crate::ports::{BlobStore, MailSessions, Store, on_session};
use crate::{AccountId, BlobId, ConversationId, CoreError, CoreResult, MessageId};

#[path = "delete_survey.rs"]
mod survey;

use survey::{Survey, trash_of};

/// Moves messages to the provider's Trash and deletes them here.
pub struct DeleteService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    sessions: Arc<dyn MailSessions>,
    events: EventBus,
}

/// How many messages one IMAP command moves and one transaction deletes: a
/// longer UID list may pass a server's line limit, and a longer
/// transaction makes sync wait.
const BATCH: usize = 500;

/// A message and where it is on the server.
#[derive(Clone)]
struct Located {
    id: MessageId,
    locations: Vec<MessageLocation>,
}

/// At most [`BATCH`] UIDs of one folder (with one UIDVALIDITY) to move,
/// each with its message.
struct Group {
    folder: String,
    uidvalidity: u32,
    members: Vec<(u32, MessageId)>,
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
        let located = self.locate(ids).await?;
        if located.iter().any(|message| message.locations.is_empty()) {
            return Err(CoreError::Validation(
                "the message is not on the server yet; cancel its send instead".into(),
            ));
        }
        let located = [located, self.reactions_to(ids).await?].concat();
        let trash = trash_of(&self.store.folders(account).await?)?;
        let (done, error) = self.move_and_delete(account, &located, &trash).await;
        let mut conversations: Vec<ConversationId> = messages
            .iter()
            .filter(|message| done.contains(&message.id))
            .map(|message| message.conversation_id)
            .collect();
        conversations.sort_unstable();
        conversations.dedup();
        if !conversations.is_empty() {
            self.publish(account, &conversations);
        }
        error.map_or(Ok(()), Err)
    }

    /// See [`Pulse::delete_conversation_on_provider`](crate::facade::Pulse::delete_conversation_on_provider).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn delete_conversation(
        &self,
        id: ConversationId,
    ) -> CoreResult<ConversationDeletion> {
        let account = self.store.conversation(id).await?.account_id;
        let account = self.store.account(account).await?;
        let ids = self.store.message_ids(id).await?;
        // Any job, not only one in flight: a queued or failed message is
        // only here, and the user may still want it; an accepted one is
        // about to be filed in Sent.
        if !self.store.jobs_for_messages(&ids).await?.is_empty() {
            return Err(CoreError::Validation(
                "a message of the chat is not sent, or not filed in Sent yet".into(),
            ));
        }
        let outcome = self.empty_and_delete(id, &account, &ids).await;
        // Also after a failure: part of the messages may be gone.
        self.publish(account.id, &[id]);
        outcome
    }

    /// Deletes the conversation's messages `ids`, then the conversation,
    /// unless mail arrived in it meanwhile.
    async fn empty_and_delete(
        &self,
        id: ConversationId,
        account: &Account,
        ids: &[MessageId],
    ) -> CoreResult<ConversationDeletion> {
        if !ids.is_empty() {
            let (located, trash) = self.locate_on_server(account, ids).await?;
            let (done, error) = self.move_and_delete(account.id, &located, &trash).await;
            match error {
                None => {}
                // `Validation` promises that nothing changed; here the
                // account stopped half-way.
                Some(CoreError::Validation(reason)) if !done.is_empty() => {
                    return Err(CoreError::Network(reason));
                }
                Some(error) => return Err(error),
            }
        }
        match self.store.delete_empty_conversation(id).await {
            Ok(Some(blobs)) => self.delete_files(blobs).await,
            Ok(None) => return Ok(ConversationDeletion::KeptNewMail),
            // Sync saw the messages leave their folder, and was first.
            Err(CoreError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
        Ok(ConversationDeletion::Deleted)
    }

    /// The messages where the server has them now, and its Trash: the
    /// stored locations that still hold, and the copies found by
    /// Message-ID of messages that may have more. A message left without
    /// any is only here, as far as Pulse can tell.
    async fn locate_on_server(
        &self,
        account: &Account,
        ids: &[MessageId],
    ) -> CoreResult<(Vec<Located>, String)> {
        let mut located = self.locate(ids).await?;
        let survey = Survey::take(&*self.sessions, account, &located).await?;
        let mut incomplete = HashSet::new();
        for message in &mut located {
            let stored = message.locations.len();
            survey.drop_stale(message);
            if message.locations.is_empty() || message.locations.len() < stored {
                incomplete.insert(message.id);
            }
        }
        let mut wanted = Vec::new();
        for batch in located.chunks(BATCH) {
            let candidates: Vec<MessageId> = batch
                .iter()
                .filter(|m| incomplete.contains(&m.id) || survey.lacks_sent_copy(m))
                .map(|message| message.id)
                .collect();
            let messages = self.store.messages(&candidates).await?;
            let sought = messages.into_iter().filter(|message| {
                incomplete.contains(&message.id) || message.direction == Direction::Outgoing
            });
            wanted.extend(sought.map(|message| (message.id, message.message_id_header)));
        }
        let mut found: HashMap<MessageId, Vec<MessageLocation>> = HashMap::new();
        for (id, location) in survey.find(&*self.sessions, account, &wanted).await? {
            found.entry(id).or_default().push(location);
        }
        for message in &mut located {
            for location in found.remove(&message.id).unwrap_or_default() {
                if !message.locations.contains(&location) {
                    message.locations.push(location);
                }
            }
        }
        Ok((located, survey.trash))
    }

    /// Moves the messages to `trash` group by group, and deletes each here
    /// as soon as its every location moved, so a failure (or a server that
    /// stops answering) leaves at most one group unaccounted for. Messages
    /// with nothing to move (in Trash already, or nowhere on the server)
    /// are deleted last. Returns what was deleted here, and the error that
    /// stopped the rest.
    async fn move_and_delete(
        &self,
        account: AccountId,
        located: &[Located],
        trash: &str,
    ) -> (Vec<MessageId>, Option<CoreError>) {
        let groups = groups(located, trash);
        let mut unmoved: HashMap<MessageId, usize> = HashMap::new();
        for (_, id) in groups.iter().flat_map(|group| &group.members) {
            *unmoved.entry(*id).or_default() += 1;
        }
        let nothing_to_move: Vec<MessageId> = located
            .iter()
            .map(|message| message.id)
            .filter(|id| !unmoved.contains_key(id))
            .collect();
        let mut done = Vec::with_capacity(located.len());
        for group in groups {
            if let Err(error) = self.move_group(account, &group, trash).await {
                return (done, Some(error));
            }
            let mut moved = Vec::with_capacity(group.members.len());
            for (_, id) in &group.members {
                let left = unmoved.entry(*id).or_default();
                *left = left.saturating_sub(1);
                if *left == 0 {
                    moved.push(*id);
                }
            }
            if let Err(error) = self.delete_here(&moved).await {
                return (done, Some(error));
            }
            done.extend(moved);
        }
        for batch in nothing_to_move.chunks(BATCH) {
            if let Err(error) = self.delete_here(batch).await {
                return (done, Some(error));
            }
            done.extend_from_slice(batch);
        }
        (done, None)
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

    /// The mails of the reactions to `ids`: without the message they are on,
    /// each would turn into one of its own. Those that did not go out yet
    /// stay the user's to take off.
    async fn reactions_to(&self, ids: &[MessageId]) -> CoreResult<Vec<Located>> {
        let reactions = self.store.reactions_to(ids).await?;
        let reactions: Vec<MessageId> = reactions.iter().map(|message| message.id).collect();
        if reactions.is_empty() {
            return Ok(Vec::new());
        }
        let jobs = self.store.jobs_for_messages(&reactions).await?;
        let mut located = self.locate(&reactions).await?;
        located.retain(|reaction| !jobs.iter().any(|job| job.message_id == reaction.id));
        Ok(located)
    }

    /// The messages with their stored locations, in the order of `ids`.
    async fn locate(&self, ids: &[MessageId]) -> CoreResult<Vec<Located>> {
        let mut located = Vec::with_capacity(ids.len());
        for id in ids {
            let locations = self.store.message_locations(*id).await?;
            located.push(Located { id: *id, locations });
        }
        Ok(located)
    }

    /// Moves one group to `trash`, as an on-demand task of its own: each
    /// has the full time limit, and a download can run in between.
    async fn move_group(&self, account: AccountId, group: &Group, trash: &str) -> CoreResult<()> {
        let (folder, trash) = (group.folder.clone(), trash.to_owned());
        let uidvalidity = group.uidvalidity;
        let uids: Vec<u32> = group.members.iter().map(|(uid, _)| *uid).collect();
        on_session(&*self.sessions, account, move |session| {
            Box::pin(async move {
                session
                    .move_messages(&folder, uidvalidity, &uids, &trash)
                    .await
            })
        })
        .await
    }

    /// Deletes the messages here, then their files.
    async fn delete_here(&self, ids: &[MessageId]) -> CoreResult<()> {
        let blobs = self.store.delete_messages(ids).await?;
        self.delete_files(blobs).await;
        Ok(())
    }

    /// Deletes files no row refers to any more. One left behind is
    /// collected at the next start.
    async fn delete_files(&self, blobs: Vec<BlobId>) {
        for blob in blobs {
            let _ = self.blobs.delete(blob).await;
        }
    }

    /// Tells the UI that messages of `conversations` are gone.
    fn publish(&self, account: AccountId, conversations: &[ConversationId]) {
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        for conversation in conversations {
            self.events.publish(CoreEvent::MessagesChanged {
                conversation: *conversation,
            });
        }
    }
}

/// The messages' locations outside Trash, by folder and UIDVALIDITY, in
/// groups of at most [`BATCH`].
fn groups(located: &[Located], trash: &str) -> Vec<Group> {
    let mut folders: BTreeMap<(&str, u32), Vec<(u32, MessageId)>> = BTreeMap::new();
    for message in located {
        for location in message.locations.iter().filter(|l| l.folder != trash) {
            folders
                .entry((&location.folder, location.uidvalidity))
                .or_default()
                .push((location.uid, message.id));
        }
    }
    let mut groups = Vec::new();
    for ((folder, uidvalidity), members) in folders {
        groups.extend(members.chunks(BATCH).map(|members| Group {
            folder: folder.to_owned(),
            uidvalidity,
            members: members.to_vec(),
        }));
    }
    groups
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

#[cfg(test)]
#[path = "delete_conversation_tests.rs"]
mod conversation_tests;
