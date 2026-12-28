//! Tests of [`DecryptService`] against the in-memory server and store.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::ports::{AccountRepo, MessageRepo};
use crate::testing::fixtures::OWNER;
use crate::testing::server_fixture::{ServerFixture, with_file};

const CONTENT: &str = "Subject: The plan\r\nAttachment: application/pdf 25 plan.pdf\r\n\r\nAt noon";

fn service(f: &ServerFixture) -> DecryptService {
    DecryptService::new(
        f.store.clone(),
        f.blobs.clone(),
        f.sessions.clone(),
        f.reader.clone(),
        f.events.clone(),
    )
}

/// An encrypted message that came while the keychain refused the key.
async fn locked(f: &ServerFixture) -> MessageId {
    f.keys.enable(f.account.id).await.unwrap();
    let raw = f.encrypted("e1@pulse.example", CONTENT, None).await;
    let at = f.deliver("INBOX", &raw);
    f.secrets.set_denied(true);
    let id = f.store_whole(&raw, &[at]).await;
    f.secrets.set_denied(false);
    assert_eq!(
        f.store.message(id).await.unwrap().encryption,
        Some(Encryption::NoKey)
    );
    id
}

#[tokio::test]
async fn a_locked_message_is_decrypted_later() {
    let f = ServerFixture::new().await;
    let id = locked(&f).await;
    let mut events = f.events.subscribe();

    let now = service(&f).decrypt(id).await.unwrap();

    assert_eq!(now, Some(Encryption::Unsigned));
    let message = f.store.message(id).await.unwrap();
    assert_eq!(message.encryption, Some(Encryption::Unsigned));
    assert_eq!(message.body_text, "At noon");
    assert_eq!(message.subject.as_deref(), Some("The plan"));
    assert_eq!(message.attachments.len(), 1);
    let conversation = message.conversation_id;
    assert_eq!(
        events.try_recv(),
        Some(CoreEvent::MessagesChanged { conversation })
    );
    let account = f.account.id;
    assert_eq!(
        events.try_recv(),
        Some(CoreEvent::ConversationsChanged { account })
    );
}

/// One over the size limit came as a header; decrypting fetches it.
#[tokio::test]
async fn a_message_that_was_not_loaded_is_fetched() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let raw = f.encrypted("e1@pulse.example", CONTENT, None).await;
    let at = f.deliver("INBOX", &raw);
    let id = f.store_partial(&at).await;
    let before = f.store.message(id).await.unwrap();
    assert_eq!(before.encryption, Some(Encryption::NotLoaded));

    service(&f).decrypt(id).await.unwrap();

    let message = f.store.message(id).await.unwrap();
    assert_eq!(message.body_text, "At noon");
    assert!(!message.partial);
}

/// A second click must not fetch it again, nor give its files new ids.
#[tokio::test]
async fn a_message_that_was_read_is_left_alone() {
    let f = ServerFixture::new().await;
    let id = locked(&f).await;
    service(&f).decrypt(id).await.unwrap();
    let (before, runs) = (f.store.message(id).await.unwrap(), f.sessions.runs());

    let again = service(&f).decrypt(id).await.unwrap();

    assert_eq!(again, Some(Encryption::Unsigned));
    assert_eq!(f.sessions.runs(), runs);
    assert_eq!(f.store.message(id).await.unwrap(), before);
}

#[tokio::test]
async fn without_a_key_nothing_is_fetched() {
    let f = ServerFixture::new().await;
    let raw = crate::testing::FakeMimeCodec::encrypted(
        "e1@pulse.example",
        "anna@pulse.example",
        &[],
        "nonsense",
    );
    let id = f.arrive(&raw).await;

    let now = service(&f).decrypt(id).await.unwrap();
    assert_eq!(now, Some(Encryption::NoKey));
    assert_eq!(f.sessions.runs(), 0);
}

#[tokio::test]
async fn an_ordinary_message_has_nothing_to_decrypt() {
    let f = ServerFixture::new().await;
    let id = f.arrive(&with_file("f1@pulse.example", b"%PDF")).await;
    let refused = service(&f).decrypt(id).await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
}

/// Stores `raw` as sync does while the keychain refuses, but with the
/// server holding `instead` in its place.
async fn swapped(f: &ServerFixture, raw: &[u8], instead: &[u8]) -> MessageId {
    let at = f.deliver("INBOX", instead);
    f.secrets.set_denied(true);
    let id = f.store_whole(raw, &[at]).await;
    f.secrets.set_denied(false);
    id
}

