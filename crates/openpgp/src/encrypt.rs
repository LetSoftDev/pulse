//! Writing an encrypted message.

use pgp::composed::{ArmorOptions, MessageBuilder, SubpacketConfig};
use pgp::crypto::hash::HashAlgorithm;
use pgp::crypto::sym::SymmetricKeyAlgorithm;
use pgp::packet::{Subpacket, SubpacketData};
use pgp::types::{KeyDetails, Password, Timestamp as PgpTimestamp};
use pulse_core::Timestamp;

use crate::{MAX_MESSAGE_BYTES, OpenPgpError, PublicKey, SecretKey, packets, policy};

/// Encrypts `content` to `recipients` and to the sender's own key, signed by
/// the sender. The result is text, ready for a mail.
///
/// It is not compressed: the size would tell something about the text.
///
/// All or nothing: `Key` if one of the keys must not be used at `now`.
pub fn encrypt(
    content: &[u8],
    sender: &SecretKey,
    recipients: &[PublicKey],
    now: Timestamp,
) -> Result<String, OpenPgpError> {
    if content.len() > MAX_MESSAGE_BYTES {
        return Err(OpenPgpError::TooLarge);
    }
    let own = sender.public_key();
    let mut readers = vec![&own];
    for recipient in recipients {
        if readers
            .iter()
            .all(|reader| reader.fingerprint() != recipient.fingerprint())
        {
            readers.push(recipient);
        }
    }
    if readers.len() > packets::MOST_READERS {
        return Err(OpenPgpError::TooLarge);
    }
    let mut rng = rand::rng();
    // The older container (SEIPD v1): every program reads it, and the key
    // of a reader does not have to say that it knows the newer one.
    let mut builder = MessageBuilder::from_bytes("", content.to_vec())
        .seipd_v1(&mut rng, SymmetricKeyAlgorithm::AES256);
    for reader in &readers {
        builder
            .encrypt_to_key(&mut rng, reader.encryption_key(now)?)
            .map_err(|_| OpenPgpError::Failed)?;
    }
    builder.sign_with_subpackets(
        &sender.signed().primary_key,
        Password::empty(),
        HashAlgorithm::Sha512,
        signature_details(sender, &readers, now)?,
    );
    builder
        .to_armored_string(&mut rng, ArmorOptions::default())
        .map_err(|_| OpenPgpError::Failed)
}

/// What the signature states besides the text: when, by whom and for whom.
/// Naming the readers stops one of them from passing the signed text on, as
/// if it had been written to someone else.
fn signature_details(
    sender: &SecretKey,
    readers: &[&PublicKey],
    now: Timestamp,
) -> Result<SubpacketConfig, OpenPgpError> {
    let key = &sender.signed().primary_key;
    let now = u32::try_from(policy::seconds(now)).map_err(|_| OpenPgpError::Failed)?;
    let mut details = vec![
        SubpacketData::SignatureCreationTime(PgpTimestamp::from_secs(now)),
        SubpacketData::IssuerFingerprint(key.fingerprint()),
    ];
    details.extend(readers.iter().map(|reader| {
        SubpacketData::IntendedRecipientFingerprint(reader.signed().primary_key.fingerprint())
    }));
    let subpackets = |details: Vec<SubpacketData>| {
        details
            .into_iter()
            .map(Subpacket::regular)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| OpenPgpError::Failed)
    };
    Ok(SubpacketConfig::UserDefined {
        hashed: subpackets(details)?,
        unhashed: subpackets(vec![SubpacketData::IssuerKeyId(key.legacy_key_id())])?,
    })
}
