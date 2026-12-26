//! What several of the test files need. `pgp` itself is used here, to make
//! what Pulse would never make.

#![allow(dead_code, clippy::unwrap_used)]

use pgp::composed::{
    Deserializable, MessageBuilder, SignedPublicKey, SignedSecretKey, SubpacketConfig,
};
use pgp::crypto::hash::HashAlgorithm;
use pgp::crypto::sym::SymmetricKeyAlgorithm;
use pgp::packet::{
    KeyFlags, PacketTrait, PublicKeyEncryptedSessionKey, PublicSubkey, Signature, SignatureConfig,
    SignatureType, Subpacket, SubpacketData, SymEncryptedProtectedData,
};
use pgp::ser::Serialize;
use pgp::types::{
    CompressionAlgorithm, ExpirationDuration, KeyDetails, Password, SigningKey, Tag,
    Timestamp as PgpTimestamp,
};
use pulse_core::{EmailAddress, Timestamp};
use pulse_openpgp::{PublicKey, SecretKey};

/// The keys are dated by the system clock, so the tests use it too.
pub fn now() -> Timestamp {
    let since = std::time::UNIX_EPOCH.elapsed().unwrap();
    Timestamp::from_millis(i64::try_from(since.as_millis()).unwrap())
}

pub fn in_days(days: i64) -> Timestamp {
    Timestamp::from_millis(now().as_millis() + days * 24 * 60 * 60 * 1000)
}

/// The same moment for `pgp`.
pub fn to_pgp(time: Timestamp) -> PgpTimestamp {
    PgpTimestamp::from_secs(u32::try_from(time.as_millis() / 1000).unwrap())
}

/// Someone's key, for Pulse and for `pgp`.
pub fn person(name: &str) -> (SecretKey, SignedSecretKey) {
    let address = EmailAddress::parse(&format!("{name}@pulse.example")).unwrap();
    let key = SecretKey::generate(&address).unwrap();
    let raw = SignedSecretKey::from_bytes(key.to_secret().unwrap().expose()).unwrap();
    (key, raw)
}

/// A public key made by GnuPG.
pub fn fixture(name: &str) -> PublicKey {
    PublicKey::parse(&fixture_file(name)).unwrap()
}

pub fn fixture_file(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}.asc", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

/// The key as Pulse reads it from someone's mail.
pub fn read(key: &SignedPublicKey) -> PublicKey {
    PublicKey::parse(&key.to_bytes().unwrap()).unwrap()
}

pub fn can(what: impl FnOnce(&mut KeyFlags)) -> SubpacketData {
    let mut flags = KeyFlags::default();
    what(&mut flags);
    SubpacketData::KeyFlags(flags)
}

pub fn days(count: u32) -> ExpirationDuration {
    ExpirationDuration::from_days(count.try_into().unwrap())
}

/// A signature of a key over itself, that says what a test wants.
pub struct Statement<'a> {
    pub by: &'a SignedSecretKey,
    pub kind: SignatureType,
    pub hash: HashAlgorithm,
    pub says: Vec<SubpacketData>,
    pub made: Timestamp,
    /// Said to be something the reader must understand.
    pub critical: Option<SubpacketData>,
}

impl<'a> Statement<'a> {
    pub fn new(by: &'a SignedSecretKey, kind: SignatureType) -> Self {
        Self {
            by,
            kind,
            hash: HashAlgorithm::Sha256,
            says: Vec::new(),
            made: now(),
            critical: None,
        }
    }

    pub fn hash(mut self, hash: HashAlgorithm) -> Self {
        self.hash = hash;
        self
    }

    pub fn made(mut self, when: Timestamp) -> Self {
        self.made = when;
        self
    }

    pub fn says(mut self, what: SubpacketData) -> Self {
        self.says.push(what);
        self
    }

    fn config(self) -> SignatureConfig {
        let made = SubpacketData::SignatureCreationTime(to_pgp(self.made));
        let mut config = SignatureConfig::v4(self.kind, self.by.primary_key.algorithm(), self.hash);
        config.hashed_subpackets = std::iter::once(made)
            .chain(self.says)
            .map(|data| Subpacket::regular(data).unwrap())
            .chain(self.critical.map(|data| Subpacket::critical(data).unwrap()))
            .collect();
        config
    }

    /// Over the key itself.
    pub fn on_key(self) -> Signature {
        let key = &self.by.primary_key;
        self.config()
            .sign_key(key, &Password::empty(), key.public_key())
            .unwrap()
    }

