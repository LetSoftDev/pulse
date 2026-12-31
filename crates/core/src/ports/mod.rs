//! Ports: the traits adapters implement (`docs/ENGINEERING.md` §1).
//!
//! The store ports, [`BlobStore`] and [`SearchIndex`] have an in-memory fake
//! in `pulse_core::testing` and a contract suite that the fake and every
//! real adapter run, so they behave the same. [`Clock`] has the test
//! `FixedClock` and no suite. [`MimeCodec`] has one implementation,
//! `pulse-mime`, tested with `.eml` fixtures; its fake arrives with the
//! first core service that uses it. [`SecretStore`] and [`MailTransport`]
//! have a fake and a contract suite; [`Authenticator`] has a scripted fake
//! (its only real implementation needs a browser), and so has
//! [`ServerFinder`] and [`Unsubscriber`] (the network at large), and
//! [`AddressBook`] (the user's own). [`MailSessions`] has
//! `DirectSessions`, which connects per task. [`ArchiveCodec`] has
//! `FakeArchiveCodec`, which keeps archives in memory.

mod address_book;
mod archive;
mod archive_codec;
mod auth;
mod blobs;
mod blocked_senders;
mod clock;
mod confirmed_senders;
mod joined_addresses;
mod keys;
mod marks;
mod mime;
mod notifier;
mod openpgp;
mod outbox;
mod owner_check;
mod search;
mod secrets;
mod send_attempt;
mod server_finder;
mod sessions;
mod store;
mod templates;
mod transport;
mod unsubscriber;
mod workers;

pub use address_book::AddressBook;
pub use archive::{ArchiveRepo, ArchiveRows, DraftRow, RestoreRows, RestoredDraft};
pub use archive_codec::{
    ArchiveCodec, ExportFileError, MAX_EXPORT_FILE_BYTES, MIN_PASSPHRASE_CHARS,
};
pub use auth::Authenticator;
pub use blobs::BlobStore;
pub use blocked_senders::BlockedSenderRepo;
pub use clock::Clock;
pub use confirmed_senders::ConfirmedSenderRepo;
pub use joined_addresses::JoinedAddressRepo;
pub use keys::KeyRepo;
pub use marks::MarkRepo;
pub use mime::MimeCodec;
pub use notifier::Notifier;
pub use openpgp::{DecryptRequest, Decrypted, EncryptRequest, OpenPgp};
pub use outbox::{OutboxRepo, QueuedSend, Typed};
pub use owner_check::OwnerCheck;
pub use search::{SearchFrom, SearchHit, SearchIndex, SearchQuery};
pub use secrets::SecretStore;
pub use send_attempt::SendAttempt;
pub use server_finder::ServerFinder;
pub use sessions::{MailSessions, SessionFuture, SessionTask, on_session};
pub use store::{
    AccountRepo, BlobRefRepo, ContactRepo, ConversationRepo, DraftRepo, FileRepo, ImageSenderRepo,
    MessageRepo, SettingsRepo, Store, SyncStateRepo,
};
pub use templates::TemplateRepo;
pub use transport::{MAX_IDLE_WAIT, MailSession, MailTransport};
pub use unsubscriber::Unsubscriber;
pub use workers::WorkerControl;
