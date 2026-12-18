//! Use cases the UI and the sync engine call. Services hold ports as trait
//! objects and publish [`CoreEvent`](crate::events::CoreEvent)s after changes.

mod compose;
mod conversations;
mod credentials;
mod drafts;
mod ingest;
mod send;
mod send_request;

pub use conversations::ConversationService;
pub use credentials::CredentialService;
pub use drafts::DraftService;
pub use ingest::IngestService;
pub use send::SendService;
pub use send_request::SendRequest;
