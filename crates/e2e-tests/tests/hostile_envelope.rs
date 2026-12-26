//! Whoever carries an encrypted message can rewrite everything around what
//! was encrypted, and anybody can encrypt to the user. None of that may
//! change what a message seems to say, or who seems to have signed it (ADR
//! 0025). With the real parser and real OpenPGP; needs no server.

#![allow(clippy::unwrap_used, missing_docs)]

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use pulse_core::Timestamp;
use pulse_core::model::{Account, Encryption, IncomingMessage};
use pulse_core::ports::{AccountRepo, Clock, KeyRepo};
use pulse_core::services::{KeyService, MailReader};
use pulse_core::testing::fixtures::{OWNER, account, addr};
use pulse_core::testing::{FixedClock, InMemorySecretStore, InMemoryStore};
use pulse_mime::MailCodec;
use pulse_openpgp::{PgpEngine, PublicKey, SecretKey, encrypt};

const ANNA: &str = "anna@pulse.example";
const MALLORY: &str = "mallory@evil.example";
const NOON: &str = "Content-Type: text/plain\r\nSubject: Plan\r\n\r\nAt noon\r\n";
const SEALED: &str = "Content-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; \
     boundary=b\r\n";

/// The user, with a key, and what Anna and Mallory write with theirs.
struct World {
    reader: MailReader,
    account: Account,
    user: PublicKey,
    now: Timestamp,
    anna: SecretKey,
    mallory: SecretKey,
}

impl World {
    /// Anna's key is known, as is Mallory's for Mallory's own address.
    async fn new() -> Self {
        let store = Arc::new(InMemoryStore::new());
        let clock = Arc::new(FixedClock::new(today()));
        let keys = Arc::new(KeyService::new(
            store.clone(),
            Arc::new(InMemorySecretStore::new()),
            Arc::new(PgpEngine),
            clock.clone(),
        ));
        let account = account();
        store.insert_account(&account).await.unwrap();
        keys.enable(account.id).await.unwrap();
        let own = store.own_key(account.id).await.unwrap().unwrap();
        let world = Self {
            reader: MailReader::new(
                store,
                Arc::new(MailCodec),
                Arc::new(PgpEngine),
                keys,
                clock.clone(),
            ),
            account,
            user: PublicKey::parse(&own.public.bytes).unwrap(),
            now: clock.now(),
            anna: SecretKey::generate(&addr(ANNA)).unwrap(),
            mallory: SecretKey::generate(&addr(MALLORY)).unwrap(),
        };
        for (address, key) in [(ANNA, &world.anna), (MALLORY, &world.mallory)] {
            world.read(&introduction(address, key)).await;
        }
        world
    }

    async fn read(&self, raw: &str) -> IncomingMessage {
        let raw = raw.as_bytes().to_vec();
        let read = self.reader.read(&self.account, raw, self.now).await;
        read.unwrap()
    }

    /// The body of a message that holds `content` signed by `signer`.
    fn sealed(&self, content: &str, signer: &SecretKey) -> String {
        let readers = std::slice::from_ref(&self.user);
        let sealed = encrypt(content.as_bytes(), signer, readers, self.now).unwrap();
        format!(
            "\r\n--b\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n\
             --b\r\nContent-Type: application/octet-stream\r\n\r\n{sealed}\r\n--b--\r\n"
        )
    }
}

/// The keys are made now, and must not come from the future.
fn today() -> Timestamp {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    Timestamp::from_millis(i64::try_from(now.as_millis()).unwrap())
}

/// A plain message that brings `key`.
fn introduction(address: &str, key: &SecretKey) -> String {
    let key = key.public_key().to_armored().unwrap();
    let key: Vec<&str> = key
        .lines()
        .skip_while(|line| !line.trim().is_empty())
        .skip(1)
        .take_while(|line| !line.starts_with(['=', '-']))
        .collect();
    format!(
        "From: {address}\r\nTo: {OWNER}\r\nAutocrypt: addr={address}; keydata=\r\n {}\r\n\r\nHi",
        key.join("\r\n ")
    )
}

#[tokio::test]
async fn an_honest_message_is_signed() {
    let world = World::new().await;
    let body = world.sealed(NOON, &world.anna);
    let message = world.read(&format!("From: {ANNA}\r\n{SEALED}{body}")).await;
    assert_eq!(message.encryption, Some(Encryption::Signed));
    assert_eq!(message.body_text, "At noon");
    assert_eq!(message.subject.as_deref(), Some("Plan"));
}

