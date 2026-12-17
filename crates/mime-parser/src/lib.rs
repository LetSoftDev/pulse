//! Pulse MIME codec (spec §3, §5): turns received mail into
//! `pulse_core::model::IncomingMessage` and outgoing messages into MIME
//! bytes. Pure functions over bytes; no I/O.
//!
//! The crate lives in `crates/mime-parser`; its package name is
//! `pulse-mime`.

mod error;
mod file_name;
mod html_text;
mod quote;

pub use error::MimeError;
pub use file_name::{MAX_FILE_NAME_BYTES, safe_file_name};
pub use html_text::html_to_text;
pub use quote::split_quote;
