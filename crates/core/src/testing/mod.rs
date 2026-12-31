//! Test support shared by every crate (feature `testing`): fixtures,
//! in-memory fakes of the ports and the contract suites every adapter must
//! pass (`docs/ENGINEERING.md` §6). Not part of the production API.

mod clock;
pub mod contract;
mod deletion;
mod direct_sessions;
mod fake_address_book;
mod fake_archive;
mod fake_auth;
mod fake_core;
mod fake_finder;
mod fake_invitation;
mod fake_mime;
mod fake_openpgp;
mod fake_owner_check;
mod fake_unsubscriber;
pub mod fixtures;
mod memory_blobs;
mod memory_mail;
mod memory_secrets;
mod memory_store;
mod notifier;
pub mod server_fixture;
mod workers;

pub use clock::FixedClock;
pub use deletion::delete_whole;
pub use direct_sessions::DirectSessions;
pub use fake_address_book::{FakeAddressBook, no_address_book};
pub use fake_archive::FakeArchiveCodec;
pub use fake_auth::FakeAuthenticator;
pub use fake_core::FakeCore;
pub use fake_finder::{FakeServerFinder, mail_servers};
pub use fake_invitation::{MEETING_START, meeting};
pub use fake_mime::FakeMimeCodec;
pub use fake_openpgp::{FakeOpenPgp, mail_reader, mail_writer};
pub use fake_owner_check::{FakeOwnerCheck, no_app_lock};
pub use fake_unsubscriber::FakeUnsubscriber;
pub use memory_blobs::{GetGate, InMemoryBlobStore};
pub use memory_mail::{InMemoryMailServer, SentMail};
pub use memory_secrets::InMemorySecretStore;
pub use memory_store::InMemoryStore;
pub use notifier::RecordingNotifier;
pub use workers::{RecordingWorkers, WorkerCall};
