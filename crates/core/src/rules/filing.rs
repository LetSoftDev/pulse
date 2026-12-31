//! Files a message into a conversation and decides categories (spec §3.1).

use crate::model::{
    Category, ConversationKey, ConversationStats, Direction, IncomingMessage, Message, MessageKind,
};
use crate::rules::kind::personal_kind;
use crate::rules::{Parties, classify_kind, normalize_message_id};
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

/// Files `message` (whose resolved id is `message_id`) for the user, whose
/// addresses are `own`, the account's main one first.
#[must_use]
pub fn file_message(message: &IncomingMessage, message_id: &str, own: &[EmailAddress]) -> Filing {
    let root = thread_root(
        &message.references,
        message.in_reply_to.as_deref(),
        message_id,
    );
    file(message.into(), classify_kind(message, own), root, own)
}

/// Files the stored `message` again after the user's addresses became `own`,
/// and changes what depends on it: whether it was sent or received, and what
/// follows from that. Its conversation is the caller's to change; `None` if
/// it stays in the thread it is in.
///
/// What tells automatic mail apart is not stored, but it does not depend on
/// the user's addresses either: such mail stays what it is. A message still
/// on its way out stays the user's, even if the address it is sent from is
/// not theirs any more.
#[must_use]
pub fn refile(message: &mut Message, own: &[EmailAddress]) -> Option<Filing> {
    let mut own = own.to_vec();
    if message.status.is_unfinished() {
        own.push(message.from.address.clone());
    }
    let parties = Parties::from(&*message);
    let kind = match message.kind {
        MessageKind::Bulk => MessageKind::Bulk,
        MessageKind::Direct | MessageKind::Multi => personal_kind(parties, &own),
    };
    let root = thread_root(
        &message.references,
        message.in_reply_to.as_deref(),
        &message.message_id_header,
    );
    let filing = file(parties, kind, root, &own);
    // Its thread may be named after an id that another message has: then
    // `root` is not the one it was filed with.
    let stays = message.kind == MessageKind::Multi && kind == MessageKind::Multi;
    message.set_filing(&filing);
    (!stays).then_some(filing)
}

fn file(parties: Parties<'_>, kind: MessageKind, root: String, own: &[EmailAddress]) -> Filing {
    let direction = if own.contains(&parties.from.address) {
        Direction::Outgoing
    } else {
        Direction::Incoming
    };
    if kind == MessageKind::Multi {
        return Filing {
            direction,
            kind,
            key: ConversationKey::Thread { root },
            peer: None,
        };
    }
    let peer = match direction {
        Direction::Incoming => parties.from.clone(),
        Direction::Outgoing => match parties.others(own).first() {
            Some(other) => (*other).clone(),
            None => note_to_self(parties.from, own),
        },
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

/// With no other participant (a note to self, or a Bcc-only copy in Sent)
/// the user is the peer: such mail is filed under "Notes to self" on purpose,
/// one chat whichever of their addresses it names.
fn note_to_self(from: &Mailbox, own: &[EmailAddress]) -> Mailbox {
    let main = own.first().unwrap_or(&from.address);
    Mailbox::new(main.clone(), from.name.clone())
}

/// The thread a multi-party message joins: the first `References` id, else
/// `In-Reply-To`, else the message itself. The subject is never used.
fn thread_root(references: &[String], in_reply_to: Option<&str>, message_id: &str) -> String {
    references
        .first()
        .map(String::as_str)
        .or(in_reply_to)
        .and_then(normalize_message_id)
        .unwrap_or_else(|| message_id.to_owned())
}

/// Title for a new conversation: the peer's name for chats, the subject for
/// threads.
#[must_use]
pub fn conversation_title(filing: &Filing, subject: Option<&str>) -> Option<String> {
    match &filing.peer {
        Some(peer) => Some(peer.display_name().to_owned()),
        None => subject.map(str::to_owned),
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
            reaction: None,
            body_html: None,
            html_omitted: false,
            partial: false,
            encryption: None,
            content_digest: None,
            quotable: false,
            headers: HeaderFacts::default(),
            seen: false,
            starred: false,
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
        let filing = file_message(&msg, "m1@pulse.example", &[owner()]);
        assert_eq!(filing.direction, Direction::Incoming);
        assert_eq!(filing.kind, MessageKind::Direct);
        assert_eq!(
            filing.key,
            ConversationKey::Direct {
                peer: EmailAddress::parse("anna@pulse.example").unwrap()
            }
        );
        assert_eq!(
            conversation_title(&filing, msg.subject.as_deref()).as_deref(),
            Some("Anna")
        );
    }

    #[test]
    fn outgoing_direct_mail_is_filed_under_the_recipient() {
        let msg = message(
            mailbox("me@pulse.example", None),
            vec![mailbox("anna@pulse.example", None)],
        );
        let filing = file_message(&msg, "m1@pulse.example", &[owner()]);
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
        let filing = file_message(&msg, "m1@pulse.example", &[owner()]);
        assert_eq!(filing.key, ConversationKey::Direct { peer: owner() });
    }

    #[test]
    fn multi_party_mail_joins_the_thread_root_never_the_subject() {
        let to = vec![
            mailbox("me@pulse.example", None),
            mailbox("marek@pulse.example", None),
        ];
        let mut msg = message(mailbox("anna@pulse.example", None), to);
        let filing = file_message(&msg, "m1@pulse.example", &[owner()]);
        assert_eq!(
            filing.key,
            ConversationKey::Thread {
                root: "m1@pulse.example".into()
            }
        );
        assert_eq!(filing.peer, None);
        assert_eq!(
            conversation_title(&filing, msg.subject.as_deref()).as_deref(),
            Some("Flat")
        );

        msg.in_reply_to = Some("parent@pulse.example".into());
        assert_eq!(
            file_message(&msg, "m2@pulse.example", &[owner()]).key,
            ConversationKey::Thread {
                root: "parent@pulse.example".into()
            }
        );

        msg.references = vec!["root@pulse.example".into(), "parent@pulse.example".into()];
        assert_eq!(
            file_message(&msg, "m2@pulse.example", &[owner()]).key,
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
        assert_eq!(
            file_message(&msg, "m1@pulse.example", &[owner()])
                .key
                .value(),
            "root@pulse.example"
        );
        msg.references = vec!["<>".into()];
        assert_eq!(
            file_message(&msg, "m1@pulse.example", &[owner()])
                .key
                .value(),
            "m1@pulse.example"
        );
    }

    #[test]
    fn outgoing_direct_and_bulk_use_the_recipient_as_peer() {
        let mut msg = message(
            mailbox("me@pulse.example", None),
            vec![mailbox("anna@pulse.example", Some("Anna"))],
        );
        let filing = file_message(&msg, "m1@pulse.example", &[owner()]);
        assert_eq!(filing.kind, MessageKind::Direct);
        assert_eq!(filing.peer.unwrap().address.as_str(), "anna@pulse.example");

        msg.headers.list_unsubscribe = true;
        let filing = file_message(&msg, "m1@pulse.example", &[owner()]);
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
        let filing = file_message(&msg, "m1@pulse.example", &[owner()]);
        assert_eq!(filing.direction, Direction::Outgoing);
        assert_eq!(filing.key, ConversationKey::Direct { peer: owner() });
    }
}