    /// Over the key's first name.
    pub fn on_name(self) -> Signature {
        let key = &self.by.primary_key;
        let name = &self.by.details.users[0].id;
        self.config()
            .sign_certification(key, key.public_key(), &Password::empty(), Tag::UserId, name)
            .unwrap()
    }

    /// Over a subkey, perhaps someone else's.
    pub fn on_subkey(self, subkey: &PublicSubkey) -> Signature {
        let key = &self.by.primary_key;
        self.config()
            .sign_subkey_binding(key, key.public_key(), &Password::empty(), subkey)
            .unwrap()
    }
}

/// What says that `subkey` agrees to belong to the key of `owner`: real if
/// `signer` is the subkey itself.
pub fn agreement(
    signer: &impl SigningKey,
    subkey: &PublicSubkey,
    owner: &SignedSecretKey,
    hash: HashAlgorithm,
) -> SubpacketData {
    let made = SubpacketData::SignatureCreationTime(to_pgp(now()));
    let mut config = SignatureConfig::v4(SignatureType::KeyBinding, signer.algorithm(), hash);
    config.hashed_subpackets = vec![Subpacket::regular(made).unwrap()];
    let owner = owner.primary_key.public_key();
    let signature = config
        .sign_primary_key_binding(signer, subkey, &Password::empty(), owner)
        .unwrap();
    SubpacketData::EmbeddedSignature(Box::new(signature))
}

/// What a message is made of.
pub struct Recipe<'a> {
    pub text: Vec<u8>,
    pub signers: Vec<&'a dyn SigningKey>,
    pub hash: HashAlgorithm,
    pub signed_at: Timestamp,
    /// Whom the signatures say they are for.
    pub named_reader: Option<&'a SignedSecretKey>,
    /// What the signatures say must be understood.
    pub critical: Option<SubpacketData>,
    pub packed: bool,
}

impl Default for Recipe<'_> {
    fn default() -> Self {
        Self {
            text: b"Hello".to_vec(),
            signers: Vec::new(),
            hash: HashAlgorithm::Sha256,
            signed_at: now(),
            named_reader: None,
            critical: None,
            packed: false,
        }
    }
}

impl<'a> Recipe<'a> {
    pub fn signed_by(signer: &'a dyn SigningKey) -> Self {
        Self {
            signers: vec![signer],
            ..Self::default()
        }
    }

    pub fn encrypted_to(self, reader: &SignedSecretKey) -> Vec<u8> {
        let mut rng = rand::rng();
        let mut builder = MessageBuilder::from_bytes("", self.text)
            .seipd_v1(&mut rng, SymmetricKeyAlgorithm::AES256);
        if self.packed {
            builder.compression(CompressionAlgorithm::ZLIB);
        }
        let public = reader.to_public_key();
        builder
            .encrypt_to_key(&mut rng, &public.public_subkeys[0])
            .unwrap();
        for signer in self.signers {
            let made = SubpacketData::SignatureCreationTime(to_pgp(self.signed_at));
            let issuer = SubpacketData::IssuerFingerprint(signer.fingerprint());
            let reader = self.named_reader.map(|reader| {
                SubpacketData::IntendedRecipientFingerprint(reader.primary_key.fingerprint())
            });
            let hashed = [made, issuer]
                .into_iter()
                .chain(reader)
                .map(|data| Subpacket::regular(data).unwrap())
                .chain(
                    self.critical
                        .clone()
                        .map(|data| Subpacket::critical(data).unwrap()),
                )
                .collect();
            let details = SubpacketConfig::UserDefined {
                hashed,
                unhashed: Vec::new(),
            };
            builder.sign_with_subpackets(signer, Password::empty(), self.hash, details);
        }
        builder.to_vec(&mut rng).unwrap()
    }
}

/// Encrypts packets as they are, whatever they mean.
pub fn encrypt_packets(packets: &[u8], reader: &SignedSecretKey) -> Vec<u8> {
    let mut rng = rand::rng();
    let cipher = SymmetricKeyAlgorithm::AES256;
    let session_key = cipher.new_session_key(&mut rng);
    let public = reader.to_public_key();
    let subkey = &public.public_subkeys[0];
    let mut message = Vec::new();
    PublicKeyEncryptedSessionKey::from_session_key_v3(
        &mut rng,
        &session_key,
        cipher,
        subkey,
        false,
    )
    .unwrap()
    .to_writer_with_header(&mut message)
    .unwrap();
    SymEncryptedProtectedData::encrypt_seipdv1(&mut rng, cipher, session_key.as_ref(), packets)
        .unwrap()
        .to_writer_with_header(&mut message)
        .unwrap();
    message
}
