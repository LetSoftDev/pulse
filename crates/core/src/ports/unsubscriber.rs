//! Asking a sender to stop its newsletter (ADR 0020).

use async_trait::async_trait;

use crate::CoreResult;
use crate::model::UnsubscribeLink;

/// Contacts the host a newsletter names for unsubscribing. Implemented by
/// `pulse-email` and by `testing::FakeUnsubscriber`.
///
/// The host is chosen by the sender of the mail, so
/// [`unsubscribe`](Self::unsubscribe) is called only after the user saw it
/// and agreed.
#[async_trait]
pub trait Unsubscriber: Send + Sync {
    /// `link` if Pulse may contact it or open it in the browser: `https` on
    /// the usual port of a named public host, without a login in it.
    /// `None` for anything else. No I/O.
    fn check(&self, link: &str) -> Option<UnsubscribeLink>;

    /// Sends the one-click request of RFC 8058 to `link`, once. It carries
    /// nothing about the user beyond what the link itself says; a redirect
    /// is not followed.
    ///
    /// `Network` if the host cannot be reached or does not answer in time
    /// (it may have got the request); `Protocol` if it answers anything
    /// but success or its certificate is not trusted; `Validation` if
    /// [`check`](Self::check) refuses the link.
    async fn unsubscribe(&self, link: &UnsubscribeLink) -> CoreResult<()>;
}
