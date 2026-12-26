//! Encrypted mail in the sync worker (ADR 0025): decrypted before it is
//! stored, so the first thing the user sees is the text.

#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::model::{
    AccountActivity, Encryption, KeyDecision, Notice, OutboxState, PeerKey, ProviderKind,
};
use pulse_core::ports::{KeyRepo, OutboxRepo, WorkerControl};
use pulse_core::testing::fixtures::{OWNER, addr};
use pulse_core::testing::{FakeMimeCodec, FakeOpenPgp};
use support::{Harness, PEER, eventually, run_for};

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

/// It was encrypted when it was written; at its time Anna has another key.
#[tokio::test(start_paused = true)]
async fn a_message_for_a_key_that_changed_waits_for_the_user() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    h.keys.enable(h.account.id).await.unwrap();
    let now = h.ctx.clock.now();
    let first = FakeOpenPgp::key_of(PEER, 1);
    let mut anna = PeerKey::first(h.account.id, addr(PEER), first, (now, now));
    h.store.save_peer_key(&anna).await.unwrap();
    let send = h.send_service(workers.clone());
    let mut ids = Vec::new();
    for (encrypted, minutes) in [(true, 60), (true, 120), (false, 120)] {
        let mut request = Harness::request(h.chat().await, "At noon");
        request.encrypted = encrypted;
        request.send_at = Some(now.plus(Duration::from_secs(minutes * 60)));
        ids.push(send.send(request).await.unwrap());
        send.set_lock(h.chat().await, pulse_core::model::Lock::Open)
            .await
            .unwrap();
    }
    run_for(Duration::from_secs(61 * 60)).await;
    assert_eq!(h.server.sent().len(), 1, "the key is still right");

    let second = FakeOpenPgp::key_of(PEER, 2);
    anna.offered = vec![second.clone()];
    assert!(anna.decide(&KeyDecision::Accept(second.fingerprint), h.ctx.clock.now()));
    h.store.save_peer_key(&anna).await.unwrap();
    run_for(Duration::from_secs(60 * 60)).await;

    assert_eq!(h.server.sent().len(), 2, "the one in the clear");
    let stopped = h.store.outbox_job(ids[1]).await.unwrap();
    assert_eq!(stopped.state, OutboxState::Failed);
    assert!(stopped.was_stopped_for_key() && !stopped.has_missed_its_time());
    let told = h.notices.notices();
    assert!(
        matches!(&told[..], [Notice::SendProblem { .. }]),
        "{told:?}"
    );
    workers.shutdown().await;
}
