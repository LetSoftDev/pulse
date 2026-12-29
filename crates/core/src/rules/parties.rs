//! Who a message is between, as the rules read it.

use crate::model::{IncomingMessage, Message};
use crate::{EmailAddress, Mailbox};

/// The people named in a message's header, new or stored. `Bcc` is left out:
/// no rule may tell others about it.
#[derive(Clone, Copy)]
pub struct Parties<'a> {
    /// Who wrote it.
    pub from: &'a Mailbox,
    /// Its `To`.
    pub to: &'a [Mailbox],
    /// Its `Cc`.
    pub cc: &'a [Mailbox],
}

impl<'a> Parties<'a> {
    /// Everyone but the user, whose addresses are `own`: each once, in header
    /// order.
    #[must_use]
    pub fn others(self, own: &[EmailAddress]) -> Vec<&'a Mailbox> {
        let mut others: Vec<&Mailbox> = Vec::new();
        let everyone = std::iter::once(self.from).chain(self.to).chain(self.cc);
        for mailbox in everyone {
            let is_new = !others.iter().any(|seen| seen.address == mailbox.address);
            if is_new && !own.contains(&mailbox.address) {
                others.push(mailbox);
            }
        }
        others
    }
}

impl<'a> From<&'a IncomingMessage> for Parties<'a> {
    fn from(message: &'a IncomingMessage) -> Self {
        Self {
            from: &message.from,
            to: &message.to,
            cc: &message.cc,
        }
    }
}

impl<'a> From<&'a Message> for Parties<'a> {
    fn from(message: &'a Message) -> Self {
        Self {
            from: &message.from,
            to: &message.to,
            cc: &message.cc,
        }
    }
}
