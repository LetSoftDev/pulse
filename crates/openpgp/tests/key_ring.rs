//! A key that was replaced (ADR 0028), and files with several keys.

#![allow(clippy::unwrap_used)]

mod common;

use common::{fixture, fixture_file as file, in_days, now, person, read};
use pulse_core::{EmailAddress, Secret, Timestamp};
use pulse_openpgp::{
    KeyProblem, KeyRing, OpenPgpError, PublicKey, SecretKey, SignatureCheck, decrypt, encrypt,
    is_for,
};

const CONTENT: &[u8] = b"At noon";

fn me() -> EmailAddress {
    EmailAddress::parse("me@pulse.example").unwrap()
}

/// A ring whose first key was replaced; and that first key.
fn renewed() -> (KeyRing, SecretKey) {
    let old = SecretKey::generate(&me()).unwrap();
    (KeyRing::new(old.clone()).renew(&me()).unwrap(), old)
}

fn publics(ring: &KeyRing) -> Vec<PublicKey> {
    ring.keys().iter().map(SecretKey::public_key).collect()
}

/// `text` from Anna to `reader`.
fn from_anna(reader: &PublicKey) -> String {
    let (anna, _) = person("anna");
    encrypt(CONTENT, &anna, std::slice::from_ref(reader), now()).unwrap()
}

#[test]
fn a_replaced_key_is_revoked_and_still_reads() {
    let (ring, old) = renewed();
    let [new, revoked] = &publics(&ring)[..] else {
        panic!("two keys");
    };
    assert_eq!(new.check(in_days(1)), Ok(()));
    assert_eq!(revoked.fingerprint(), old.public_key().fingerprint());
    assert_eq!(revoked.check(in_days(1)), Err(KeyProblem::Revoked));
    assert!(revoked.is_revoked() && !new.is_revoked());

    for reader in [&old.public_key(), new] {
        let message = from_anna(reader);
        let opened = decrypt(message.as_bytes(), ring.keys(), &[], now()).unwrap();
        assert_eq!(opened.content.as_slice(), CONTENT);
    }
}

/// Whoever took the old secret cannot write as the user any more.
#[test]
fn a_replaced_key_signs_nothing() {
    let (ring, old) = renewed();
    let (ben, _) = person("ben");
    let message = encrypt(CONTENT, &old, &[ben.public_key()], now()).unwrap();
    let signed = |known: PublicKey| {
        let own = std::slice::from_ref(&ben);
        let opened = decrypt(message.as_bytes(), own, &[known], now()).unwrap();
        opened.signature
    };
    let before = signed(old.public_key());
    assert!(matches!(before, SignatureCheck::Valid(_)), "{before:?}");
    let after = signed(publics(&ring).remove(1));
    assert!(!matches!(after, SignatureCheck::Valid(_)), "{after:?}");
}

#[test]
fn a_ring_survives_the_keychain_whole() {
    let (ring, _) = renewed();
    let ring = ring.renew(&me()).unwrap();
    let restored = KeyRing::from_secret(&ring.to_secret().unwrap()).unwrap();
    assert_eq!(publics(&restored), publics(&ring));
    assert_eq!(publics(&ring).len(), 3);
    for key in publics(&ring) {
        let found = restored.find(&key.fingerprint()).unwrap();
        assert_eq!(found.public_key(), key);
    }
    let (_, stranger) = renewed();
    let stranger = stranger.public_key().fingerprint();
    assert!(restored.find(&stranger).is_none());

    // One key, as it was kept before there were rings.
    let one = SecretKey::generate(&me()).unwrap();
    let read = KeyRing::from_secret(&one.to_secret().unwrap()).unwrap();
    assert_eq!(publics(&read), [one.public_key()]);

    // A part of it lost must not go unnoticed: the next change would delete
    // the rest.
    let whole = ring.to_secret().unwrap();
    let cut = whole.expose()[..whole.expose().len() - 20].to_vec();
    let public = fixture("anna").to_bytes().unwrap();
    for broken in [cut, public, Vec::new(), b"junk".to_vec()] {
        let refused = KeyRing::from_secret(&Secret::new(broken)).unwrap_err();
        assert_eq!(refused, OpenPgpError::NotAKey);
    }
    assert!(!format!("{ring:?}").contains("pulse"));
}