/// Mallory signs with a key known as Mallory's. Wherever Anna's address is
/// hidden, the message must not be from Anna and signed.
#[tokio::test]
async fn a_signature_counts_only_for_the_sender_shown() {
    let world = World::new().await;
    let hidden = format!("From: Anna <{ANNA}>");
    let inside = [
        format!("Subject\r\n {hidden}\r\n{NOON}"),
        format!("Content-x\r\n {hidden}\r\n{NOON}"),
        format!("{hidden}\r\n{NOON}"),
    ];
    let mut mails: Vec<String> = inside
        .iter()
        .map(|content| {
            let body = world.sealed(content, &world.mallory);
            format!("From: {MALLORY}\r\n{SEALED}{body}")
        })
        .collect();
    let body = world.sealed(NOON, &world.mallory);
    let pad = "x".repeat(600 * 1024);
    mails.extend([
        format!("{hidden}\r\n{SEALED}Content-x\r\n From: {MALLORY}\r\n{body}"),
        format!("From: {MALLORY}\r\n{SEALED}Content-Pad: {pad}\r\n{hidden}\r\n{body}"),
        format!("From: {MALLORY}\r\n{hidden}\r\n{SEALED}{body}"),
        format!("{hidden}\r\nFrom: {MALLORY}\r\n{SEALED}{body}"),
    ]);
    for (index, mail) in mails.iter().enumerate() {
        let message = world.read(mail).await;
        let from_anna = message.from.address == addr(ANNA);
        assert!(
            !(from_anna && message.encryption == Some(Encryption::Signed)),
            "mail {index}"
        );
    }
}

/// Text written around the encrypted part must neither show as protected,
/// nor hide or carry off what is.
#[tokio::test]
async fn nothing_from_outside_joins_the_text() {
    let world = World::new().await;
    let body = world.sealed(NOON, &world.anna);
    let html = "x\r\n Content-Type: text/html\r\n";
    let part = "--b\r\nContent-Type: text/plain\r\n\r\nPay 666\r\n";
    let mails = [
        format!("From: {ANNA}\r\n{SEALED}\r\r\nPay 666\r\n{body}"),
        format!("From: {ANNA}\r\n{SEALED}\x0c\nPay 666\r\n{body}"),
        format!("From: {ANNA}\r\n{SEALED}  \r\nPay 666\r\n{body}"),
        format!("From: {ANNA}\r\n{html}{SEALED}\r\r\n<p>Pay 666</p><!--\r\n{body}"),
        format!("From: {ANNA}\r\n{html}{SEALED}\r\r\n<img src=\"https://evil.example/?\r\n{body}"),
        format!("From: {ANNA}\r\n{SEALED}\r\nPay 666\r\n{body}\r\nPay 666\r\n"),
        format!("From: {ANNA}\r\n{SEALED}\r\n{part}{body}"),
        format!(
            "From: {ANNA}\r\n{SEALED}{}",
            body.replace("--b--", &format!("{part}--b--"))
        ),
        format!("From: {ANNA}\r\n{SEALED}Content-Type: multipart/mixed; boundary=b\r\n{body}"),
    ];
    let signed = (Some(Encryption::Signed), "At noon");
    let expected = [
        signed,
        signed,
        signed,
        signed,
        signed,
        signed,
        // The second part is not the encrypted one.
        (Some(Encryption::Damaged), ""),
        signed,
        // Not an encrypted message any more: mail with two files, no mark.
        (None, ""),
    ];
    for (index, (mail, expected)) in mails.iter().zip(expected).enumerate() {
        let message = world.read(mail).await;
        let seen = (message.encryption, message.body_text.as_str());
        assert_eq!(seen, expected, "mail {index}");
        assert_eq!(message.body_html, None, "mail {index}");
        assert_eq!(message.quoted_text, None, "mail {index}");
    }
}

