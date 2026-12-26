//! One test for each rule of `src/policy.rs` that the keys in `fixtures/`
//! do not reach. The keys here are made and signed for the occasion.

#![allow(clippy::unwrap_used)]

mod common;

use common::{Recipe, Statement, can, days, in_days, now, person, read, to_pgp};
use pgp::composed::{
    EncryptionCaps, Esk, KeyType, Message, SecretKeyParamsBuilder, SignedPublicKey,
    SignedSecretKey, SubkeyParamsBuilder,
};
use pgp::crypto::ecc_curve::ECCCurve;
use pgp::crypto::hash::HashAlgorithm;
use pgp::packet::{Notation, PacketTrait, Signature, SignatureType, Subpacket, SubpacketData};
use pgp::ser::Serialize;
use pgp::types::Password;
use pulse_core::Timestamp;
use pulse_openpgp::{KeyProblem, PublicKey, SignatureCheck, decrypt, encrypt};

const NAME: SignatureType = SignatureType::CertPositive;
const KEY: SignatureType = SignatureType::Key;
const SUBKEY: SignatureType = SignatureType::SubkeyBinding;

/// The flags of the primary key of a usual person.
fn signs() -> SubpacketData {
    can(|flags| {
        flags.set_certify(true);
        flags.set_sign(true);
    })
}

fn encrypts() -> SubpacketData {
    can(|flags| flags.set_encrypt_comms(true))
}

/// The key of `person` with nothing but `signature` on its name.
fn named(person: &SignedSecretKey, signature: Signature) -> SignedPublicKey {
    let mut key = person.to_public_key();
    key.details.users[0].signatures = vec![signature];
    key
}

/// What Ben is told about a text signed by the first key of `author` at
/// `signed_at`, if he has `key` for them and reads it in 60 days.
fn check(author: &SignedSecretKey, key: &SignedPublicKey, signed_at: Timestamp) -> SignatureCheck {
    let (ben, ben_raw) = person("ben");
    let message = Recipe {
        signed_at,
        ..Recipe::signed_by(&author.primary_key)
    }
    .encrypted_to(&ben_raw);
    decrypt(&message, &[ben], &[read(key)], in_days(60))
        .unwrap()
        .signature
}

fn valid(key: &SignedPublicKey) -> SignatureCheck {
    SignatureCheck::Valid(read(key).fingerprint())
}

/// A key of RSA all through, with one subkey to sign and one to encrypt:
/// only with RSA does `pgp` itself accept a signature with SHA-1.
fn rsa_person() -> SignedSecretKey {
    let kind = KeyType::Rsa(2048);
    let subkey = |encrypts: bool| {
        let mut subkey = SubkeyParamsBuilder::default();
        subkey.key_type(kind.clone());
        if encrypts {
            subkey.can_encrypt(EncryptionCaps::All);
        } else {
            subkey.can_sign(true);
        }
        subkey.build().unwrap()
    };
    SecretKeyParamsBuilder::default()
        .key_type(kind.clone())
        .can_certify(true)
        .primary_user_id("<anna@pulse.example>".into())
        .subkey(subkey(false))
        .subkey(subkey(true))
        .build()
        .unwrap()
        .generate(&mut rand::rng())
        .unwrap()
}

/// The agreement of Anna's first subkey to belong to her key.
fn agreement(anna: &SignedSecretKey, hash: HashAlgorithm) -> SubpacketData {
    let subkey = &anna.secret_subkeys[0].key;
    common::agreement(subkey, subkey.public_key(), anna, hash)
}

