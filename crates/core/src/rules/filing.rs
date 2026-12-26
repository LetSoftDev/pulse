//! Files a message into a conversation and decides categories (spec §3.1).

use crate::model::{
    Category, ConversationKey, ConversationStats, Direction, IncomingMessage, MessageKind,
};
use crate::rules::{classify_kind, normalize_message_id, other_participants};
use crate::{EmailAddress, Mailbox};

/// Where a message goes: its direction, kind, conversation key and — for
/// direct conversations — the other person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filing {
    /// Sent or received.
    pub direction: Direction,
    /// Direct, multi-party or bulk.
    pub kind: MessageKind,
    /// The conversation it belongs to.
    pub key: ConversationKey,
    /// The other person of a direct conversation; `None` for threads.
    pub peer: Option<Mailbox>,
}

/// Outgoing when the owner sent it, incoming otherwise.
#[must_use]
pub fn direction_of(message: &IncomingMessage, owner: &EmailAddress) -> Direction {
    if message.from.address == *owner {
        Direction::Outgoing
    } else {
        Direction::Incoming
    }
}

/// Files `message` (whose resolved id is `message_id`) for `owner`.
#[must_use]
pub fn file_message(message: &IncomingMessage, message_id: &str, owner: &EmailAddress) -> Filing {
    let direction = direction_of(message, owner);
    let kind = classify_kind(message, owner);
    if kind == MessageKind::Multi {
        return Filing {
            direction,
            kind,
            key: ConversationKey::Thread {
                root: thread_root(message, message_id),
            },
            peer: None,
        };
    }
    // With no other participant (a note to self, or a Bcc-only copy in Sent)
    // the owner is the peer: such mail is filed under "Notes to self" on purpose.
    let peer = match direction {
        Direction::Incoming => message.from.clone(),
        Direction::Outgoing => other_participants(message, owner)
            .first()
            .map_or_else(|| message.from.clone(), |mailbox| (*mailbox).clone()),
    };
    Filing {
        direction,
        kind,
        key: ConversationKey::Direct {
            peer: peer.address.clone(),
        },
        peer: Some(peer),
    }
}

/// The thread a multi-party message joins: the first `References` id, else
/// `In-Reply-To`, else the message itself. The subject is never used.
#[must_use]
pub fn thread_root(message: &IncomingMessage, message_id: &str) -> String {
    message
        .references
        .first()
        .or(message.in_reply_to.as_ref())
        .and_then(|id| normalize_message_id(id))
        .unwrap_or_else(|| message_id.to_owned())
}

/// Title for a new conversation: the peer's name for chats, the subject for
/// threads.
#[must_use]
pub fn conversation_title(filing: &Filing, message: &IncomingMessage) -> Option<String> {
    match &filing.peer {
        Some(peer) => Some(peer.display_name().to_owned()),
        None => message.subject.clone(),
    }
}

