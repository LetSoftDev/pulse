//! What Pulse accepts: the rules `pgp` leaves to its callers.
//!
//! Everything here is a closed list. What is not on it is refused, so a new
//! or an old algorithm is never let in by accident. An independent audit
//! (AC-04) starts with this file.

use pgp::composed::{SignedPublicKey, SignedPublicSubKey};
use pgp::crypto::hash::HashAlgorithm;
use pgp::packet::{KeyFlags, Signature, SignatureType, SubpacketData};
use pgp::ser::Serialize;
use pgp::types::{
    EcdhPublicParamsCurve, EcdsaPublicParams, EddsaLegacyPublicParams, KeyDetails, KeyVersion,
    PublicParams, SignedUser, Tag, VerifyingKey,
};
use pulse_core::Timestamp;

use crate::KeyProblem;

/// How far ahead another computer's clock may be. A signature from later
/// than that is ignored.
const CLOCK_SKEW_SECS: u64 = 24 * 60 * 60;

/// RSA keys shorter than this can be broken, or soon will be.
const MIN_RSA_BITS: u16 = 2048;

/// A moment as OpenPGP counts it: seconds since 1970, never negative.
pub(crate) fn seconds(time: Timestamp) -> u64 {
    u64::try_from(time.as_millis() / 1000).unwrap_or(0)
}

/// The other way round.
pub(crate) fn to_timestamp(seconds: u64) -> Timestamp {
    Timestamp::from_millis(i64::try_from(seconds.saturating_mul(1000)).unwrap_or(i64::MAX))
}

/// Whether a signature made with `hash` still proves anything. SHA-1 and MD5
/// do not: two texts with the same hash can be made.
const fn is_strong(hash: HashAlgorithm) -> bool {
    matches!(
        hash,
        HashAlgorithm::Sha256
            | HashAlgorithm::Sha384
            | HashAlgorithm::Sha512
            | HashAlgorithm::Sha3_256
            | HashAlgorithm::Sha3_512
    )
}

/// Whether the key's own algorithm is one Pulse accepts, for signing.
fn may_sign(key: &impl KeyDetails) -> bool {
    match key.public_params() {
        PublicParams::RSA(_) => rsa_is_long_enough(key.public_params()),
        PublicParams::Ed25519(_)
        | PublicParams::EdDSALegacy(EddsaLegacyPublicParams::Ed25519 { .. }) => true,
        PublicParams::ECDSA(params) => matches!(
            params,
            EcdsaPublicParams::P256 { .. }
                | EcdsaPublicParams::P384 { .. }
                | EcdsaPublicParams::P521 { .. }
        ),
        _ => false,
    }
}

/// The same for encryption.
fn may_encrypt(key: &impl KeyDetails) -> bool {
    match key.public_params() {
        PublicParams::RSA(_) => rsa_is_long_enough(key.public_params()),
        PublicParams::X25519(_) => true,
        PublicParams::ECDH(params) => matches!(
            params.curve_params,
            EcdhPublicParamsCurve::Curve25519Legacy { .. }
                | EcdhPublicParamsCurve::P256 { .. }
                | EcdhPublicParamsCurve::P384 { .. }
                | EcdhPublicParamsCurve::P521 { .. }
        ),
        _ => false,
    }
}

/// `pgp` reads RSA keys of any length. On the wire the modulus comes first,
/// after its length in bits.
fn rsa_is_long_enough(params: &PublicParams) -> bool {
    params.to_bytes().is_ok_and(|bytes| match bytes.as_slice() {
        [high, low, ..] => u16::from_be_bytes([*high, *low]) >= MIN_RSA_BITS,
        _ => false,
    })
}

/// Keeps of a key only what it proves about itself: signatures made by its
/// own primary key that check out. Other people's signatures, damaged ones
/// and pictures go. `pgp` offers only all or nothing: it refuses the whole
/// key for one signature it cannot check.
///
/// Our rules on hashes do not apply to a revocation: distrusting it would
/// mean trusting the key. (`pgp` still refuses SHA-1 with elliptic curves.)
/// One by another key, which the owner may appoint for that, is not known.
pub(crate) fn keep_what_is_proven(key: &mut SignedPublicKey) {
    let primary = key.primary_key.clone();
    let details = &mut key.details;
    details
        .revocation_signatures
        .retain(|signature| signature.verify_key(&primary).is_ok());
    details
        .direct_signatures
        .retain(|signature| is_trustworthy(signature) && signature.verify_key(&primary).is_ok());
    for user in &mut details.users {
        let id = &user.id;
        user.signatures.retain(|signature| {
            (is_revocation(signature) || is_trustworthy(signature))
                && signature
                    .verify_certification(&primary, Tag::UserId, id)
                    .is_ok()
        });
    }
    details.users.retain(|user| !user.signatures.is_empty());
    details.user_attributes.clear();
    for subkey in &mut key.public_subkeys {
        let SignedPublicSubKey { key, signatures } = subkey;
        signatures.retain(|signature| {
            (is_revocation(signature) || is_trustworthy(signature))
                && signature.verify_subkey_binding(&primary, key).is_ok()
                && signing_is_mutual(signature, key, &primary)
        });
    }
    key.public_subkeys
        .retain(|subkey| !subkey.signatures.is_empty());
}

