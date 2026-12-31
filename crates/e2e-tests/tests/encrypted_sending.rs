//! Encrypted mail sent through `PulseRuntime` over GreenMail (ADR 0027),
//! with real OpenPGP: a plain message brings the key, the answer goes out
//! encrypted, and the server holds none of its words. Run with
//! `cargo xtask test-integration`.
//!
//! Other tests use the same GreenMail users: this one empties their folders
//! first and finds its messages by a token in the text.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use empty::EMPTY_FOLDERS;
use pulse_core::model::{Encryption, MessageStatus};
use pulse_core::rules::LockState;
use pulse_core::services::SendRequest;
use pulse_core::{AccountId, ConversationId};
use pulse_runtime::PulseRuntime;
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::{env, raw_imap};

#[path = "support/empty.rs"]
mod empty;
#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

fn request(chat: ConversationId, text: &str, encrypted: bool) -> SendRequest {
    SendRequest {
        conversation: chat,
        body_text: text.to_owned(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        encrypted,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    }
}

/// The lock `account` sees in its chat with `peer`.
fn lock(runtime: &PulseRuntime, account: AccountId, peer: &str) -> LockState {
    let pulse = runtime.pulse();
    let lock = async {
        let accounts = pulse.accounts().await.unwrap();
        let mut mine = accounts.iter().map(|view| &view.account);
        let own = mine.find(|one| one.id == account).unwrap();
        let from = own.address.clone();
        pulse.lock_to(account, from, peer.to_owned()).await
    };
    runtime.handle().block_on(lock).unwrap().unwrap()
}

/// The message with this Message-ID as the server has it in `folder`.
async fn on_server(host: &str, login: &str, password: &str, folder: &str, id: &str) -> String {
    let select = format!("SELECT {folder}");
    let search = format!("SEARCH HEADER Message-ID {id}");
    let found = raw_imap(host, login, password, &[&select, &search]).await;
    let line = found.lines().find(|line| line.starts_with("* SEARCH"));
    let number = line.and_then(|line| line.split(' ').nth(2)).unwrap().trim();
    let fetch = format!("FETCH {number} BODY[]");
    raw_imap(host, login, password, &[&select, &fetch]).await
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn an_answer_goes_out_encrypted_once_the_key_is_known() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &EMPTY_FOLDERS);
    let dir = tempfile::tempdir().unwrap();
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let (hello, secret) = (
        format!("hello{}", since.as_nanos()),
        format!("secret{}", since.as_nanos()),
    );
    let runtime = machine.start(dir.path());
    let (pulse, handle) = (runtime.pulse(), runtime.handle());
    let add = |address, name, password| {
        let account = greenmail_account(address, name, password, &host);
        handle.block_on(pulse.add_account(account)).unwrap()
    };
    let (anna, ben) = (add(ANNA, "Anna", "anna-pw"), add(BEN, "Ben", "ben-pw"));
    wait_for("both accounts idle", || all_idle(&runtime, &[anna, ben]));
    for account in [anna, ben] {
        handle.block_on(pulse.enable_encryption(account)).unwrap();
    }

    let chat = handle.block_on(pulse.start_chat(anna, BEN.into(), None));
    let sent = pulse.send_message(request(chat.unwrap(), &hello, false));
    handle.block_on(sent).unwrap();
    wait_for("Ben has the message", || {
        tagged(&runtime, ben, ANNA, &hello).len() == 1
    });
    let first = tagged(&runtime, ben, ANNA, &hello).remove(0).message;
    assert_eq!(first.encryption, None);
    let open = lock(&runtime, ben, ANNA);
    assert!(open.can_encrypt() && !open.closed, "{open:?}");

    let text = format!("{secret}\nThe door code is 0000");
    let mut answer = request(first.conversation_id, &text, true);
    let file = pulse.attach_file(
        "codes.csv".into(),
        "text/csv".into(),
        secret.clone().into_bytes(),
    );
    answer.attachments = vec![handle.block_on(file).unwrap()];
    handle.block_on(pulse.send_message(answer)).unwrap();
    wait_for("Anna has the answer", || {
        tagged(&runtime, anna, BEN, &secret).len() == 1
    });
    wait_for("Ben's copy is sent", || {
        let mine = tagged(&runtime, ben, ANNA, &secret);
        mine.len() == 1 && mine[0].message.status == MessageStatus::Sent
    });

    let read = tagged(&runtime, anna, BEN, &secret).remove(0).message;
    assert_eq!(read.encryption, Some(Encryption::Signed));
    assert_eq!(read.body_text.trim_end(), text);
    assert_eq!(read.subject, Some(format!("Re: {hello}")));
    let file = handle.block_on(pulse.download_attachment(read.attachments[0].id));
    let content = pulse.attachment_content(file.unwrap().id);
    assert_eq!(handle.block_on(content).unwrap(), secret.as_bytes());
    assert!(lock(&runtime, anna, BEN).closed, "her answer is encrypted");
    assert!(lock(&runtime, ben, ANNA).closed);

    let id = &read.message_id_header;
    for (login, password, folder) in [(ANNA, "anna-pw", "INBOX"), (BEN, "ben-pw", "Sent")] {
        let raw = handle.block_on(on_server(&host, login, password, folder, id));
        assert!(raw.contains("BEGIN PGP MESSAGE"), "{folder}: {raw}");
        for told in [&hello, &secret, "door code", "codes.csv"] {
            assert!(!raw.contains(told), "{folder}: {raw}");
        }
    }
    drop(pulse);
    runtime.shutdown();
}
