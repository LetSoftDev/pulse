//! Writing mail as it goes to the server, encrypted or not (ADR 0027): the
//! counterpart of [`MailReader`].

use std::sync::Arc;

use crate::model::{
    Account, Encryption, IncomingMessage, Lock, Message, OutboxJob, OutgoingMessage,
};
use crate::ports::{BlobStore, Clock, EncryptRequest, MimeCodec, OpenPgp, Store};
use crate::rules::{LockState, OwnKeyUse, Recipients};
use crate::services::keys::ReaderKeys;
use crate::services::{KeyService, MailReader};
use crate::{CoreError, CoreResult, EmailAddress, EncryptionError, Timestamp};

/// Builds outgoing mail and encrypts it where the lock is closed.
pub struct MailWriter {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    codec: Arc<dyn MimeCodec>,
    openpgp: Arc<dyn OpenPgp>,
    keys: Arc<KeyService>,
    reader: Arc<MailReader>,
    clock: Arc<dyn Clock>,
}

/// A message ready to be sent.
pub(super) struct Written {
    /// Its bytes.
    pub mime: Vec<u8>,
    /// The same bytes read back, for the chat.
    pub local: IncomingMessage,
}

impl MailWriter {
    /// Creates the service.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        codec: Arc<dyn MimeCodec>,
        openpgp: Arc<dyn OpenPgp>,
        keys: Arc<KeyService>,
        reader: Arc<MailReader>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            blobs,
            codec,
            openpgp,
            keys,
            reader,
            clock,
        }
    }

    /// The lock of a message of `account` to `to`, sent from its address
    /// `from`, in a conversation whose lock is `stored`. `None` while nothing
    /// can be encrypted (encryption is switched off, or `from` is not the
    /// main address), unless the lock is closed: then the message waits for
    /// the user to open it.
    pub(super) async fn lock(
        &self,
        account: &Account,
        from: &EmailAddress,
        stored: Option<Lock>,
        to: &Recipients,
    ) -> CoreResult<Option<LockState>> {
        let now = self.clock.now();
        let state = self.lock_and_keys(account, from, stored, to, now).await?;
        Ok(state.map(|(lock, _)| lock))
    }

    async fn lock_and_keys(
        &self,
        account: &Account,
        from: &EmailAddress,
        stored: Option<Lock>,
        to: &Recipients,
        at: Timestamp,
    ) -> CoreResult<Option<(LockState, ReaderKeys)>> {
        let own = match self.store.own_key(account.id).await? {
            None => OwnKeyUse::Missing,
            Some(_) if *from != account.address => OwnKeyUse::OtherAddress,
            Some(_) => OwnKeyUse::Ready,
        };
        let keys = match own {
            OwnKeyUse::Missing => ReaderKeys::default(),
            _ => self.keys.of_readers(account, to, at).await?,
        };
        let lock = LockState::new(stored, own, keys.readers.clone());
        let shown = own == OwnKeyUse::Ready || lock.closed;
        Ok(shown.then_some((lock, keys)))
    }

    /// The bytes of `message`, which goes into a conversation whose lock is
    /// `stored`; `encrypted` if the user saw it closed. While encryption is
    /// switched on, one from the main address carries the user's key.
    ///
    /// An encrypted message is decrypted again, as a check: one the user
    /// could not read in *Sent* does not go out.
    ///
    /// # Errors
    ///
    /// An [`EncryptionError`]; as [`MimeCodec::build`] and
    /// [`MimeCodec::parse`].
    pub(super) async fn write(
        &self,
        account: &Account,
        stored: Option<Lock>,
        mut message: OutgoingMessage,
        encrypted: bool,
    ) -> CoreResult<Written> {
        let to = Recipients {
            to: message.to.clone(),
            cc: message.cc.clone(),
            bcc: message.bcc.clone(),
        };
        let at = message.date;
        let from = message.from.address.clone();
        let state = self.lock_and_keys(account, &from, stored, &to, at).await?;
        if let Some((lock, _)) = &state {
            lock.check(encrypted)?;
        }
        let own = self.store.own_key(account.id).await?;
        // The key says whose it is: nobody would find it under another address.
        let own = own.filter(|_| from == account.address);
        message.key = own.map(|key| key.public.bytes);
        match state {
            Some((_, keys)) if encrypted => self.encrypt(account, message, keys).await,
            None if encrypted && from != account.address => {
                Err(EncryptionError::OtherAddress.into())
            }
            None if encrypted => Err(EncryptionError::OwnKeyMissing.into()),
            _ => {
                let mime = self.codec.build(message).await?;
                let local = self.codec.parse(mime.clone(), self.clock.now()).await?;
                Ok(Written { mime, local })
            }
        }
    }

    /// Whether the user can send the message of `job` again as it was
    /// written: one in the clear is refused (`LockClosed`) once the lock is
    /// closed, an encrypted one (`KeyChanged`) unless
    /// [its keys are still right](Self::is_for_its_readers).
    pub(super) async fn check_again(&self, job: &OutboxJob) -> CoreResult<()> {
        if !self.is_for_its_readers(job).await? {
            return Err(EncryptionError::KeyChanged.into());
        }
        let message = self.store.message(job.message_id).await?;
        if message.encryption.is_some() {
            return Ok(());
        }
        let account = self.store.account(job.account_id).await?;
        let chat = self.store.conversation(job.conversation_id).await?;
        let to = Recipients {
            to: message.to,
            cc: message.cc,
            bcc: message.bcc,
        };
        let lock = self
            .lock(&account, &message.from.address, chat.lock, &to)
            .await?;
        if lock.is_some_and(|lock| lock.closed) {
            return Err(EncryptionError::LockClosed.into());
        }
        Ok(())
    }

    /// Whether everybody the message of `job` goes to can read it with the
    /// key Pulse would use for them now. It was encrypted when the user wrote
    /// it, and since then somebody's key may have changed or expired. A
    /// message in the clear needs no key.
    pub async fn is_for_its_readers(&self, job: &OutboxJob) -> CoreResult<bool> {
        let message = self.store.message(job.message_id).await?;
        if message.encryption.is_none() {
            return Ok(true);
        }
        let account = self.store.account(job.account_id).await?;
        let to = Recipients {
            to: message.to,
            cc: message.cc,
            bcc: Vec::new(),
        };
        let now = self.clock.now();
        let ReaderKeys { keys, readers } = self.keys.of_readers(&account, &to, now).await?;
        if !(readers.without_key.is_empty() && readers.changed.is_empty()) {
            return Ok(false);
        }
        let mime = self.blobs.get(job.mime_blob).await?;
        let checked = match self.codec.encrypted_content(mime).await {
            Ok(Some(sealed)) => self.openpgp.is_for(sealed, keys, now).await,
            Ok(None) => Ok(false),
            Err(error) => Err(error),
        };
        match checked {
            Err(CoreError::Validation(_) | CoreError::Protocol(_)) => Ok(false),
            checked => checked,
        }
    }

    async fn encrypt(
        &self,
        account: &Account,
        mut message: OutgoingMessage,
        keys: ReaderKeys,
    ) -> CoreResult<Written> {
        let own = self.keys.secret(account.id).await?;
        let known = self.store.own_key(account.id).await?;
        let (own, known) = own.zip(known).ok_or(EncryptionError::OwnKeyMissing)?;
        // A message for later is signed as of then, or its reader would see
        // when it was written.
        let at = message.date;
        let envelope = message.envelope();
        // Mail programs look for it outside, before they decrypt.
        message.key = None;
        let request = EncryptRequest {
            content: self.codec.build_content(message).await?,
            own,
            signer: known.public.fingerprint,
            readers: keys.keys,
            now: at,
        };
        let sealed = self.openpgp.encrypt(request).await?;
        let mime = self.codec.build_encrypted(envelope, sealed).await?;
        match self.reader.read_at(account, mime.clone(), at, at).await {
            Ok(local) if local.encryption == Some(Encryption::Signed) => {
                Ok(Written { mime, local })
            }
            // The parser's: too large, now that it is encrypted.
            Ok(_) | Err(CoreError::Protocol(_)) => Err(EncryptionError::NotReadBack.into()),
            Err(error) => Err(error),
        }
    }

    /// The content of each file of `message`, which was not sent yet, from
    /// `mime`, its bytes.
    pub(super) async fn files(&self, message: &Message, mime: Vec<u8>) -> CoreResult<Vec<Vec<u8>>> {
        if message.attachments.is_empty() {
            return Ok(Vec::new());
        }
        let plain = self.reader.plain(message, mime).await?;
        let mut files = Vec::with_capacity(message.attachments.len());
        for file in &message.attachments {
            let part = file.meta.part_path.clone();
            files.push(self.codec.attachment_content(plain.clone(), part).await?);
        }
        Ok(files)
    }
}

#[cfg(test)]
#[path = "mail_writer_tests.rs"]
mod tests;
