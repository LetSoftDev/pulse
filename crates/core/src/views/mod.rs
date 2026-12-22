//! Read models shaped for screens. Stores and the facade fill them; the
//! UI renders them.

mod account;
mod chat_list;
mod import_report;
mod message;
mod original;
mod sender_images;

pub use account::AccountView;
pub use chat_list::{ChatListItem, ChatListQuery, PREVIEW_CHARS, preview_of};
pub use import_report::ImportReport;
pub use message::MessageView;
pub use original::OriginalView;
pub use sender_images::SenderImages;
