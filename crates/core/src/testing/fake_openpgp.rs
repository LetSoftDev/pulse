//! An [`OpenPgp`] without cryptography, for tests of the services and the
//! sync engine: `pulse-openpgp` is the real one, tested with GnuPG.
//!
//! A key is the text `key <number> <address>`, its secret half `secret of`
//! that. The number and the address make it that key; what may follow is what
//! its owner says about it: ` until <when it expires>`, ` said <when they said
//! it>` (both in milliseconds) and ` revoked`. Several keys, in a file or in
//! one secret, have `; ` between them.
//!
//! An encrypted message is a line that names the keys it is for (as above), one that names who signed it (` at ` when, in
//! milliseconds, if it says so), and the content: build one with
//! [`FakeOpenPgp::encrypted`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use async_trait::async_trait;

use crate::model::{Encryption, Fingerprint, FoundKey, KeyPair, KeyState, PublicKey};
use crate::ports::{
    BlobStore, Clock, DecryptRequest, Decrypted, EncryptRequest, OpenPgp, SecretStore, Store,
};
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

    /// `key` with ` said <at>` and, if it is, ` revoked`: a copy its owner
    /// changed.
    #[must_use]
    pub fn copy_of(key: &PublicKey, at: Timestamp, revoked: bool) -> PublicKey {
        let key = String::from_utf8_lossy(&key.bytes);
        let revoked = if revoked { " revoked" } else { "" };
        public(&format!("{key} said {}{revoked}", at.as_millis()))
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
    blobs: Arc<dyn BlobStore>,
    secrets: Arc<dyn SecretStore>,
    clock: Arc<dyn Clock>,
) -> Arc<MailWriter> {
    let (keys, reader) = mail_reader(store.clone(), secrets, clock.clone());
    let (codec, openpgp) = (Arc::new(FakeMimeCodec), Arc::new(FakeOpenPgp::default()));
    Arc::new(MailWriter::new(
        store, blobs, codec, openpgp, keys, reader, clock,
    ))
}

/// The number and the address: which key it is.
fn id(key: &str) -> String {
    key.splitn(4, ' ').take(3).collect::<Vec<_>>().join(" ")
}

/// The time after `word`, if the key says one.
fn time(key: &str, word: &str) -> Option<Timestamp> {
    let mut words = key.split(' ').skip_while(|at| *at != word).skip(1);
    words.next()?.parse().ok().map(Timestamp::from_millis)
}

fn state(key: &str, now: Timestamp) -> KeyState {
    if key.ends_with(" revoked") {
        KeyState::Revoked
    } else if time(key, "until").is_some_and(|end| end < now) {
        KeyState::Unusable
    } else {
        KeyState::Usable
    }
}

/// The keys in `text`, which has `; ` between them.
fn keys(text: &str) -> CoreResult<Vec<&str>> {
    let keys: Vec<_> = text.split("; ").collect();
    let all = keys.iter().all(|key| key.starts_with("key "));
    all.then_some(keys)
        .ok_or_else(|| CoreError::Validation("not a key".into()))
}

fn encrypted_for(content: &str, readers: &[PublicKey], signer: Option<&PublicKey>) -> String {
    let name = |key: &PublicKey| String::from_utf8_lossy(&key.bytes).into_owned();
    let signer = signer.map_or_else(|| "nobody".to_owned(), name);
    let readers: Vec<String> = readers.iter().map(name).collect();
    format!("for {}\r\nby {signer}\r\n{content}", readers.join("; "))
}

/// Which keys the first line of `message` names.
fn readers(message: &str) -> Option<Vec<String>> {
    let (first, _) = message.split_once("\r\n")?;
    let keys = first.strip_prefix("for ")?.split("; ");
    Some(keys.map(id).collect())
}

fn public(text: &str) -> PublicKey {
    PublicKey {
        bytes: text.as_bytes().to_vec(),
        fingerprint: Fingerprint::new(
            id(text)
                .bytes()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>(),
        ),
    }
}

/// The user's keys in `text`, the first of which is in use.
fn ring(text: &str) -> CoreResult<KeyPair> {
    Ok(KeyPair {
        secret: Secret::from(format!("secret of {text}")),
        public: public(keys(text)?[0]),
    })
}

/// The text of the user's keys.
fn text_of(secret: &Secret) -> CoreResult<&str> {
    let keys = secret.expose_text()?.strip_prefix("secret of ");
    keys.ok_or_else(|| CoreError::Validation("not a key".into()))
}

#[async_trait]
impl OpenPgp for FakeOpenPgp {
    async fn generate(&self, address: EmailAddress) -> CoreResult<KeyPair> {
        let number = self.made.fetch_add(1, Ordering::Relaxed) + 1;
        ring(&format!("key {number} {}", address.as_str()))
    }

