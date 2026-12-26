//! Reading an encrypted message.

use std::fmt;

use pgp::composed::{DecryptionOptions, Edata, Esk, Message, PlainSessionKey, SignedSecretKey};
use pgp::packet::{PublicKeyEncryptedSessionKey, Signature, SubpacketData};
use pgp::types::{
    DecryptionKey, EskType, KeyDetails, Password, PkeskVersion, Seipdv1ReadMode, Tag,
};
use pulse_core::Timestamp;
use zeroize::Zeroizing;

use crate::packets::{self, Bytes};
use crate::{Fingerprint, MAX_MESSAGE_BYTES, OpenPgpError, PublicKey, SecretKey, policy};

/// What a message holds once it is decrypted.
pub struct Decrypted {
    /// The content, whole and unchanged since it was encrypted. Not
    /// trusted for that: anyone can encrypt anything to a public key.
    /// Wiped when dropped, as far as this crate can: `pgp` leaves copies of
    /// its own in memory.
    pub content: Zeroizing<Vec<u8>>,
    /// Who vouches for it.
    pub signature: SignatureCheck,
    /// When they signed it; `None` unless the signature is valid.
    pub signed_at: Option<Timestamp>,
}

impl fmt::Debug for Decrypted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decrypted")
            .field("content", &"[redacted]")
            .field("signature", &self.signature)
            .finish()
    }
}

/// What the signature inside a message says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureCheck {
    /// There is none.
    Unsigned,
    /// Made by the key with this fingerprint, for this reader. That is one of
    /// the `senders` given to [`decrypt`], not yet the person in the `From`
    /// line: give it only the keys known for that address.
    Valid(Fingerprint),
    /// Made by a key that was not among those given.
    UnknownKey,
    /// Damaged, made with a key that must not be used, or meant for someone
    /// else.
    Invalid,
}

/// Decrypts `message` (text or bytes) with one of `own` keys and checks its
/// signature against the keys of the possible `senders`.
///
/// Nothing of a message that was changed or cut off is returned:
/// `Damaged`. `NoMatchingKey` if it is for someone else's key.
pub fn decrypt(
    message: &[u8],
    own: &[SecretKey],
    senders: &[PublicKey],
    now: Timestamp,
) -> Result<Decrypted, OpenPgpError> {
    if message.len() > MAX_MESSAGE_BYTES {
        return Err(OpenPgpError::TooLarge);
    }
    let opened = unpack(open(&packets::to_binary(message)?, own)?)?;
    let mut signed = Message::from_bytes(&opened[..]).map_err(|_| OpenPgpError::Damaged)?;
    let content = packets::read(&mut signed, opened.len())?;
    let (signature, signed_at) = check_signatures(&signed, own, senders, now);
    Ok(Decrypted {
        content,
        signature,
        signed_at,
    })
}

/// Whether each of `readers` can read `message` with the key that is to be
/// used `now`. It is not decrypted.
pub fn is_for(message: &[u8], readers: &[PublicKey], now: Timestamp) -> Result<bool, OpenPgpError> {
    if message.len() > MAX_MESSAGE_BYTES {
        return Err(OpenPgpError::TooLarge);
    }
    let message = packets::to_binary(message)?;
    let (esk, _) = envelope(&message)?;
    Ok(readers.iter().all(|reader| {
        reader.encryption_key(now).is_ok_and(|subkey| {
            esk.iter().any(|esk| {
                matches!(esk, Esk::PublicKeyEncryptedSessionKey(esk) if esk.match_identity(&subkey.key))
            })
        })
    }))
}

/// Takes the encryption off. All of it is decrypted and checked before a
/// byte is used (EFAIL), and the result is not parsed here: `pgp` would, and
/// a small message can hold millions of packets.
fn open(message: &[u8], own: &[SecretKey]) -> Result<Bytes, OpenPgpError> {
    let (esk, mut edata) = envelope(message)?;
    let session_key = esk
        .iter()
        .find_map(|esk| match esk {
            Esk::PublicKeyEncryptedSessionKey(esk) => {
                own.iter().find_map(|key| session_key(esk, key.signed()))
            }
            Esk::SymKeyEncryptedSessionKey(_) => None,
        })
        .ok_or(OpenPgpError::NoMatchingKey)?;
    let check_first = DecryptionOptions::new().set_seipdv1_read_mode(Seipdv1ReadMode::CheckFirst {
        max_message_size: MAX_MESSAGE_BYTES,
    });
    edata
        .decrypt_with_options(&session_key, check_first)
        .map_err(|_| OpenPgpError::Damaged)?;
    packets::read::<Edata<'_>>(&mut edata, message.len())
}

