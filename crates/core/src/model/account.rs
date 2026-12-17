//! Connected mail accounts.

use std::fmt;

use crate::{AccountId, EmailAddress, Timestamp};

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
#[derive(Clone, Debug, PartialEq, Eq)]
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
/// Names must be opaque (e.g. `pulse-<account uuid>`), never an address,
/// because they appear in logs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SecretRef(String);

impl SecretRef {
    /// Creates a reference to the keychain entry called `name`.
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
    /// The account's own address; mail from it is "outgoing".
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
}

impl Account {
    /// Default history window for a new account (spec §4).
    pub const DEFAULT_HISTORY_DAYS: u32 = 90;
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
    fn only_big_providers_save_sent_mail_themselves() {
        assert!(ProviderKind::Gmail.saves_sent_automatically());
        assert!(ProviderKind::Outlook.saves_sent_automatically());
        assert!(!ProviderKind::Generic.saves_sent_automatically());
    }
}
