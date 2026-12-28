//! IMAP over async-imap: connecting, logging in, and the
//! [`MailSession`](pulse_core::ports::MailSession) operations.

mod append;
mod capabilities;
mod connect;
mod depth;
mod error;
mod fetch;
mod folders;
mod idle;
mod move_messages;
mod progress;
mod reply;
mod selected;
mod session;
mod structure;
mod uids;

pub(crate) use connect::{greet, log_in, open};
pub(crate) use progress::Watched;
pub(crate) use session::ImapSession;

/// What async-imap needs of a connection: the TLS stream in production, a
/// plain TCP stream in tests against the scripted server.
pub(crate) trait Stream:
    tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + std::fmt::Debug + Send
{
}

impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + std::fmt::Debug + Send> Stream
    for T
{
}