#[test]
fn a_key_must_not_hang_on_a_broken_hash() {
    let anna = rsa_person();
    let (sha1, sha256) = (HashAlgorithm::Sha1, HashAlgorithm::Sha256);
    let on_name = |hash| {
        let signature = Statement::new(&anna, NAME).hash(hash).says(signs());
        read(&named(&anna, signature.on_name())).check(now())
    };
    assert_eq!(on_name(sha256), Ok(()));
    assert_eq!(on_name(sha1), Err(KeyProblem::Unsupported));

    let on_subkey = |hash| {
        let mut key = anna.to_public_key();
        let subkey = &mut key.public_subkeys[1];
        subkey.signatures = vec![
            Statement::new(&anna, SUBKEY)
                .hash(hash)
                .says(encrypts())
                .on_subkey(&subkey.key),
        ];
        read(&key).check(now())
    };
    assert_eq!(on_subkey(sha256), Ok(()));
    assert_eq!(on_subkey(sha1), Err(KeyProblem::CannotEncrypt));

    let (ben, ben_raw) = person("ben");
    let message = Recipe::signed_by(&anna.secret_subkeys[0].key).encrypted_to(&ben_raw);
    let on_agreement = |hash| {
        let mut key = anna.to_public_key();
        let subkey = &mut key.public_subkeys[0];
        subkey.signatures = vec![
            Statement::new(&anna, SUBKEY)
                .says(can(|flags| flags.set_sign(true)))
                .says(agreement(&anna, hash))
                .on_subkey(&subkey.key),
        ];
        let own = std::slice::from_ref(&ben);
        let opened = decrypt(&message, own, &[read(&key)], now()).unwrap();
        (opened.signature, valid(&key))
    };
    let (signature, valid) = on_agreement(sha256);
    assert_eq!(signature, valid);
    assert_eq!(on_agreement(sha1).0, SignatureCheck::UnknownKey);
}

/// Some programs write the agreement of a subkey where anybody can write. It
/// is kept, without what others added there.
#[test]
fn an_agreement_that_is_not_signed_itself_counts() {
    let anna = rsa_person();
    let (ben, ben_raw) = person("ben");
    let mut key = anna.to_public_key();
    let subkey = &mut key.public_subkeys[0];
    let mut binding = Statement::new(&anna, SUBKEY)
        .says(can(|flags| flags.set_sign(true)))
        .on_subkey(&subkey.key);
    let note = |text: &str| SubpacketData::PolicyURI(text.repeat(1000));
    let mut agreed = agreement(&anna, HashAlgorithm::Sha256);
    if let SubpacketData::EmbeddedSignature(agreed) = &mut agreed {
        let note = Subpacket::regular(note("a")).unwrap();
        agreed.unhashed_subpacket_push(note).unwrap();
    }
    for data in [note("b"), agreed, note("c")] {
        let packet = Subpacket::regular(data).unwrap();
        binding.unhashed_subpacket_push(packet).unwrap();
    }
    subkey.signatures = vec![binding];
    let size = key.to_bytes().unwrap().len();

    let read = read(&key);

    assert_eq!(read.to_bytes().unwrap().len() / 1000, size / 1000 - 3);
    let message = Recipe::signed_by(&anna.secret_subkeys[0].key).encrypted_to(&ben_raw);
    let own = std::slice::from_ref(&ben);
    let opened = decrypt(&message, own, &[read], now()).unwrap();
    assert_eq!(opened.signature, valid(&key));
}

#[test]
fn a_key_with_a_condition_nobody_knows_is_not_used() {
    let (_, anna) = person("anna");
    let notation = SubpacketData::Notation(Notation {
        readable: true,
        name: b"only-if@pulse.example"[..].into(),
        value: b"it rains"[..].into(),
    });
    let experiment = SubpacketData::Experimental(101, b"it rains"[..].into());
    for condition in [notation, experiment] {
        let mut statement = Statement::new(&anna, NAME).says(signs());
        statement.critical = Some(condition);
        let key = named(&anna, statement.on_name());
        assert_eq!(read(&key).check(now()), Err(KeyProblem::Unsupported));
    }
}

#[test]
fn a_subkey_of_a_kind_pulse_does_not_accept_signs_nothing() {
    let subkey = SubkeyParamsBuilder::default()
        .key_type(KeyType::ECDSA(ECCCurve::Secp256k1))
        .can_sign(true)
        .build()
        .unwrap();
    let anna = SecretKeyParamsBuilder::default()
        .key_type(KeyType::Ed25519Legacy)
        .can_certify(true)
        .primary_user_id("<anna@pulse.example>".into())
        .subkey(subkey)
        .build()
        .unwrap()
        .generate(&mut rand::rng())
        .unwrap();
    let (ben, ben_raw) = person("ben");
    let message = Recipe::signed_by(&anna.secret_subkeys[0].key).encrypted_to(&ben_raw);
    let senders = [read(&anna.to_public_key())];
    let opened = decrypt(&message, &[ben], &senders, now()).unwrap();
    assert_eq!(opened.signature, SignatureCheck::Invalid);
}

#[test]
fn a_statement_about_a_key_can_run_out_itself() {
    let (_, anna) = person("anna");
    let statement = Statement::new(&anna, NAME)
        .says(signs())
        .says(SubpacketData::SignatureExpirationTime(days(10)));
    let key = read(&named(&anna, statement.on_name()));
    assert_eq!(key.check(in_days(5)), Ok(()));
    assert_eq!(key.check(in_days(60)), Err(KeyProblem::Unsupported));
}

