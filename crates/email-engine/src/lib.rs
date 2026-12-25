//! Pulse mail transport: IMAP and SMTP over TLS (spec §2.2, §4, §5;
//! ADR 0007).
//!
//! [`EmailTransport`] implements `pulse_core::ports::MailTransport`: it
//! opens IMAP sessions and sends mail over SMTP with the outcome
//! classified for the outbox (`Accepted`, `Transient`, `Permanent`,
//! `Unknown`). TLS is rustls with the OS trust store; there is no
//! plaintext mode.
//!
//! [`ServerDiscovery`] implements `pulse_core::ports::ServerFinder`: the
//! servers of a new account, found from its address (ADR 0018).
//!
//! [`UnsubscribeClient`] implements `pulse_core::ports::Unsubscriber`: the
//! one-click request that ends a newsletter (ADR 0020).

// Pinning trusts one certificate without the OS checks: test builds only.
#[cfg(all(feature = "test-pinning", not(debug_assertions)))]
compile_error!("test-pinning is for tests only");

mod config;
mod discovery;
mod error;
mod imap;
mod smtp;
#[cfg(test)]
mod test_servers;
mod tls;
mod transport;
mod unsubscribe;

pub use config::TransportConfig;
pub use discovery::ServerDiscovery;
pub use error::EmailError;
pub use tls::TlsTrust;
#[cfg(any(test, feature = "test-pinning"))]
pub use tls::certificate_sha256;
pub use transport::EmailTransport;
pub use unsubscribe::UnsubscribeClient;
