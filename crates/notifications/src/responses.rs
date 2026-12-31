//! What the user did with a notice: which buttons it has, which one was
//! pressed and for which conversation. The notice's identifier carries the
//! conversation: the system hands it back with the response, also when that
//! starts Pulse anew.
//!
//! Only macOS shows notices so far, so elsewhere only the callback's types
//! are built (and, for its tests, the mapping).

use std::fmt;
use std::sync::Arc;

use pulse_core::ConversationId;
#[cfg(any(target_os = "macos", test))]
use pulse_core::model::Notice;

/// Told what the user did with a notice. The system calls it on a thread of
/// its choosing, possibly before the window exists, so it must return at once
/// and must not panic.
pub type OnNoticeResponse = Arc<dyn Fn(NoticeResponse) + Send + Sync>;

/// What the user did with a notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeResponse {
    /// Clicked it: opens its conversation. `None` for a notice about several;
    /// the app still has to show its window.
    Open(Option<ConversationId>),
    /// Pressed a button about this conversation. The window stays as it is.
    Act(ConversationId, NoticeAction),
}

/// A button of a notice. `Debug` hides the text.
#[derive(Clone, PartialEq, Eq)]
pub enum NoticeAction {
    /// *Reply*, with what the user typed; never blank.
    Reply(String),
    /// *Mark as read*.
    MarkRead,
    /// *Archive*.
    Archive,
}

impl fmt::Debug for NoticeAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Reply(_) => "Reply(<hidden>)",
            Self::MarkRead => "MarkRead",
            Self::Archive => "Archive",
        })
    }
}

/// The identifier of the *Reply* button.
#[cfg(any(target_os = "macos", test))]
pub(crate) const REPLY: &str = "reply";
/// The identifier of the *Mark as read* button.
#[cfg(any(target_os = "macos", test))]
pub(crate) const MARK_READ: &str = "mark-read";
/// The identifier of the *Archive* button.
#[cfg(any(target_os = "macos", test))]
pub(crate) const ARCHIVE: &str = "archive";

/// Which buttons a notice has.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Buttons {
    /// *Reply*, *Mark as read*, *Archive*.
    WithReply,
    /// The same with *Reply to all*: the notice names the sender only.
    WithReplyToAll,
    /// *Mark as read*, *Archive*.
    WithoutReply,
}

#[cfg(any(target_os = "macos", test))]
impl Buttons {
    /// The buttons of `notice`. Only a new message has them, and *Reply* only
    /// if the notice shows its text: nobody should answer what they cannot
    /// see, be it hidden by the settings or encrypted.
    pub(crate) fn of(notice: &Notice) -> Option<Self> {
        match notice {
            Notice::NewMessage { text: None, .. } => Some(Self::WithoutReply),
            Notice::NewMessage { group: true, .. } => Some(Self::WithReplyToAll),
            Notice::NewMessage { group: false, .. } => Some(Self::WithReply),
            Notice::NewMessages { .. }
            | Notice::Reminder { .. }
            | Notice::Reminders { .. }
            | Notice::SendProblem { .. } => None,
        }
    }

    /// The name macOS knows this set of buttons by.
    pub(crate) const fn category(self) -> &'static str {
        match self {
            Self::WithReply => "message",
            Self::WithReplyToAll => "message-to-group",
            Self::WithoutReply => "message-without-text",
        }
    }
}

/// What the user did: the system says that `action` was chosen on the notice
/// with `identifier`, with `text` if they typed some. Anything but a button
/// is a click. `None` if there is nothing to do: the reply is blank.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn response(
    identifier: &str,
    action: &str,
    text: Option<String>,
) -> Option<NoticeResponse> {
    let conversation = conversation_of(identifier);
    let action = match action {
        REPLY => NoticeAction::Reply(text.filter(|text| !text.trim().is_empty())?),
        MARK_READ => NoticeAction::MarkRead,
        ARCHIVE => NoticeAction::Archive,
        _ => return Some(NoticeResponse::Open(conversation)),
    };
    Some(NoticeResponse::Act(conversation?, action))
}

/// The identifier of the notice that only counts new messages.
#[cfg(any(target_os = "macos", test))]
const NEW_MAIL: &str = "pulse-new-mail";
/// The identifier of the notice that only counts reminders.
#[cfg(any(target_os = "macos", test))]
const REMINDERS: &str = "pulse-reminders";
/// What the identifier of a reminder starts with, like [`SEND`].
#[cfg(any(target_os = "macos", test))]
const REMINDER: &str = "remind-";
/// What the identifier of a send problem starts with, so it does not
/// replace the notice of new mail in the same chat.
#[cfg(any(target_os = "macos", test))]
const SEND: &str = "send-";

/// The notice's identifier: a newer notice with the same one replaces
/// the older, so a busy chat shows one notice, not a stack. Ids are
/// random UUIDs, not content.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn identifier(notice: &Notice) -> String {
    match notice {
        Notice::NewMessage { conversation, .. } => conversation.to_string(),
        Notice::NewMessages { .. } => NEW_MAIL.to_owned(),
        Notice::Reminder { conversation, .. } => format!("{REMINDER}{conversation}"),
        Notice::Reminders { .. } => REMINDERS.to_owned(),
        Notice::SendProblem { conversation, .. } => format!("{SEND}{conversation}"),
    }
}

