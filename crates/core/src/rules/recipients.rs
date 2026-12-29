//! Who a message written in a conversation goes to (spec §3.1, §5).

use std::fmt;

use crate::model::{ConversationKey, Message};
use crate::rules::Parties;
use crate::{EmailAddress, Mailbox};

/// `To`, `Cc` and `Bcc` of a message written in a conversation.
///
/// `Debug` shows the counts only.
#[derive(Clone, PartialEq, Eq)]
pub struct Recipients {
    /// `To`.
    pub to: Vec<Mailbox>,
    /// `Cc`.
    pub cc: Vec<Mailbox>,
    /// `Bcc`: the SMTP envelope only, never a header.
    pub bcc: Vec<Mailbox>,
}

impl fmt::Debug for Recipients {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recipients")
            .field("to", &self.to.len())
            .field("cc", &self.cc.len())
            .field("bcc", &self.bcc.len())
            .finish()
    }
}

/// The recipients of a new message in a conversation:
/// - a direct conversation: its peer (`peer_name` from the contact);
/// - a thread: "reply all" to `latest`, its newest message (or the one
///   replied to): its sender in `To` (its `To` when the user sent it),
///   everyone else but the user in `Cc`. Its `Bcc` is never included:
///   the people the user blind-copied must stay hidden.
///
/// `own` are the user's addresses. `bcc` is what they added; themselves,
/// repeats and anyone already in `To` or `Cc` are dropped from it. A message whose only recipients are
/// in `Bcc` is valid.
///
/// `None` for a thread without messages, which cannot happen (a thread is
/// created by its first message).
#[must_use]
pub fn recipients(
    key: &ConversationKey,
    peer_name: Option<&str>,
    latest: Option<&Message>,
    own: &[EmailAddress],
    bcc: &[Mailbox],
) -> Option<Recipients> {
    let (to, cc) = match key {
        ConversationKey::Direct { peer } => (
            vec![Mailbox::new(peer.clone(), peer_name.map(str::to_owned))],
            Vec::new(),
        ),
        ConversationKey::Thread { .. } => {
            let latest = latest?;
            let others = Parties::from(latest).others(own).into_iter().cloned();
            if own.contains(&latest.from.address) {
                others.partition(|m| latest.to.iter().any(|to| to.address == m.address))
            } else {
                others.partition(|m| m.address == latest.from.address)
            }
        }
    };
    let mut blind: Vec<Mailbox> = Vec::new();
    for mailbox in bcc {
        let known = |list: &[Mailbox]| list.iter().any(|m| m.address == mailbox.address);
        if !own.contains(&mailbox.address) && !known(&to) && !known(&cc) && !known(&blind) {
            blind.push(mailbox.clone());
        }
    }
    Some(Recipients { to, cc, bcc: blind })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FiledMessage;
    use crate::testing::fixtures::{OWNER, addr, incoming, mailbox};
    use crate::{AccountId, ConversationId};

    fn stored(from: &str, to: &[&str], cc: &[&str], bcc: &[&str]) -> Message {
        let mut message = incoming("t1@pulse.example", from, to, 1_000);
        message.cc = cc.iter().map(|a| mailbox(a, None)).collect();
        message.bcc = bcc.iter().map(|a| mailbox(a, None)).collect();
        Message::from_filed(
            &FiledMessage::new(&[addr(OWNER)], message),
            AccountId::new(),
            ConversationId::new(),
        )
    }

    fn addresses(list: &[Mailbox]) -> Vec<&str> {
        list.iter().map(|m| m.address.as_str()).collect()
    }

    fn thread() -> ConversationKey {
        ConversationKey::Thread {
            root: "t1@pulse.example".into(),
        }
    }

    #[test]
    fn a_direct_conversation_writes_to_its_peer() {
        let key = ConversationKey::Direct {
            peer: addr("anna@pulse.example"),
        };
        let r = recipients(&key, Some("Anna"), None, &[addr(OWNER)], &[]).unwrap();
        assert_eq!(r.to, vec![mailbox("anna@pulse.example", Some("Anna"))]);
        assert!(r.cc.is_empty() && r.bcc.is_empty());
    }

    #[test]
    fn a_thread_replies_to_all_but_the_owner() {
        let received = stored(
            "anna@pulse.example",
            &[OWNER, "ben@pulse.example"],
            &["cleo@pulse.example"],
            &[],
        );
        let r = recipients(&thread(), None, Some(&received), &[addr(OWNER)], &[]).unwrap();
        assert_eq!(addresses(&r.to), ["anna@pulse.example"]);
        assert_eq!(
            addresses(&r.cc),
            ["ben@pulse.example", "cleo@pulse.example"]
        );

        let sent = stored(
            OWNER,
            &["anna@pulse.example", "ben@pulse.example"],
            &["cleo@pulse.example"],
            &[],
        );
        let r = recipients(&thread(), None, Some(&sent), &[addr(OWNER)], &[]).unwrap();
        assert_eq!(
            addresses(&r.to),
            ["anna@pulse.example", "ben@pulse.example"]
        );
        assert_eq!(addresses(&r.cc), ["cleo@pulse.example"]);
        assert_eq!(recipients(&thread(), None, None, &[addr(OWNER)], &[]), None);
    }

    #[test]
    fn reply_all_never_reveals_who_was_blind_copied() {
        let sent = stored(OWNER, &["anna@pulse.example"], &[], &["dana@pulse.example"]);
        let r = recipients(&thread(), None, Some(&sent), &[addr(OWNER)], &[]).unwrap();
        assert_eq!(addresses(&r.to), ["anna@pulse.example"]);
        assert!(r.cc.is_empty() && r.bcc.is_empty(), "{r:?}");
    }

    #[test]
    fn added_bcc_drops_the_owner_repeats_and_visible_recipients() {
        let key = ConversationKey::Direct {
            peer: addr("anna@pulse.example"),
        };
        let bcc = [
            mailbox("dana@pulse.example", None),
            mailbox("anna@pulse.example", None),
            mailbox(OWNER, None),
            mailbox("dana@pulse.example", Some("Dana")),
        ];
        let r = recipients(&key, None, None, &[addr(OWNER)], &bcc).unwrap();
        assert_eq!(addresses(&r.bcc), ["dana@pulse.example"]);
    }

    #[test]
    fn a_thread_whose_newest_message_was_bcc_only_gives_a_bcc_only_reply() {
        let blind = stored(OWNER, &[], &[], &["dana@pulse.example"]);
        let bcc = [mailbox("dana@pulse.example", None)];
        let r = recipients(&thread(), None, Some(&blind), &[addr(OWNER)], &bcc).unwrap();
        assert!(r.to.is_empty() && r.cc.is_empty());
        assert_eq!(addresses(&r.bcc), ["dana@pulse.example"]);
    }

    #[test]
    fn debug_shows_counts_only() {
        let key = ConversationKey::Direct {
            peer: addr("anna@pulse.example"),
        };
        let r = recipients(&key, Some("Anna"), None, &[addr(OWNER)], &[]).unwrap();
        assert!(!format!("{r:?}").contains("anna"));
    }
}
