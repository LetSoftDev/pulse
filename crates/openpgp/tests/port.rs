//! [`PgpEngine`], the way the core uses it.

#![allow(clippy::unwrap_used)]

mod common;

use common::{fixture_file, now, person};
use pulse_core::model::{Encryption, KeyPair, PublicKey as KnownKey};
use pulse_core::ports::{DecryptRequest, Decrypted, EncryptRequest, OpenPgp};
use pulse_core::{CoreError, EmailAddress, Secret};
use pulse_openpgp::{PgpEngine, SecretKey, encrypt};

const CONTENT: &[u8] = b"Content-Type: text/plain\r\n\r\nAt noon";

async fn new_key(name: &str) -> KeyPair {
    let address = EmailAddress::parse(&format!("{name}@pulse.example")).unwrap();
    PgpEngine.generate(address).await.unwrap()
}

/// `CONTENT` from `from` to `to`.
fn message(from: &KeyPair, to: &KeyPair) -> Vec<u8> {
    let from = SecretKey::from_secret(&from.secret).unwrap();
    let to = SecretKey::from_secret(&to.secret).unwrap().public_key();
    encrypt(CONTENT, &from, &[to], now()).unwrap().into()
}

async fn open(message: Vec<u8>, own: &KeyPair, sender: Option<&KeyPair>) -> Decrypted {
    let request = DecryptRequest {
        message,
        own: own.secret.clone(),
        sender: sender.map(|key| key.public.clone()),
        now: now(),
    };
    PgpEngine.decrypt(request).await.unwrap()
}

fn read(signature: Encryption) -> Decrypted {
    Decrypted::Read {
        content: CONTENT.to_vec(),
        signature,
    }
}

#[tokio::test]
async fn a_message_is_read_and_its_signature_checked() {
    let (anna, me, eve) = (
        new_key("anna").await,
        new_key("me").await,
        new_key("eve").await,
    );
    let sealed = message(&anna, &me);

    let from_anna = open(sealed.clone(), &me, Some(&anna)).await;
    assert_eq!(from_anna, read(Encryption::Signed));
    let nobody_known = open(sealed.clone(), &me, None).await;
    assert_eq!(nobody_known, read(Encryption::UnknownSigner));
    let another_known = open(sealed.clone(), &me, Some(&eve)).await;
    assert_eq!(another_known, read(Encryption::UnknownSigner));
    let not_for_eve = open(sealed, &eve, Some(&anna)).await;
    assert_eq!(not_for_eve, Decrypted::NotRead(Encryption::NoKey));
    let nonsense = open(b"nonsense".to_vec(), &me, None).await;
    assert_eq!(nonsense, Decrypted::NotRead(Encryption::Damaged));
}

/// Written for Anna, it can be read by the user too, in *Sent*.
#[tokio::test]
async fn a_message_is_written_for_its_readers_and_the_user() {
    let (anna, me, eve) = (
        new_key("anna").await,
        new_key("me").await,
        new_key("eve").await,
    );
    let request = |readers: Vec<KnownKey>, own: &KeyPair| EncryptRequest {
        content: CONTENT.to_vec(),
        own: own.secret.clone(),
        readers,
        now: now(),
    };

    let sealed = PgpEngine.encrypt(request(vec![anna.public.clone()], &me));
    let sealed = sealed.await.unwrap();

    let text = String::from_utf8(sealed.clone()).unwrap();
    assert!(
        text.starts_with("-----BEGIN PGP MESSAGE-----\r\n"),
        "{text}"
    );
    assert!(!text.replace("\r\n", "").contains(['\r', '\n']));
    for reader in [&anna, &me] {
        let read_by = open(sealed.clone(), reader, Some(&me)).await;
        assert_eq!(read_by, read(Encryption::Signed));
    }
    let not_for_eve = open(sealed, &eve, Some(&me)).await;
    assert_eq!(not_for_eve, Decrypted::NotRead(Encryption::NoKey));

    let expired = KnownKey {
        bytes: fixture_file("expired"),
        fingerprint: anna.public.fingerprint.clone(),
    };
    let broken = KeyPair {
        secret: Secret::new(b"junk".to_vec()),
        public: me.public.clone(),
    };
    for request in [
        request(vec![anna.public.clone(), expired], &me),
        request(vec![anna.public.clone()], &broken),
    ] {
        let refused = PgpEngine.encrypt(request).await;
        assert!(
            matches!(refused, Err(CoreError::Validation(_))),
            "{refused:?}"
        );
    }
}

/// A keychain entry that got broken must not stop the mail.
#[tokio::test]
async fn a_broken_own_key_reads_nothing() {
    let (anna, mut me) = (new_key("anna").await, new_key("me").await);
    let sealed = message(&anna, &me);
    me.secret = Secret::new(b"junk".to_vec());
    let locked = open(sealed, &me, Some(&anna)).await;
    assert_eq!(locked, Decrypted::NotRead(Encryption::NoKey));
}

#[tokio::test]
async fn a_secret_gives_its_key_back() {
    let made = new_key("me").await;
    let read = PgpEngine.key_pair(made.secret.clone()).await.unwrap();
    assert_eq!(read.public, made.public);
    let refused = PgpEngine.key_pair(Secret::new(b"junk".to_vec())).await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
}

/// Only a key that may be used is taken, so it can be stored and trusted
/// to work later.
#[tokio::test]
async fn a_key_that_must_not_be_used_is_refused() {
    let (key, _) = person("anna");
    let public = key.public_key();
    let KnownKey { bytes, fingerprint } = PgpEngine
        .public_key(public.to_bytes().unwrap(), now())
        .await
        .unwrap();
    assert_eq!(fingerprint, public.fingerprint());
    assert_eq!(bytes, public.to_bytes().unwrap());

    for name in ["revoked", "expired", "sign-only"] {
        let refused = PgpEngine.public_key(fixture_file(name), now()).await;
        assert!(matches!(refused, Err(CoreError::Validation(_))), "{name}");
    }
}
