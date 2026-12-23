//! SMTP submission (spec §5): connect and authenticate with `mail-send`,
//! then run the transaction ourselves so every failure is classified
//! (ADR 0007).

mod classify;
mod connect;
mod send;
mod submit;

pub(crate) use connect::greet;
pub(crate) use send::{check, send};
