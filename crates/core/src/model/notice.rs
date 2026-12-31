//! Desktop notifications (spec §2.2 `Notifier`): what one may say.

use std::fmt;

use crate::ConversationId;

/// A desktop notification, already narrowed to the user's
/// [`NotificationContent`](crate::model::NotificationContent): a field
/// the setting hides is `None`, so no adapter can show more than the user
/// allowed.
///
/// `Debug` hides the sender, the recipient and the text.
#[derive(Clone, PartialEq, Eq)]
pub enum Notice {
    /// One new message.
    NewMessage {
        /// Its conversation: a later notice for it may replace this one.
        conversation: ConversationId,
        /// An answer goes to several people.
        group: bool,
        /// The sender's name, or address when it has none.
        sender: Option<String>,
        /// The start of the text ([`preview_of`](crate::views::preview_of)).
        text: Option<String>,
    },
    /// Several new messages at once: never any content.
    NewMessages {
        /// How many.
        count: u32,
    },
    /// A chat came back because its reminder was due.
    Reminder {
        /// The chat.
        conversation: ConversationId,
        /// The newest message is the user's own: nobody answered it.
        no_reply: bool,
        /// The other person of the newest message: its sender, or its first
        /// recipient. The name, or the address when they have none.
        person: Option<String>,
        /// The start of its text.
        text: Option<String>,
    },
    /// Several chats came back at once: never any content.
    Reminders {
        /// How many.
        count: u32,
    },
    /// A message the user sent did not go out, or may not have.
    SendProblem {
        /// Its conversation.
        conversation: ConversationId,
        /// `Failed` or `Uncertain`.
        problem: SendProblem,
        /// The first recipient's name, or address when it has none.
        recipient: Option<String>,
        /// The start of the text.
        text: Option<String>,
    },
}

/// Which send problem a [`Notice::SendProblem`] reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendProblem {
    /// Not sent: the user can try again.
    Failed,
    /// Maybe sent: the user can send it again, knowing it may arrive twice.
    Uncertain,
}

impl Notice {
    /// What may be shown while Pulse is locked (ADR 0041): that something came
    /// or happened, and nothing of what the mail says or who wrote. A new
    /// message is only counted, so its notice has no chat to act on.
    #[must_use]
    pub fn for_locked(self) -> Self {
        match self {
            Self::NewMessage { .. } => Self::NewMessages { count: 1 },
            Self::Reminder {
                conversation,
                no_reply,
                ..
            } => Self::Reminder {
                conversation,
                no_reply,
                person: None,
                text: None,
            },
            Self::SendProblem {
                conversation,
                problem,
                ..
            } => Self::SendProblem {
                conversation,
                problem,
                recipient: None,
                text: None,
            },
            counted @ (Self::NewMessages { .. } | Self::Reminders { .. }) => counted,
        }
    }
}

impl fmt::Debug for Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown = |field: &Option<String>| if field.is_some() { "<hidden>" } else { "None" };
        match self {
            Self::NewMessage {
                conversation,
                group,
                sender,
                text,
            } => f
                .debug_struct("NewMessage")
                .field("conversation", conversation)
                .field("group", group)
                .field("sender", &shown(sender))
                .field("text", &shown(text))
                .finish(),
            Self::NewMessages { count } => {
                f.debug_struct("NewMessages").field("count", count).finish()
            }
            Self::Reminder {
                conversation,
                no_reply,
                person,
                text,
            } => f
                .debug_struct("Reminder")
                .field("conversation", conversation)
                .field("no_reply", no_reply)
                .field("person", &shown(person))
                .field("text", &shown(text))
                .finish(),
            Self::Reminders { count } => f.debug_struct("Reminders").field("count", count).finish(),
            Self::SendProblem {
                conversation,
                problem,
                recipient,
                text,
            } => f
                .debug_struct("SendProblem")
                .field("conversation", conversation)
                .field("problem", problem)
                .field("recipient", &shown(recipient))
                .field("text", &shown(text))
                .finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_debug_notice_hides_its_content() {
        let notices = [
            Notice::NewMessage {
                conversation: ConversationId::new(),
                group: false,
                sender: Some("Anna Secret".into()),
                text: Some("the secret plan".into()),
            },
            Notice::Reminder {
                conversation: ConversationId::new(),
                no_reply: true,
                person: Some("Anna Secret".into()),
                text: Some("the secret plan".into()),
            },
            Notice::SendProblem {
                conversation: ConversationId::new(),
                problem: SendProblem::Failed,
                recipient: Some("anna@pulse.example".into()),
                text: Some("the secret plan".into()),
            },
        ];
        for notice in notices {
            let shown = format!("{notice:?}");
            assert!(!shown.contains("ecret"), "{shown}");
            assert!(!shown.contains("pulse.example"), "{shown}");
            assert!(shown.contains("<hidden>"), "{shown}");
        }
    }
}
