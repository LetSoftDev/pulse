//! Whether and what to notify (spec §2.2 `Notifier`; M2.4 plan,
//! decision 6): only mail that arrives, never the user's own or mail
//! already read, never a category switched off; and sends that failed or
//! may have failed. What a notice shows is narrowed here, to the user's
//! [`NotificationContent`], so no adapter can show more.

use std::collections::HashMap;
use std::sync::Arc;

use crate::model::{
    Direction, Message, Notice, NotificationContent, OutboxJob, OutboxState, SendProblem,
};
use crate::ports::{Notifier, Store};
use crate::views::preview_of;
use crate::{ConversationId, CoreResult, Mailbox, MessageId};

/// Decides which events become desktop notices and what they may show.
pub struct NoticeService {
    store: Arc<dyn Store>,
    notifier: Arc<dyn Notifier>,
}

impl NoticeService {
    /// More new messages than this in one batch make one summary.
    pub const MAX_SINGLE: usize = 3;

    /// A service over `store`, showing notices through `notifier`.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, notifier: Arc<dyn Notifier>) -> Self {
        Self { store, notifier }
    }

    /// Notifies for `messages`, just stored from mail that arrived: up to
    /// [`MAX_SINGLE`](Self::MAX_SINGLE) notices, one per message, or one
    /// summary without content for more.
    pub async fn new_mail(&self, messages: &[MessageId]) -> CoreResult<()> {
        if messages.is_empty() {
            return Ok(());
        }
        let settings = self.store.settings().await?.notifications;
        let mut stored: HashMap<MessageId, Message> = self
            .store
            .messages(messages)
            .await?
            .into_iter()
            .map(|message| (message.id, message))
            .collect();
        // Each conversation is read once, however many messages it got.
        let mut notifies: HashMap<ConversationId, bool> = HashMap::new();
        let mut notable = Vec::new();
        // In the caller's order: it decides which messages are shown one by
        // one.
        for id in messages {
            let Some(message) = stored.remove(id) else {
                continue;
            };
            if message.direction != Direction::Incoming || message.seen {
                continue;
            }
            let wanted = match notifies.get(&message.conversation_id) {
                Some(wanted) => *wanted,
                None => {
                    let category = self
                        .store
                        .conversation(message.conversation_id)
                        .await?
                        .category;
                    let wanted = settings.notifies(category);
                    notifies.insert(message.conversation_id, wanted);
                    wanted
                }
            };
            if wanted {
                notable.push(message);
            }
        }
        if notable.len() > Self::MAX_SINGLE {
            let count = u32::try_from(notable.len()).unwrap_or(u32::MAX);
            return self.notifier.notify(Notice::NewMessages { count }).await;
        }
        for message in notable {
            let (sender, text) = narrow(settings.content, &message.from, &message);
            let notice = Notice::NewMessage {
                conversation: message.conversation_id,
                sender,
                text,
            };
            self.notifier.notify(notice).await?;
        }
        Ok(())
    }

    /// Notifies for a job that just became `Failed` or `Uncertain`; any
    /// other state is ignored. The user must act on both: try again, or
    /// decide whether to send again.
    pub async fn send_problem(&self, job: &OutboxJob) -> CoreResult<()> {
        let problem = match job.state {
            OutboxState::Failed => SendProblem::Failed,
            OutboxState::Uncertain => SendProblem::Uncertain,
            _ => return Ok(()),
        };
        let content = self.store.settings().await?.notifications.content;
        let message = self.store.message(job.message_id).await?;
        let first = message
            .to
            .iter()
            .chain(&message.cc)
            .chain(&message.bcc)
            .next();
        let (recipient, text) = match first {
            Some(recipient) => narrow(content, recipient, &message),
            None => (None, None),
        };
        let notice = Notice::SendProblem {
            conversation: job.conversation_id,
            problem,
            recipient,
            text,
        };
        self.notifier.notify(notice).await
    }
}

/// The person and the start of `message`'s text, as far as `content`
/// allows: the one place the content setting is applied.
fn narrow(
    content: NotificationContent,
    person: &Mailbox,
    message: &Message,
) -> (Option<String>, Option<String>) {
    let name = || {
        person
            .name
            .clone()
            .unwrap_or_else(|| person.address.as_str().to_owned())
    };
    let text = || Some(preview_of(&message.body_text)).filter(|text| !text.is_empty());
    match content {
        NotificationContent::SenderAndText => (Some(name()), text()),
        NotificationContent::SenderOnly => (Some(name()), None),
        NotificationContent::Nothing => (None, None),
    }
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
