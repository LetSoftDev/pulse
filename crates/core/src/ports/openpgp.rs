//! OpenPGP (technical specification §08, ADR 0024). Implemented by
//! `pulse-openpgp`.

use std::fmt;

use async_trait::async_trait;

use crate::model::{Encryption, KeyPair, PublicKey};
use crate::{CoreResult, EmailAddress, Secret, Timestamp};

/// Makes keys and reads encrypted messages.
///
/// Every method is CPU work on untrusted input; the adapter moves it off the
/// async threads and reports a panic as an error, as
/// [`MimeCodec`](super::MimeCodec) does. No error contains key material,
/// text or addresses.
#[async_trait]
pub trait OpenPgp: Send + Sync {
    /// A new key for `address`.
    async fn generate(&self, address: EmailAddress) -> CoreResult<KeyPair>;

    /// The key whose secret half is `secret`. `Validation` if it is none.
    async fn key_pair(&self, secret: Secret) -> CoreResult<KeyPair>;

    /// Reads someone's public key, as their mail brought it. `Validation` if
    /// it is no key, or one that must not be used at `now`.
    async fn public_key(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<PublicKey>;

    /// Decrypts a message and checks who signed it.
    async fn decrypt(&self, request: DecryptRequest) -> CoreResult<Decrypted>;
}

/// What [`OpenPgp::decrypt`] takes.
pub struct DecryptRequest {
    /// The encrypted message, as text or bytes.
    pub message: Vec<u8>,
    /// The user's key.
    pub own: Secret,
    /// The key known for the sender, if any: only what it signed counts as
    /// signed by them.
    pub sender: Option<PublicKey>,
    /// "Now".
    pub now: Timestamp,
}

impl fmt::Debug for DecryptRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecryptRequest").finish_non_exhaustive()
    }
}

/// What came of [`OpenPgp::decrypt`].
#[derive(Clone, PartialEq, Eq)]
pub enum Decrypted {
    /// The content, whole and unchanged since it was encrypted. It is no more
    /// to be trusted than other mail: anyone can encrypt anything to a public
    /// key.
    Read {
        /// A MIME part with its own header.
        content: Vec<u8>,
        /// What the signature says; [`Encryption::is_read`] always.
        signature: Encryption,
    },
    /// Nothing. Why; never [`Encryption::is_read`].
    NotRead(Encryption),
}

impl fmt::Debug for Decrypted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { signature, .. } => f
                .debug_struct("Read")
                .field("signature", signature)
                .finish_non_exhaustive(),
            Self::NotRead(why) => f.debug_tuple("NotRead").field(why).finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_shows_no_content() {
        let read = Decrypted::Read {
            content: b"See you at ten".to_vec(),
            signature: Encryption::Signed,
        };
        assert_eq!(format!("{read:?}"), "Read { signature: Signed, .. }");
        let request = DecryptRequest {
            message: b"cipher".to_vec(),
            own: Secret::from("hunter2".to_owned()),
            sender: None,
            now: Timestamp::from_millis(1),
        };
        assert_eq!(format!("{request:?}"), "DecryptRequest { .. }");
    }
}
