//! Keys someone put together from parts of other keys.

#![allow(clippy::unwrap_used)]

mod common;

use common::{Recipe, Statement, agreement, can, now, person, read};
use pgp::composed::{
    KeyType, SecretKeyParamsBuilder, SignedPublicKey, SignedPublicSubKey, SubkeyParamsBuilder,
};
use pgp::crypto::hash::HashAlgorithm;
use pgp::packet::SignatureType;
use pulse_openpgp::{KeyProblem, SignatureCheck, decrypt};

#[test]
fn a_subkey_slipped_into_a_key_is_not_written_to() {
    // Eve gives Ben Anna's key with her own part for encryption in it.
    let ((_, anna), (_, eve)) = (person("anna"), person("eve"));
    let mut forged = anna.to_public_key();
    forged.public_subkeys = eve.to_public_key().public_subkeys;
    assert_eq!(read(&forged).check(now()), Err(KeyProblem::CannotEncrypt));
}

#[test]
fn nobody_can_claim_someone_elses_signing_key() {
    // Anna signs with a subkey. Eve lists that subkey as her own, to be
    // taken for the author of what Anna writes.
    let ((ben, ben_raw), (_, eve)) = (person("ben"), person("eve"));
    let signing = SubkeyParamsBuilder::default()
        .key_type(KeyType::Ed25519Legacy)
        .can_sign(true)
        .build()
        .unwrap();
    let anna = SecretKeyParamsBuilder::default()
        .key_type(KeyType::Ed25519Legacy)
        .can_certify(true)
        .primary_user_id("<anna@pulse.example>".into())
        .subkey(signing)
        .build()
        .unwrap()
        .generate(&mut rand::rng())
        .unwrap();
    let claimed = anna.to_public_key().public_subkeys[0].key.clone();
    let binding = || {
        Statement::new(&eve, SignatureType::SubkeyBinding).says(can(|flags| flags.set_sign(true)))
    };
    // Eve cannot sign for the subkey, so she leaves its agreement out, or
    // signs it with her own key.
    let own_word = agreement(&eve.primary_key, &claimed, &eve, HashAlgorithm::Sha256);
    let forged = [binding(), binding().says(own_word)].map(|binding| {
        let binding = binding.on_subkey(&claimed);
        let mut key = eve.to_public_key();
        key.public_subkeys
            .push(SignedPublicSubKey::new(claimed.clone(), vec![binding]));
        key
    });

    let message = Recipe::signed_by(&anna.secret_subkeys[0].key).encrypted_to(&ben_raw);
    let author = |key: &SignedPublicKey| {
        let own = std::slice::from_ref(&ben);
        decrypt(&message, own, &[read(key)], now())
            .unwrap()
            .signature
    };
    let anna = anna.to_public_key();
    assert_eq!(
        author(&anna),
        SignatureCheck::Valid(read(&anna).fingerprint())
    );
    for key in &forged {
        assert_eq!(author(key), SignatureCheck::UnknownKey);
    }
}
