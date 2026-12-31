//! One person with two addresses (ADR 0036) end to end through
//! `PulseRuntime` against GreenMail. Run with `cargo xtask test-integration`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::EmailAddress;
use pulse_core::services::SendRequest;
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::{env, raw_imap};

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// Anna's other address. GreenMail has no such user: her mail from it is put
/// into Ben's mailbox.
const HOME: &str = "anna@home.example";

/// Ben joins Anna's two addresses. Mail that comes later from either is in the
/// one chat, an answer reaches the address that wrote last, and separating
/// gives each its own chat again.
#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn mail_from_both_addresses_is_one_chat_until_they_are_separated() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent"]);
    let dir = tempfile::tempdir().unwrap();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let nanos = nanos.as_nanos();
    let runtime = machine.start(dir.path());
    let (pulse, handle) = (runtime.pulse(), runtime.handle());
    let arrives = |from: &str, token: &str| {
        let mail = format!(
            "From: {from}\r\nTo: {BEN}\r\nSubject: Hello\r\nMessage-ID: <{token}@pulse.example>\r\n\
             MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\n{token}\r\n"
        );
        let append = format!("APPEND INBOX {{{}}}\r\n{mail}", mail.len());
        let answer = handle.block_on(raw_imap(&host, BEN, "ben-pw", &[&append]));
        assert!(answer.contains("t1 OK"), "{answer}");
    };
    let (work, home) = (format!("work{nanos}"), format!("home{nanos}"));
    arrives(ANNA, &work);
    arrives(HOME, &home);
    let account = greenmail_account(BEN, "Ben", "ben-pw", &host);
    let ben = handle.block_on(pulse.add_account(account)).unwrap();
    wait_for("the account idle", || all_idle(&runtime, &[ben]));
    let has = |peer: &str, token: &str| tagged(&runtime, ben, peer, token).len() == 1;
    wait_for("both messages", || has(ANNA, &work) && has(HOME, &home));
    assert!(!has(ANNA, &home));

    let address = |address: &str| EmailAddress::parse(address).unwrap();
    handle
        .block_on(pulse.join_addresses(address(ANNA), address(HOME)))
        .unwrap();
    assert!(has(ANNA, &home) && has(HOME, &work), "one chat");
    let (later, last) = (format!("later{nanos}"), format!("last{nanos}"));
    arrives(HOME, &later);
    wait_for("mail from home in it", || has(ANNA, &later));
    arrives(ANNA, &last);
    wait_for("mail from work in it", || has(HOME, &last));

    let chat = handle.block_on(pulse.start_chat(ben, HOME.into(), None));
    let chat = chat.unwrap();
    let answer = format!("answer{nanos}");
    let request = SendRequest {
        conversation: chat,
        body_text: answer.clone(),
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
    };
    handle.block_on(pulse.send_message(request)).unwrap();
    let search = format!("UID SEARCH TEXT {answer}");
    wait_for("Anna has the answer", || {
        let commands = ["SELECT INBOX", search.as_str()];
        let found = handle.block_on(raw_imap(&host, ANNA, "anna-pw", &commands));
        found.lines().any(|line| {
            let uids = line.strip_prefix("* SEARCH").unwrap_or_default();
            !uids.trim().is_empty()
        })
    });

    handle
        .block_on(pulse.separate_address(address(HOME)))
        .unwrap();
    assert!(has(HOME, &home) && has(HOME, &later) && !has(HOME, &last));
    assert!(has(ANNA, &work) && has(ANNA, &last) && has(ANNA, &answer));
    assert!(!has(ANNA, &later));
    drop(pulse);
    runtime.shutdown();
}
