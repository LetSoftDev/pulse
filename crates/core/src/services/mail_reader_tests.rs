//! Tests of [`MailReader`] over the fakes.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::model::SentKey;
use crate::ports::KeyRepo;
use crate::testing::fixtures::{OWNER, addr};
use crate::testing::server_fixture::ServerFixture;
use crate::testing::{FakeMimeCodec, FakeOpenPgp};

const ANNA: &str = "anna@pulse.example";
const AT: Timestamp = Timestamp::from_millis(1);

async fn enabled() -> ServerFixture {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    f
}

async fn read(f: &ServerFixture, raw: Vec<u8>) -> IncomingMessage {
    f.reader.read(&f.account, raw, AT).await.unwrap()
}

/// The hidden subject, the text and the files are read as of any mail.
#[tokio::test]
async fn an_encrypted_message_is_read_like_any_other() {
    let f = enabled().await;
    let content = "Subject: The plan\r\nAttachment: application/pdf 25 plan.pdf\r\n\r\nAt noon";
    let raw = f.encrypted("e1@pulse.example", content, None).await;

    let message = read(&f, raw).await;

    assert_eq!(message.encryption, Some(Encryption::Unsigned));
    assert_eq!(message.subject.as_deref(), Some("The plan"));
    assert_eq!(message.body_text, "At noon");
    assert_eq!(message.attachments.len(), 1);
    assert_eq!(message.from.address, addr(ANNA), "from the envelope");
    assert_eq!(message.message_id.as_deref(), Some("e1@pulse.example"));
}

#[tokio::test]
async fn a_signature_is_checked_against_the_known_key() {
    let f = enabled().await;
    let (anna, other) = (FakeOpenPgp::key_of(ANNA, 1), FakeOpenPgp::key_of(ANNA, 2));
    let signed = f.encrypted("e1@pulse.example", "\r\nHi", Some(&anna)).await;
    let before = read(&f, signed.clone()).await;
    assert_eq!(before.encryption, Some(Encryption::UnknownSigner));

    let sent = SentKey {
        key: anna.bytes,
        asks: false,
    };
    let now = f.clock.now();
    let learned = f.keys.learn(&f.account, &addr(ANNA), &sent, now).await;
    learned.unwrap();

    let after = read(&f, signed).await;
    assert_eq!(after.encryption, Some(Encryption::Signed));
    let forged = f
        .encrypted("e2@pulse.example", "\r\nHi", Some(&other))
        .await;
    let forged = read(&f, forged).await;
    assert_eq!(forged.encryption, Some(Encryption::UnknownSigner));
}

/// The key a message brings checks that very message: the first one of a
/// sender counts as signed with the key known from then on.
#[tokio::test]
async fn a_key_is_learned_from_mail_only_with_encryption_on() {
    let raw = |id: &str| {
        let key = String::from_utf8(FakeOpenPgp::key_of(ANNA, 1).bytes).unwrap();
        format!("From: {ANNA}\r\nTo: {OWNER}\r\nMessage-ID: <{id}>\r\nAutocrypt: {key}\r\n\r\nHi")
            .into_bytes()
    };
    let f = ServerFixture::new().await;
    read(&f, raw("p1@pulse.example")).await;
    assert_eq!(
        f.store.peer_key(f.account.id, &addr(ANNA)).await.unwrap(),
        None
    );

    f.keys.enable(f.account.id).await.unwrap();
    let message = read(&f, raw("p2@pulse.example")).await;

    assert_eq!(message.encryption, None);
    let known = f.store.peer_key(f.account.id, &addr(ANNA)).await.unwrap();
    assert_eq!(known.unwrap().public, FakeOpenPgp::key_of(ANNA, 1));
}

/// What cannot be read keeps its envelope, so the user sees who wrote.
#[tokio::test]
async fn a_message_that_cannot_be_read_says_why() {
    let f = enabled().await;
    let stranger = FakeOpenPgp::key_of("ben@pulse.example", 1);
    let for_other = FakeOpenPgp::encrypted("\r\nHi", &stranger, None);
    let own = f.store.own_key(f.account.id).await.unwrap().unwrap();
    let twice = FakeOpenPgp::encrypted("Encrypted: yes\r\n\r\nHi", &own.public, None);
    for (body, why) in [
        (for_other.as_str(), Encryption::NoKey),
        ("nonsense", Encryption::Damaged),
        (twice.as_str(), Encryption::Damaged),
    ] {
        let raw = FakeMimeCodec::encrypted("e1@pulse.example", ANNA, &[OWNER], body);
        let message = read(&f, raw).await;
        assert_eq!(message.encryption, Some(why));
        assert_eq!(message.body_text, "");
        assert_eq!(message.from.address, addr(ANNA));
    }
}

#[tokio::test]
async fn without_a_key_nothing_is_opened() {
    let f = ServerFixture::new().await;
    let raw = FakeMimeCodec::encrypted("e1@pulse.example", ANNA, &[OWNER], "nonsense");
    let message = read(&f, raw).await;
    assert_eq!(message.encryption, Some(Encryption::NoKey));
}

/// Mail must keep coming when macOS refuses the key.
#[tokio::test]
async fn a_keychain_that_refuses_does_not_hold_up_mail() {
    let f = enabled().await;
    let raw = f.encrypted("e1@pulse.example", "\r\nHi", None).await;
    f.secrets.set_denied(true);
    let message = read(&f, raw).await;
    assert_eq!(message.encryption, Some(Encryption::NoKey));
}
