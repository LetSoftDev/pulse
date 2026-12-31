//! A blocked sender (ADR 0034) end to end through `PulseRuntime` against
//! GreenMail: the mail is loaded from the server, but asks for no attention.
//! Run with `cargo xtask test-integration`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::EmailAddress;
use pulse_core::model::Notice;
use pulse_core::services::SendRequest;
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::env;

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// Ben, on a Mac of his own, blocks Anna; her next message comes quietly,
/// and the one after he unblocked her as ever.
#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn mail_from_a_blocked_sender_comes_without_a_sound() {
    let host = env("PULSE_GREENMAIL_HOST");
    let (annas, bens) = (
        Machine::for_greenmail(&host, &["CREATE Sent"]),
        Machine::for_greenmail(&host, &["CREATE Sent"]),
    );
    let (annas_dir, bens_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (hers, his) = (annas.start(annas_dir.path()), bens.start(bens_dir.path()));
    let (her_pulse, his_pulse) = (hers.pulse(), his.pulse());
    let account = greenmail_account(ANNA, "Anna", "anna-pw", &host);
    let anna = hers.handle().block_on(her_pulse.add_account(account));
    let anna = anna.unwrap();
    let account = greenmail_account(BEN, "Ben", "ben-pw", &host);
    let ben = his.handle().block_on(his_pulse.add_account(account));
    let ben = ben.unwrap();
    // Mail sent after the first passes is new mail, not history.
    wait_for("Anna idle", || all_idle(&hers, &[anna]));
    wait_for("Ben idle", || all_idle(&his, &[ben]));

    let chat = her_pulse.start_chat(anna, BEN.into(), Some("Ben".into()));
    let chat = hers.handle().block_on(chat).unwrap();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let nanos = nanos.as_nanos();
    let write = |token: &str| {
        let request = SendRequest {
            conversation: chat,
            body_text: format!("{token} are you there?"),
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
        let sent = her_pulse.send_message(request);
        hers.handle().block_on(sent).unwrap();
        wait_for("Ben has it", || !tagged(&his, ben, ANNA, token).is_empty());
        let his_chat = tagged(&his, ben, ANNA, token)[0].message.conversation_id;
        his.handle().block_on(his_pulse.chat(his_chat)).unwrap()
    };
    let rang = |token: &str| {
        let notices = bens.notices.notices();
        notices.iter().any(|notice| {
            matches!(notice, Notice::NewMessage { text: Some(text), .. } if text.contains(token))
        })
    };

    let sender = EmailAddress::parse(ANNA).unwrap();
    let block = his_pulse.block_sender(sender.clone());
    his.handle().block_on(block).unwrap();
    let quiet = format!("quiet{nanos}");
    let his_chat = write(&quiet);
    assert!(his_chat.archived && his_chat.blocked);
    assert!(his_chat.unread_count > 0, "it is not read for him");

    let unblock = his_pulse.unblock_sender(sender);
    his.handle().block_on(unblock).unwrap();
    let heard = format!("heard{nanos}");
    let his_chat = write(&heard);
    assert!(!his_chat.archived && !his_chat.blocked);
    wait_for("Ben is notified", || rang(&heard));
    assert!(!rang(&quiet));
    hers.shutdown();
    his.shutdown();
}