/// The automatic category of a conversation (spec §3.1).
#[must_use]
pub fn auto_category(key: &ConversationKey, stats: &ConversationStats) -> Category {
    match key {
        ConversationKey::Thread { .. } => Category::OtherMail,
        ConversationKey::Direct { .. } => {
            if stats.only_bulk() {
                Category::Newsletter
            } else {
                Category::Chat
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timestamp;
    use crate::model::HeaderFacts;

    fn mailbox(address: &str, name: Option<&str>) -> Mailbox {
        Mailbox::new(
            EmailAddress::parse(address).unwrap(),
            name.map(str::to_owned),
        )
    }

    fn message(from: Mailbox, to: Vec<Mailbox>) -> IncomingMessage {
        IncomingMessage {
            message_id: Some("m1@pulse.example".into()),
            in_reply_to: None,
            references: Vec::new(),
            from,
            to,
            cc: Vec::new(),
            bcc: Vec::new(),
            date: Timestamp::from_millis(0),
            subject: Some("Flat".into()),
            body_text: String::new(),
            quoted_text: None,
            body_html: None,
            html_omitted: false,
            partial: false,
            encryption: None,
            content_digest: None,
            quotable: false,
            headers: HeaderFacts::default(),
            seen: false,
            attachments: Vec::new(),
            location: None,
        }
    }

    fn owner() -> EmailAddress {
        EmailAddress::parse("me@pulse.example").unwrap()
    }

    #[test]
    fn incoming_direct_mail_is_filed_under_the_sender() {
        let msg = message(
            mailbox("anna@pulse.example", Some("Anna")),
            vec![mailbox("me@pulse.example", None)],
        );
        let filing = file_message(&msg, "m1@pulse.example", &owner());
        assert_eq!(filing.direction, Direction::Incoming);
        assert_eq!(filing.kind, MessageKind::Direct);
        assert_eq!(
            filing.key,
            ConversationKey::Direct {
                peer: EmailAddress::parse("anna@pulse.example").unwrap()
            }
        );
        assert_eq!(conversation_title(&filing, &msg).as_deref(), Some("Anna"));
    }

    #[test]
    fn outgoing_direct_mail_is_filed_under_the_recipient() {
        let msg = message(
            mailbox("me@pulse.example", None),
            vec![mailbox("anna@pulse.example", None)],
        );
        let filing = file_message(&msg, "m1@pulse.example", &owner());
        assert_eq!(filing.direction, Direction::Outgoing);
        assert_eq!(
            filing.key,
            ConversationKey::Direct {
                peer: EmailAddress::parse("anna@pulse.example").unwrap()
            }
        );
    }

    #[test]
    fn note_to_self_is_filed_under_the_owner() {
        let msg = message(
            mailbox("me@pulse.example", None),
            vec![mailbox("me@pulse.example", None)],
        );
        let filing = file_message(&msg, "m1@pulse.example", &owner());
        assert_eq!(filing.key, ConversationKey::Direct { peer: owner() });
    }

    #[test]
    fn multi_party_mail_joins_the_thread_root_never_the_subject() {
        let to = vec![
            mailbox("me@pulse.example", None),
            mailbox("marek@pulse.example", None),
        ];
        let mut msg = message(mailbox("anna@pulse.example", None), to);
        let filing = file_message(&msg, "m1@pulse.example", &owner());
        assert_eq!(
            filing.key,
            ConversationKey::Thread {
                root: "m1@pulse.example".into()
            }
        );
        assert_eq!(filing.peer, None);
        assert_eq!(conversation_title(&filing, &msg).as_deref(), Some("Flat"));

        msg.in_reply_to = Some("parent@pulse.example".into());
        assert_eq!(
            file_message(&msg, "m2@pulse.example", &owner()).key,
            ConversationKey::Thread {
                root: "parent@pulse.example".into()
            }
        );

        msg.references = vec!["root@pulse.example".into(), "parent@pulse.example".into()];
        assert_eq!(
            file_message(&msg, "m2@pulse.example", &owner()).key,
            ConversationKey::Thread {
                root: "root@pulse.example".into()
            }
        );
    }

    #[test]
    fn categories_follow_the_spec() {
        let direct = ConversationKey::Direct { peer: owner() };
        let thread = ConversationKey::Thread { root: "r".into() };
        let empty = ConversationStats::default();
        let only_bulk = ConversationStats {
            message_count: 2,
            has_direct: false,
            user_sent: false,
        };
        let replied = ConversationStats {
            message_count: 3,
            has_direct: false,
            user_sent: true,
        };
        let personal = ConversationStats {
            message_count: 1,
            has_direct: true,
            user_sent: false,
        };

        assert_eq!(auto_category(&thread, &personal), Category::OtherMail);
        assert_eq!(
            auto_category(&direct, &empty),
            Category::Chat,
            "start_chat creates an empty chat"
        );
        assert_eq!(auto_category(&direct, &only_bulk), Category::Newsletter);
        assert_eq!(auto_category(&direct, &replied), Category::Chat);
        assert_eq!(auto_category(&direct, &personal), Category::Chat);
    }

    #[test]
    fn thread_root_ignores_angle_brackets() {
        let to = vec![
            mailbox("me@pulse.example", None),
            mailbox("marek@pulse.example", None),
        ];
        let mut msg = message(mailbox("anna@pulse.example", None), to);
        msg.references = vec!["<root@pulse.example>".into()];
        assert_eq!(thread_root(&msg, "m1@pulse.example"), "root@pulse.example");
        msg.references = vec!["<>".into()];
        assert_eq!(thread_root(&msg, "m1@pulse.example"), "m1@pulse.example");
    }

    #[test]
    fn outgoing_direct_and_bulk_use_the_recipient_as_peer() {
        let mut msg = message(
            mailbox("me@pulse.example", None),
            vec![mailbox("anna@pulse.example", Some("Anna"))],
        );
        let filing = file_message(&msg, "m1@pulse.example", &owner());
        assert_eq!(filing.kind, MessageKind::Direct);
        assert_eq!(filing.peer.unwrap().address.as_str(), "anna@pulse.example");

        msg.headers.list_unsubscribe = true;
        let filing = file_message(&msg, "m1@pulse.example", &owner());
        assert_eq!(filing.kind, MessageKind::Bulk);
        assert_eq!(
            filing.key,
            ConversationKey::Direct {
                peer: EmailAddress::parse("anna@pulse.example").unwrap()
            }
        );
    }

    #[test]
    fn outgoing_without_recipients_is_filed_under_the_owner() {
        let msg = message(mailbox("me@pulse.example", None), Vec::new());
        let filing = file_message(&msg, "m1@pulse.example", &owner());
        assert_eq!(filing.direction, Direction::Outgoing);
        assert_eq!(filing.key, ConversationKey::Direct { peer: owner() });
    }
}
