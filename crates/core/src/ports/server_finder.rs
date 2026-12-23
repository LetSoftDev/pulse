//! Finding the mail servers of a domain (ADR 0018).

use async_trait::async_trait;

use crate::EmailAddress;
use crate::model::MailServers;

/// Looks for the servers of an address's domain on the network.
/// Implemented by `pulse-email` and by `testing::FakeServerFinder`.
#[async_trait]
pub trait ServerFinder: Send + Sync {
    /// The servers that `address`'s domain announces, or that answer
    /// under its usual names; `None` if there are none or the network is
    /// down. Ends within a few seconds.
    ///
    /// Contacts only hosts of that domain and those it redirects to, over
    /// verified TLS, and tells them nothing about the user: not the
    /// address, only its domain.
    async fn find(&self, address: &EmailAddress) -> Option<MailServers>;
}
