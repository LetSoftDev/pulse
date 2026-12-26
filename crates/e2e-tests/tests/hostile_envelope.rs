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