    async fn key_pair(&self, secret: Secret) -> CoreResult<KeyPair> {
        ring(text_of(&secret)?)
    }

    async fn renew(&self, own: Secret, address: EmailAddress) -> CoreResult<KeyPair> {
        let new = self.generate(address).await?;
        let mut all = vec![text_of(&new.secret)?.to_owned()];
        for old in keys(text_of(&own)?)? {
            all.push(format!("{} revoked", old.trim_end_matches(" revoked")));
        }
        ring(&all.join("; "))
    }

    async fn public_file(&self, own: Secret) -> CoreResult<Vec<u8>> {
        Ok(text_of(&own)?.as_bytes().to_vec())
    }

    async fn read_keys(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<Vec<FoundKey>> {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let found = keys(&text)?.into_iter().map(|key| FoundKey {
            public: public(key),
            addresses: key
                .split(' ')
                .nth(2)
                .and_then(|address| EmailAddress::parse(address).ok())
                .into_iter()
                .collect(),
            said_at: time(key, "said").unwrap_or(Timestamp::from_millis(0)),
            state: state(key, now),
        });
        Ok(found.collect())
    }

    async fn public_key(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<PublicKey> {
        match self.read_keys(bytes, now).await?.as_slice() {
            [key] if key.state == KeyState::Usable => Ok(key.public.clone()),
            _ => Err(CoreError::Validation("not a usable key".into())),
        }
    }

    /// The later copy, or the one that is revoked.
    async fn merge(&self, known: PublicKey, copy: PublicKey) -> CoreResult<PublicKey> {
        let text = |key: &PublicKey| String::from_utf8_lossy(&key.bytes).into_owned();
        let rank = |key: &str| (key.ends_with(" revoked"), time(key, "said"));
        let newer = rank(&text(&copy)) > rank(&text(&known));
        Ok(if newer { copy } else { known })
    }

    async fn encrypt(&self, request: EncryptRequest) -> CoreResult<Vec<u8>> {
        let own = keys(text_of(&request.own)?)?.into_iter().map(public);
        let own = own
            .into_iter()
            .find(|key| key.fingerprint == request.signer);
        let own = own.ok_or_else(|| CoreError::Validation("not a key".into()))?;
        let own = self.public_key(own.bytes, request.now).await?;
        let content = String::from_utf8_lossy(&request.content).into_owned();
        let mut readers = request.readers;
        readers.push(own.clone());
        let mut signer = own;
        let at = format!(" at {}", request.now.as_millis());
        signer.bytes.extend_from_slice(at.as_bytes());
        Ok(encrypted_for(&content, &readers, Some(&signer)).into_bytes())
    }

    async fn decrypt(&self, request: DecryptRequest) -> CoreResult<Decrypted> {
        let message = String::from_utf8_lossy(&request.message).into_owned();
        let mut lines = message.splitn(3, "\r\n").skip(1);
        let signer = lines.next().and_then(|line| line.strip_prefix("by "));
        let (Some(readers), Some(signer)) = (readers(&message), signer) else {
            return Ok(Decrypted::NotRead(Encryption::Damaged));
        };
        let own = keys(text_of(&request.own)?)?;
        if !own.into_iter().any(|key| readers.contains(&id(key))) {
            return Ok(Decrypted::NotRead(Encryption::NoKey));
        }
        // A test that says no time means the right one.
        let (signer, signed_at) = match signer.split_once(" at ") {
            Some((signer, at)) => (signer, Timestamp::from_millis(at.parse().unwrap_or(0))),
            None => (signer, request.dated),
        };
        let apart = signed_at.as_millis().abs_diff(request.dated.as_millis());
        let day = Duration::from_secs(24 * 60 * 60);
        let signature = match request.sender {
            // As the real one: clocks differ, but not by more than a day.
            _ if signed_at > request.now.plus(day) => Encryption::BadSignature,
            _ if signer == "nobody" => Encryption::Unsigned,
            Some(sender) if sender.fingerprint == public(signer).fingerprint => {
                if u128::from(apart) > day.as_millis() {
                    Encryption::BadSignature
                } else {
                    Encryption::Signed
                }
            }
            _ => Encryption::UnknownSigner,
        };
        let content = lines.next().unwrap_or_default().as_bytes().to_vec();
        Ok(Decrypted::Read { content, signature })
    }

    async fn is_for(
        &self,
        message: Vec<u8>,
        people: Vec<PublicKey>,
        _now: Timestamp,
    ) -> CoreResult<bool> {
        let named = readers(&String::from_utf8_lossy(&message))
            .ok_or_else(|| CoreError::Validation("not encrypted".into()))?;
        let mut people = people.iter();
        Ok(people.all(|key| named.contains(&id(&String::from_utf8_lossy(&key.bytes)))))
    }
}
