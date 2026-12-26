//! Messages no honest mail program makes.

#![allow(clippy::unwrap_used)]

mod common;

use common::{Recipe, encrypt_packets, now, person, read};
use pgp::composed::{KeyType, MessageBuilder, SecretKeyParamsBuilder};
use pgp::crypto::aead::{AeadAlgorithm, ChunkSize};
use pgp::crypto::hash::HashAlgorithm;
use pgp::crypto::sym::SymmetricKeyAlgorithm;
use pgp::packet::{Notation, PacketTrait, SignatureConfig, SignatureType, SubpacketData};
use pgp::types::{KeyDetails, Password};
use pulse_openpgp::{Decrypted, MAX_MESSAGE_BYTES, OpenPgpError, SignatureCheck, decrypt};

/// A text of five bytes, as a packet.
const TEXT: &[u8] = b"\xcb\x0bb\x00\x00\x00\x00\x00Hello";

/// Announces a signature that comes after the text.
const ANNOUNCED: &[u8] = b"\xc4\x0d\x03\x00\x08\x16\x01\x02\x03\x04\x05\x06\x07\x08\x01";

/// Puts packets into a packet for compressed data, by the method "none".
fn wrap(packets: &[u8]) -> Vec<u8> {
    let length = u32::try_from(packets.len() + 1).unwrap();
    [&[0xc8, 0xff], &length.to_be_bytes()[..], &[0], packets].concat()
}

/// What Ben sees of these packets, encrypted to him.
fn open_packets(packets: &[u8]) -> Result<Decrypted, OpenPgpError> {
    let (ben, ben_raw) = person("ben");
    decrypt(&encrypt_packets(packets, &ben_raw), &[ben], &[], now())
}

#[test]
fn only_a_text_with_its_signatures_is_opened() {
    let anna = person("anna").1;
    let hidden = encrypt_packets(TEXT, &anna);
    // With a signature that follows, or `pgp` itself would refuse it.
    let signed = |packets: &[u8]| {
        let mut signed = [ANNOUNCED, packets].concat();
        SignatureConfig::v4(
            SignatureType::Binary,
            anna.primary_key.algorithm(),
            HashAlgorithm::Sha256,
        )
        .sign(&anna.primary_key, &Password::empty(), &b"Hello"[..])
        .unwrap()
        .to_writer_with_header(&mut signed)
        .unwrap();
        signed
    };
    for good in [TEXT.to_vec(), wrap(TEXT), signed(TEXT), wrap(&signed(TEXT))] {
        assert_eq!(&*open_packets(&good).unwrap().content, b"Hello");
    }
    let nested = [
        ("nothing", Vec::new()),
        ("two texts", TEXT.repeat(2)),
        ("packed twice", wrap(&wrap(TEXT))),
        ("signed, then packed", signed(&wrap(TEXT))),
        ("a message in a message", hidden.clone()),
        ("a message in a packed one", wrap(&hidden)),
        ("a signed message", signed(&hidden)),
        ("a text and something", [TEXT, &wrap(TEXT)].concat()),
    ];
    for (name, packets) in nested {
        assert_eq!(
            open_packets(&packets).unwrap_err(),
            OpenPgpError::Damaged,
            "{name}"
        );
    }
}

#[test]
fn a_flood_of_packets_is_refused_before_it_is_parsed() {
    // `pgp` would keep them all in memory, and then say `Damaged`: there
    // are no signatures after the text.
    let flood = [&ANNOUNCED.repeat(100_000), TEXT].concat();
    for packets in [wrap(&flood), flood] {
        assert_eq!(open_packets(&packets).unwrap_err(), OpenPgpError::TooLarge);
    }
}

#[test]
fn a_huge_signature_is_refused_before_it_is_parsed() {
    // Version 6 allows millions of empty statements in one signature.
    let size = 200_000_u32;
    let statements = [1, 100].repeat(size as usize / 2);
    let body = [&[6, 0, 27, 8], &size.to_be_bytes()[..], &statements].concat();
    let length = u32::try_from(body.len()).unwrap().to_be_bytes();
    let packets = [&[0xc2, 0xff], &length[..], &body, TEXT].concat();
    assert_eq!(open_packets(&packets).unwrap_err(), OpenPgpError::TooLarge);
}

#[test]
fn a_message_for_a_crowd_of_readers_is_refused() {
    let (ben, ben_raw) = person("ben");
    let message = encrypt_packets(TEXT, &ben_raw);
    // The first packet is the one for Ben: 0xc1, its length, its body.
    let reader = &message[..usize::from(message[1]) + 2];
    let crowd = |count| {
        let message = [&reader.repeat(count), &message[..]].concat();
        decrypt(&message, std::slice::from_ref(&ben), &[], now())
    };
    assert!(crowd(10).is_ok());
    assert_eq!(crowd(2000).unwrap_err(), OpenPgpError::TooLarge);
}

