//! Pulse MIME codec (spec §3, §5): turns received mail into
//! `pulse_core::model::IncomingMessage` and outgoing messages into MIME
//! bytes. Pure functions over bytes; no I/O.
//!
//! The crate lives in `crates/mime-parser`; its package name is
//! `pulse-mime`.

mod autocrypt;
mod build;
mod calendar;
mod cid;
mod codec;
mod embedded;
mod encrypted;
mod error;
mod file_name;
mod headers;
mod html_budget;
#[cfg(test)]
mod html_hostile;
mod html_limits;
mod html_quote;
mod html_reparse;
mod html_sink;
mod html_tags;
mod html_text;
mod html_tree;
mod html_write;
mod image_urls;
mod parse;
mod parser;
mod partial;
mod parts;
mod photo;
mod protected;
mod protected_header;
mod quote;
mod reaction;
mod sanitize;
mod text_cap;
mod trackers;
mod transfer;
mod unsubscribe;

pub use build::build_message;
pub use calendar::read_invitation;
pub use codec::MailCodec;
pub use embedded::{MAX_EMBEDDED_BYTES, MAX_EMBEDDED_IMAGES, embedded_images};
pub use encrypted::encrypted_content;
pub use error::MimeError;
pub use file_name::{MAX_FILE_NAME_BYTES, safe_file_name};
pub use html_budget::{
    MAX_HTML_ELEMENTS, MAX_HTML_MARKUP_BYTES, MAX_HTML_PARSE_TIME, MAX_HTML_TREE_WORK,
};
pub use html_limits::MAX_HTML_BYTES;
pub use html_text::html_to_text;
pub use parse::{attachment_content, parse_content, parse_message};
pub use parser::MAX_MESSAGE_BYTES;
pub use partial::parse_partial_message;
pub use photo::{MAX_PHOTO_PIXEL_BYTES, PREVIEW_EDGE, photo_preview};
pub use protected::{build_content, build_encrypted};
pub use quote::split_quote;
pub use sanitize::clean_html;
pub use text_cap::{BODY_CUT_MARKER, MAX_BODY_TEXT_BYTES};
pub use transfer::decode_transfer;
pub use unsubscribe::{MAX_UNSUBSCRIBE_LINK_BYTES, MAX_UNSUBSCRIBE_LINKS, unsubscribe_headers};