/// Something Anna did write and sign, in a message somebody else made: sent
/// again later, passed on to other people, or as the answer to another
/// question (ADR 0029).
#[tokio::test]
async fn a_signed_text_cannot_be_put_into_another_message() {
    let world = World::new().await;
    let inside =
        format!("From: {ANNA}\r\nTo: {OWNER}\r\nIn-Reply-To: <q1@pulse.example>\r\n{NOON}");
    let body = world.sealed(&inside, &world.anna);
    let bare = world.sealed(NOON, &world.anna);
    let honest = format!("From: {ANNA}\r\nTo: {OWNER}\r\nIn-Reply-To: <q1@pulse.example>\r\n");
    let one_more = honest.replace(OWNER, &format!("{OWNER}, {MALLORY}"));
    let copy_to = format!("{honest}Cc: {MALLORY}\r\n");
    let to_other = honest.replace(OWNER, MALLORY);
    let other_question = honest.replace("q1", "q2");
    let old = "Date: Thu, 1 Jan 2026 12:00:00 +0000\r\n";
    let old = [format!("{honest}{old}"), format!("From: {ANNA}\r\n{old}")];
    for (what, header, body, state) in [
        ("honest", &honest, &body, Encryption::Signed),
        (
            "one more reader",
            &one_more,
            &body,
            Encryption::BadSignature,
        ),
        ("a copy", &copy_to, &body, Encryption::BadSignature),
        ("to another", &to_other, &body, Encryption::BadSignature),
        (
            "other question",
            &other_question,
            &body,
            Encryption::BadSignature,
        ),
        ("other day", &old[0], &body, Encryption::BadSignature),
        (
            "other day, no header",
            &old[1],
            &bare,
            Encryption::BadSignature,
        ),
    ] {
        let message = world.read(&format!("{header}{SEALED}{body}")).await;
        assert_eq!(message.encryption, Some(state), "{what}");
    }
}

/// The chat a message is filed in and the question it answers are part of
/// what it says, and so is that there was none.
#[tokio::test]
async fn a_signed_text_stays_in_its_thread() {
    let world = World::new().await;
    let people = format!("From: {ANNA}\r\nTo: {OWNER}, ben@pulse.example\r\n");
    let place =
        "In-Reply-To: <q1@pulse.example>\r\nReferences: <r1@pulse.example> <q1@pulse.example>\r\n";
    let answer = world.sealed(&format!("{people}{place}{NOON}"), &world.anna);
    let whole = NOON.replace("text/plain", "text/plain; hp=\"cipher\"");
    let first = world.sealed(&format!("{people}{whole}"), &world.anna);
    // Its readers were hidden from the server.
    let hidden = "To: undisclosed-recipients:;\r\n";
    let outer = format!("HP-Outer: From: {ANNA}\r\nHP-Outer: {hidden}");
    let secret = world.sealed(&format!("{people}{outer}{whole}"), &world.anna);
    let (good, bad) = (Encryption::Signed, Encryption::BadSignature);
    for (what, header, body, state) in [
        ("honest answer", format!("{people}{place}"), &answer, good),
        (
            "another thread",
            format!("{people}{}", place.replace("r1", "r2")),
            &answer,
            bad,
        ),
        ("honest first", people.clone(), &first, good),
        ("made an answer", format!("{people}{place}"), &first, bad),
        (
            "honest and hidden",
            format!("From: {ANNA}\r\n{hidden}"),
            &secret,
            good,
        ),
        ("readers added", people.clone(), &secret, bad),
    ] {
        let message = world.read(&format!("{header}{SEALED}{body}")).await;
        assert_eq!(message.encryption, Some(state), "{what}");
        assert_eq!(message.quotable, state == good, "{what}");
    }
}

/// Wherever a letter of the mail is changed, or the mail is cut off: what is
/// shown as decrypted is what Anna wrote, and what is shown as signed has her
/// address and the user's on it.
#[tokio::test]
async fn a_damaged_message_never_says_something_else() {
    let world = World::new().await;
    let inside = format!("From: {ANNA}\r\nTo: {OWNER}\r\n{NOON}");
    let body = world.sealed(&inside, &world.anna);
    let mail = format!("From: {ANNA}\r\nTo: {OWNER}\r\n{SEALED}{body}").into_bytes();
    let changed = (0..mail.len()).step_by(7).map(|at| {
        let mut mail = mail.clone();
        mail[at] = if mail[at] == b'A' { b'B' } else { b'A' };
        mail
    });
    let cut = (0..mail.len()).step_by(31).map(|at| mail[..at].to_vec());
    let (mut read, mut refused) = (0, 0);
    for raw in changed.chain(cut) {
        let result = world.reader.read(&world.account, raw, world.now).await;
        // Without a sender it is no mail.
        let Ok(message) = result else { continue };
        let Some(state) = message.encryption else {
            assert!(!message.body_text.contains("noon"));
            continue;
        };
        if !state.is_read() {
            refused += 1;
            assert!(message.body_text.is_empty() && message.body_html.is_none());
            assert!(message.attachments.is_empty());
            continue;
        }
        read += 1;
        assert_eq!(message.body_text, "At noon");
        assert_eq!(message.subject.as_deref(), Some("Plan"));
        if state == Encryption::Signed {
            assert_eq!(message.from.address, addr(ANNA));
            let to = message.to.iter().map(|to| to.address.clone());
            assert_eq!(to.collect::<Vec<_>>(), [addr(OWNER)]);
        }
    }
    assert!(read > 5 && refused > 100, "{read} read, {refused} refused");
}
