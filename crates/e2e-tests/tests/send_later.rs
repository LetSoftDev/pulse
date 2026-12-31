//! *Send later* (ADR 0022) end to end through `PulseRuntime` against
//! GreenMail: nothing leaves before the chosen time, and the recipient
//! gets the message dated at it. Run with `cargo xtask test-integration`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pulse_core::Timestamp;
use pulse_core::services::SendRequest;
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::env;

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// Long enough to see that the message waits.
const AHEAD: Duration = Duration::from_secs(8);

fn now() -> Timestamp {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    Timestamp::from_millis(i64::try_from(now.as_millis()).unwrap())
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn a_message_for_later_arrives_at_its_time_and_dated_so() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent"]);
    let dir = tempfile::tempdir().unwrap();
    let runtime = machine.start(dir.path());
    let (pulse, handle) = (runtime.pulse(), runtime.handle());
    let add = |address, name, password| {
        let account = greenmail_account(address, name, password, &host);
        handle.block_on(pulse.add_account(account)).unwrap()
    };
    let anna = add(ANNA, "Anna", "anna-pw");
    let ben = add(BEN, "Ben", "ben-pw");
    wait_for("both accounts idle", || all_idle(&runtime, &[anna, ben]));
    let chat = pulse.start_chat(anna, BEN.into(), Some("Ben".into()));
    let chat = handle.block_on(chat).unwrap();

    let at = now().plus(AHEAD);
    let token = format!("later{}", at.as_millis());
    let request = SendRequest {
        conversation: chat,
        body_text: format!("{token} good morning"),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: Some(at),
        from: None,
        to: None,
        unsigned: false,
    };
    handle.block_on(pulse.send_message(request)).unwrap();
    let written = tagged(&runtime, anna, BEN, &token).remove(0);
    assert!(written.message.date < at);
    assert_eq!(written.outbox.unwrap().send_at, Some(at));

    wait_for("Ben has it", || {
        let arrived = !tagged(&runtime, ben, ANNA, &token).is_empty();
        assert!(!arrived || now() >= at, "it left before its time");
        arrived
    });
    let seconds = |date: Timestamp| date.as_millis().div_euclid(1_000);
    let received = tagged(&runtime, ben, ANNA, &token).remove(0);
    assert_eq!(seconds(received.message.date), seconds(at));
    wait_for("Anna's job done", || {
        tagged(&runtime, anna, BEN, &token)[0].outbox.is_none()
    });
    let sent = tagged(&runtime, anna, BEN, &token);
    assert_eq!(sent.len(), 1, "the copy in Sent is the same message");
    assert_eq!(sent[0].message.date, at);
}
