//! Whether and what to notify (spec §2.2 `Notifier`; M2.4 plan,
//! decision 6): only mail that arrives, never the user's own or mail
//! already read, never a muted chat, a blocked sender or a category switched off; sends that
//! failed or may have failed; and reminders, which the user asked for, so
//! neither a mute nor a category holds them back. What a notice shows is
//! narrowed here, to the user's [`NotificationContent`] and to nothing while
//! Pulse is locked, so no adapter can show more.

use std::collections::HashMap;
use std::sync::Arc;

use crate::model::{
    Category, Conversation, Direction, Message, Notice, NotificationContent, OutboxJob,
    OutboxState, Reminder, SendProblem,
};
use crate::ports::{Notifier, Store};
use crate::rules::KnownPeople;
use crate::services::{AddressBookService, AppLockService, known_people};
use crate::views::preview_of;
use crate::{ConversationId, CoreResult, Mailbox, MessageId};

/// Decides which events become desktop notices and what they may show.
pub struct NoticeService {
    store: Arc<dyn Store>,
    notifier: Arc<dyn Notifier>,
    address_book: Arc<AddressBookService>,
    app_lock: Arc<AppLockService>,
}

impl NoticeService {
    /// More new messages than this in one batch, or more reminders at once,
    /// make one summary.
    pub const MAX_SINGLE: usize = 3;

