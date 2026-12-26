//! OpenPGP (technical specification §08, ADR 0024). Implemented by
//! `pulse-openpgp`.

use std::fmt;

use async_trait::async_trait;

use crate::model::{Encryption, Fingerprint, FoundKey, KeyPair, PublicKey};
use crate::{CoreResult, EmailAddress, Secret, Timestamp};

/// Makes keys, writes encrypted messages and reads them.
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
    /// Of several ([`Self::renew`]) it is the newest.
    async fn key_pair(&self, secret: Secret) -> CoreResult<KeyPair>;

    /// A new key for `address` in place of those in `own`. The secret half of
    /// the result holds them all: the old ones are revoked and only read the
    /// mail written to them. `Validation` if `own` cannot be read.
    async fn renew(&self, own: Secret, address: EmailAddress) -> CoreResult<KeyPair>;

    /// The public halves of the user's keys `own`, as a file for others. It
    /// says which were revoked. `Validation` if `own` cannot be read.
    async fn public_file(&self, own: Secret) -> CoreResult<Vec<u8>>;

    /// Every key in a file or in a message, also those that must not be used
    /// at `now`. `Validation` if there is none.
    async fn read_keys(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<Vec<FoundKey>>;

    /// `known` with everything `copy`, a copy of the same key, proves
    /// besides, so that nothing its owner said gets lost: neither a new date
    /// nor a revocation. `Validation` if `copy` cannot be read.
    async fn merge(&self, known: PublicKey, copy: PublicKey) -> CoreResult<PublicKey>;

    /// Reads someone's public key, as their mail brought it. `Validation` if
    /// it is no key, or one that must not be used at `now`.
    async fn public_key(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<PublicKey>;

    /// Encrypts for the readers and the user, signed by the user. The result
    /// is text, with lines ending in CRLF. `Validation` if a key must not be
    /// used at `now`, or it is too large.
    async fn encrypt(&self, request: EncryptRequest) -> CoreResult<Vec<u8>>;

    /// Decrypts a message and checks who signed it.
    async fn decrypt(&self, request: DecryptRequest) -> CoreResult<Decrypted>;

    /// Whether the encrypted `message` can be read with each of the keys of
    /// `readers`, as they are to be used at `now`. `Validation` if it is no
    /// encrypted message.
    async fn is_for(
        &self,
        message: Vec<u8>,
        readers: Vec<PublicKey>,
        now: Timestamp,
    ) -> CoreResult<bool>;
}

/// What [`OpenPgp::encrypt`] takes.
pub struct EncryptRequest {
    /// What to encrypt: a MIME part of its own.
    pub content: Vec<u8>,
    /// The user's keys.
    pub own: Secret,
    /// The one of them that signs, and reads the message in *Sent*.
    pub signer: Fingerprint,
    /// Who else can read it.
    pub readers: Vec<PublicKey>,
    /// "Now": when it is signed.
    pub now: Timestamp,
}

impl fmt::Debug for EncryptRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptRequest")
            .field("readers", &self.readers.len())
            .finish_non_exhaustive()
    }
}

/// What [`OpenPgp::decrypt`] takes.
pub struct DecryptRequest {
    /// The encrypted message, as text or bytes.
    pub message: Vec<u8>,
    /// The user's keys, any of which may read it.
    pub own: Secret,
    /// The key known for the sender, if any: only what it signed counts as
    /// signed by them.
    pub sender: Option<PublicKey>,
    /// The date on the message. What was signed more than a day before or
    /// after has a bad signature: somebody sent an old message again.
    pub dated: Timestamp,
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
            dated: Timestamp::from_millis(1),
            now: Timestamp::from_millis(1),
        };
        assert_eq!(format!("{request:?}"), "DecryptRequest { .. }");
        let request = EncryptRequest {
            content: b"See you at ten".to_vec(),
            own: Secret::from("hunter2".to_owned()),
            signer: Fingerprint::new("ABCDEF"),
            readers: Vec::new(),
            now: Timestamp::from_millis(1),
        };
        assert_eq!(format!("{request:?}"), "EncryptRequest { readers: 0, .. }");
    }
}
