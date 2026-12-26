//! An [`OpenPgp`] without cryptography, for tests of the services and the
//! sync engine: `pulse-openpgp` is the real one, tested with GnuPG.
//!
//! A key is the text `key <number> <address>` (` until ` when it expires, in
//! milliseconds, if it does), its secret half `secret of` that. An encrypted message is a line that names the keys it is for
//! (`; ` between them), one that names who signed it (` at ` when, in
//! milliseconds, if it says so), and the content: build one with
//! [`FakeOpenPgp::encrypted`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use async_trait::async_trait;

use crate::model::{Encryption, Fingerprint, KeyPair, PublicKey};
use crate::ports::{Clock, DecryptRequest, Decrypted, EncryptRequest, OpenPgp, SecretStore, Store};
use crate::services::{KeyService, MailReader, MailWriter};
use crate::testing::FakeMimeCodec;
use crate::{CoreError, CoreResult, EmailAddress, Secret, Timestamp};

/// The fake. Each key it makes is a new one.
#[derive(Debug, Default)]
pub struct FakeOpenPgp {
    made: AtomicU32,
}

impl FakeOpenPgp {
    /// The key of someone else, for `address`; another `number` is another
    /// key.
    #[must_use]
    pub fn key_of(address: &str, number: u32) -> PublicKey {
        public(&format!("key {number} {address}"))
    }

    /// The key of someone else, for `address`, that expires at `end`.
    #[must_use]
    pub fn key_until(address: &str, end: Timestamp) -> PublicKey {
        public(&format!("key 1 {address} until {}", end.as_millis()))
    }

    /// `content` (header lines, a blank line, the text) encrypted for
    /// `reader`, signed by `signer`.
    #[must_use]
    pub fn encrypted(content: &str, reader: &PublicKey, signer: Option<&PublicKey>) -> String {
        encrypted_for(content, std::slice::from_ref(reader), signer)
    }
}

/// The services that read encrypted mail, over the fakes and these ports.
#[must_use]
pub fn mail_reader(
    store: Arc<dyn Store>,
    secrets: Arc<dyn SecretStore>,
    clock: Arc<dyn Clock>,
) -> (Arc<KeyService>, Arc<MailReader>) {
    let openpgp = Arc::new(FakeOpenPgp::default());
    let keys = Arc::new(KeyService::new(
        store.clone(),
        secrets,
        openpgp.clone(),
        clock.clone(),
    ));
    let codec = Arc::new(FakeMimeCodec);
    let reader = MailReader::new(store, codec, openpgp, keys.clone(), clock);
    (keys, Arc::new(reader))
}

/// What writes mail, over the fakes and these ports. For an account without
/// encryption `secrets` can be a store of its own.
#[must_use]
pub fn mail_writer(
    store: Arc<dyn Store>,
    secrets: Arc<dyn SecretStore>,
    clock: Arc<dyn Clock>,
) -> Arc<MailWriter> {
    let (keys, reader) = mail_reader(store.clone(), secrets, clock.clone());
    let (codec, openpgp) = (Arc::new(FakeMimeCodec), Arc::new(FakeOpenPgp::default()));
    Arc::new(MailWriter::new(store, codec, openpgp, keys, reader, clock))
}

fn has_expired(key: &str, now: Timestamp) -> bool {
    let end = key.split_once(" until ").map(|(_, end)| end.parse());
    end.is_some_and(|end| end.is_ok_and(|end: i64| end < now.as_millis()))
}

fn encrypted_for(content: &str, readers: &[PublicKey], signer: Option<&PublicKey>) -> String {
    let name = |key: &PublicKey| String::from_utf8_lossy(&key.bytes).into_owned();
    let signer = signer.map_or_else(|| "nobody".to_owned(), name);
    let readers: Vec<String> = readers.iter().map(name).collect();
    format!("for {}\r\nby {signer}\r\n{content}", readers.join("; "))
}

fn public(text: &str) -> PublicKey {
    PublicKey {
        bytes: text.as_bytes().to_vec(),
        fingerprint: Fingerprint::new(
            text.bytes()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>(),
        ),
    }
}

fn pair(text: &str) -> KeyPair {
    KeyPair {
        secret: Secret::from(format!("secret of {text}")),
        public: public(text),
    }
}

#[async_trait]
impl OpenPgp for FakeOpenPgp {
    async fn generate(&self, address: EmailAddress) -> CoreResult<KeyPair> {
        let number = self.made.fetch_add(1, Ordering::Relaxed) + 1;
        Ok(pair(&format!("key {number} {}", address.as_str())))
    }

    async fn key_pair(&self, secret: Secret) -> CoreResult<KeyPair> {
        let text = secret.expose_text()?;
        text.strip_prefix("secret of ")
            .map(pair)
            .ok_or_else(|| CoreError::Validation("not a key".into()))
    }

    async fn public_key(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<PublicKey> {
        String::from_utf8(bytes)
            .ok()
            .filter(|text| text.starts_with("key ") && !has_expired(text, now))
            .map(|text| public(&text))
            .ok_or_else(|| CoreError::Validation("not a usable key".into()))
    }

    async fn encrypt(&self, request: EncryptRequest) -> CoreResult<Vec<u8>> {
        let own = self.key_pair(request.own).await?.public;
        let content = String::from_utf8_lossy(&request.content).into_owned();
        let mut readers = request.readers;
        readers.push(own.clone());
        let mut signer = own;
        let at = format!(" at {}", request.now.as_millis());
        signer.bytes.extend_from_slice(at.as_bytes());
        Ok(encrypted_for(&content, &readers, Some(&signer)).into_bytes())
    }

    async fn decrypt(&self, request: DecryptRequest) -> CoreResult<Decrypted> {
        let own = self.key_pair(request.own).await?.public;
        let message = String::from_utf8_lossy(&request.message).into_owned();
        let mut lines = message.splitn(3, "\r\n");
        let mut named = |prefix| lines.next().and_then(|line| line.strip_prefix(prefix));
        let (Some(reader), Some(signer)) = (named("for "), named("by ")) else {
            return Ok(Decrypted::NotRead(Encryption::Damaged));
        };
        if reader
            .split("; ")
            .all(|reader| reader.as_bytes() != own.bytes)
        {
            return Ok(Decrypted::NotRead(Encryption::NoKey));
        }
        let (signer, signed_at) = signer.split_once(" at ").unwrap_or((signer, "0"));
        let signed_at = Timestamp::from_millis(signed_at.parse().unwrap_or_default());
        let signature = match request.sender {
            // As the real one: clocks differ, but not by more than a day.
            _ if signed_at > request.now.plus(Duration::from_secs(24 * 60 * 60)) => {
                Encryption::BadSignature
            }
            _ if signer == "nobody" => Encryption::Unsigned,
            Some(sender) if sender.bytes == signer.as_bytes() => Encryption::Signed,
            _ => Encryption::UnknownSigner,
        };
        let content = lines.next().unwrap_or_default().as_bytes().to_vec();
        Ok(Decrypted::Read { content, signature })
    }
}
