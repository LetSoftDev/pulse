//! Rendering without a window: the tests and `cargo xtask preview` build
//! a `VirtualDom` here and render it to HTML with `dioxus-ssr`. The
//! fixtures are synthetic (ENGINEERING §5): made-up names and
//! `*.example` addresses.

mod accounts;
pub(crate) mod address_book;
mod conversations;
mod dom;
mod encryption;
mod files;
pub mod fixtures;
pub mod gallery;
mod joining;
mod meetings;
mod newsletter;
mod people;
mod photos;
mod reactions;
mod reminders;
mod search;
mod send_later;
pub(crate) mod sign_in_code;
mod templates;
mod threads;

pub use dom::{dom, dom_in_colours};
