//! Mail another program deletes or files, end to end through
//! `PulseRuntime` against GreenMail (ADR 0019). Run with
//! `cargo xtask test-integration`.
//!
//! Other tests use the same GreenMail users, so this one finds its
//! messages by a token in the text.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::{env, raw_imap};

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// Runs `commands` in Ben's mailbox, as another program would.
fn as_ben(host: &str, commands: &[&str]) -> String {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(raw_imap(host, BEN, "ben-pw", commands))
}

/// An `APPEND` of a message from Anna whose text and Message-ID hold
/// `token`.
fn append(token: &str) -> String {
    let mail = format!(
        "From: Anna <{ANNA}>\r\nTo: {BEN}\r\nSubject: Hi\r\n\
         Message-ID: <{token}@pulse.example>\r\n\
         Date: Tue, 01 Dec 2026 10:00:00 +0000\r\n\r\n{token}\r\n"
    );
    format!("APPEND INBOX {{{}}}\r\n{mail}", mail.len())
}

/// The UID in Ben's INBOX of the message `token` names.
fn uid(host: &str, token: &str) -> String {
    let search = format!("UID SEARCH HEADER Message-ID \"{token}@pulse.example\"");
    let answer = as_ben(host, &["SELECT INBOX", &search]);
    let uids = answer
        .lines()
        .find_map(|line| line.strip_prefix("* SEARCH "));
    uids.unwrap().trim().to_owned()
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn mail_deleted_by_another_program_leaves_pulse() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent", "CREATE Trash", "CREATE Filed"]);
    as_ben(&host, &["CREATE Trash", "CREATE Filed"]);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let [trashed, expunged, filed, kept] =
        ["trashed", "expunged", "filed", "kept"].map(|what| format!("{what}{nanos}"));
    let all = [&trashed, &expunged, &filed, &kept];
    for token in all {
        as_ben(&host, &[&append(token)]);
    }

    let dir = tempfile::tempdir().unwrap();
    let runtime = machine.start(dir.path());
    let pulse = runtime.pulse();
    let account = greenmail_account(BEN, "Ben", "ben-pw", &host);
    let ben = runtime
        .handle()
        .block_on(pulse.add_account(account))
        .unwrap();
    wait_for("the account idles", || all_idle(&runtime, &[ben]));
    let stored = |token: &str| tagged(&runtime, ben, ANNA, token).len() == 1;
    wait_for("all four are here", || all.iter().all(|t| stored(t)));

    let (one, two, three) = (
        uid(&host, &trashed),
        uid(&host, &expunged),
        uid(&host, &filed),
    );
    as_ben(
        &host,
        &[
            "SELECT INBOX",
            &format!("UID COPY {one} Trash"),
            &format!("UID COPY {three} Filed"),
            &format!("UID STORE {one},{two},{three} +FLAGS (\\Deleted)"),
            "EXPUNGE",
        ],
    );
    wait_for("the deleted ones left", || {
        !stored(&trashed) && !stored(&expunged)
    });
    assert!(stored(&filed), "filed is not deleted");
    assert!(stored(&kept));
    drop(pulse);
    runtime.shutdown();
}
