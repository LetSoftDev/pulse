//! [`PgpEngine`], the way the core uses it.

#![allow(clippy::unwrap_used)]

mod common;

use common::{fixture_file, now, person};
use pulse_core::model::{Encryption, KeyPair, KeyState, PublicKey};
use pulse_core::ports::{DecryptRequest, Decrypted, EncryptRequest, OpenPgp};
use pulse_core::{CoreError, EmailAddress, Secret, Timestamp};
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
    open_dated(message, own, sender, now()).await
}

async fn open_dated(
    message: Vec<u8>,
    own: &KeyPair,
    sender: Option<&KeyPair>,
    dated: Timestamp,
) -> Decrypted {
    let request = DecryptRequest {
        message,
        own: own.secret.clone(),
        sender: sender.map(|key| key.public.clone()),
        dated,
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
    let request = |readers: Vec<PublicKey>, own: &KeyPair| EncryptRequest {
        content: CONTENT.to_vec(),
        own: own.secret.clone(),
        signer: own.public.fingerprint.clone(),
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

    let expired = PublicKey {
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
    let PublicKey { bytes, fingerprint } = PgpEngine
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

/// The store says which key is in use, the keychain holds them all.
#[tokio::test]
async fn a_replaced_key_reads_and_the_new_one_writes() {
    let (anna, old) = (new_key("anna").await, new_key("me").await);
    let address = EmailAddress::parse("me@pulse.example").unwrap();
    let new = PgpEngine.renew(old.secret.clone(), address).await.unwrap();
    assert_ne!(new.public.fingerprint, old.public.fingerprint);
    let read_again = PgpEngine.key_pair(new.secret.clone()).await.unwrap();
    assert_eq!(read_again.public, new.public);

    for written_to in [&old, &new] {
        let opened = open(message(&anna, written_to), &new, Some(&anna)).await;
        assert_eq!(opened, read(Encryption::Signed));
    }
    let request = |signer: &KeyPair| EncryptRequest {
        content: CONTENT.to_vec(),
        own: new.secret.clone(),
        signer: signer.public.fingerprint.clone(),
        readers: vec![anna.public.clone()],
        now: now(),
    };
    let sealed = PgpEngine.encrypt(request(&new)).await.unwrap();
    let by_new = open(sealed.clone(), &anna, Some(&new)).await;
    assert_eq!(by_new, read(Encryption::Signed));
    for not_in_use in [&old, &anna] {
        let refused = PgpEngine.encrypt(request(not_in_use)).await;
        assert!(refused.is_err(), "revoked, or none of the user's");
    }
    let is_for = async |key: &KeyPair| {
        let readers = vec![key.public.clone()];
        PgpEngine.is_for(sealed.clone(), readers, now()).await
    };
    assert_eq!(is_for(&anna).await, Ok(true));
    assert_eq!(is_for(&old).await, Ok(false));
}

/// What the user gives to others, as another Pulse reads it.
#[tokio::test]
async fn a_public_file_brings_every_key_and_its_state() {
    let old = new_key("me").await;
    let address = EmailAddress::parse("me@pulse.example").unwrap();
    let new = PgpEngine.renew(old.secret.clone(), address.clone());
    let new = new.await.unwrap();

    let file = PgpEngine.public_file(new.secret.clone()).await.unwrap();

    let found = PgpEngine.read_keys(file, now()).await.unwrap();
    let [first, second] = &found[..] else {
        panic!("two keys: {found:?}");
    };
    assert_eq!(
        (&first.public, first.state),
        (&new.public, KeyState::Usable)
    );
    assert_eq!(second.public.fingerprint, old.public.fingerprint);
    assert_eq!(second.state, KeyState::Revoked);
    assert_eq!(first.addresses, [address]);

    let state = async |name: &str| {
        let found = PgpEngine.read_keys(fixture_file(name), now()).await;
        found.unwrap()[0].state
    };
    assert_eq!(state("anna").await, KeyState::Usable);
    // Its owner can still give it another subkey.
    assert_eq!(state("revoked-subkey").await, KeyState::Unusable);
    assert_eq!(state("revoked").await, KeyState::Revoked);
    assert_eq!(state("expired").await, KeyState::Unusable);
    let nothing = PgpEngine.read_keys(b"Hello".to_vec(), now()).await;
    assert!(
        matches!(nothing, Err(CoreError::Validation(_))),
        "{nothing:?}"
    );
}

/// An old message that comes again under a new date is not what its sender
/// says now.
#[tokio::test]
async fn a_signature_counts_only_near_the_date_of_the_message() {
    let (anna, me) = (new_key("anna").await, new_key("me").await);
    let sealed = message(&anna, &me);
    let hours = |hours: i64| Timestamp::from_millis(now().as_millis() + hours * 60 * 60 * 1000);
    for (apart, state) in [
        (-25, Encryption::BadSignature),
        (-23, Encryption::Signed),
        (23, Encryption::Signed),
        (25, Encryption::BadSignature),
    ] {
        let opened = open_dated(sealed.clone(), &me, Some(&anna), hours(apart)).await;
        assert_eq!(opened, read(state), "{apart} hours");
    }
}

/// Someone may hand on a copy without what the owner said last.
#[tokio::test]
async fn copies_of_a_key_are_put_together() {
    let anna = new_key("anna").await;
    let new = PgpEngine
        .renew(
            anna.secret.clone(),
            EmailAddress::parse("anna@pulse.example").unwrap(),
        )
        .await
        .unwrap();
    let file = PgpEngine.public_file(new.secret).await.unwrap();
    let keys = PgpEngine.read_keys(file, now()).await.unwrap();
    let revoked = keys[1].public.clone();
    assert_eq!(revoked.fingerprint, anna.public.fingerprint);
    let state = |key: PublicKey| async move {
        PgpEngine.read_keys(key.bytes, now()).await.unwrap()[0].state
    };

    for (known, copy) in [(&anna.public, &revoked), (&revoked, &anna.public)] {
        let merged = PgpEngine.merge(known.clone(), copy.clone()).await.unwrap();
        assert_eq!(state(merged).await, KeyState::Revoked);
    }
    let same = PgpEngine
        .merge(anna.public.clone(), anna.public.clone())
        .await;
    assert_eq!(same.unwrap(), anna.public, "nothing new");
    let other = PgpEngine.merge(anna.public.clone(), new.public).await;
    assert_eq!(other.unwrap(), anna.public, "another key");

    let junk = |key: &PublicKey| PublicKey {
        bytes: b"junk".to_vec(),
        fingerprint: key.fingerprint.clone(),
    };
    let replaced = PgpEngine.merge(junk(&revoked), revoked.clone()).await;
    assert_eq!(replaced.unwrap(), revoked, "one nobody can read any more");
    let refused = PgpEngine.merge(revoked.clone(), junk(&revoked)).await;
    assert!(matches!(refused, Err(CoreError::Validation(_))));
}