/// A subkey that signs must itself agree to belong to the primary key.
/// Otherwise anyone could claim someone else's signing key as their own.
fn signing_is_mutual(
    binding: &Signature,
    subkey: &pgp::packet::PublicSubkey,
    primary: &pgp::packet::PublicKey,
) -> bool {
    if is_revocation(binding) || !binding.key_flags().sign() {
        return true;
    }
    binding.embedded_signature().is_some_and(|agreed| {
        is_trustworthy(agreed) && agreed.verify_primary_key_binding(subkey, primary).is_ok()
    })
}

/// Whether `signature` has a strong hash and says nothing Pulse does not
/// understand but is told it must.
fn is_trustworthy(signature: &Signature) -> bool {
    signature.hash_alg().is_some_and(is_strong)
        && signature.config().is_some_and(|config| {
            !config.hashed_subpackets().any(|packet| {
                packet.is_critical
                    && matches!(
                        packet.data,
                        SubpacketData::Notation(_)
                            | SubpacketData::Experimental(..)
                            | SubpacketData::Other(..)
                    )
            })
        })
}

pub(crate) fn is_revocation(signature: &Signature) -> bool {
    matches!(
        signature.typ(),
        Some(
            SignatureType::CertRevocation
                | SignatureType::SubkeyRevocation
                | SignatureType::KeyRevocation
        )
    )
}

/// The newest of `signatures` that counts at `now`: not from the future, not
/// expired itself, and with a date, which every signature must have.
fn newest<'a>(signatures: impl Iterator<Item = &'a Signature>, now: u64) -> Option<&'a Signature> {
    signatures
        .filter(|signature| !is_revocation(signature) && counts_at(signature, now))
        .max_by_key(|signature| created(signature))
}

fn created(signature: &Signature) -> u64 {
    signature
        .created()
        .map_or(0, |time| u64::from(time.as_secs()))
}

/// Whether `signature` has a date that is not in the future, and has not
/// expired.
fn counts_at(signature: &Signature, now: u64) -> bool {
    let Some(made) = signature.created().map(|time| u64::from(time.as_secs())) else {
        return false;
    };
    let expires = signature
        .signature_expiration_time()
        .and_then(|after| after.as_secs())
        .map_or(0, u64::from);
    made <= now + CLOCK_SKEW_SECS && (expires == 0 || made + expires > now)
}

/// Whether a key made at `key`'s date, with the lifetime the first of
/// `signatures` to name one gives it, is alive at `at`.
fn is_alive(key: &impl KeyDetails, signatures: &[&Signature], at: u64) -> bool {
    let made = u64::from(key.created_at().as_secs());
    let lifetime = signatures
        .iter()
        .find_map(|signature| signature.key_expiration_time())
        .and_then(|after| after.as_secs())
        .map_or(0, u64::from);
    made <= at + CLOCK_SKEW_SECS && (lifetime == 0 || made + lifetime > at)
}

