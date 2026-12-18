//! An in-memory [`MailTransport`](crate::ports::MailTransport): IMAP folders
//! and SMTP delivery between the users it knows. It must behave like
//! `pulse-email` against a real server; the contract suite checks both.

mod faults;
mod server;
mod session;
mod structure;

pub use server::{InMemoryMailServer, SentMail};