#[test]
fn a_key_whose_only_name_was_withdrawn_is_not_used() {
    let (_, anna) = person("anna");
    let mut key = anna.to_public_key();
    assert_eq!(read(&key).check(now()), Ok(()));
    let withdrawn = Statement::new(&anna, SignatureType::CertRevocation).on_name();
    key.details.users[0].signatures.push(withdrawn);
    assert_eq!(read(&key).check(now()), Err(KeyProblem::Unsupported));
}

#[test]
fn what_a_key_says_about_itself_is_put_together() {
    // The name says until when, and what for; the key itself, later, says
    // neither. That must not make the key live forever, nor stop it from
    // signing.
    let (_, anna) = person("anna");
    let on_name = Statement::new(&anna, NAME)
        .says(signs())
        .says(SubpacketData::KeyExpirationTime(days(10)));
    let mut key = named(&anna, on_name.on_name());
    key.details.direct_signatures = vec![Statement::new(&anna, KEY).on_key()];
    assert_eq!(read(&key).check(in_days(5)), Ok(()));
    assert_eq!(read(&key).check(in_days(60)), Err(KeyProblem::Expired));
    assert_eq!(check(&anna, &key, in_days(5)), valid(&key));

    // Where both speak, the newer one counts.
    let lives = |count, kind, made| {
        Statement::new(&anna, kind)
            .made(made)
            .says(signs())
            .says(SubpacketData::KeyExpirationTime(days(count)))
    };
    for (on_key, on_name, result) in [(100, 10, Err(KeyProblem::Expired)), (10, 100, Ok(()))] {
        let mut key = named(&anna, lives(on_name, NAME, in_days(3)).on_name());
        key.details.direct_signatures = vec![lives(on_key, KEY, now()).on_key()];
        assert_eq!(read(&key).check(in_days(60)), result);
    }

    // And the other way round.
    let mut key = named(&anna, Statement::new(&anna, NAME).says(signs()).on_name());
    let on_key = Statement::new(&anna, KEY).says(SubpacketData::KeyExpirationTime(days(10)));
    key.details.direct_signatures = vec![on_key.on_key()];
    assert_eq!(read(&key).check(in_days(60)), Err(KeyProblem::Expired));
}

#[test]
fn a_revocation_counts_wherever_it_stands() {
    let (_, anna) = person("anna");
    let revocation = Statement::new(&anna, SignatureType::KeyRevocation).on_key();
    let mut after_name = anna.to_public_key();
    after_name.details.users[0]
        .signatures
        .push(revocation.clone());
    assert_eq!(read(&after_name).check(now()), Err(KeyProblem::Revoked));
    // `pgp` drops one at the end of the file.
    let mut file = anna.to_public_key().to_bytes().unwrap();
    revocation.to_writer_with_header(&mut file).unwrap();
    let key = PublicKey::parse(&file).unwrap();
    assert_eq!(key.check(now()), Err(KeyProblem::Revoked));
    // One made by somebody else means nothing.
    let mut key = anna.to_public_key();
    let foreign = Statement::new(&person("eve").1, SignatureType::KeyRevocation).on_key();
    key.details.revocation_signatures.push(foreign);
    assert_eq!(read(&key).check(now()), Ok(()));
}

#[test]
fn a_signature_counts_only_by_a_key_that_may_sign_then() {
    let (_, anna) = person("anna");
    let usual = anna.to_public_key();
    assert_eq!(check(&anna, &usual, now()), valid(&usual));

    let mut revoked = usual.clone();
    let revocation = Statement::new(&anna, SignatureType::KeyRevocation).on_key();
    revoked.details.revocation_signatures.push(revocation);
    assert_eq!(check(&anna, &revoked, now()), SignatureCheck::Invalid);

    // What was signed in time stays valid.
    let ten_days = Statement::new(&anna, NAME)
        .says(signs())
        .says(SubpacketData::KeyExpirationTime(days(10)));
    let expired = named(&anna, ten_days.on_name());
    assert_eq!(check(&anna, &expired, in_days(5)), valid(&expired));
    assert_eq!(check(&anna, &expired, in_days(20)), SignatureCheck::Invalid);

    let certifies = can(|flags| flags.set_certify(true));
    let silent = named(&anna, Statement::new(&anna, NAME).says(certifies).on_name());
    assert_eq!(check(&anna, &silent, now()), SignatureCheck::Invalid);
}

