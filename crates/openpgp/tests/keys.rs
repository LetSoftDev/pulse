//! Which keys Pulse accepts. The files in `fixtures/` were made by GnuPG
//! (`fixtures/make.sh`), dated 2026-01-01 where it matters.

#![allow(clippy::unwrap_used)]

mod common;

use common::{fixture as key, fixture_file as file};
use pulse_core::{EmailAddress, Secret, Timestamp};
use pulse_openpgp::{KeyProblem, MAX_KEY_BYTES, OpenPgpError, PublicKey, SecretKey};

/// 2026-01-10, 2026-06-01 and 2027-01-10.
const DAY_10: Timestamp = Timestamp::from_millis(1_768_003_200_000);
const JUNE: Timestamp = Timestamp::from_millis(1_780_272_000_000);
const NEXT_YEAR: Timestamp = Timestamp::from_millis(1_799_539_200_000);

#[test]
fn usual_keys_are_accepted() {
    for name in ["anna", "rsa", "nist"] {
        assert_eq!(key(name).check(NEXT_YEAR), Ok(()), "{name}");
    }
}

#[test]
fn keys_that_must_not_be_used_say_why() {
    let cases = [
        ("brainpool", KeyProblem::Unsupported),
        ("short", KeyProblem::Unsupported),
        ("short-subkey", KeyProblem::Unsupported),
        ("sha1", KeyProblem::Unsupported),
        ("sign-only", KeyProblem::CannotEncrypt),
        ("expired", KeyProblem::Expired),
        ("expired-subkey", KeyProblem::Expired),
        ("revoked", KeyProblem::Revoked),
        ("revoked-subkey", KeyProblem::Revoked),
    ];
    for (name, problem) in cases {
        assert_eq!(key(name).check(NEXT_YEAR), Err(problem), "{name}");
    }
}

#[test]
fn a_key_is_good_until_its_time_is_over() {
    for name in ["expired", "expired-subkey"] {
        assert_eq!(key(name).check(DAY_10), Ok(()), "{name}");
        assert_eq!(key(name).check(JUNE), Err(KeyProblem::Expired), "{name}");
    }
    // It was made for 30 days too, and then prolonged.
    assert_eq!(key("prolonged").check(JUNE), Ok(()));
}

#[test]
fn a_key_from_the_future_is_not_used_yet() {
    let before = Timestamp::from_millis(DAY_10.as_millis() - 30 * 24 * 60 * 60 * 1000);
    assert!(key("expired").check(before).is_err());
}

#[test]
fn a_strangers_signature_neither_spoils_a_key_nor_stays_on_it() {
    let key = key("signed-by-anna");
    assert_eq!(key.check(NEXT_YEAR), Ok(()));
    let stored = key.to_bytes().unwrap();
    let anna = key_id("anna");
    assert!(
        !stored.windows(anna.len()).any(|part| part == anna),
        "Anna's signature is still there"
    );
}

/// The last eight bytes of a key's fingerprint: its id in signatures.
fn key_id(name: &str) -> Vec<u8> {
    let digits = key(name).fingerprint();
    let digits = &digits.as_str()[24..];
    (0..8)
        .map(|at| u8::from_str_radix(&digits[at * 2..at * 2 + 2], 16).unwrap())
        .collect()
}

#[test]
fn a_key_survives_being_stored() {
    let anna = key("anna");
    let bytes = anna.to_bytes().unwrap();
    assert_eq!(PublicKey::parse(&bytes).unwrap(), anna);
    let text = anna.to_armored().unwrap();
    assert!(text.starts_with("-----BEGIN PGP PUBLIC KEY BLOCK-----"));
    assert_eq!(PublicKey::parse(text.as_bytes()).unwrap(), anna);
}

#[test]
fn a_file_that_is_not_one_key_is_refused() {
    assert_eq!(PublicKey::parse(b"").unwrap_err(), OpenPgpError::NotAKey);
    assert_eq!(
        PublicKey::parse(b"Hello").unwrap_err(),
        OpenPgpError::NotAKey
    );
    assert_eq!(
        PublicKey::parse(&file("two-keys")).unwrap_err(),
        OpenPgpError::SeveralKeys
    );
    let two_blocks = [file("anna"), file("nist")].concat();
    assert_eq!(
        PublicKey::parse(&two_blocks).unwrap_err(),
        OpenPgpError::SeveralKeys
    );
    assert_eq!(
        PublicKey::parse(&vec![b'a'; MAX_KEY_BYTES + 1]).unwrap_err(),
        OpenPgpError::TooLarge
    );
}

#[test]
fn a_changed_key_is_never_used() {
    // Every byte in turn: the key is refused, or what it proves about
    // itself is still the same key.
    let anna = key("anna");
    let bytes = anna.to_bytes().unwrap();
    for at in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[at] ^= 0x01;
        if let Ok(read) = PublicKey::parse(&changed)
            && read.check(NEXT_YEAR).is_ok()
        {
            assert_eq!(read.fingerprint(), anna.fingerprint(), "byte {at}");
        }
    }
}

#[test]
fn an_own_key_is_new_each_time_and_survives_the_keychain() {
    let address = EmailAddress::parse("me@pulse.example").unwrap();
    let mine = SecretKey::generate(&address).unwrap();
    let other = SecretKey::generate(&address).unwrap();
    let public = mine.public_key();
    assert_ne!(public.fingerprint(), other.public_key().fingerprint());
    assert_eq!(public.fingerprint().as_str().len(), 40);
    assert_eq!(public.check(NEXT_YEAR), Ok(()));
    let restored = SecretKey::from_secret(&mine.to_secret().unwrap()).unwrap();
    assert_eq!(restored.public_key(), public);
    // Autocrypt's own limit for the whole header is 10 KiB.
    assert!(public.to_bytes().unwrap().len() < 1024);
}

#[test]
fn a_public_key_is_not_taken_for_an_own_one() {
    let public = key("anna").to_bytes().unwrap();
    assert_eq!(
        SecretKey::from_secret(&Secret::new(public)).unwrap_err(),
        OpenPgpError::NotAKey
    );
}

#[test]
fn debug_shows_nothing_of_a_key() {
    let address = EmailAddress::parse("me@pulse.example").unwrap();
    let mine = SecretKey::generate(&address).unwrap();
    let public = mine.public_key();
    assert_eq!(format!("{mine:?}"), "SecretKey([redacted])");
    assert_eq!(format!("{public:?}"), "PublicKey([redacted])");
    assert_eq!(
        format!("{:?}", public.fingerprint()),
        "Fingerprint([redacted])"
    );
}