/// The parts of an encrypted message: its key, once for each reader, and
/// what is encrypted.
fn envelope(message: &[u8]) -> Result<(Vec<Esk>, Edata<'_>), OpenPgpError> {
    let kinds = packets::kinds(message, packets::MOST_READERS)?;
    let [readers @ .., Tag::SymEncryptedProtectedData] = kinds.as_slice() else {
        return Err(OpenPgpError::Damaged);
    };
    if !readers.iter().all(|kind| {
        matches!(
            kind,
            Tag::PublicKeyEncryptedSessionKey | Tag::SymKeyEncryptedSessionKey
        )
    }) {
        return Err(OpenPgpError::Damaged);
    }
    match Message::from_bytes(message) {
        Ok(Message::Encrypted { esk, edata, .. }) => Ok((esk, edata)),
        _ => Err(OpenPgpError::Damaged),
    }
}

/// The key of the message, if `esk` holds it for one of the subkeys of `key`.
fn session_key(
    esk: &PublicKeyEncryptedSessionKey,
    key: &SignedSecretKey,
) -> Option<PlainSessionKey> {
    let kind = match esk.version() {
        PkeskVersion::V3 => EskType::V3_4,
        PkeskVersion::V6 => EskType::V6,
        PkeskVersion::Other(_) => return None,
    };
    let values = esk.values().ok()?;
    key.secret_subkeys
        .iter()
        .filter(|subkey| esk.match_identity(subkey.key.public_key()))
        .find_map(|subkey| {
            subkey
                .key
                .decrypt(&Password::empty(), values, kind)
                .ok()?
                .ok()
        })
}

/// Takes the packing off, if there is any, down to one text with its
/// signatures. Any other order of parts is refused: no mail program makes
/// one, and what a signature then covers is open to tricks.
fn unpack(layer: Bytes) -> Result<Bytes, OpenPgpError> {
    let kinds = packets::kinds(&layer, packets::MOST_PARTS)?;
    if kinds != [Tag::CompressedData] {
        return is_signed_text(&kinds)
            .then_some(layer)
            .ok_or(OpenPgpError::Damaged);
    }
    let Ok(Message::Compressed { reader, .. }) = Message::from_bytes(&layer[..]) else {
        return Err(OpenPgpError::Damaged);
    };
    // Not `Message::decompress`: it parses what comes out.
    let mut packed = reader.decompress().map_err(|_| OpenPgpError::Damaged)?;
    let unpacked = packets::read(&mut packed, layer.len())?;
    is_signed_text(&packets::kinds(&unpacked, packets::MOST_PARTS)?)
        .then_some(unpacked)
        .ok_or(OpenPgpError::Damaged)
}

/// One text, with nothing but signatures around it.
fn is_signed_text(kinds: &[Tag]) -> bool {
    let is_signature = |kind: &Tag| matches!(kind, Tag::Signature | Tag::OnePassSignature);
    let others: Vec<&Tag> = kinds.iter().filter(|kind| !is_signature(kind)).collect();
    others == [&Tag::LiteralData]
}

/// The best the signatures of a message read to its end say: one that is
/// valid is enough. And when that one was made.
fn check_signatures(
    message: &Message<'_>,
    own: &[SecretKey],
    senders: &[PublicKey],
    now: Timestamp,
) -> (SignatureCheck, Option<Timestamp>) {
    let Message::Signed { reader, .. } = message else {
        return (SignatureCheck::Unsigned, None);
    };
    let count = reader.num_signatures().unwrap_or(0);
    let mut result = SignatureCheck::UnknownKey;
    for index in 0..count {
        let Ok(Some(signature)) = reader.signature(index) else {
            result = SignatureCheck::Invalid;
            continue;
        };
        let Some(sender) = senders.iter().find(|key| names(signature, key)) else {
            continue;
        };
        let now = policy::seconds(now);
        let made = signature.created().map_or(0, |time| time.as_secs().into());
        let valid = policy::message_signature_counts(signature, now)
            && is_addressed_to(signature, own)
            && policy::signing_keys(sender.signed(), now, made)
                .into_iter()
                .any(|key| message.verify_nested_explicit(index, key).is_ok());
        if valid {
            let made = policy::to_timestamp(made);
            return (SignatureCheck::Valid(sender.fingerprint()), Some(made));
        }
        result = SignatureCheck::Invalid;
    }
    (result, None)
}

/// Whether `signature` says it was made by `key` or by one of its subkeys.
fn names(signature: &Signature, key: &PublicKey) -> bool {
    let key = key.signed();
    let ids = signature.issuer_key_id();
    let fingerprints = signature.issuer_fingerprint();
    let named = |part: &dyn KeyDetails| {
        ids.contains(&&part.legacy_key_id()) || fingerprints.contains(&&part.fingerprint())
    };
    named(&key.primary_key) || key.public_subkeys.iter().any(|subkey| named(&subkey.key))
}

/// Whether `signature` was made for one of `own` keys. One that names no
/// reader is for everybody.
fn is_addressed_to(signature: &Signature, own: &[SecretKey]) -> bool {
    let Some(config) = signature.config() else {
        return false;
    };
    let mut named = config
        .hashed_subpackets()
        .filter_map(|packet| match &packet.data {
            SubpacketData::IntendedRecipientFingerprint(reader) => Some(reader),
            _ => None,
        })
        .peekable();
    named.peek().is_none()
        || named.any(|reader| {
            own.iter()
                .any(|key| key.signed().primary_key.fingerprint() == *reader)
        })
}
