//! An [`OpenPgp`] without cryptography, for tests of the services and the
//! sync engine: `pulse-openpgp` is the real one, tested with GnuPG.
//!
//! A key is the text `key <number> <address>`, its secret half `secret of`
//! that. An encrypted message is a line that names the key it is for, one
//! that names who signed it, and the content: build one with
//! [`FakeOpenPgp::encrypt`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use async_trait::async_trait;

use crate::model::{Encryption, Fingerprint, KeyPair, PublicKey};
use crate::ports::{Clock, DecryptRequest, Decrypted, OpenPgp, SecretStore, Store};
use crate::services::{KeyService, MailReader};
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

    /// `content` (header lines, a blank line, the text) encrypted for
    /// `reader`, signed by `signer`.
    #[must_use]
    pub fn encrypt(content: &str, reader: &PublicKey, signer: Option<&PublicKey>) -> String {
        let name = |key: &PublicKey| String::from_utf8_lossy(&key.bytes).into_owned();
        let signer = signer.map_or_else(|| "nobody".to_owned(), name);
        format!("for {}\r\nby {signer}\r\n{content}", name(reader))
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

    async fn public_key(&self, bytes: Vec<u8>, _now: Timestamp) -> CoreResult<PublicKey> {
        String::from_utf8(bytes)
            .ok()
            .filter(|text| text.starts_with("key "))
            .map(|text| public(&text))
            .ok_or_else(|| CoreError::Validation("not a key".into()))
    }

    async fn decrypt(&self, request: DecryptRequest) -> CoreResult<Decrypted> {
        let own = self.key_pair(request.own).await?.public;
        let message = String::from_utf8_lossy(&request.message).into_owned();
        let mut lines = message.splitn(3, "\r\n");
        let mut named = |prefix| lines.next().and_then(|line| line.strip_prefix(prefix));
        let (Some(reader), Some(signer)) = (named("for "), named("by ")) else {
            return Ok(Decrypted::NotRead(Encryption::Damaged));
        };
        if reader.as_bytes() != own.bytes {
            return Ok(Decrypted::NotRead(Encryption::NoKey));
        }
        let signature = match request.sender {
            _ if signer == "nobody" => Encryption::Unsigned,
            Some(sender) if sender.bytes == signer.as_bytes() => Encryption::Signed,
            _ => Encryption::UnknownSigner,
        };
        let content = lines.next().unwrap_or_default().as_bytes().to_vec();
        Ok(Decrypted::Read { content, signature })
    }
}
