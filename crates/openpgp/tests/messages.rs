//! Encrypting, decrypting, and what must not be readable.

#![allow(clippy::unwrap_used)]

mod common;

use common::{fixture, in_days, now};
use pulse_openpgp::{
    KeyProblem, MAX_MESSAGE_BYTES, OpenPgpError, SecretKey, SignatureCheck, decrypt, encrypt,
};

const TEXT: &[u8] = "Привет! Shall we meet at 10?".as_bytes();

fn person(name: &str) -> SecretKey {
    common::person(name).0
}

#[test]
fn the_reader_and_the_sender_can_open_it_and_nobody_else() {
    let (anna, ben, eve) = (person("anna"), person("ben"), person("eve"));
    let message = encrypt(TEXT, &anna, &[ben.public_key()], now()).unwrap();
    assert!(message.starts_with("-----BEGIN PGP MESSAGE-----"));
    for reader in [&ben, &anna] {
        let opened = decrypt(
            message.as_bytes(),
            std::slice::from_ref(reader),
            &[anna.public_key()],
            now(),
        )
        .unwrap();
        assert_eq!(&*opened.content, TEXT);
        assert_eq!(
            opened.signature,
            SignatureCheck::Valid(anna.public_key().fingerprint())
        );
    }
    assert_eq!(
        decrypt(message.as_bytes(), &[eve], &[], now()).unwrap_err(),
        OpenPgpError::NoMatchingKey
    );
    assert_eq!(
        decrypt(message.as_bytes(), &[], &[], now()).unwrap_err(),
        OpenPgpError::NoMatchingKey
    );
}

#[test]
fn an_older_key_still_reads_old_mail() {
    let (anna, old, new) = (person("anna"), person("ben"), person("ben"));
    let message = encrypt(TEXT, &anna, &[old.public_key()], now()).unwrap();
    let opened = decrypt(message.as_bytes(), &[new, old], &[], now()).unwrap();
    assert_eq!(&*opened.content, TEXT);
}

#[test]
fn a_signature_by_an_unknown_key_is_not_called_valid() {
    let (anna, ben, eve) = (person("anna"), person("ben"), person("eve"));
    // Eve writes as Anna: anyone has Ben's public key.
    let message = encrypt(TEXT, &eve, &[ben.public_key()], now()).unwrap();
    let opened = decrypt(message.as_bytes(), &[ben], &[anna.public_key()], now()).unwrap();
    assert_eq!(opened.signature, SignatureCheck::UnknownKey);
}

#[test]
fn a_signature_dated_in_the_future_is_invalid() {
    let (anna, ben) = (person("anna"), person("ben"));
    let message = encrypt(TEXT, &anna, &[ben.public_key()], in_days(30)).unwrap();
    let opened = decrypt(message.as_bytes(), &[ben], &[anna.public_key()], now()).unwrap();
    assert_eq!(opened.signature, SignatureCheck::Invalid);
}

#[test]
fn nothing_is_encrypted_if_one_key_must_not_be_used() {
    let (anna, ben) = (person("anna"), person("ben"));
    for (name, problem) in [
        ("revoked", KeyProblem::Revoked),
        ("expired", KeyProblem::Expired),
        ("sign-only", KeyProblem::CannotEncrypt),
        ("short", KeyProblem::Unsupported),
    ] {
        assert_eq!(
            encrypt(TEXT, &anna, &[ben.public_key(), fixture(name)], now()),
            Err(OpenPgpError::Key(problem)),
            "{name}"
        );
    }
}

#[test]
fn every_accepted_kind_of_key_can_be_written_to() {
    let anna = person("anna");
    let readers = [fixture("anna"), fixture("rsa"), fixture("nist")];
    let message = encrypt(TEXT, &anna, &readers, now()).unwrap();
    // The sender's own copy opens; `gnupg.rs` opens the others.
    assert!(decrypt(message.as_bytes(), &[anna], &[], now()).is_ok());
}

/// The message inside the text form.
fn to_binary(message: &str) -> Vec<u8> {
    use pgp::armor::Dearmor;
    use std::io::Read;
    let mut bytes = Vec::new();
    Dearmor::new(message.as_bytes())
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

#[test]
fn a_changed_or_cut_message_shows_nothing() {
    let (anna, ben) = (person("anna"), person("ben"));
    let message = to_binary(&encrypt(TEXT, &anna, &[ben.public_key()], now()).unwrap());
    let own = [ben];
    let senders = [anna.public_key()];
    let whole = decrypt(&message, &own, &senders, now()).unwrap();
    assert_eq!(&*whole.content, TEXT);
    let mut refused = 0;
    for at in 0..message.len() {
        let mut changed = message.clone();
        changed[at] ^= 0x01;
        match decrypt(&changed, &own, &senders, now()) {
            Err(_) => refused += 1,
            // The part for the other reader is not Ben's to check.
            Ok(opened) => {
                assert_eq!(&*opened.content, TEXT, "byte {at}");
                assert_eq!(opened.signature, whole.signature, "byte {at}");
            }
        }
        assert!(
            decrypt(&message[..at], &own, &senders, now()).is_err(),
            "cut at {at}"
        );
    }
    assert!(refused > message.len() / 2, "only {refused} refused");
}

#[test]
fn what_is_not_an_encrypted_message_is_refused() {
    let ben = person("ben");
    let key = ben.public_key().to_armored().unwrap();
    for bytes in [&b""[..], b"Hello", key.as_bytes()] {
        assert_eq!(
            decrypt(bytes, std::slice::from_ref(&ben), &[], now()).unwrap_err(),
            OpenPgpError::Damaged
        );
    }
}

#[test]
fn too_much_is_refused() {
    let ben = person("ben");
    let huge = vec![0; MAX_MESSAGE_BYTES + 1];
    assert_eq!(
        encrypt(&huge, &ben, &[], now()).unwrap_err(),
        OpenPgpError::TooLarge
    );
    assert_eq!(
        decrypt(&huge, &[ben], &[], now()).unwrap_err(),
        OpenPgpError::TooLarge
    );
}

#[test]
fn debug_shows_nothing_of_the_text() {
    let ben = person("ben");
    let message = encrypt(TEXT, &ben, &[], now()).unwrap();
    let opened = decrypt(message.as_bytes(), &[ben], &[], now()).unwrap();
    assert!(!format!("{opened:?}").contains("meet"));
}
