//! The store port of the addresses the user vouched for (ADR 0039).

use async_trait::async_trait;

use crate::{CoreResult, EmailAddress};

/// The addresses that write under the name of somebody the user knows and that
/// the user said are fine: Pulse does not warn of them again, on any account.
/// Removing the last account forgets them.
#[async_trait]
pub trait ConfirmedSenderRepo: Send + Sync {
    /// Every confirmed address, in order.
    async fn confirmed_senders(&self) -> CoreResult<Vec<EmailAddress>>;
    /// Confirms `address`. Nothing happens if it is confirmed already.
    async fn confirm_sender(&self, address: &EmailAddress) -> CoreResult<()>;
}
