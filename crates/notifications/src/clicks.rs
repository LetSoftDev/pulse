//! Which conversation a click on a notice opens. The notice's identifier
//! carries it: the system hands the identifier back with the click, also
//! when the click starts Pulse anew.
//!
//! Only macOS shows notices so far, so elsewhere only the callback's type
//! is built (and, for its tests, the mapping).

use std::sync::Arc;

use pulse_core::ConversationId;
#[cfg(any(target_os = "macos", test))]
use pulse_core::model::Notice;

/// Told about each notice the user clicks: its conversation, or `None` for
/// a notice about several (the app still has to show its window). The
/// system calls it on a thread of its choosing, possibly before the window
/// exists, so it must return at once and must not panic.
pub type OnNoticeClick = Arc<dyn Fn(Option<ConversationId>) + Send + Sync>;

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

/// The conversation behind an [`identifier`]; `None` for the counting
/// notices, which belong to no single chat, and for anything unknown.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn conversation_of(identifier: &str) -> Option<ConversationId> {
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

    #[test]
    fn a_message_notice_leads_to_its_conversation() {
        let conversation = ConversationId::new();
        let notice = Notice::NewMessage {
            conversation,
            sender: None,
            text: None,
        };
        assert_eq!(conversation_of(&identifier(&notice)), Some(conversation));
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
