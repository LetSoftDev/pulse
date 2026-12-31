//! Messages with what a conversation page shows besides them.

use std::collections::HashMap;

use crate::model::{Message, OutboxJob};
use crate::ports::Store;
use crate::rules::may_react;
use crate::views::{MessageView, put_on_message};
use crate::{CoreResult, MessageId};

/// The views of `messages`, all of one conversation, in the same order.
pub(crate) async fn message_views(
    store: &dyn Store,
    messages: Vec<Message>,
) -> CoreResult<Vec<MessageView>> {
    let Some(first) = messages.first() else {
        return Ok(Vec::new());
    };
    let own = store.account(first.account_id).await?.own_addresses();
    let ids: Vec<MessageId> = messages.iter().map(|message| message.id).collect();
    let reactions = store.reactions_to(&ids).await?;
    let joined = match reactions.is_empty() {
        true => Vec::new(),
        false => store.joined_addresses().await?,
    };
    let jobs = jobs_of(store, messages.iter().chain(&reactions)).await?;
    let mut to: HashMap<&str, Vec<&Message>> = HashMap::new();
    for reaction in &reactions {
        if let Some(target) = &reaction.in_reply_to {
            to.entry(target).or_default().push(reaction);
        }
    }
    let views = messages.into_iter().map(|message| {
        let reactions = to.remove(message.message_id_header.as_str());
        let reactions = reactions.unwrap_or_default();
        let unseen = reactions.iter().filter(|reaction| !reaction.seen);
        MessageView {
            outbox: jobs.get(&message.id).cloned(),
            can_react: may_react(&message, &own),
            unseen_reactions: unseen.map(|reaction| reaction.id).collect(),
            reactions: put_on_message(&reactions, &joined, |id| jobs.get(&id).cloned()),
            message,
        }
    });
    Ok(views.collect())
}

/// The outbox jobs of `messages`, by message. Only one that Pulse sent can
/// have a job; received mail needs no lookup.
async fn jobs_of(
    store: &dyn Store,
    messages: impl Iterator<Item = &Message>,
) -> CoreResult<HashMap<MessageId, OutboxJob>> {
    let sent: Vec<MessageId> = messages
        .filter(|message| message.is_outgoing())
        .map(|message| message.id)
        .collect();
    if sent.is_empty() {
        return Ok(HashMap::new());
    }
    let jobs = store.jobs_for_messages(&sent).await?;
    Ok(jobs.into_iter().map(|job| (job.message_id, job)).collect())
}
