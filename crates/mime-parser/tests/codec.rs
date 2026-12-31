//! `MailCodec` through the core port, as the sync engine and the outbox
//! use it.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use pulse_core::model::{Composition, OutgoingMessage};
use pulse_core::ports::MimeCodec;
use pulse_core::testing::fixtures::{OWNER, mailbox};
use pulse_core::{CoreError, Timestamp};
use pulse_mime::MailCodec;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[tokio::test]
async fn the_port_parses_builds_and_maps_errors() {
    let codec: &dyn MimeCodec = &MailCodec;
    let message = OutgoingMessage {
        reaction: None,
        message_id: "port-1@pulse.example".into(),
        from: mailbox(OWNER, None),
        to: vec![mailbox("anna@pulse.example", None)],
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(0),
        subject: None,
        body_text: "Hi".into(),
        composition: Composition::New,
        attachments: Vec::new(),
        key: None,
        signature: None,
    };
    let raw = codec.build(message).await.unwrap();
    let parsed = codec
        .parse(raw.clone(), Timestamp::from_millis(0))
        .await
        .unwrap();
    assert_eq!(parsed.body_text, "Hi");

    assert!(matches!(
        codec
            .parse(fixture("no_sender.eml"), Timestamp::from_millis(0))
            .await,
        Err(CoreError::Protocol(_))
    ));
    assert!(matches!(
        codec.attachment_content(raw, "5".into()).await,
        Err(CoreError::NotFound(_))
    ));
}
