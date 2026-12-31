//! The adapters the runtime wires into the core.

use std::sync::Arc;

use pulse_auth::OAuthAuthenticator;
use pulse_contacts::SystemAddressBook;
use pulse_core::ports::{
    AddressBook, Authenticator, MailTransport, Notifier, OwnerCheck, SecretStore, ServerFinder,
    Unsubscriber,
};
use pulse_device_owner::SystemOwnerCheck;
use pulse_email::{EmailTransport, ServerDiscovery, TransportConfig, UnsubscribeClient};
use pulse_notifications::{DesktopNotifier, OnNoticeResponse, SharedNoticeTexts};

use crate::StartError;

/// The adapters the runtime wires in. [`Adapters::system`] gives the real
/// ones; tests replace any of them with the core's fakes.
pub struct Adapters {
    /// Where the master key and account secrets live.
    pub secrets: Arc<dyn SecretStore>,
    /// IMAP and SMTP.
    pub transport: Arc<dyn MailTransport>,
    /// Finds the mail servers of a new account.
    pub finder: Arc<dyn ServerFinder>,
    /// Asks a newsletter's sender to stop it.
    pub unsubscriber: Arc<dyn Unsubscriber>,
    /// OAuth sign-in in the browser.
    pub authenticator: Arc<dyn Authenticator>,
    /// Desktop notifications.
    pub notifier: Arc<dyn Notifier>,
    /// The user's contacts.
    pub address_book: Arc<dyn AddressBook>,
    /// Asks whether the user is the owner of the computer.
    pub owner_check: Arc<dyn OwnerCheck>,
}

impl Adapters {
    /// The real adapters: the macOS login keychain, IMAP and SMTP with the
    /// OS trust store, OAuth in the system browser, and desktop
    /// notifications worded with `texts` (the app keeps a clone and sets
    /// the table of the user's language whenever it changes). `on_response`
    /// is told what the user does with each notice. Creating
    /// the notifier asks the user for permission inside an app bundle;
    /// call this before the app's event loop starts, or the click or
    /// button that started the app is lost.
    ///
    /// The contacts are not touched before the user turns them on.
    ///
    /// `KeychainUnavailable` where Pulse has no keychain adapter yet (not
    /// macOS); `Core` if the OAuth client cannot be set up.
    pub fn system(
        texts: SharedNoticeTexts,
        on_response: OnNoticeResponse,
    ) -> Result<Self, StartError> {
        let authenticator = OAuthAuthenticator::new().map_err(StartError::Core)?;
        Ok(Self {
            secrets: system_keychain()?,
            transport: Arc::new(EmailTransport::new(TransportConfig::default())),
            finder: Arc::new(ServerDiscovery::new(TransportConfig::default())),
            unsubscriber: Arc::new(UnsubscribeClient::new(TransportConfig::default())),
            authenticator: Arc::new(authenticator),
            notifier: Arc::new(DesktopNotifier::new(texts, on_response)),
            address_book: Arc::new(SystemAddressBook),
            owner_check: Arc::new(SystemOwnerCheck),
        })
    }
}

#[cfg(target_os = "macos")]
fn system_keychain() -> Result<Arc<dyn SecretStore>, StartError> {
    use pulse_auth::KeyringSecretStore;
    let store = KeyringSecretStore::login_keychain(KeyringSecretStore::SERVICE)
        .map_err(StartError::KeychainUnavailable)?;
    Ok(Arc::new(store))
}

#[cfg(not(target_os = "macos"))]
fn system_keychain() -> Result<Arc<dyn SecretStore>, StartError> {
    Err(StartError::KeychainUnavailable(
        pulse_core::CoreError::Storage("this platform has no keychain adapter yet".into()),
    ))
}
