//! Copies of one key put together: what its owner said in any of them holds.

#![allow(clippy::unwrap_used, missing_docs)]

mod common;

use common::{Statement, can, in_days, now, person, read};
use pgp::composed::{SignedPublicKey, SignedPublicSubKey, SignedSecretKey};
use pgp::packet::{Signature, SignatureType, Subpacket, SubpacketData};
use pgp::ser::Serialize;
use pgp::types::KeyDetails;
use pulse_openpgp::{KeyProblem, PublicKey};

/// The key with another subkey to encrypt to, and with that one revoked.
fn anna_and_her_subkey() -> (SignedSecretKey, SignedPublicKey, SignedPublicKey) {
    let (_, anna) = person("anna");
    let key = anna.to_public_key();
    let mut revoked = key.clone();
    let subkey = &mut revoked.public_subkeys[0];
    let revocation = Statement::new(&anna, SignatureType::SubkeyRevocation).on_subkey(&subkey.key);
    subkey.signatures.push(revocation);
    (anna, key, revoked)
}

#[test]
fn a_subkey_stays_revoked_whatever_copy_comes() {
    let (anna, key, revoked) = anna_and_her_subkey();
    // Newer by its date, and silent about the revocation.
    let mut newer = key.clone();
    let subkey = &newer.public_subkeys[0].key;
    let again = Statement::new(&anna, SignatureType::SubkeyBinding)
        .made(in_days(1))
        .says(can(|flags| flags.set_encrypt_comms(true)))
        .on_subkey(subkey);
    newer.public_subkeys[0].signatures = vec![again];
    let newer = read(&newer);
    assert_eq!(newer.check(in_days(2)), Ok(()));

    let known = read(&revoked);
    for merged in [known.merged(&newer), newer.merged(&known)] {
        let merged = merged.unwrap();
        assert_eq!(merged.check(in_days(2)), Err(KeyProblem::Revoked));
        let stored = PublicKey::parse(&merged.to_bytes().unwrap()).unwrap();
        assert!(stored == merged, "it survives being stored");
    }
}

#[test]
fn a_part_only_one_copy_has_is_kept() {
    let (_, key, _) = anna_and_her_subkey();
    let mut bare = key.clone();
    bare.public_subkeys.clear();
    let (whole, bare) = (read(&key), read(&bare));
    assert_eq!(bare.check(now()), Err(KeyProblem::CannotEncrypt));
    assert_eq!(bare.merged(&whole).unwrap().check(now()), Ok(()));
    assert!(whole.merged(&bare).unwrap() == whole);
}

#[test]
fn another_key_adds_nothing() {
    let (_, anna, _) = anna_and_her_subkey();
    let (_, other, _) = anna_and_her_subkey();
    let (anna, other) = (read(&anna), read(&other));
    assert!(anna.merged(&other).unwrap() == anna);
}

/// What is not protected of a signature anybody can change, and so make a
/// new copy for every message.
#[test]
fn a_signature_that_was_only_dressed_up_is_no_new_one() {
    let (_, key, _) = anna_and_her_subkey();
    let dressed_up = |signature: &Signature| {
        let there = signature.config().unwrap().unhashed_subpackets().cloned();
        let note = SubpacketData::PreferredKeyServer("https://evil.example".into());
        let more: Vec<_> = there.chain([Subpacket::regular(note).unwrap()]).collect();
        assert!(more.len() > 1, "who signed stands there, now twice");
        let mut signature = signature.clone();
        for packet in more {
            signature.unhashed_subpacket_push(packet).unwrap();
        }
        signature
    };
    let mut copy = key.clone();
    let name = &mut copy.details.users[0].signatures[0];
    *name = dressed_up(name);
    let SignedPublicSubKey { signatures, .. } = &mut copy.public_subkeys[0];
    signatures[0] = dressed_up(&signatures[0]);
    assert!(copy != key, "the change is there");
    let (known, copy) = (read(&key), read(&copy));
    assert!(copy == known, "and gone");
    assert!(known.merged(&copy).unwrap() == known);
}

