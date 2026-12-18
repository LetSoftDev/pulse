//! A message as a conversation page shows it.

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
}
