//! Putting an emoji on a message (ADR 0038): a mail of its own, to the people
//! the message is between.

use super::{SendRequest, SendService};
use crate::model::{Message, OutboxJob, Reaction};
use crate::rules::may_react;
use crate::{CoreError, CoreResult, MessageId, OutboxJobId};

impl SendService {
    /// See [`Pulse::react`](crate::facade::Pulse::react).
    ///
    /// # Errors
    ///
    /// As the facade method says; nothing goes out then.
    pub async fn react(&self, message: MessageId, emoji: &str) -> CoreResult<OutboxJobId> {
        let refused = |why: &str| Err(CoreError::Validation(why.into()));
        let reaction = Reaction::parse(emoji).filter(|reaction| reaction.emoji().count() == 1);
        let Some(reaction) = reaction else {
            return refused("a reaction is one emoji");
        };
        // Two clicks at once must not send the same emoji twice.
        let _one_at_a_time = self.reacting.lock().await;
        let target = self.store.message(message).await?;
        let account = self.store.account(target.account_id).await?;
        if !may_react(&target, &account.own_addresses()) {
            return refused("this message takes no reaction");
        }
        let put = self.store.reactions_to(&[target.id]).await?;
        let sent = put.into_iter().filter(Message::is_outgoing);
        let sent: Vec<Message> = sent.collect();
        let emoji = sent.iter().filter_map(|message| message.reaction.as_ref());
        let own: Vec<&str> = emoji.flat_map(Reaction::emoji).collect();
        if own.contains(&reaction.text().as_str()) {
            return refused("the user has put this emoji on it");
        }
        let unsent = self.unsent(&sent).await?;
        if own.len() - unsent.len() >= Reaction::MAX {
            return refused("the user has put too many emoji on it");
        }
        let request = SendRequest {
            conversation: target.conversation_id,
            body_text: reaction.text(),
            bcc: Vec::new(),
            attachments: Vec::new(),
            reply_to: Some(target.id),
            forward_of: None,
            encrypted: false,
            reveals_encrypted: false,
            draft_revision: None,
            send_at: None,
            from: None,
            to: None,
            unsigned: true,
        };
        let mut request = self.as_composer_shows(request).await?;
        // Whatever the lock says: see `may_stand_on`.
        request.encrypted |= target.encryption.is_some();
        let job = self.deliver(request, Vec::new(), Some(reaction)).await?;
        for before in unsent {
            // If it went out meanwhile, there are two.
            let _ = self.cancel(before).await;
        }
        Ok(job)
    }

    /// See [`Pulse::used_emoji`](crate::facade::Pulse::used_emoji).
    pub async fn used_emoji(&self) -> CoreResult<Vec<String>> {
        /// As many as the picker shows.
        const LIMIT: u32 = 16;
        let mut used: Vec<String> = Vec::new();
        for reaction in self.store.own_reactions(LIMIT).await? {
            for emoji in reaction.emoji() {
                if !used.iter().any(|known| known == emoji) {
                    used.push(emoji.to_owned());
                }
            }
        }
        Ok(used)
    }

    /// The jobs of those of the `reactions` that nobody can have yet.
    async fn unsent(&self, reactions: &[Message]) -> CoreResult<Vec<OutboxJobId>> {
        let ids: Vec<MessageId> = reactions.iter().map(|reaction| reaction.id).collect();
        let jobs = self.store.jobs_for_messages(&ids).await?.into_iter();
        let unsent = jobs.filter(OutboxJob::is_surely_unsent);
        Ok(unsent.map(|job| job.id).collect())
    }
}

#[cfg(test)]
#[path = "react_tests.rs"]
mod tests;
