//! Putting an emoji on a message (ADR 0038): a mail of its own, to the people
//! the message is between.

use super::{SendRequest, SendService};
use crate::model::Reaction;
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
        let own = put.iter().filter(|reaction| reaction.is_outgoing());
        let own: Vec<&str> = own
            .flat_map(|message| message.reaction.iter().flat_map(Reaction::emoji))
            .collect();
        if own.len() >= Reaction::MAX || own.contains(&reaction.text().as_str()) {
            return refused("the user has put this emoji on it, or too many");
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
        self.deliver(request, Vec::new(), Some(reaction)).await
    }
}

#[cfg(test)]
#[path = "react_tests.rs"]
mod tests;
