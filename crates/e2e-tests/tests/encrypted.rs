//! Encrypted mail end to end through `PulseRuntime` against GreenMail (ADR
//! 0025), with real OpenPGP: the key is made, mail encrypted for it is read
//! with its files, and one too large to come at once is read on request. Run
//! with `cargo xtask test-integration`.
//!
//! Other tests use the same GreenMail users: this one empties their folders
//! first and finds its messages by a token in the text.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::{SystemTime, UNIX_EPOCH};

use empty::EMPTY_FOLDERS;
use pulse_core::model::{Encryption, SecretRef};
use pulse_core::ports::SecretStore;
use pulse_core::{EmailAddress, Timestamp};
use pulse_openpgp::{PublicKey, SecretKey, encrypt};
use pulse_support::{ANNA, BEN, Machine, all_idle, greenmail_account, tagged, wait_for};
use support::{env, raw_imap};

#[path = "support/empty.rs"]
mod empty;
#[path = "support/pulse.rs"]
mod pulse_support;
mod support;

/// Mail from Anna to Ben the way mail programs write it (RFC 3156, RFC
/// 9788): her key in the header, the subject and a file inside.
fn mail(id: &str, content: &str, anna: &SecretKey, ben: &PublicKey) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let now = Timestamp::from_millis(i64::try_from(now.as_millis()).unwrap());
    let sealed = encrypt(content.as_bytes(), anna, std::slice::from_ref(ben), now).unwrap();
    let key = anna.public_key().to_armored().unwrap();
    // The base64 lines of the text form, without its checksum.
    let key: Vec<&str> = key
        .lines()
        .skip_while(|line| !line.is_empty())
        .skip(1)
        .take_while(|line| !line.starts_with(['=', '-']))
        .collect();
    format!(
        "From: {ANNA}\r\nTo: {BEN}\r\nSubject: ...\r\nMessage-ID: <{id}@pulse.example>\r\n\
         Autocrypt: addr={ANNA}; prefer-encrypt=mutual; keydata=\r\n {}\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/encrypted;\r\n \
         protocol=\"application/pgp-encrypted\"; boundary=XX\r\n\r\n\
         --XX\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n\
         --XX\r\nContent-Type: application/octet-stream; name=encrypted.asc\r\n\r\n\
         {}\r\n--XX--\r\n",
        key.join("\r\n "),
        sealed.replace("\r\n", "\n").replace('\n', "\r\n"),
    )
}

fn content(text: &str, file: &str) -> String {
    format!(
        "Content-Type: multipart/mixed; boundary=YY; protected-headers=\"v1\"\r\n\
         Subject: The plan\r\n\r\n\
         --YY\r\nContent-Type: text/plain\r\n\r\n{text}\r\n\
         --YY\r\nContent-Type: text/csv; name=rows.csv\r\n\
         Content-Disposition: attachment; filename=rows.csv\r\n\r\n{file}\r\n--YY--\r\n"
    )
}

#[test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
fn encrypted_mail_is_read_with_its_files() {
    let host = env("PULSE_GREENMAIL_HOST");
    let machine = Machine::for_greenmail(&host, &EMPTY_FOLDERS);
    let dir = tempfile::tempdir().unwrap();
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let token = format!("sealed{}", since.as_nanos());
    let runtime = machine.start(dir.path());
    let (pulse, handle) = (runtime.pulse(), runtime.handle());
    let account = greenmail_account(BEN, "Ben", "ben-pw", &host);
    let ben = handle.block_on(pulse.add_account(account)).unwrap();
    wait_for("the account idle", || all_idle(&runtime, &[ben]));
    handle.block_on(pulse.enable_encryption(ben)).unwrap();
    let name = SecretRef::for_encryption(ben);
    let secret = handle.block_on(machine.secrets.get(&name));
    let secret = secret.unwrap().unwrap();
    let bens_key = SecretKey::from_secret(&secret).unwrap().public_key();
    let anna = SecretKey::generate(&EmailAddress::parse(ANNA).unwrap()).unwrap();
    let deliver = |id: &str, content: &str| {
        let mail = mail(id, content, &anna, &bens_key);
        let append = format!("APPEND INBOX {{{}}}\r\n{mail}", mail.len());
        let answer = handle.block_on(raw_imap(&host, BEN, "ben-pw", &[&append]));
        assert!(
            answer.contains("t1 OK"),
            "{}",
            &answer[..answer.len().min(500)]
        );
    };
    let file_of = |message: &pulse_core::model::Message| {
        let [file] = &message.attachments[..] else {
            panic!("{:?}", message.attachments);
        };
        assert_eq!(file.meta.file_name, "rows.csv");
        let downloaded = handle.block_on(pulse.download_attachment(file.id)).unwrap();
        handle
            .block_on(pulse.attachment_content(downloaded.id))
            .unwrap()
    };

    deliver(&token, &content(&token, "1,2"));
    wait_for("Ben has the message", || {
        tagged(&runtime, ben, ANNA, &token).len() == 1
    });

    let message = tagged(&runtime, ben, ANNA, &token).remove(0).message;
    assert_eq!(message.encryption, Some(Encryption::Signed));
    assert_eq!(message.subject.as_deref(), Some("The plan"));
    assert_eq!(file_of(&message), b"1,2");

    // Over the sync's 2 MiB limit: only its header comes.
    let large = format!("large{token}");
    let rows = "1,2,3,4\r\n".repeat(300_000);
    deliver(&large, &content(&large, rows.trim_end()));
    let chat = message.conversation_id;
    let locked = || {
        let page = handle.block_on(pulse.conversation_page(chat, None, 50));
        let page = page.unwrap().into_iter();
        page.map(|view| view.message)
            .find(|message| message.message_id_header.starts_with(&large))
    };
    wait_for("Ben has the large one", || locked().is_some());
    let message = locked().unwrap();
    assert_eq!(message.encryption, Some(Encryption::NotLoaded));
    assert!(message.attachments.is_empty(), "its envelope is no file");

    let read = handle.block_on(pulse.decrypt_message(message.id)).unwrap();

    assert_eq!(read, Some(Encryption::Signed));
    let message = tagged(&runtime, ben, ANNA, &large).remove(0).message;
    assert_eq!(file_of(&message), rows.trim_end().as_bytes());
    drop(pulse);
    runtime.shutdown();
}
