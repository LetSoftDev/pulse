//! Decides a message's [`MessageKind`] from its own headers (spec §3.1).

use super::Parties;
use crate::EmailAddress;
use crate::model::{HeaderFacts, IncomingMessage, MessageKind};

/// Decides the kind of `message` for the user, whose addresses are `own`.
///
/// - A delivery report is never `Bulk`, unless a list sent it: "your message
///   was not delivered" must not hide among newsletters.
/// - `Bulk` if any of these holds: a `List-Id` header, a `List-Unsubscribe`
///   header, `Precedence` of `bulk`, `list` or `junk`, `Auto-Submitted`
///   other than `no` (all case-insensitive), or a no-reply sender. For the
///   sender check, `-`, `_` and `.` are removed from the local part first;
///   it then matches if it starts with `noreply` or `donotreply`, or equals
///   `mailerdaemon` or `postmaster`. So `no-reply@`, `do_not_reply@` and
///   `mailer_daemon@` all count.
/// - `Multi` if more than one participant besides the user appears in
///   From/To/Cc ([`Parties::others`]).
/// - `Direct` otherwise.
///
/// Order matters: bulk signals win over participant counting, so a newsletter
/// sent to many people is still `Bulk` (and lands under its sender).
#[must_use]
pub fn classify_kind(message: &IncomingMessage, own: &[EmailAddress]) -> MessageKind {
    if is_bulk(&message.headers, &message.from.address) {
        MessageKind::Bulk
    } else {
        personal_kind(message.into(), own)
    }
}

/// The kind of a message that is not `Bulk`.
pub(super) fn personal_kind(parties: Parties<'_>, own: &[EmailAddress]) -> MessageKind {
    if parties.others(own).len() > 1 {
        MessageKind::Multi
    } else {
        MessageKind::Direct
    }
}

fn is_bulk(headers: &HeaderFacts, from: &EmailAddress) -> bool {
    if headers.delivery_report && headers.list_id.is_none() {
        return false;
    }
    let precedence_bulk = headers.precedence.as_deref().is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "bulk" | "list" | "junk"
        )
    });
    let auto_submitted = headers
        .auto_submitted
        .as_deref()
        .is_some_and(|value| !value.trim().eq_ignore_ascii_case("no"));
    headers.list_id.is_some()
        || headers.list_unsubscribe
        || precedence_bulk
        || auto_submitted
        || is_no_reply(from)
}

fn is_no_reply(address: &EmailAddress) -> bool {
    let local: String = address
        .local_part()
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | '.'))
        .collect();
    local.starts_with("noreply")
        || local.starts_with("donotreply")
        || local == "mailerdaemon"
        || local == "postmaster"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mailbox;
    use crate::Timestamp;

    fn mailbox(address: &str) -> Mailbox {
        Mailbox::new(EmailAddress::parse(address).unwrap(), None)
    }

    fn message(from: &str, to: &[&str], cc: &[&str]) -> IncomingMessage {
        IncomingMessage {
            message_id: Some("m@pulse.example".into()),
            in_reply_to: None,
            references: Vec::new(),
            from: mailbox(from),
            to: to.iter().map(|a| mailbox(a)).collect(),
            cc: cc.iter().map(|a| mailbox(a)).collect(),
            bcc: Vec::new(),
            date: Timestamp::from_millis(0),
            subject: None,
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
    fn one_other_person_is_direct() {
        let msg = message("anna@pulse.example", &["me@pulse.example"], &[]);
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Direct);
    }

    #[test]
    fn owner_in_cc_does_not_count_as_a_participant() {
        let msg = message(
            "anna@pulse.example",
            &["me@pulse.example"],
            &["ME@pulse.example"],
        );
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Direct);
    }

    #[test]
    fn two_other_people_is_multi() {
        let msg = message(
            "anna@pulse.example",
            &["me@pulse.example"],
            &["marek@pulse.example"],
        );
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Multi);
        let sent = message(
            "me@pulse.example",
            &["anna@pulse.example", "marek@pulse.example"],
            &[],
        );
        assert_eq!(classify_kind(&sent, &[owner()]), MessageKind::Multi);
    }

    #[test]
    fn mail_to_yourself_is_direct() {
        let msg = message("me@pulse.example", &["me@pulse.example"], &[]);
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Direct);
    }

    #[test]
    fn list_and_automated_headers_make_bulk() {
        let mut msg = message("news@shop.example", &["me@pulse.example"], &[]);
        msg.headers.list_id = Some("<news.shop.example>".into());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);

        let mut msg = message("news@shop.example", &["me@pulse.example"], &[]);
        msg.headers.list_unsubscribe = true;
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);

        let mut msg = message("news@shop.example", &["me@pulse.example"], &[]);
        msg.headers.precedence = Some(" Bulk ".into());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);

        let mut msg = message("robot@shop.example", &["me@pulse.example"], &[]);
        msg.headers.auto_submitted = Some("auto-generated".into());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);
    }

    #[test]
    fn a_delivery_report_is_not_bulk() {
        let mut msg = message("mailer-daemon@pulse.example", &["me@pulse.example"], &[]);
        msg.headers.auto_submitted = Some("auto-replied".into());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);
        msg.headers.delivery_report = true;
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Direct);
        msg.headers.list_id = Some("<news.shop.example>".into());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);
    }

    #[test]
    fn auto_submitted_no_is_not_bulk() {
        let mut msg = message("anna@pulse.example", &["me@pulse.example"], &[]);
        msg.headers.auto_submitted = Some("no".into());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Direct);
    }

    #[test]
    fn no_reply_senders_are_bulk() {
        for sender in [
            "noreply@shop.example",
            "no-reply@shop.example",
            "do_not_reply@shop.example",
            "MAILER-DAEMON@shop.example",
        ] {
            let msg = message(sender, &["me@pulse.example"], &[]);
            assert_eq!(
                classify_kind(&msg, &[owner()]),
                MessageKind::Bulk,
                "{sender}"
            );
        }
    }

    #[test]
    fn bulk_wins_over_many_recipients() {
        let mut msg = message(
            "news@shop.example",
            &["me@pulse.example", "a@pulse.example", "b@pulse.example"],
            &[],
        );
        msg.headers.list_id = Some("<news.shop.example>".into());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);
    }

    #[test]
    fn same_person_in_to_and_cc_is_direct() {
        let msg = message(
            "me@pulse.example",
            &["marek@pulse.example"],
            &["marek@pulse.example"],
        );
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Direct);
    }

    #[test]
    fn other_participants_keep_header_order_and_drop_duplicates() {
        let msg = message(
            "anna@pulse.example",
            &["me@pulse.example", "marek@pulse.example"],
            &["ANNA@pulse.example", "zoe@pulse.example"],
        );
        let addresses: Vec<&str> = Parties::from(&msg)
            .others(&[owner()])
            .iter()
            .map(|m| m.address.as_str())
            .collect();
        assert_eq!(
            addresses,
            [
                "anna@pulse.example",
                "marek@pulse.example",
                "zoe@pulse.example"
            ]
        );
    }

    /// RFC 3834 §5: any `Auto-Submitted` value other than `no` marks an
    /// automatic message; an empty value is not `no`, so it counts as bulk.
    #[test]
    fn empty_auto_submitted_value_is_bulk() {
        let mut msg = message("anna@pulse.example", &["me@pulse.example"], &[]);
        msg.headers.auto_submitted = Some(String::new());
        assert_eq!(classify_kind(&msg, &[owner()]), MessageKind::Bulk);
    }
}
