//! What a key brings along that nobody signed.

use pgp::composed::SignedPublicKey;
use pgp::packet::{PublicSubkey, Signature, Subpacket, SubpacketData};
use pgp::types::KeyDetails;

use crate::policy;

/// Every signature has a part that it does not cover, where anybody can write
/// anything. All that is kept of it is who signed, if that is true (most
/// programs write it there), and a subkey's agreement (`policy.rs`), which is a
/// signature itself.
/// [`policy::keep_what_is_proven`] must have run on `key`.
pub(crate) fn drop_what_is_not_signed(key: &mut SignedPublicKey) {
    let primary = key.primary_key.clone();
    let details = &mut key.details;
    let on_key = details.revocation_signatures.iter_mut();
    let on_key = on_key.chain(&mut details.direct_signatures);
    let on_names = details.users.iter_mut();
    let on_names = on_names.flat_map(|user| &mut user.signatures);
    for signature in on_key.chain(on_names) {
        drop_notes(signature, &primary, None);
    }
    for subkey in &mut key.public_subkeys {
        for binding in &mut subkey.signatures {
            // Only the agreement of a subkey that signs was checked.
            let agreed = !policy::is_revocation(binding) && binding.key_flags().sign();
            drop_notes(binding, &primary, agreed.then_some(&subkey.key));
        }
    }
}

/// Leaves one note of each kind that counts, in a signature by `signer`. An
/// agreement only if it is by `agreed`.
fn drop_notes(signature: &mut Signature, signer: &impl KeyDetails, agreed: Option<&PublicSubkey>) {
    let Some(config) = signature.config() else {
        return;
    };
    let is_agreement = |note: &Subpacket| matches!(note.data, SubpacketData::EmbeddedSignature(_));
    let mut agreement = agreed.is_some() && !config.hashed_subpackets().any(is_agreement);
    let (mut key_id, mut fingerprint) = (true, true);
    let notes = config.unhashed_subpackets().map(|note| {
        let kept = match &note.data {
            SubpacketData::IssuerKeyId(id) if *id == signer.legacy_key_id() => {
                std::mem::take(&mut key_id)
            }
            SubpacketData::IssuerFingerprint(number) if *number == signer.fingerprint() => {
                std::mem::take(&mut fingerprint)
            }
            SubpacketData::EmbeddedSignature(_) => std::mem::take(&mut agreement),
            _ => false,
        };
        kept.then(|| note.clone())
    });
    let notes: Vec<Option<Subpacket>> = notes.collect();
    for (at, note) in notes.into_iter().enumerate().rev() {
        // These fail only for a packet of unknown length, and leave it as it
        // is.
        match note {
            None => drop(signature.unhashed_subpacket_remove(at)),
            Some(mut note) => {
                if let (SubpacketData::EmbeddedSignature(agreement), Some(subkey)) =
                    (&mut note.data, agreed)
                {
                    drop_notes(agreement, subkey, None);
                    drop(signature.unhashed_subpacket_remove(at));
                    if let Ok(note) = Subpacket::regular(note.data) {
                        drop(signature.unhashed_subpacket_insert(at, note));
                    }
                }
            }
        }
    }
}
