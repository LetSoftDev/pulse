//! Use cases the UI and the sync engine call. Services hold ports as trait
//! objects and publish [`CoreEvent`](crate::events::CoreEvent)s after changes.

mod accounts;
mod attachments;
mod cancel;
mod compose;
mod conversations;
mod credentials;
mod delete;
mod download_locks;
mod drafts;
mod export;
mod find_servers;
mod gone;
mod housekeeping;
mod ingest;
mod notices;
mod originals;
mod people;
mod photo_cache;
mod reminders;
mod send;
mod send_request;
mod server_fetch;
mod unsubscribe;

pub use accounts::{AccountPorts, AccountService};
pub use attachments::AttachmentService;
pub use conversations::ConversationService;
pub use credentials::{CredentialService, FreshSignIn};
pub use delete::DeleteService;
pub use drafts::DraftService;
pub use export::ExportService;
pub use find_servers::find_servers;
pub use gone::forget_gone_messages;
pub use housekeeping::collect_orphan_blobs;
pub use ingest::IngestService;
pub use notices::NoticeService;
pub use originals::OriginalService;
pub use people::people;
pub use reminders::ReminderService;
pub use send::SendService;
pub use send_request::SendRequest;
pub use server_fetch::MAX_FETCH_BYTES;
pub use unsubscribe::UnsubscribeService;
