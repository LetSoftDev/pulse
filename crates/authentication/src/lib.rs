//! Pulse credentials: account secrets in the OS keychain, and OAuth 2.0
//! sign-in for Gmail and Outlook through the system browser (spec §1
//! FR-01, §6; ADR 0008).
//!
//! [`KeyringSecretStore`] implements `pulse_core::ports::SecretStore` and
//! [`OAuthAuthenticator`] implements `pulse_core::ports::Authenticator`.
//! Nothing here talks to a Letsoft server, and no token reaches a log.

mod browser;
mod error;
mod http;
mod keychain;
mod loopback;
mod oauth;
mod providers;

pub use browser::system_browser;
pub use error::AuthError;
pub use keychain::KeyringSecretStore;
pub use oauth::OAuthAuthenticator;
pub use providers::OAuthProvider;
