//! A message as a conversation page shows it.

use super::ReactionView;
use crate::MessageId;
use crate::model::{Message, OutboxJob};

/// A message in a conversation page (P10).
///
/// `Debug` is safe to log: [`Message`]'s and [`OutboxJob`]'s redact
/// content and addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageView {
    /// The message.
    pub message: Message,
    /// Its outbox job while it has one (`Sending`, `Failed`,
    /// `Uncertain`): its id is what "Try again", "Send again" and cancel
    /// act on; its state and error tell the UI what to show.
    pub outbox: Option<OutboxJob>,
    /// What people put on it, oldest first.
    pub reactions: Vec<ReactionView>,
    /// The mails of those reactions that are not marked read yet: they do not
    /// count as unread, so only this tells that there is something to mark.
    pub unseen_reactions: Vec<MessageId>,
    /// Whether the user may put a reaction on it.
    pub can_react: bool,
}
