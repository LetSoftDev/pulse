//! Reading mail as it came from the server, encrypted or not (ADR 0025).
//!
//! What was encrypted is read apart from the message it came in, and the two
//! are never joined as bytes: whoever carried the message could have written
//! anything into its unprotected part. From outside come the sender, the
//! addressees, the date and the ids; from inside everything the message says.

use std::sync::Arc;

use crate::model::{
    Account, ContentDigest, Encryption, IncomingMessage, Message, MessageContent, PartialMessage,
};
use crate::ports::{Clock, DecryptRequest, Decrypted, MimeCodec, OpenPgp, Store};
use crate::services::KeyService;
use crate::{CoreError, CoreResult, EmailAddress, EncryptionError, Timestamp};

/// Parses fetched mail, decrypting it where the user has the key.
pub struct MailReader {
    store: Arc<dyn Store>,
    codec: Arc<dyn MimeCodec>,
    openpgp: Arc<dyn OpenPgp>,
    keys: Arc<KeyService>,
    clock: Arc<dyn Clock>,
}

/// An encrypted message, decrypted or not.
enum Opened {
    /// What was encrypted, a MIME part of its own, and what its signature
    /// says.
    Read(Vec<u8>, Encryption),
    /// Why it could not be read.
    NotRead(Encryption),
}

impl MailReader {
    /// Creates the service.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        codec: Arc<dyn MimeCodec>,
        openpgp: Arc<dyn OpenPgp>,
        keys: Arc<KeyService>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            codec,
            openpgp,
            keys,
            clock,
        }
    }

    /// Parses a raw message of `account`; see
    /// [`MimeCodec::parse`](crate::ports::MimeCodec::parse) for the arguments
    /// and errors. While encryption is switched off, no key and no encrypted
    /// message is looked into.
    ///
    /// A message that cannot be decrypted is no error: it is stored with its
    /// envelope and says why ([`IncomingMessage::encryption`]).
    pub async fn read(
        &self,
        account: &Account,
        raw: Vec<u8>,
        fallback_date: Timestamp,
    ) -> CoreResult<IncomingMessage> {
        let now = self.clock.now();
        self.read_at(account, raw, fallback_date, now).await
    }

    /// [`Self::read`] as if it were `now`, for a message that is dated
    /// later.
    pub(super) async fn read_at(
        &self,
        account: &Account,
        raw: Vec<u8>,
        fallback_date: Timestamp,
        now: Timestamp,
    ) -> CoreResult<IncomingMessage> {
        if self.store.own_key(account.id).await?.is_none() {
            return self.codec.parse(raw, fallback_date).await;
        }
        let mut outside = self.codec.parse(raw.clone(), fallback_date).await?;
        let sender = outside.from.address.clone();
        if let Some(key) = &outside.headers.autocrypt {
            let date = outside.date;
            self.keys.learn(account, &sender, key, date).await?;
        }
        if outside.encryption.is_none() {
            return Ok(outside);
        }
        let (content, state) = match self.open(account, &sender, raw, now).await? {
            Opened::Read(content, state) => (content, state),
            Opened::NotRead(why) => {
                outside.encryption = Some(why);
                return Ok(outside);
            }
        };
        let digest = ContentDigest::of(&content);
        match self.codec.parse_content(content).await {
            Ok(inside) if inside.encryption.is_none() => Ok(outside.with_content(MessageContent {
                encryption: Some(state),
                digest: Some(digest),
                ..inside
            })),
            // Encrypted nonsense, or encrypted once more, which no mail
            // program does. The envelope is still worth showing.
            Ok(_) | Err(CoreError::Protocol(_)) => {
                outside.encryption = Some(Encryption::Damaged);
                Ok(outside)
            }
            Err(error) => Err(error),
        }
    }

    /// Parses a message that was fetched without its body; see
    /// [`MimeCodec::parse_partial`](crate::ports::MimeCodec::parse_partial).
    pub async fn read_partial(&self, partial: PartialMessage) -> CoreResult<IncomingMessage> {
        self.codec.parse_partial(partial).await
    }

    /// What the files and pictures of the stored `message` are taken from:
    /// `raw`, its bytes, or what was encrypted in them.
    /// [`EncryptionError::OwnKeyMissing`] if its key is gone; `Protocol` if
    /// it holds something else than when it was read: a server could otherwise slip
    /// files into a message somebody signed.
    pub(super) async fn plain(&self, message: &Message, raw: Vec<u8>) -> CoreResult<Vec<u8>> {
        if message.encryption.is_none() {
            return Ok(raw);
        }
        let account = self.store.account(message.account_id).await?;
        let (sender, now) = (&message.from.address, self.clock.now());
        match self.open(&account, sender, raw, now).await? {
            Opened::Read(content, _)
                if message.content_digest == Some(ContentDigest::of(&content)) =>
            {
                Ok(content)
            }
            Opened::Read(..) => Err(CoreError::Protocol(
                "the server sent another message than before".into(),
            )),
            Opened::NotRead(Encryption::NoKey) => Err(EncryptionError::OwnKeyMissing.into()),
            Opened::NotRead(_) => Err(CoreError::Protocol(
                "the message can no longer be decrypted".into(),
            )),
        }
    }

    async fn open(
        &self,
        account: &Account,
        sender: &EmailAddress,
        raw: Vec<u8>,
        now: Timestamp,
    ) -> CoreResult<Opened> {
        let message = match self.codec.encrypted_content(raw).await {
            Ok(Some(message)) => message,
            Ok(None) | Err(CoreError::Protocol(_)) => {
                return Ok(Opened::NotRead(Encryption::Damaged));
            }
            Err(error) => return Err(error),
        };
        let own = match self.keys.secret(account.id).await {
            Ok(Some(own)) => own,
            // An error is the keychain refusing this one entry. The mail must
            // not wait for it: the user can decrypt the message later.
            Ok(None) | Err(_) => return Ok(Opened::NotRead(Encryption::NoKey)),
        };
        let request = DecryptRequest {
            message,
            own,
            sender: self.keys.of_sender(account, sender).await?,
            now,
        };
        match self.openpgp.decrypt(request).await {
            Ok(Decrypted::Read { content, signature }) => Ok(Opened::Read(content, signature)),
            Ok(Decrypted::NotRead(why)) => Ok(Opened::NotRead(why)),
            // The parser gave up on these bytes and would again.
            Err(CoreError::Protocol(_)) => Ok(Opened::NotRead(Encryption::Damaged)),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
#[path = "mail_reader_tests.rs"]
mod tests;
