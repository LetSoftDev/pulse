//! Connected mail accounts.

use std::fmt;

use crate::{AccountId, EmailAddress, Redacted, Timestamp};

string_enum! {
    /// The provider an account belongs to. Decides presets and
    /// provider-specific behaviour.
    pub enum ProviderKind {
        /// Google Gmail.
        Gmail => "gmail",
        /// Microsoft Outlook / Office 365.
        Outlook => "outlook",
        /// Any standard IMAP/SMTP server.
        Generic => "generic",
    }
}

impl ProviderKind {
    /// Whether the provider puts a copy of sent mail into the Sent folder by
    /// itself. Decides how an uncertain send is reconciled (spec §5).
    #[must_use]
    pub const fn saves_sent_automatically(self) -> bool {
        matches!(self, Self::Gmail | Self::Outlook)
    }
}

string_enum! {
    /// Transport security of a mail server connection.
    pub enum Security {
        /// TLS from the first byte (IMAPS 993, SMTPS 465).
        Tls => "tls",
        /// Plain connection upgraded with STARTTLS (IMAP 143, SMTP 587).
        StartTls => "starttls",
    }
}

/// Host and port of a mail server.
///
/// `Debug` hides the host: a custom domain identifies the user.
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// Server host name.
    pub host: String,
    /// Server port.
    pub port: u16,
    /// How the connection is secured.
    pub security: Security,
}

/// The name of a secret in the OS keychain. The secret itself never enters
/// the database (`docs/ENGINEERING.md` §2).
///
/// Names must be opaque, never an address, because they appear in logs:
/// create them with [`SecretRef::for_account`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SecretRef(String);

impl SecretRef {
    /// The keychain entry for `account`'s credentials: `pulse-<account
    /// uuid>`. Opaque by construction, so it is safe in logs.
    #[must_use]
    pub fn for_account(account: AccountId) -> Self {
        Self(format!("pulse-{account}"))
    }

    /// The keychain entry for the secret half of `account`'s encryption key:
    /// `pulse-openpgp-<account uuid>`.
    #[must_use]
    pub fn for_encryption(account: AccountId) -> Self {
        Self(format!("pulse-openpgp-{account}"))
    }

    /// The keychain entry of the master key (spec §6). One per OS user:
    /// every data directory of that user is encrypted with it. The runtime
    /// reads it before opening the database and makes a new one only when
    /// none is stored, so opening another (empty) data directory never
    /// replaces it.
    #[must_use]
    pub fn master_key() -> Self {
        Self("pulse-master-key".into())
    }

    /// Rehydrates a name that was stored earlier (by the database layer).
    /// New names come from [`SecretRef::for_account`].
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// The keychain entry name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How Pulse authenticates to the provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthMethod {
    /// Password or app password stored in the keychain.
    Password(SecretRef),
    /// OAuth 2.0 tokens stored in the keychain.
    OAuth2(SecretRef),
}

impl AuthMethod {
    /// Stable name of the method, for storage.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Password(_) => "password",
            Self::OAuth2(_) => "oauth2",
        }
    }

    /// The keychain entry holding the credentials.
    #[must_use]
    pub const fn secret(&self) -> &SecretRef {
        match self {
            Self::Password(secret) | Self::OAuth2(secret) => secret,
        }
    }

    /// Rebuilds a method from [`Self::kind`] and its secret reference.
    #[must_use]
    pub fn from_parts(kind: &str, secret: SecretRef) -> Option<Self> {
        match kind {
            "password" => Some(Self::Password(secret)),
            "oauth2" => Some(Self::OAuth2(secret)),
            _ => None,
        }
    }
}

/// A connected mailbox.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    /// Identifier.
    pub id: AccountId,
    /// The main address: the account's name, what it signs in with, and the
    /// one its encryption key is for.
    pub address: EmailAddress,
    /// Name used in the From header of sent mail.
    pub display_name: Option<String>,
    /// Provider kind.
    pub provider: ProviderKind,
    /// Incoming mail server.
    pub imap: Endpoint,
    /// Outgoing mail server.
    pub smtp: Endpoint,
    /// How to authenticate.
    pub auth: AuthMethod,
    /// How many days of history to sync initially; `None` means all.
    pub history_days: Option<u32>,
    /// When the account was added.
    pub created_at: Timestamp,
    /// The user name for IMAP and SMTP when it is not the address (some
    /// corporate servers and hosting providers); `None` logs in with
    /// `address`. Use [`Account::login_name`].
    pub login: Option<String>,
    /// Other addresses whose mail comes to this mailbox, which the user can
    /// write from too (ADR 0031). Never the main one, no repeats.
    pub aliases: Vec<EmailAddress>,
    /// Put under the user's first message in a chat; `None` for none.
    pub signature: Option<String>,
}

