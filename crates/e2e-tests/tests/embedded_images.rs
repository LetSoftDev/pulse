//! *Show original* of a message that carries its own pictures, end to end
//! through `PulseRuntime` against GreenMail: the picture is fetched from
//! the server and written into the cleaned HTML. Run with
//! `cargo xtask test-integration`.
//!
//! Other tests use the same GreenMail users, so this one finds its
//! message by a token in the text.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::model::{CleanHtml, EmbeddedImages, RemoteImages};
use pulse_core::views::OriginalView;
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::{env, raw_imap};

#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// A mail from Anna to Ben whose HTML shows a GIF it carries.
fn mail_with_picture(token: &str) -> String {
    format!(
        "From: {ANNA}\r\nTo: {BEN}\r\nSubject: A picture\r\nMessage-ID: <{token}@pulse.example>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=XX\r\n\r\n\
         --XX\r\nContent-Type: text/html\r\n\r\n\
         <p>{token}</p><img src=\"cid:dot%40pulse.example\">\r\n\
         --XX\r\nContent-Type: image/gif\r\nContent-ID: <dot@pulse.example>\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n\
         R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7\r\n--XX--\r\n"
    )
}

fn html(view: OriginalView) -> CleanHtml {
    match view {
        OriginalView::Html(clean) => clean,
        other => panic!("not HTML: {other:?}"),
    }
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn a_picture_inside_a_message_is_fetched_and_shown() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &["CREATE Sent", "CREATE Trash"]);
    let dir = tempfile::tempdir().unwrap();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let token = format!("picture{nanos}");

    let runtime = machine.start(dir.path());
    let (pulse, handle) = (runtime.pulse(), runtime.handle());
    let mail = mail_with_picture(&token);
    let append = format!("APPEND INBOX {{{}}}\r\n{mail}", mail.len());
    let answer = handle.block_on(raw_imap(&host, BEN, "ben-pw", &[&append]));
    assert!(answer.contains("t1 OK"), "{answer}");
    let account = greenmail_account(BEN, "Ben", "ben-pw", &host);
    let ben = handle.block_on(pulse.add_account(account)).unwrap();
    wait_for("the account idle", || all_idle(&runtime, &[ben]));
    wait_for("Ben has the message", || {
        tagged(&runtime, ben, ANNA, &token).len() == 1
    });
    let message = tagged(&runtime, ben, ANNA, &token).remove(0).message;
    assert!(message.attachments.is_empty(), "the picture is no file");

    let original =
        |images| handle.block_on(pulse.original_message(message.id, RemoteImages::Blocked, images));
    let before = html(original(EmbeddedImages::default()).unwrap());
    assert_eq!(before.embedded_images_missing(), 1);

    let images = handle.block_on(pulse.embedded_images(message.id)).unwrap();
    let after = html(original(images).unwrap());
    assert_eq!(after.embedded_images_missing(), 0);
    assert!(after.html().contains("src=\"data:image/gif;base64,R0lGOD"));
    drop(pulse);
    runtime.shutdown();
}