/// Every [`identifier`] a notice about `conversation` can have.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn identifiers_of(conversation: ConversationId) -> [String; 3] {
    ["", REMINDER, SEND].map(|kind| format!("{kind}{conversation}"))
}

/// The conversation behind an [`identifier`]; `None` for the counting
/// notices, which belong to no single chat, and for anything unknown.
#[cfg(any(target_os = "macos", test))]
fn conversation_of(identifier: &str) -> Option<ConversationId> {
    identifier
        .strip_prefix(SEND)
        .or_else(|| identifier.strip_prefix(REMINDER))
        .unwrap_or(identifier)
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use pulse_core::model::SendProblem;

    use super::*;

    fn message(text: Option<&str>, group: bool) -> Notice {
        Notice::NewMessage {
            conversation: ConversationId::new(),
            group,
            sender: Some("Anna".into()),
            text: text.map(str::to_owned),
        }
    }

    #[test]
    fn only_a_message_whose_text_shows_can_be_answered() {
        let of = |text, group| Buttons::of(&message(text, group));
        assert_eq!(of(Some("Hi"), false), Some(Buttons::WithReply));
        assert_eq!(of(Some("Hi"), true), Some(Buttons::WithReplyToAll));
        assert_eq!(of(None, false), Some(Buttons::WithoutReply));
        assert_eq!(of(None, true), Some(Buttons::WithoutReply));
        for notice in [
            Notice::NewMessages { count: 5 },
            Notice::Reminders { count: 5 },
            Notice::Reminder {
                conversation: ConversationId::new(),
                no_reply: false,
                person: None,
                text: Some("Hi".into()),
            },
            Notice::SendProblem {
                conversation: ConversationId::new(),
                problem: SendProblem::Failed,
                recipient: None,
                text: Some("Hi".into()),
            },
        ] {
            assert_eq!(Buttons::of(&notice), None);
        }
    }

    #[test]
    fn a_button_acts_on_the_conversation_of_its_notice() {
        let chat = ConversationId::new();
        let pressed = |action, text: Option<&str>| {
            response(&chat.to_string(), action, text.map(str::to_owned))
        };
        let act = |action| Some(NoticeResponse::Act(chat, action));
        assert_eq!(
            pressed(REPLY, Some("Yes")),
            act(NoticeAction::Reply("Yes".into()))
        );
        assert_eq!(pressed(MARK_READ, None), act(NoticeAction::MarkRead));
        assert_eq!(pressed(ARCHIVE, None), act(NoticeAction::Archive));
        for blank in [None, Some(""), Some(" \n")] {
            assert_eq!(pressed(REPLY, blank), None);
        }
        assert_eq!(response(NEW_MAIL, ARCHIVE, None), None);
    }

    #[test]
    fn anything_but_a_button_is_a_click() {
        let chat = ConversationId::new();
        let click = "com.apple.UNNotificationDefaultActionIdentifier";
        assert_eq!(
            response(&chat.to_string(), click, None),
            Some(NoticeResponse::Open(Some(chat)))
        );
        assert_eq!(
            response(NEW_MAIL, click, None),
            Some(NoticeResponse::Open(None))
        );
    }

    #[test]
    fn debug_hides_the_reply() {
        let action = NoticeAction::Reply("secret plan".into());
        let debug = format!("{:?}", NoticeResponse::Act(ConversationId::new(), action));
        assert!(!debug.contains("secret"), "{debug}");
    }

    #[test]
    fn a_message_notice_leads_to_its_conversation() {
        let conversation = ConversationId::new();
        let notice = Notice::NewMessage {
            conversation,
            group: false,
            sender: None,
            text: None,
        };
        assert_eq!(conversation_of(&identifier(&notice)), Some(conversation));
        assert!(identifiers_of(conversation).contains(&identifier(&notice)));
    }

    #[test]
    fn a_send_problem_leads_to_its_conversation_under_its_own_identifier() {
        let conversation = ConversationId::new();
        let notice = Notice::SendProblem {
            conversation,
            problem: SendProblem::Failed,
            recipient: None,
            text: None,
        };
        let id = identifier(&notice);
        assert_ne!(id, conversation.to_string());
        assert_eq!(conversation_of(&id), Some(conversation));
        assert!(identifiers_of(conversation).contains(&id));
    }

    #[test]
    fn a_reminder_leads_to_its_conversation_under_its_own_identifier() {
        let conversation = ConversationId::new();
        let id = identifier(&Notice::Reminder {
            conversation,
            no_reply: false,
            person: None,
            text: None,
        });
        assert_ne!(id, conversation.to_string());
        assert_eq!(conversation_of(&id), Some(conversation));
        assert!(identifiers_of(conversation).contains(&id));
        let count = identifier(&Notice::Reminders { count: 5 });
        assert_eq!(conversation_of(&count), None);
    }

    #[test]
    fn a_count_or_an_unknown_identifier_leads_nowhere() {
        let count = identifier(&Notice::NewMessages { count: 5 });
        assert_eq!(conversation_of(&count), None);
        assert_eq!(conversation_of(""), None);
        assert_eq!(conversation_of("send-"), None);
    }
}
