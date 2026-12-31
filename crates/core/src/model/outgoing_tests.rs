//! Tests of what a message being sent carries.

use super::*;
use crate::model::FiledMessage;
use crate::testing::fixtures::{OWNER, addr, incoming, mailbox};
use crate::{AccountId, ConversationId};

fn original() -> Message {
    stored(Some("parent@pulse.example"))
}

/// A message from Anna inside a thread, with the given Message-ID.
fn stored(message_id: Option<&str>) -> Message {
    let mut incoming = incoming(
        "parent@pulse.example",
        "anna@pulse.example",
        &[OWNER],
        1_000,
    );
    incoming.message_id = message_id.map(str::to_owned);
    incoming.subject = Some("Budget for Anna".into());
    incoming.body_text = "secret numbers".into();
    incoming.references = vec!["root@pulse.example".into()];
    let filed = FiledMessage::new(&[addr(OWNER)], incoming);
    Message::from_filed(&filed, AccountId::new(), ConversationId::new())
}

#[test]
fn reply_threads_under_the_original() {
    let Composition::Reply {
        in_reply_to,
        references,
        original,
    } = Composition::reply_to(&original(), false)
    else {
        panic!("not a reply");
    };
    assert_eq!(in_reply_to.as_deref(), Some("parent@pulse.example"));
    assert_eq!(references, ["root@pulse.example", "parent@pulse.example"]);
    assert_eq!(original.unwrap().body_text, "secret numbers");
}

/// What was encrypted must not get into mail that is not.
#[test]
fn a_reply_does_not_quote_an_encrypted_message() {
    let mut message = original();
    message.encryption = Some(crate::model::Encryption::Signed);
    message.quotable = true;
    let Composition::Reply {
        in_reply_to,
        original,
        ..
    } = Composition::reply_to(&message, false)
    else {
        panic!("not a reply");
    };
    assert_eq!(in_reply_to.as_deref(), Some("parent@pulse.example"));
    assert!(original.is_none());
    let reply = Composition::reply_to(&message, true);
    let Composition::Reply { original, .. } = reply else {
        panic!("not a reply");
    };
    assert!(original.is_some(), "it is encrypted again");
}

/// Everything the mail servers must not see is left out.
#[test]
fn an_envelope_keeps_the_place_and_hides_the_rest() {
    let message = OutgoingMessage {
        reaction: None,
        message_id: "new@pulse.example".into(),
        from: mailbox(OWNER, None),
        to: vec![mailbox("anna@pulse.example", Some("Anna"))],
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(5),
        subject: Some("Budget".into()),
        body_text: "my reply".into(),
        composition: Composition::reply_to(&original(), true),
        attachments: vec![OutgoingAttachment {
            file_name: "salary.pdf".into(),
            mime_type: "application/pdf".into(),
            content: vec![1],
        }],
        key: Some(b"key".to_vec()),
        signature: None,
    };
    let expected = OutgoingMessage {
        subject: Some("[...]".into()),
        body_text: String::new(),
        composition: Composition::Reply {
            in_reply_to: Some("parent@pulse.example".into()),
            references: vec!["root@pulse.example".into(), "parent@pulse.example".into()],
            original: None,
        },
        attachments: Vec::new(),
        ..message.clone()
    };
    assert!(message.envelope() == expected);
    let forward = OutgoingMessage {
        composition: Composition::forward(&original()),
        subject: None,
        ..message
    };
    assert!(forward.envelope().composition == Composition::New);
    assert_eq!(forward.envelope().subject, None);
}

#[test]
fn a_reply_never_names_the_local_fallback_id() {
    let original = stored(None);
    assert!(is_fallback_message_id(&original.message_id_header));
    let Composition::Reply {
        in_reply_to,
        references,
        ..
    } = Composition::reply_to(&original, false)
    else {
        panic!("not a reply");
    };
    assert_eq!(in_reply_to, None);
    assert_eq!(references, ["root@pulse.example"]);
}

#[test]
fn a_forward_carries_the_quoted_text_and_a_reply_does_not() {
    let mut message = original();
    message.body_text = "Agreed, see below.\n".into();
    message.quoted_text = Some("> The figures".into());
    let Composition::Forward { original } = Composition::forward(&message) else {
        panic!("not a forward");
    };
    assert_eq!(original.body_text, "Agreed, see below.\n\n> The figures");
    let Composition::Reply { original, .. } = Composition::reply_to(&message, false) else {
        panic!("not a reply");
    };
    assert_eq!(original.unwrap().body_text, "Agreed, see below.\n");
}

#[test]
fn debug_hides_people_text_and_file_names() {
    let message = OutgoingMessage {
        reaction: None,
        message_id: "new@pulse.example".into(),
        from: mailbox(OWNER, None),
        to: vec![mailbox("anna@pulse.example", Some("Anna"))],
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(5),
        subject: Some("Re: Budget for Anna".into()),
        body_text: "my reply".into(),
        composition: Composition::reply_to(&original(), false),
        attachments: vec![OutgoingAttachment {
            file_name: "anna-salary.pdf".into(),
            mime_type: "application/pdf".into(),
            content: vec![1, 2, 3],
        }],
        key: Some(b"anna's key".to_vec()),
        signature: Some("a secret signature".into()),
    };
    let debug = format!("{message:?}");
    for secret in ["anna", "Anna", "Budget", "reply", "secret", "new@", "me@"] {
        assert!(!debug.contains(secret), "{secret} in {debug}");
    }
    assert!(debug.contains("Reply"), "{debug}");
    let attachment = format!("{:?}", message.attachments[0]);
    assert!(!attachment.contains("anna"), "{attachment}");
    assert!(attachment.contains("application/pdf"), "{attachment}");
    assert_eq!(
        format!("{:?}", Composition::forward(&original())),
        "Forward"
    );
    let quoted = format!("{:?}", OriginalMessage::from_message(&original()));
    assert!(
        !quoted.contains("anna") && !quoted.contains("secret"),
        "{quoted}"
    );
}

/// The emoji in its place in the thread, with the first line of the message
/// it is on, if that may be repeated: no signature, no quote.
#[test]
fn a_reaction_repeats_a_line_at_most() {
    let reply = OutgoingMessage {
        reaction: None,
        message_id: "new@pulse.example".into(),
        from: mailbox(OWNER, None),
        to: vec![mailbox("anna@pulse.example", None)],
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(5),
        subject: Some("Re: Budget".into()),
        body_text: "typed".into(),
        composition: Composition::reply_to(&original(), false),
        attachments: Vec::new(),
        key: None,
        signature: Some("Regards".into()),
    };
    let reaction = Reaction::parse("👍").unwrap();
    let mail = reply.clone().into_reaction(reaction.clone());
    assert_eq!(mail.body_text, "👍");
    let sent = mail.reaction.as_ref().unwrap();
    assert_eq!(sent.reaction, reaction);
    assert_eq!(sent.on, "secret numbers");
    assert_eq!(mail.signature, None);
    let Composition::Reply {
        in_reply_to,
        original,
        ..
    } = &mail.composition
    else {
        panic!("not a reply");
    };
    assert!(in_reply_to.is_some() && original.is_none());
    assert!(mail.envelope().reaction.is_none(), "not on the outside");

    let mut encrypted = self::original();
    encrypted.encryption = Some(crate::model::Encryption::Signed);
    let reply = OutgoingMessage {
        composition: Composition::reply_to(&encrypted, false),
        ..reply
    };
    assert_eq!(reply.into_reaction(reaction).reaction.unwrap().on, "");
}