#[test]
fn a_text_signed_for_someone_else_is_not_valid() {
    // Eve got a signed text from Anna and passes it on to Ben, as if Anna
    // had written it to him.
    let ((anna, anna_raw), (ben, ben_raw), (_, eve_raw)) =
        (person("anna"), person("ben"), person("eve"));
    let check = |named_reader| {
        let message = Recipe {
            named_reader,
            ..Recipe::signed_by(&anna_raw.primary_key)
        }
        .encrypted_to(&ben_raw);
        let own = std::slice::from_ref(&ben);
        decrypt(&message, own, &[anna.public_key()], now())
            .unwrap()
            .signature
    };
    let valid = SignatureCheck::Valid(anna.public_key().fingerprint());
    assert_eq!(check(Some(&eve_raw)), SignatureCheck::Invalid);
    assert_eq!(check(Some(&ben_raw)), valid);
    // Most programs name nobody.
    assert_eq!(check(None), valid);
}

#[test]
fn a_message_without_a_signature_says_so() {
    let (ben, ben_raw) = person("ben");
    let message = Recipe::default().encrypted_to(&ben_raw);
    let opened = decrypt(&message, &[ben], &[], now()).unwrap();
    assert_eq!(&*opened.content, b"Hello");
    assert_eq!(opened.signature, SignatureCheck::Unsigned);
}

#[test]
fn a_signature_with_a_broken_hash_is_not_valid() {
    let (ben, ben_raw) = person("ben");
    // An RSA key: `pgp` itself refuses SHA-1 only with elliptic curves.
    let anna_raw = SecretKeyParamsBuilder::default()
        .key_type(KeyType::Rsa(2048))
        .can_certify(true)
        .can_sign(true)
        .primary_user_id("<anna@pulse.example>".into())
        .build()
        .unwrap()
        .generate(&mut rand::rng())
        .unwrap();
    let anna = read(&anna_raw.to_public_key());
    let check = |hash| {
        let message = Recipe {
            hash,
            ..Recipe::signed_by(&anna_raw.primary_key)
        }
        .encrypted_to(&ben_raw);
        let own = std::slice::from_ref(&ben);
        decrypt(&message, own, std::slice::from_ref(&anna), now())
            .unwrap()
            .signature
    };
    assert_eq!(
        check(HashAlgorithm::Sha256),
        SignatureCheck::Valid(anna.fingerprint())
    );
    assert_eq!(check(HashAlgorithm::Sha1), SignatureCheck::Invalid);
}

#[test]
fn a_signature_with_a_condition_nobody_knows_is_not_valid() {
    let ((anna, anna_raw), (ben, ben_raw)) = (person("anna"), person("ben"));
    let condition = SubpacketData::Notation(Notation {
        readable: true,
        name: b"only-if@pulse.example"[..].into(),
        value: b"it rains"[..].into(),
    });
    let message = Recipe {
        critical: Some(condition),
        ..Recipe::signed_by(&anna_raw.primary_key)
    }
    .encrypted_to(&ben_raw);
    let opened = decrypt(&message, &[ben], &[anna.public_key()], now()).unwrap();
    assert_eq!(opened.signature, SignatureCheck::Invalid);
}

#[test]
fn a_small_message_does_not_unpack_to_a_huge_one() {
    let (ben, ben_raw) = person("ben");
    let message = Recipe {
        text: vec![0; MAX_MESSAGE_BYTES + 1],
        packed: true,
        ..Recipe::default()
    }
    .encrypted_to(&ben_raw);
    assert!(message.len() < 1024 * 1024, "{} bytes", message.len());
    assert_eq!(
        decrypt(&message, &[ben], &[], now()).unwrap_err(),
        OpenPgpError::TooLarge
    );
}

#[test]
fn a_message_with_a_crowd_of_signatures_is_refused() {
    let ((anna, anna_raw), (ben, ben_raw)) = (person("anna"), person("ben"));
    let open = |count| {
        let message = Recipe {
            signers: vec![&anna_raw.primary_key; count],
            ..Recipe::default()
        }
        .encrypted_to(&ben_raw);
        let own = std::slice::from_ref(&ben);
        decrypt(&message, own, &[anna.public_key()], now())
    };
    let valid = SignatureCheck::Valid(anna.public_key().fingerprint());
    assert_eq!(open(8).unwrap().signature, valid);
    assert_eq!(open(9).unwrap_err(), OpenPgpError::TooLarge);
}

#[test]
fn the_newer_container_is_read_and_protected_too() {
    let (ben, ben_raw) = person("ben");
    let mut rng = rand::rng();
    let mut builder = MessageBuilder::from_bytes("", vec![b'a'; 500]).seipd_v2(
        &mut rng,
        SymmetricKeyAlgorithm::AES256,
        AeadAlgorithm::Ocb,
        ChunkSize::C64B,
    );
    builder
        .encrypt_to_key(&mut rng, &ben_raw.to_public_key().public_subkeys[0])
        .unwrap();
    let message = builder.to_vec(&mut rng).unwrap();
    let open = |message: &[u8]| decrypt(message, std::slice::from_ref(&ben), &[], now());
    assert_eq!(*open(&message).unwrap().content, [b'a'; 500]);
    for at in 0..message.len() {
        assert!(open(&message[..at]).is_err(), "cut at {at}");
        let mut changed = message.clone();
        changed[at] ^= 0x01;
        if let Ok(opened) = open(&changed) {
            assert_eq!(*opened.content, [b'a'; 500], "byte {at}");
        }
    }
}