#[test]
fn a_subkey_signs_only_until_it_is_revoked_or_expires() {
    let anna = rsa_person();
    let (ben, ben_raw) = person("ben");
    let check = |signatures: Vec<Signature>, signed_at| {
        let mut key = anna.to_public_key();
        key.public_subkeys[0].signatures = signatures;
        let message = Recipe {
            signed_at,
            ..Recipe::signed_by(&anna.secret_subkeys[0].key)
        }
        .encrypted_to(&ben_raw);
        let own = std::slice::from_ref(&ben);
        let opened = decrypt(&message, own, &[read(&key)], in_days(60)).unwrap();
        opened.signature
    };
    let subkey = anna.to_public_key().public_subkeys[0].key.clone();
    let bound = Statement::new(&anna, SUBKEY)
        .says(can(|flags| flags.set_sign(true)))
        .says(agreement(&anna, HashAlgorithm::Sha256))
        .says(SubpacketData::KeyExpirationTime(days(10)))
        .on_subkey(&subkey);
    let revoked = Statement::new(&anna, SignatureType::SubkeyRevocation).on_subkey(&subkey);
    assert_eq!(
        check(vec![bound.clone()], in_days(5)),
        valid(&anna.to_public_key())
    );
    assert_eq!(
        check(vec![bound.clone()], in_days(20)),
        SignatureCheck::Invalid
    );
    assert_eq!(
        check(vec![bound, revoked], in_days(5)),
        SignatureCheck::Invalid
    );
}

/// A key with subkeys for encryption made so many days ago.
fn with_encryption_subkeys(ages: [i64; 3]) -> SignedSecretKey {
    let mut key = SecretKeyParamsBuilder::default();
    key.key_type(KeyType::Ed25519Legacy)
        .can_certify(true)
        .can_sign(true)
        .primary_user_id("<anna@pulse.example>".into());
    for age in ages {
        let subkey = SubkeyParamsBuilder::default()
            .key_type(KeyType::ECDH(ECCCurve::Curve25519Legacy))
            .can_encrypt(EncryptionCaps::All)
            .created_at(to_pgp(in_days(-age)))
            .build()
            .unwrap();
        key.subkey(subkey);
    }
    key.build().unwrap().generate(&mut rand::rng()).unwrap()
}

#[test]
fn the_newest_subkey_is_written_to() {
    let anna = with_encryption_subkeys([5, 1, 9]);
    let (me, _) = person("me");
    let message = encrypt(b"Hello", &me, &[read(&anna.to_public_key())], now()).unwrap();
    let (message, _) = Message::from_string(&message).unwrap();
    let Message::Encrypted { esk, .. } = message else {
        panic!("not encrypted");
    };
    let written_to: Vec<_> = anna
        .secret_subkeys
        .iter()
        .map(|subkey| {
            esk.iter().any(|esk| match esk {
                Esk::PublicKeyEncryptedSessionKey(esk) => {
                    esk.match_identity(subkey.key.public_key())
                }
                Esk::SymKeyEncryptedSessionKey(_) => false,
            })
        })
        .collect();
    assert_eq!(written_to, [false, true, false]);
}

#[test]
fn a_message_names_its_readers_and_is_not_compressed() {
    let ((me, _), (ben, ben_raw)) = (person("me"), person("ben"));
    let message = encrypt(b"Hello", &me, &[ben.public_key()], now()).unwrap();
    let (message, _) = Message::from_string(&message).unwrap();
    let mut opened = message.decrypt(&Password::empty(), &ben_raw).unwrap();
    assert!(!opened.is_compressed());
    assert_eq!(opened.as_data_vec().unwrap(), b"Hello");
    let Message::Signed { reader, .. } = &opened else {
        panic!("not signed");
    };
    let signature = reader.signature(0).unwrap().unwrap();
    let mut named: Vec<_> = signature
        .config()
        .unwrap()
        .hashed_subpackets()
        .filter_map(|packet| match &packet.data {
            SubpacketData::IntendedRecipientFingerprint(reader) => {
                Some(reader.to_string().to_uppercase())
            }
            _ => None,
        })
        .collect();
    named.sort();
    let mut readers = [me, ben].map(|key| key.public_key().fingerprint().as_str().to_owned());
    readers.sort();
    assert_eq!(named, readers);
}
