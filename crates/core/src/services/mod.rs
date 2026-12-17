//! Use cases the UI and the sync engine call. Services hold ports as trait
//! objects and publish [`CoreEvent`](crate::events::CoreEvent)s after changes.

mod conversations;
mod ingest;

pub use conversations::ConversationService;
pub use ingest::IngestService;
