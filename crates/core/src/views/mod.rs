//! Read models shaped for screens. Stores and the facade fill them; the
//! UI renders them.

mod account;
mod chat_list;
mod import_report;
mod message;
mod original;
mod people;
mod sender_images;
mod unsubscribe_offer;

pub use account::AccountView;
pub use chat_list::{ChatListItem, ChatListQuery, PREVIEW_CHARS, preview_of};
pub use import_report::ImportReport;
pub use message::MessageView;
pub use original::OriginalView;
pub use people::{ContactKind, Correspondence, PersonView, SharedFile};
pub use sender_images::SenderImages;
pub use unsubscribe_offer::{UnsubscribeOffer, UnsubscribeWay};