#[test]
fn the_public_file_tells_which_key_was_revoked() {
    let (ring, _) = renewed();
    let text = ring.to_armored_public().unwrap();
    let start = b"-----BEGIN PGP PUBLIC KEY BLOCK-----";
    assert!(text.starts_with(start));
    let read = PublicKey::parse_file(&text).unwrap();
    assert_eq!(read, publics(&ring));
}

#[test]
fn a_file_may_hold_several_keys() {
    let numbers = |file: &[u8]| {
        let keys = PublicKey::parse_file(file).unwrap();
        let numbers = keys.iter().map(PublicKey::fingerprint);
        numbers.collect::<Vec<_>>()
    };
    let of = |name: &str| fixture(name).fingerprint();
    assert_eq!(numbers(&file("anna")), [of("anna")]);
    assert_eq!(numbers(&file("two-keys")), [of("rsa"), of("nist")]);
    let letter = [
        b"Hi, my key:\r\n\r\n".to_vec(),
        file("anna"),
        file("revoked"),
    ]
    .concat();
    assert_eq!(numbers(&letter), [of("anna"), of("revoked")]);
    let binary = fixture("anna").to_bytes().unwrap();
    assert_eq!(numbers(&binary), [of("anna")]);
    // A version of keys nobody has yet: it takes no other key with it.
    let mut unknown = binary.clone();
    let version = if unknown[0] == 0x99 { 3 } else { 2 };
    assert_eq!(unknown[version], 4, "the version of the first key");
    unknown[version] = 99;
    let rsa = fixture("rsa").to_bytes().unwrap();
    assert_eq!(numbers(&[unknown, rsa].concat()), [of("rsa")]);

    let (anna, _) = person("anna");
    let secret = anna.to_secret().unwrap().expose().to_vec();
    for nothing in [b"".to_vec(), b"Hello".to_vec(), secret] {
        let refused = PublicKey::parse_file(&nothing).unwrap_err();
        assert_eq!(refused, OpenPgpError::NotAKey);
    }
    let many = binary.repeat(33);
    let refused = PublicKey::parse_file(&many).unwrap_err();
    assert_eq!(refused, OpenPgpError::SeveralKeys);
}

#[test]
fn a_key_says_whose_it_is_and_since_when() {
    let anna = fixture("anna");
    let address = EmailAddress::parse("anna@pulse.example").unwrap();
    assert_eq!(anna.addresses(now()), [address]);
    // `make.sh` dates them.
    let first_of = |day: i64| Timestamp::from_millis(1_767_225_600_000 + day * 86_400_000);
    assert_eq!(anna.last_statement(), first_of(0));
    assert_eq!(fixture("prolonged").last_statement(), first_of(14));
    let (ring, old) = renewed();
    assert!(publics(&ring)[1].last_statement() >= old.public_key().last_statement());
}

/// A name the owner took back is not theirs any more.
#[test]
fn a_withdrawn_name_does_not_count() {
    use common::Statement;
    use pgp::packet::SignatureType;
    let (_, anna) = person("anna");
    let mut key = anna.to_public_key();
    assert_eq!(read(&key).addresses(now()).len(), 1);
    let withdrawn = Statement::new(&anna, SignatureType::CertRevocation).on_name();
    key.details.users[0].signatures.push(withdrawn);
    assert_eq!(read(&key).addresses(now()), []);
}

#[test]
fn a_message_tells_whose_key_it_is_for() {
    let (anna, ben) = (person("anna").0.public_key(), person("ben").0.public_key());
    let (ring, old) = renewed();
    let message = from_anna(&anna);
    let is_for = |keys: &[&PublicKey], at| {
        let keys: Vec<PublicKey> = keys.iter().copied().cloned().collect();
        is_for(message.as_bytes(), &keys, at).unwrap()
    };
    assert!(is_for(&[&anna], now()) && is_for(&[], now()));
    assert!(!is_for(&[&ben], now()) && !is_for(&[&anna, &ben], now()));

    // Nobody is to use a key that was replaced since.
    let message = from_anna(&old.public_key());
    let fits = |key: &PublicKey| {
        let keys = std::slice::from_ref(key);
        pulse_openpgp::is_for(message.as_bytes(), keys, now()).unwrap()
    };
    assert!(fits(&old.public_key()));
    assert!(!fits(&publics(&ring)[1]) && !fits(&publics(&ring)[0]));
    let nonsense = pulse_openpgp::is_for(b"nonsense", &[], now());
    assert!(nonsense.is_err());
}
