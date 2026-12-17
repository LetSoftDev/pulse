//! Domain entities (spec §3). Plain data plus the behaviour that keeps them
//! consistent; the rules that decide *where* a message goes live in
//! `crate::rules`.

mod account;
mod attachment;
mod contact;
mod conversation;
mod incoming;
mod message;
mod sync_state;

pub use account::{Account, AuthMethod, Endpoint, ProviderKind, SecretRef, Security};
pub use attachment::{Attachment, AttachmentMeta};
pub use contact::Contact;
pub use conversation::{
    Category, CategorySource, Conversation, ConversationKey, ConversationStats,
};
pub use incoming::{HeaderFacts, IncomingMessage};
pub use message::{Direction, Message, MessageKind, MessageLocation, MessageStatus};
pub use sync_state::FolderCursor;