    /// A service over `store`, showing notices through `notifier`, with the
    /// names people have in `address_book` and nothing of the mail while
    /// `app_lock` is closed.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        notifier: Arc<dyn Notifier>,
        address_book: Arc<AddressBookService>,
        app_lock: Arc<AppLockService>,
    ) -> Self {
        Self {
            store,
            notifier,
            address_book,
            app_lock,
        }
    }

    /// Shows `notice`, or as much of it as a locked Pulse may.
    async fn show(&self, notice: Notice) -> CoreResult<()> {
        if self.app_lock.current().locked {
            return self.notifier.notify(notice.for_locked()).await;
        }
        self.notifier.notify(notice).await?;
        // The lock takes back what was shown before it closed. This notice may
        // have come right after.
        if self.app_lock.current().locked {
            self.notifier.withdraw_all().await?;
        }
        Ok(())
    }

    /// `mailbox` with the name to show: the one in the user's address book, if
    /// it is there.
    fn named(&self, mailbox: &Mailbox) -> Mailbox {
        let mut named = mailbox.clone();
        if let Some(name) = self.address_book.book().name(&mailbox.address) {
            named.name = Some(name.to_owned());
        }
        named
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
        let blocked = self.store.blocked_senders().await?;
        // Each conversation is read once, however many messages it got.
        // `None` for one that shows no notices.
        let mut chats: HashMap<ConversationId, Option<Arc<Conversation>>> = HashMap::new();
        let mut notable = Vec::new();
        // In the caller's order: it decides which messages are shown one by
        // one.
        for id in messages {
            let Some(message) = stored.remove(id) else {
                continue;
            };
            if message.direction != Direction::Incoming
                || message.seen
                || blocked.contains(&message.from.address)
            {
                continue;
            }
            let chat = match chats.get(&message.conversation_id) {
                Some(chat) => chat.clone(),
                None => {
                    let chat = self.store.conversation(message.conversation_id).await?;
                    let wanted = !chat.muted && settings.notifies(chat.category);
                    let chat = wanted.then(|| Arc::new(chat));
                    chats.insert(message.conversation_id, chat.clone());
                    chat
                }
            };
            if let Some(chat) = chat {
                notable.push((message, chat));
            }
        }
        if notable.len() > Self::MAX_SINGLE {
            let count = u32::try_from(notable.len()).unwrap_or(u32::MAX);
            return self.show(Notice::NewMessages { count }).await;
        }
        if notable.is_empty() {
            return Ok(());
        }
        let known = known_people(&*self.store, &self.address_book.book()).await?;
        for (message, chat) in notable {
            let mut from = self.named(&message.from);
            if has_namesake(&message, &chat, &known) {
                // The address first: a long name could push it out of sight.
                from.name = from.name.map(|name| format!("{} ({name})", from.address));
            }
            let (sender, text) = narrow(settings.content, &from, &message);
            let notice = Notice::NewMessage {
                conversation: message.conversation_id,
                group: chat.key.peer().is_none(),
                sender,
                text,
            };
            self.show(notice).await?;
        }
        Ok(())
    }

    /// Notifies about `chats`, whose reminders just came: one notice each,
    /// or one summary without content for more than
    /// [`MAX_SINGLE`](Self::MAX_SINGLE).
    pub async fn reminders(&self, chats: &[ConversationId]) -> CoreResult<()> {
        if chats.is_empty() {
            return Ok(());
        }
        if chats.len() > Self::MAX_SINGLE {
            let count = u32::try_from(chats.len()).unwrap_or(u32::MAX);
            return self.show(Notice::Reminders { count }).await;
        }
        let content = self.store.settings().await?.notifications.content;
        // The chats are back already and are not looked for again: one
        // failure must not take the others' notices with it.
        let mut outcome = Ok(());
        for chat in chats {
            if let Err(error) = self.reminder(*chat, content).await {
                outcome = Err(error);
            }
        }
        outcome
    }

    async fn reminder(
        &self,
        conversation: ConversationId,
        content: NotificationContent,
    ) -> CoreResult<()> {
        let newest = self.store.messages_page(conversation, None, 1).await?.pop();
        let (mut person, mut text, mut no_reply) = (None, None, false);
        if let Some(message) = &newest {
            let reminder = self.store.conversation(conversation).await?.reminder;
            // Without one: it was cleared since.
            no_reply = reminder.is_some_and(|reminder| {
                Reminder::finds_no_reply(reminder.at, message.status, message.date)
            });
            let other = match message.direction {
                Direction::Incoming => Some(&message.from),
                Direction::Outgoing => first_recipient(message),
            };
            if let Some(other) = other {
                (person, text) = narrow(content, &self.named(other), message);
            }
        }
        let notice = Notice::Reminder {
            conversation,
            no_reply,
            person,
            text,
        };
        self.show(notice).await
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
        let (recipient, text) = match first_recipient(&message) {
            Some(recipient) => narrow(content, &self.named(recipient), &message),
            None => (None, None),
        };
        let notice = Notice::SendProblem {
            conversation: job.conversation_id,
            problem,
            recipient,
            text,
        };
        self.show(notice).await
    }

    /// Notifies that a reply typed in a notification did not go out: no
    /// window shows it. Not what it said: the lock may have held it back,
    /// and macOS keeps what a notice says.
    pub async fn reply_failed(&self, conversation: ConversationId) -> CoreResult<()> {
        let content = self.store.settings().await?.notifications.content;
        // The user is told even if the chat is gone.
        let chat = self.store.conversation(conversation).await.ok();
        let chat = chat.filter(|_| content != NotificationContent::Nothing);
        // The title of a thread is its subject, not a name.
        let person = chat.and_then(|chat| Some((chat.key.peer()?.clone(), chat.title)));
        let recipient = match person {
            Some((peer, title)) => {
                let book = self.address_book.book();
                let name = book.name(&peer).map(str::to_owned).or(title);
                Some(name.unwrap_or_else(|| peer.to_string()))
            }
            None => None,
        };
        let notice = Notice::SendProblem {
            conversation,
            problem: SendProblem::Failed,
            recipient,
            text: None,
        };
        self.show(notice).await
    }
}

/// Whether `message` came from a new address under the name of somebody the
/// user knows (ADR 0039). In the window the chat says so.
fn has_namesake(message: &Message, chat: &Conversation, known: &KnownPeople) -> bool {
    let sender = chat.key.peer().zip(message.from.name.as_deref());
    chat.category != Category::Newsletter
        && sender.is_some_and(|(peer, name)| known.namesake(peer, name).is_some())
}

fn first_recipient(message: &Message) -> Option<&Mailbox> {
    let mut all = message.to.iter().chain(&message.cc).chain(&message.bcc);
    all.next()
}

/// The person and the start of `message`'s text, as far as `content`
/// allows: the one place the content setting is applied. The text of an
/// encrypted message is never shown: macOS keeps what a notice said, outside
/// of Pulse's encrypted data.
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
    let text = || {
        Some(preview_of(&message.body_text))
            .filter(|text| !text.is_empty() && message.encryption.is_none())
    };
    match content {
        NotificationContent::SenderAndText => (Some(name()), text()),
        NotificationContent::SenderOnly => (Some(name()), None),
        NotificationContent::Nothing => (None, None),
    }
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