/// The stored sender stays: another message's text and signature must not
/// be shown as theirs.
#[tokio::test]
async fn another_message_in_its_place_is_refused() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let raw = f.encrypted("e1@pulse.example", CONTENT, None).await;
    let text = String::from_utf8(raw.clone()).unwrap();
    for (what, with) in [
        ("anna@pulse.example", "mallory@pulse.example"),
        ("e1@pulse.example", "e2@pulse.example"),
        ("Message-ID: <e1@pulse.example>\r\n", ""),
    ] {
        let id = swapped(&f, &raw, text.replacen(what, with, 1).as_bytes()).await;
        let before = f.store.message(id).await.unwrap();

        let refused = service(&f).decrypt(id).await;

        assert!(
            matches!(refused, Err(CoreError::Protocol(_))),
            "{with}: {refused:?}"
        );
        assert_eq!(f.store.message(id).await.unwrap(), before);
        crate::testing::delete_whole(&*f.store, f.account.id, 100)
            .await
            .unwrap();
        f.store.insert_account(&f.account).await.unwrap();
        f.keys.enable(f.account.id).await.unwrap();
    }
}

/// Its made-up id depends on the text, which was hidden so far.
#[tokio::test]
async fn a_message_without_an_id_is_decrypted() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let raw = f.encrypted("e1@pulse.example", CONTENT, None).await;
    let raw = String::from_utf8(raw).unwrap();
    let raw = raw.replace("Message-ID: <e1@pulse.example>\r\n", "");
    let id = swapped(&f, raw.as_bytes(), raw.as_bytes()).await;
    let now = service(&f).decrypt(id).await.unwrap();
    assert_eq!(now, Some(Encryption::Unsigned));
}

/// Its id was taken by other mail, so it is stored under a made-up one.
#[tokio::test]
async fn a_message_whose_id_was_taken_is_decrypted() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let taken = crate::testing::FakeMimeCodec::mail(
        "e1@pulse.example",
        "mallory@pulse.example",
        &[],
        1_000,
    );
    f.arrive(&taken).await;
    let raw = f.encrypted("e1@pulse.example", CONTENT, None).await;

    let id = swapped(&f, &raw, &raw).await;
    let now = service(&f).decrypt(id).await.unwrap();

    assert_eq!(now, Some(Encryption::Unsigned));
}

/// Older databases may have marked a message that is not encrypted: it is
/// mail like any other then.
#[tokio::test]
async fn one_that_is_not_encrypted_after_all_loses_the_mark() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let raw = f.encrypted("e1@pulse.example", CONTENT, None).await;
    let open = with_file("e1@pulse.example", b"%PDF");
    let id = swapped(&f, &raw, &open).await;

    let now = service(&f).decrypt(id).await.unwrap();

    assert_eq!(now, None);
    let message = f.store.message(id).await.unwrap();
    assert_eq!((message.encryption, message.attachments.len()), (None, 1));
}

/// One the parser refuses, or would for its size, is not downloaded again
/// at every click.
#[tokio::test]
async fn a_message_that_can_never_be_read_says_so() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let raw = f.encrypted("e1@pulse.example", CONTENT, None).await;
    let mut large = raw.clone();
    large.resize(MAX_ENCRYPTED_BYTES as usize + 1, b'x');
    let id = swapped(&f, &raw, &large).await;

    let now = service(&f).decrypt(id).await.unwrap();

    assert_eq!(now, Some(Encryption::Damaged));
    let message = f.store.message(id).await.unwrap();
    assert_eq!(message.encryption, Some(Encryption::Damaged));
    assert_eq!(message.subject.as_deref(), Some("..."));
}

/// What is shown came first and stays, so the signature must fit that, not
/// what the server sends along when the user clicks.
#[tokio::test]
async fn a_signature_must_fit_the_message_that_is_shown() {
    let thread = "In-Reply-To: <q1@pulse.example>\r\nReferences: <r1@pulse.example>\r\n";
    let content = format!("To: {OWNER}\r\n{thread}\r\nYes");
    let mallory = "Cc: mallory@evil.example\r\nDate:";
    for (what, with, state) in [
        ("Date: 1000", "Date: 1000", Encryption::Signed),
        ("Date: 1000", "Date: 90000000", Encryption::BadSignature),
        ("Date:", mallory, Encryption::BadSignature),
        ("<q1@", "<q2@", Encryption::BadSignature),
        ("<r1@", "<r2@", Encryption::BadSignature),
    ] {
        let f = ServerFixture::new().await;
        // Later than all of these dates: none is in the future.
        f.clock.set(crate::Timestamp::from_millis(100_000_000));
        f.keys.enable(f.account.id).await.unwrap();
        let mut anna = f.knows_key("anna@pulse.example", false).await;
        anna.bytes.extend_from_slice(b" at 1000");
        let raw = f.encrypted("e1@pulse.example", &content, Some(&anna)).await;
        let real = String::from_utf8(raw).unwrap();
        let real = real.replacen("Date:", &format!("{thread}Date:"), 1);
        let shown = real.replacen(what, with, 1);
        let id = swapped(&f, shown.as_bytes(), real.as_bytes()).await;

        let now = service(&f).decrypt(id).await.unwrap();

        assert_eq!(now, Some(state), "{with}");
        let message = f.store.message(id).await.unwrap();
        assert_eq!(message.may_be_quoted(true), state == Encryption::Signed);
    }
}