/// A note in front that names another signer must not take the place of the
/// true one: the key would be read once, and not from the database.
#[test]
fn a_false_note_of_who_signed_is_dropped() {
    let (anna, mut key, _) = anna_and_her_subkey();
    let (_, other, _) = anna_and_her_subkey();
    let mut revoked = key.clone();
    let revocation = Statement::new(&anna, SignatureType::KeyRevocation).on_key();
    revoked.details.revocation_signatures.push(revocation);
    let issuer = |key: &SignedPublicKey| {
        let id = SubpacketData::IssuerKeyId(key.primary_key.legacy_key_id());
        Subpacket::regular(id).unwrap()
    };
    // Nothing but the notes says who signed.
    let name = Statement::new(&anna, SignatureType::CertPositive)
        .says(can(|flags| flags.set_sign(true)))
        .on_name();
    key.details.users[0].signatures = vec![name];
    for signature in [
        &mut key.details.users[0].signatures[0],
        &mut revoked.details.revocation_signatures[0],
    ] {
        for note in [issuer(&other), issuer(&anna.to_public_key())] {
            signature.unhashed_subpacket_push(note).unwrap();
        }
    }
    let stored = |key: &PublicKey| PublicKey::parse(&key.to_bytes().unwrap()).unwrap();
    assert_eq!(stored(&read(&key)).check(now()), Ok(()));
    let merged = read(&key).merged(&read(&revoked)).unwrap();
    assert_eq!(stored(&merged).check(now()), Err(KeyProblem::Revoked));
}

/// The same packets, with the head of those of the kinds `tags` written the old
/// way: anybody can do that, and some programs always do.
fn reframed(key: &SignedPublicKey, tags: &[u8]) -> PublicKey {
    let bytes = key.to_bytes().unwrap();
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some([head, first, second]) = bytes.get(at..at + 3) {
        let (tag, first) = (head & 0x3f, usize::from(*first));
        let (size, body) = match first {
            0..192 => (first, at + 2),
            192..224 => ((first - 192) * 256 + usize::from(*second) + 192, at + 3),
            _ => panic!("a packet too long for this test"),
        };
        if tags.contains(&tag) {
            out.push(0x81 | (tag << 2));
            out.extend(u16::try_from(size).unwrap().to_be_bytes());
            out.extend(&bytes[body..body + size]);
        } else {
            out.extend(&bytes[at..body + size]);
        }
        at = body + size;
    }
    PublicKey::parse(&out).unwrap()
}

const PRIMARY: u8 = 6;
const NAME: u8 = 13;
const SUBKEY: u8 = 14;

#[test]
fn a_key_written_in_another_way_is_the_same() {
    let (anna, key, subkey_revoked) = anna_and_her_subkey();
    let mut revoked = key.clone();
    let revocation = Statement::new(&anna, SignatureType::KeyRevocation).on_key();
    revoked.details.revocation_signatures.push(revocation);
    for (whole, withdrawn) in [(&key, &subkey_revoked), (&key, &revoked)] {
        for tags in [&[PRIMARY][..], &[SUBKEY], &[PRIMARY, NAME, SUBKEY]] {
            for (known, copy) in [
                (read(withdrawn), reframed(whole, tags)),
                (read(whole), reframed(withdrawn, tags)),
            ] {
                assert_eq!(copy.fingerprint(), known.fingerprint());
                let merged = known.merged(&copy).unwrap();
                assert_eq!(merged.check(now()), Err(KeyProblem::Revoked), "{tags:?}");
            }
        }
    }
    let known = read(&key);
    let same = known.merged(&reframed(&key, &[PRIMARY, NAME, SUBKEY]));
    assert!(same.unwrap() == known, "it does not grow");
}

/// The thief of a key could fill it up, so that its revocation has no room.
#[test]
fn a_revocation_finds_room_in_a_key_filled_up() {
    let (anna, key, _) = anna_and_her_subkey();
    let filler = |letter: char| {
        let text = letter.to_string().repeat(60_000);
        Statement::new(&anna, SignatureType::Key)
            .says(SubpacketData::PolicyURI(text))
            .on_key()
    };
    let mut full = key.clone();
    full.details.direct_signatures = ('a'..='d').map(filler).collect();
    let mut last = key.clone();
    last.details.direct_signatures = vec![filler('z')];
    let revocation = Statement::new(&anna, SignatureType::KeyRevocation).on_key();
    let mut revoked = last.clone();
    revoked.details.revocation_signatures.push(revocation);

    let (full, last, revoked) = (read(&full), read(&last), read(&revoked));
    let size = full.to_bytes().unwrap().len();
    assert!((200_000..256 * 1024).contains(&size), "{size}");
    assert!(full.merged(&last).unwrap() == full);
    assert!(full.merged(&revoked).unwrap() == revoked);
    assert!(revoked.merged(&full).unwrap() == revoked);
}