impl Account {
    /// Default history window for a new account (spec §4).
    pub const DEFAULT_HISTORY_DAYS: u32 = 90;

    /// Whether more history is wanted than for `before`: what a finished
    /// backfill left out is then to be downloaded.
    #[must_use]
    pub fn wants_more_history_than(&self, before: &Self) -> bool {
        match (self.history_days, before.history_days) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(now), Some(then)) => now > then,
        }
    }

    /// Every address of the user in this mailbox, the main one first. Mail
    /// from any of them is outgoing.
    #[must_use]
    pub fn own_addresses(&self) -> Vec<EmailAddress> {
        let main = std::iter::once(&self.address);
        main.chain(&self.aliases).cloned().collect()
    }

    /// Whether `address` is the user's.
    #[must_use]
    pub fn is_own(&self, address: &EmailAddress) -> bool {
        self.address == *address || self.aliases.contains(address)
    }

    /// Whose chat mail to `address` goes into: every address of the user
    /// stands for "Notes to self", which goes by the main one.
    #[must_use]
    pub fn chat_with(&self, address: EmailAddress) -> EmailAddress {
        if self.is_own(&address) {
            self.address.clone()
        } else {
            address
        }
    }

    /// The user name to log in with: `login`, or the address without one.
    #[must_use]
    pub fn login_name(&self) -> &str {
        self.login.as_deref().unwrap_or(self.address.as_str())
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("host", &Redacted(&self.host))
            .field("port", &self.port)
            .field("security", &self.security)
            .finish()
    }
}

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account")
            .field("id", &self.id)
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_forms_roundtrip() {
        for kind in [
            ProviderKind::Gmail,
            ProviderKind::Outlook,
            ProviderKind::Generic,
        ] {
            assert_eq!(ProviderKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(ProviderKind::parse("yahoo"), None);
        let auth = AuthMethod::OAuth2(SecretRef::new("pulse-1"));
        assert_eq!(
            AuthMethod::from_parts(auth.kind(), auth.secret().clone()),
            Some(auth)
        );
    }

    #[test]
    fn endpoint_debug_hides_the_host() {
        let endpoint = Endpoint {
            host: "imap.anna.example".into(),
            port: 993,
            security: Security::Tls,
        };
        let debug = format!("{endpoint:?}");
        assert!(!debug.contains("anna.example"), "{debug}");
        assert!(debug.contains("993"), "{debug}");
        assert!(debug.contains("Tls"), "{debug}");
    }

    #[test]
    fn secret_ref_for_account_is_opaque_and_stable() {
        let id = AccountId::new();
        let secret = SecretRef::for_account(id);
        assert_eq!(secret, SecretRef::for_account(id));
        assert_eq!(secret.as_str(), format!("pulse-{id}"));
        assert_ne!(secret, SecretRef::for_account(AccountId::new()));
        assert_ne!(SecretRef::master_key(), secret);
        assert_ne!(SecretRef::for_encryption(id), secret);
    }

    fn account(login: Option<&str>) -> Account {
        let id = AccountId::new();
        Account {
            id,
            address: EmailAddress::parse("anna@pulse.example").unwrap(),
            display_name: None,
            provider: ProviderKind::Generic,
            imap: Endpoint {
                host: "imap.pulse.example".into(),
                port: 993,
                security: Security::Tls,
            },
            smtp: Endpoint {
                host: "smtp.pulse.example".into(),
                port: 465,
                security: Security::Tls,
            },
            auth: AuthMethod::Password(SecretRef::for_account(id)),
            history_days: None,
            created_at: Timestamp::from_millis(0),
            login: login.map(str::to_owned),
            aliases: vec![EmailAddress::parse("anna@work.example").unwrap()],
            signature: Some("Regards, anna".into()),
        }
    }

    #[test]
    fn login_name_falls_back_to_the_address() {
        assert_eq!(account(None).login_name(), "anna@pulse.example");
        assert_eq!(account(Some("anovak")).login_name(), "anovak");
    }

    #[test]
    fn account_debug_hides_addresses_login_and_signature() {
        let debug = format!("{:?}", account(Some("anovak")));
        assert!(!debug.contains("anna"), "{debug}");
        assert!(!debug.contains("anovak"), "{debug}");
    }

    #[test]
    fn only_big_providers_save_sent_mail_themselves() {
        assert!(ProviderKind::Gmail.saves_sent_automatically());
        assert!(ProviderKind::Outlook.saves_sent_automatically());
        assert!(!ProviderKind::Generic.saves_sent_automatically());
    }
}