/// What the primary key is for, by the first of `signatures` to say so.
fn flags(signatures: &[&Signature]) -> KeyFlags {
    signatures
        .iter()
        .filter_map(|signature| signature.config())
        .flat_map(|config| config.hashed_subpackets())
        .find_map(|packet| match &packet.data {
            SubpacketData::KeyFlags(flags) => Some(flags.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The newest signature of the key on the name `user`, unless the name was
/// withdrawn since.
fn standing(user: &SignedUser, now: u64) -> Option<&Signature> {
    let newest = newest(user.signatures.iter(), now)?;
    let withdrawn = user
        .signatures
        .iter()
        .any(|signature| is_revocation(signature) && created(signature) >= created(newest));
    (!withdrawn).then_some(newest)
}

/// The names of the key. `keep_what_is_proven` must have run on it.
pub(crate) fn names(key: &SignedPublicKey, now: u64) -> impl Iterator<Item = &str> {
    let users = key.details.users.iter();
    users
        .filter(move |user| standing(user, now).is_some())
        .filter_map(|user| user.id.as_str())
}

/// The date of the newest signature of the key over itself.
/// `keep_what_is_proven` must have run on it.
pub(crate) fn last_statement(key: &SignedPublicKey) -> u64 {
    let details = &key.details;
    let on_key = details
        .revocation_signatures
        .iter()
        .chain(&details.direct_signatures);
    let on_names = details.users.iter().flat_map(|user| &user.signatures);
    let on_subkeys = key.public_subkeys.iter().flat_map(|key| &key.signatures);
    let all = on_key.chain(on_names).chain(on_subkeys);
    all.map(created).max().unwrap_or(0)
}

/// The signatures that say what the primary key is for and how long it
/// lives: the newest on the key itself and the newest on a name, the newer
/// of them first. It may leave a question open that the other answers, so
/// both are asked.
/// `keep_what_is_proven` must have run on `key`.
fn self_signatures(key: &SignedPublicKey, now: u64) -> Vec<&Signature> {
    let users = key.details.users.iter();
    let users = users.filter_map(|user| standing(user, now));
    let mut own: Vec<&Signature> = newest(key.details.direct_signatures.iter(), now)
        .into_iter()
        .chain(newest(users, now))
        .collect();
    own.sort_by_key(|signature| std::cmp::Reverse(created(signature)));
    own
}

/// What the primary key is for, if the key may be used at all: checked with
/// what is known `now`, for something that happens `at`.
fn usable_primary(key: &SignedPublicKey, now: u64, at: u64) -> Result<KeyFlags, KeyProblem> {
    // Version 4 is what Autocrypt and today's mail programs use.
    if key.primary_key.version() != KeyVersion::V4 || !may_sign(&key.primary_key) {
        return Err(KeyProblem::Unsupported);
    }
    if !key.details.revocation_signatures.is_empty() {
        return Err(KeyProblem::Revoked);
    }
    let own = self_signatures(key, now);
    if own.is_empty() {
        return Err(KeyProblem::Unsupported);
    }
    if !is_alive(&key.primary_key, &own, at) {
        return Err(KeyProblem::Expired);
    }
    Ok(flags(&own))
}

/// The subkey to encrypt to at `now`: the newest one made for messages.
pub(crate) fn encryption_key(
    key: &SignedPublicKey,
    now: u64,
) -> Result<&SignedPublicSubKey, KeyProblem> {
    usable_primary(key, now, now)?;
    let mut problem = KeyProblem::CannotEncrypt;
    let mut best: Option<&SignedPublicSubKey> = None;
    for subkey in &key.public_subkeys {
        let Some(binding) = newest(subkey.signatures.iter(), now) else {
            continue;
        };
        if !binding.key_flags().encrypt_comms() {
            continue;
        }
        if !may_encrypt(&subkey.key) || subkey.key.version() != KeyVersion::V4 {
            problem = KeyProblem::Unsupported;
        } else if subkey.signatures.iter().any(is_revocation) {
            problem = KeyProblem::Revoked;
        } else if !is_alive(&subkey.key, &[binding], now) {
            problem = KeyProblem::Expired;
        } else if best.is_none_or(|best| best.key.created_at() < subkey.key.created_at()) {
            best = Some(subkey);
        }
    }
    best.ok_or(problem)
}

/// The keys whose signature on a message made `at` counts, as known `now`.
/// A revoked key signs nothing, not even in the past: who stole it can write
/// any date.
pub(crate) fn signing_keys(key: &SignedPublicKey, now: u64, at: u64) -> Vec<&dyn VerifyingKey> {
    let Ok(flags) = usable_primary(key, now, at) else {
        return Vec::new();
    };
    let mut keys: Vec<&dyn VerifyingKey> = Vec::new();
    if flags.sign() {
        keys.push(&key.primary_key);
    }
    for subkey in &key.public_subkeys {
        let Some(binding) = newest(subkey.signatures.iter(), now) else {
            continue;
        };
        if binding.key_flags().sign()
            && may_sign(&subkey.key)
            && !subkey.signatures.iter().any(is_revocation)
            && is_alive(&subkey.key, &[binding], at)
        {
            keys.push(&subkey.key);
        }
    }
    keys
}

/// Whether a message `dated` so can be the one that was `signed_at` that
/// time. Mail programs sign as they send. A day more is far off: somebody
/// may have sent an old message again, as if it were new.
pub(crate) fn fits_date(signed_at: Option<Timestamp>, dated: Timestamp) -> bool {
    signed_at.is_some_and(|at| seconds(at).abs_diff(seconds(dated)) <= CLOCK_SKEW_SECS)
}

/// Whether a message signature is of a kind that can count, and has a date
/// that is not in the future.
pub(crate) fn message_signature_counts(signature: &Signature, now: u64) -> bool {
    is_trustworthy(signature) && counts_at(signature, now)
}
