//! Pulse end to end through `PulseRuntime` and the facade, against
//! GreenMail, with every real adapter but the keychain, the browser and
//! the system notifications. Run with `cargo xtask test-integration`.
//!
//! Anna and Ben are two accounts of one Pulse. Anna writes to Ben; Ben's
//! sync stores the message once and notifies, Anna's copy becomes `Sent`,
//! and a restart on the same data directory keeps both, once.
//!
//! Other tests use the same GreenMail users, so this one finds its
//! message by a token in the text rather than counting the mailbox.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pulse_core::AccountId;
use pulse_core::events::{CoreEvent, EventStream};
use pulse_core::model::{MessageStatus, Notice};
use pulse_core::services::SendRequest;
use pulse_runtime::PulseRuntime;
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::env;

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// Waits until every account finished a sync pass reported on `events`.
fn wait_for_passes(runtime: &PulseRuntime, events: &mut EventStream, accounts: &[AccountId]) {
    let mut left = accounts.to_vec();
    let waiting = async {
        while !left.is_empty() {
            match events.recv().await {
                Some(CoreEvent::SyncProgress { account }) => left.retain(|a| *a != account),
                Some(CoreEvent::Resynced) => left.clear(),
                Some(_) => {}
                None => panic!("the event bus closed"),
            }
        }
    };
    runtime
        .handle()
        .block_on(async { tokio::time::timeout(Duration::from_secs(60), waiting).await })
        .expect("a sync pass of every account");
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn pulse_end_to_end_through_the_runtime() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent"]);
    let dir = tempfile::tempdir().unwrap();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let token = format!("token{nanos}");

    let runtime = machine.start(dir.path());
    let pulse = runtime.pulse();
    let handle = runtime.handle();
    let anna = handle
        .block_on(pulse.add_account(greenmail_account(ANNA, "Anna", "anna-pw", &host)))
        .unwrap();
    let ben = handle
        .block_on(pulse.add_account(greenmail_account(BEN, "Ben", "ben-pw", &host)))
        .unwrap();
    // Mail sent after the first passes is new mail, not history.
    wait_for("both accounts idle", || all_idle(&runtime, &[anna, ben]));

    let chat = handle
        .block_on(pulse.start_chat(anna, BEN.into(), Some("Ben".into())))
        .unwrap();
    handle
        .block_on(pulse.send_message(SendRequest {
            conversation: chat,
            body_text: format!("{token} lunch at noon?"),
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
        }))
        .unwrap();

    wait_for("Ben has the message", || {
        tagged(&runtime, ben, ANNA, &token).len() == 1
    });
    wait_for("Anna's copy is sent", || {
        let mine = tagged(&runtime, anna, BEN, &token);
        mine.len() == 1 && mine[0].message.status == MessageStatus::Sent
    });
    let about_it = |notice: &Notice| {
        matches!(notice, Notice::NewMessage { sender: Some(name), text: Some(text), .. }
            if name == "Anna" && text.contains(&token))
    };
    wait_for("Ben is notified", || {
        machine.notices.notices().iter().any(about_it)
    });
    let notices = machine.notices.notices();
    assert_eq!(notices.iter().filter(|n| about_it(n)).count(), 1);
    drop(pulse);
    runtime.shutdown();

    let again = machine.start(dir.path());
    let mut events = again.pulse().subscribe();
    wait_for("both accounts idle again", || {
        all_idle(&again, &[anna, ben])
    });
    again.pulse().sync_now(None);
    wait_for_passes(&again, &mut events, &[anna, ben]);
    assert_eq!(tagged(&again, ben, ANNA, &token).len(), 1);
    let mine = tagged(&again, anna, BEN, &token);
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].message.status, MessageStatus::Sent);
    assert!(mine[0].outbox.is_none(), "the sent job is gone");
    again.shutdown();
}
