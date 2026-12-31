//! Forwarding a message with a file, end to end through `PulseRuntime`
//! against GreenMail: the file is downloaded from the server and arrives
//! under the forwarded text. Run with `cargo xtask test-integration`.
//!
//! Other tests use the same GreenMail users, so this one finds its
//! messages by a token in the text.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::services::SendRequest;
use pulse_core::{ConversationId, MessageId};
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::env;

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

const FILE: &[u8] = b"quarter,total\r\n3,42\r\n";

fn request(chat: ConversationId, text: String) -> SendRequest {
    SendRequest {
        conversation: chat,
        body_text: text,
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    }
}

fn forward(chat: ConversationId, text: String, original: MessageId) -> SendRequest {
    SendRequest {
        forward_of: Some(original),
        encrypted: false,
        reveals_encrypted: false,
        ..request(chat, text)
    }
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn a_forward_arrives_with_the_originals_text_and_file() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent", "CREATE Trash"]);
    let dir = tempfile::tempdir().unwrap();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let (original, comment) = (format!("original{nanos}"), format!("comment{nanos}"));

    let runtime = machine.start(dir.path());
    let (pulse, handle) = (runtime.pulse(), runtime.handle());
    let add = |address, name, password| {
        let account = greenmail_account(address, name, password, &host);
        handle.block_on(pulse.add_account(account)).unwrap()
    };
    let anna = add(ANNA, "Anna", "anna-pw");
    let ben = add(BEN, "Ben", "ben-pw");
    wait_for("both accounts idle", || all_idle(&runtime, &[anna, ben]));

    handle.block_on(async {
        let chat = pulse.start_chat(anna, BEN.into(), None).await.unwrap();
        let file = pulse
            .attach_file("figures.csv".into(), "text/csv".into(), FILE.to_vec())
            .await
            .unwrap();
        let mut message = request(chat, original.clone());
        message.attachments = vec![file];
        pulse.send_message(message).await.unwrap();
    });
    wait_for("Ben has the original", || {
        tagged(&runtime, ben, ANNA, &original).len() == 1
    });
    let received = tagged(&runtime, ben, ANNA, &original).remove(0);

    handle.block_on(async {
        let chat = pulse.start_chat(ben, ANNA.into(), None).await.unwrap();
        let message = forward(chat, comment.clone(), received.message.id);
        pulse.send_message(message).await.unwrap();
    });
    wait_for("Anna has the forward", || {
        tagged(&runtime, anna, BEN, &comment).len() == 1
    });

    let forwarded = tagged(&runtime, anna, BEN, &comment).remove(0).message;
    assert!(forwarded.body_text.contains(&original), "the original text");
    assert_eq!(forwarded.attachments.len(), 1);
    assert_eq!(forwarded.attachments[0].meta.file_name, "figures.csv");
    let content = pulse.attachment_content(forwarded.attachments[0].id);
    assert_eq!(handle.block_on(content).unwrap(), FILE);
    drop(pulse);
    runtime.shutdown();
}
