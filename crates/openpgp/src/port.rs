//! [`OpenPgp`] for the runtime to hand to the core.

use async_trait::async_trait;
use pulse_core::model::{Encryption, FoundKey, KeyPair, KeyState, PublicKey as KnownKey};
use pulse_core::ports::{DecryptRequest, Decrypted, EncryptRequest, OpenPgp};
use pulse_core::{CoreError, CoreResult, EmailAddress, Secret, Timestamp};

use crate::policy::fits_date;
use crate::{
    KeyProblem, KeyRing, OpenPgpError, PublicKey, SecretKey, SignatureCheck, decrypt, encrypt,
    is_for,
};

/// OpenPGP by `pgp` and Pulse's rules. Stateless: share one instance. Every
/// method runs on tokio's blocking pool, so it needs a tokio runtime.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgpEngine;

#[async_trait]
impl OpenPgp for PgpEngine {
    async fn generate(&self, address: EmailAddress) -> CoreResult<KeyPair> {
        off_the_runtime(move || Ok(pair(&KeyRing::new(SecretKey::generate(&address)?))?)).await
    }

    async fn key_pair(&self, secret: Secret) -> CoreResult<KeyPair> {
        off_the_runtime(move || Ok(pair(&KeyRing::from_secret(&secret)?)?)).await
    }

    async fn renew(&self, own: Secret, address: EmailAddress) -> CoreResult<KeyPair> {
        off_the_runtime(move || Ok(pair(&KeyRing::from_secret(&own)?.renew(&address)?)?)).await
    }

    async fn public_file(&self, own: Secret) -> CoreResult<Vec<u8>> {
        off_the_runtime(move || Ok(KeyRing::from_secret(&own)?.to_armored_public()?)).await
    }

    async fn read_keys(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<Vec<FoundKey>> {
        off_the_runtime(move || {
            let keys = PublicKey::parse_file(&bytes)?;
            let keys: Result<_, _> = keys.iter().map(|key| found(key, now)).collect();
            Ok(keys?)
        })
        .await
    }

    async fn public_key(&self, bytes: Vec<u8>, now: Timestamp) -> CoreResult<KnownKey> {
        off_the_runtime(move || {
            let key = PublicKey::parse(&bytes)?;
            key.check(now).map_err(OpenPgpError::from)?;
            Ok(known(&key)?)
        })
        .await
    }

    async fn merge(&self, known: KnownKey, copy: KnownKey) -> CoreResult<KnownKey> {
        off_the_runtime(move || {
            let copy = PublicKey::parse(&copy.bytes)?;
            // One an older Pulse stored and this one cannot read any more.
            let merged = match PublicKey::parse(&known.bytes) {
                Ok(known) => known.merged(&copy)?,
                Err(_) => copy,
            };
            Ok(self::known(&merged)?)
        })
        .await
    }

    async fn encrypt(&self, request: EncryptRequest) -> CoreResult<Vec<u8>> {
        off_the_runtime(move || {
            let ring = KeyRing::from_secret(&request.own)?;
            let own = ring.find(&request.signer).ok_or(OpenPgpError::NotAKey)?;
            let readers: Result<Vec<_>, _> = request
                .readers
                .iter()
                .map(|key| PublicKey::parse(&key.bytes))
                .collect();
            let sealed = encrypt(&request.content, own, &readers?, request.now)?;
            // `pgp` ends lines with LF alone, which mail must not have.
            Ok(sealed.replace("\r\n", "\n").replace('\n', "\r\n").into())
        })
        .await
    }

    async fn decrypt(&self, request: DecryptRequest) -> CoreResult<Decrypted> {
        off_the_runtime(move || Ok(read(&request))).await
    }

    async fn is_for(
        &self,
        message: Vec<u8>,
        readers: Vec<KnownKey>,
        now: Timestamp,
    ) -> CoreResult<bool> {
        off_the_runtime(move || {
            let readers: Result<Vec<_>, _> = readers
                .iter()
                .map(|key| PublicKey::parse(&key.bytes))
                .collect();
            Ok(is_for(&message, &readers?, now)?)
        })
        .await
    }
}

/// Never an error: whatever the reason, the message stays locked and mail
/// keeps coming.
fn read(request: &DecryptRequest) -> Decrypted {
    let Ok(own) = KeyRing::from_secret(&request.own) else {
        return Decrypted::NotRead(Encryption::NoKey);
    };
    let sender = request.sender.as_ref();
    let sender = sender.and_then(|key| PublicKey::parse(&key.bytes).ok());
    match decrypt(&request.message, own.keys(), sender.as_slice(), request.now) {
        Ok(read) => Decrypted::Read {
            content: read.content.to_vec(),
            signature: match read.signature {
                SignatureCheck::Unsigned => Encryption::Unsigned,
                SignatureCheck::Valid(_) if fits_date(read.signed_at, request.dated) => {
                    Encryption::Signed
                }
                SignatureCheck::Valid(_) => Encryption::BadSignature,
                SignatureCheck::UnknownKey => Encryption::UnknownSigner,
                SignatureCheck::Invalid => Encryption::BadSignature,
            },
        },
        Err(OpenPgpError::NoMatchingKey) => Decrypted::NotRead(Encryption::NoKey),
        Err(_) => Decrypted::NotRead(Encryption::Damaged),
    }
}

/// The whole ring and the key in use.
fn pair(ring: &KeyRing) -> Result<KeyPair, OpenPgpError> {
    let newest = ring.keys().first().ok_or(OpenPgpError::Failed)?;
    Ok(KeyPair {
        secret: ring.to_secret()?,
        public: known(&newest.public_key())?,
    })
}

fn found(key: &PublicKey, now: Timestamp) -> Result<FoundKey, OpenPgpError> {
    Ok(FoundKey {
        public: known(key)?,
        addresses: key.addresses(now),
        said_at: key.last_statement(),
        state: match key.check(now) {
            Ok(()) => KeyState::Usable,
            // Of one with a revoked subkey a newer copy can have another.
            Err(KeyProblem::Revoked) if key.is_revoked() => KeyState::Revoked,
            Err(_) => KeyState::Unusable,
        },
    })
}

fn known(key: &PublicKey) -> Result<KnownKey, OpenPgpError> {
    Ok(KnownKey {
        bytes: key.to_bytes()?,
        fingerprint: key.fingerprint(),
    })
}

impl From<OpenPgpError> for CoreError {
    fn from(error: OpenPgpError) -> Self {
        Self::Validation(error.to_string())
    }
}

/// Runs `work` on tokio's blocking pool. A panic in it becomes `Protocol`:
/// the same input would panic again. A task cancelled because the runtime is
/// shutting down becomes `Network`, which callers retry later.
async fn off_the_runtime<T, F>(work: F) -> CoreResult<T>
where
    F: FnOnce() -> CoreResult<T> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        Err(error) if error.is_panic() => {
            Err(CoreError::Protocol("OpenPGP data could not be read".into()))
        }
        Err(_) => Err(CoreError::Network("Pulse is shutting down".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_panic_is_a_permanent_protocol_error() {
        let result: CoreResult<()> = off_the_runtime(|| panic!("hostile input")).await;
        assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
    }
}
