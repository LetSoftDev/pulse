//! Pulse credentials: account secrets in the OS keychain, and OAuth 2.0
//! sign-in for Gmail and Outlook through the system browser (spec §1
//! FR-01, §6; ADR 0008).
//!
//! [`KeyringSecretStore`] implements `pulse_core::ports::SecretStore`.
//! Nothing here talks to a Letsoft server, and no secret reaches a log.

mod error;
mod keychain;

pub use error::AuthError;
pub use keychain::KeyringSecretStore;
