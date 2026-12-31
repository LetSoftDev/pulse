//! Read models shaped for screens. Stores and the facade fill them; the
//! UI renders them.

mod account;
mod addressing;
mod chat_list;
mod export_file;
mod files;
mod import_report;
mod keys;
mod message;
mod original;
mod people;
mod reaction;
mod sender_images;
mod unfinished_sends;
mod unsubscribe_offer;

pub use account::AccountView;
pub use addressing::Addressing;
pub use chat_list::{ChatListItem, ChatListQuery, LastReaction, PREVIEW_CHARS, preview_of};
pub use export_file::ExportFile;
pub use files::{FileItem, FileKind, FileQuery};
pub use import_report::ImportReport;
pub use keys::{KnownKeyView, LoadedKey, PersonKeys};
pub use message::MessageView;
pub use original::OriginalView;
pub use people::{ContactKind, Correspondence, PersonView, SharedFile};
pub use reaction::ReactionView;
pub(crate) use reaction::put_on_message;
pub use sender_images::SenderImages;
pub use unfinished_sends::UnfinishedSends;
pub use unsubscribe_offer::{UnsubscribeOffer, UnsubscribeWay};
