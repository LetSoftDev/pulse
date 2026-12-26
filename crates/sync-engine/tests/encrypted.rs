//! Encrypted mail in the sync worker (ADR 0025): decrypted before it is
//! stored, so the first thing the user sees is the text.

#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::model::{AccountActivity, Encryption, Notice, ProviderKind};
use pulse_core::ports::{KeyRepo, WorkerControl};
use pulse_core::testing::fixtures::OWNER;
use pulse_core::testing::{FakeMimeCodec, FakeOpenPgp};
use support::{Harness, PEER, eventually};

#[tokio::test(start_paused = true)]
async fn an_encrypted_message_arrives_decrypted() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    h.keys.enable(h.account.id).await.unwrap();
    let own = h.store.own_key(h.account.id).await.unwrap().unwrap();
    let sealed = |id: &str, text: &str| {
        let content = format!("Subject: The plan\r\n\r\n{text}");
        let body = FakeOpenPgp::encrypted(&content, &own.public, None);
        FakeMimeCodec::encrypted(id, PEER, &[OWNER], &body)
    };

    h.deliver_raw(
        "INBOX",
        sealed("e1@pulse.example", "At noon"),
        Duration::ZERO,
    );
    eventually("the message stored", || async { h.messages().len() == 1 }).await;

    let message = h.messages().remove(0);
    assert_eq!(message.encryption, Some(Encryption::Unsigned));
    assert_eq!(message.body_text, "At noon");
    assert_eq!(message.subject.as_deref(), Some("The plan"));
    let shown = h.notices.notices();
    let [Notice::NewMessage { text: None, .. }] = &shown[..] else {
        panic!("the notice tells what was encrypted: {shown:?}");
    };

    // Over the limit it comes as a header, and waits for the user.
    let large = "word ".repeat(200);
    h.deliver_raw("INBOX", sealed("e2@pulse.example", &large), Duration::ZERO);
    eventually("the large one stored", || async { h.messages().len() == 2 }).await;
    let messages = h.messages();
    let large = messages
        .iter()
        .find(|message| message.message_id_header == "e2@pulse.example");
    assert_eq!(large.unwrap().encryption, Some(Encryption::NotLoaded));
    workers.shutdown().await;
}
