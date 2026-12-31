//! Reactions (ADR 0038) end to end through `PulseRuntime` against
//! GreenMail. Run with `cargo xtask test-integration`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::services::SendRequest;
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::{env, raw_imap};

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// Ben puts an emoji on what Anna wrote, and Anna's answer to his message is
/// one as Gmail writes it. Both stand on the messages, for both of them, and
/// the copy in *Sent* adds nothing.
#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn an_emoji_stands_on_the_message_for_both_sides() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent"]);
    let dir = tempfile::tempdir().unwrap();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let (question, answer) = (
        format!("question{}", nanos.as_nanos()),
        format!("answer{}", nanos.as_nanos()),
    );
    let runtime = machine.start(dir.path());
    let (pulse, handle) = (runtime.pulse(), runtime.handle());
    let add = |address, name, password| {
        let account = greenmail_account(address, name, password, &host);
        handle.block_on(pulse.add_account(account)).unwrap()
    };
    let (anna, ben) = (add(ANNA, "Anna", "anna-pw"), add(BEN, "Ben", "ben-pw"));
    wait_for("both accounts idle", || all_idle(&runtime, &[anna, ben]));
    let write = |account, to: &str, text: &str| {
        let chat = handle.block_on(pulse.start_chat(account, to.into(), None));
        let request = SendRequest {
            conversation: chat.unwrap(),
            body_text: text.to_owned(),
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
            unsigned: true,
        };
        handle.block_on(pulse.send_message(request)).unwrap();
    };
    // Whose emoji are on the message with `token`: the user's own, or not.
    let put = |account, peer: &str, token: &str| -> Vec<(String, bool)> {
        let found = tagged(&runtime, account, peer, token);
        let on_them = found.into_iter().flat_map(|view| view.reactions);
        on_them.map(|put| (put.emoji, put.own)).collect()
    };

    write(anna, BEN, &question);
    wait_for("Ben has the question", || {
        tagged(&runtime, ben, ANNA, &question).len() == 1
    });
    let asked = tagged(&runtime, ben, ANNA, &question).remove(0);
    assert!(asked.can_react);
    handle
        .block_on(pulse.react(asked.message.id, "👍".into()))
        .unwrap();
    let thumb = |own| [("👍".to_owned(), own)];
    wait_for("Anna sees it on her question", || {
        put(anna, BEN, &question) == thumb(false)
    });
    wait_for("it is sent", || {
        let mut own = tagged(&runtime, ben, ANNA, &question).remove(0).reactions;
        own.len() == 1 && own.remove(0).outbox.is_none()
    });
    assert_eq!(put(ben, ANNA, &question), thumb(true));

    write(ben, ANNA, &answer);
    wait_for("Anna has the answer", || {
        tagged(&runtime, anna, BEN, &answer).len() == 1
    });
    let answered = tagged(&runtime, anna, BEN, &answer).remove(0).message;
    let mail = format!(
        "From: {ANNA}\r\nTo: {BEN}\r\nSubject: Re: Hello\r\n\
         Message-ID: <r{answer}@mail.gmail.example>\r\nIn-Reply-To: <{}>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nAnna reacted via Gmail\r\n\
         --b\r\nContent-Type: text/vnd.google.email-reaction+json; charset=utf-8\r\n\r\n\
         {{\"version\":1,\"emoji\":\"\\ud83c\\udf89\"}}\r\n\
         --b\r\nContent-Type: text/html\r\n\r\n<p>Anna reacted via Gmail</p>\r\n--b--\r\n",
        answered.message_id_header
    );
    let append = format!("APPEND INBOX {{{}}}\r\n{mail}", mail.len());
    let kept = handle.block_on(raw_imap(&host, BEN, "ben-pw", &[&append]));
    assert!(kept.contains("t1 OK"), "{kept}");
    wait_for("Ben sees it on the answer", || {
        put(ben, ANNA, &answer) == [("🎉".to_owned(), false)]
    });
    assert!(tagged(&runtime, ben, ANNA, "reacted via Gmail").is_empty());
    drop(pulse);
    runtime.shutdown();
}
