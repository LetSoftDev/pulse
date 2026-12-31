//! *Reply* in a notification (ADR 0032): the text goes out as if it had been
//! typed in the chat, though the user sees no composer.

use super::{SendRequest, SendService};
use crate::{ConversationId, CoreResult, OutboxJobId};

impl SendService {
    /// Sends `text` in `conversation` to whom, and from where, its composer
    /// would. A closed lock encrypts it or holds it back; it is never opened
    /// here. The conversation's draft stays.
    ///
    /// # Errors
    ///
    /// As [`Self::send`]; nothing goes out then.
    pub async fn reply(
        &self,
        conversation: ConversationId,
        text: String,
    ) -> CoreResult<OutboxJobId> {
        let request = SendRequest {
            conversation,
            body_text: text,
            bcc: Vec::new(),
            attachments: Vec::new(),
            reply_to: None,
            forward_of: None,
            encrypted: false,
            reveals_encrypted: false,
            draft_revision: None,
            send_at: None,
            from: None,
            to: None,
            unsigned: false,
        };
        self.send(self.as_composer_shows(request).await?).await
    }

    /// `request` as the composer would show it to the user before it goes:
    /// from where, to whom, and with which lock.
    pub(super) async fn as_composer_shows(
        &self,
        mut request: SendRequest,
    ) -> CoreResult<SendRequest> {
        let shown = self.recipients(&request).await?;
        request.encrypted = shown.lock.is_some_and(|lock| lock.closed);
        request.from = Some(shown.from);
        request.to = shown.to;
        Ok(request)
    }
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
