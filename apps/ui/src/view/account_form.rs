//! The account form: what the user typed and its validation into a
//! [`NewAccount`] or an [`AccountChange`]. Which servers it suggests: `account_servers`.

use std::collections::BTreeMap;
use std::fmt;

use pulse_core::facade::{AccountChange, NewAccount, SignIn};
use pulse_core::model::{Account, Endpoint, MailServers, ProviderKind, Security};
use pulse_core::{AccountId, EmailAddress, Secret};

use super::history::HistoryDepth;
use super::other_addresses::OtherAddresses;

/// A field of the form that can be wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    /// The address.
    Address,
    /// The password.
    Password,
    /// The IMAP host.
    ImapHost,
    /// The IMAP port.
    ImapPort,
    /// The SMTP host.
    SmtpHost,
    /// The SMTP port.
    SmtpPort,
    /// Another address of the user.
    OtherAddress,
}

/// What is wrong with a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldError {
    /// It is empty.
    Required,
    /// Not an address.
    BadAddress,
    /// Not a host name.
    BadHost,
    /// Not a port from 1 to 65535.
    BadPort,
    /// The server refused it (the password).
    Refused,
}

/// A field the user types into, for [`AccountForm::set`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// The address.
    Address,
    /// The name on sent mail.
    Name,
    /// The password.
    Password,
    /// The login.
    Login,
    /// The IMAP host.
    ImapHost,
    /// The IMAP port.
    ImapPort,
    /// The IMAP security (`tls` or `starttls`).
    ImapSecurity,
    /// The SMTP host.
    SmtpHost,
    /// The SMTP port.
    SmtpPort,
    /// The SMTP security (`tls` or `starttls`).
    SmtpSecurity,
    /// The history, as an index into [`HistoryDepth::CHOICES`].
    History,
    /// Another address, not in the list yet.
    OtherAddress,
    /// The signature.
    Signature,
}

impl Field {
    /// Whether the field is under *Server settings*.
    #[must_use]
    pub const fn is_server(self) -> bool {
        match self {
            Self::Address | Self::Password | Self::OtherAddress => false,
            Self::ImapHost | Self::ImapPort | Self::SmtpHost | Self::SmtpPort => true,
        }
    }
}

impl Input {
    /// The field whose error typing here answers.
    #[must_use]
    pub const fn field(self) -> Option<Field> {
        match self {
            Self::Address => Some(Field::Address),
            Self::Password => Some(Field::Password),
            Self::ImapHost => Some(Field::ImapHost),
            Self::ImapPort => Some(Field::ImapPort),
            Self::SmtpHost => Some(Field::SmtpHost),
            Self::SmtpPort => Some(Field::SmtpPort),
            Self::OtherAddress => Some(Field::OtherAddress),
            Self::Name
            | Self::Login
            | Self::ImapSecurity
            | Self::SmtpSecurity
            | Self::History
            | Self::Signature => None,
        }
    }
}

/// The errors of a form, by field.
pub type FieldErrors = BTreeMap<Field, FieldError>;

/// The form as typed. `Debug` shows only the provider and which fields
/// are filled: the rest is an address, hosts and a password.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountForm {
    /// Gmail, Outlook or another server.
    pub provider: ProviderKind,
    /// The address.
    pub address: String,
    /// The name on sent mail (optional).
    pub name: String,
    /// The password or app password.
    pub password: String,
    /// The login, when it is not the address (optional).
    pub login: String,
    /// The IMAP host.
    pub imap_host: String,
    /// The IMAP port, as typed.
    pub imap_port: String,
    /// The IMAP connection security.
    pub imap_security: Security,
    /// The SMTP host.
    pub smtp_host: String,
    /// The SMTP port, as typed.
    pub smtp_port: String,
    /// The SMTP connection security.
    pub smtp_security: Security,
    /// How much history to download.
    pub history: HistoryDepth,
    /// The user's other addresses; only a connected account has them.
    pub others: OtherAddresses,
    /// The signature (optional); the same.
    pub signature: String,
    /// The servers a search found for the address (`account_servers`).
    pub(super) found: Option<MailServers>,
}

impl AccountForm {
    /// An empty form for `provider`, with its servers when Pulse knows
    /// them and the usual TLS ports otherwise.
    #[must_use]
    pub fn for_provider(provider: ProviderKind) -> Self {
        let mut form = Self {
            provider,
            address: String::new(),
            name: String::new(),
            password: String::new(),
            login: String::new(),
            imap_host: String::new(),
            imap_port: "993".into(),
            imap_security: Security::Tls,
            smtp_host: String::new(),
            smtp_port: "465".into(),
            smtp_security: Security::Tls,
            history: HistoryDepth::Quarter,
            others: OtherAddresses::default(),
            signature: String::new(),
            found: None,
        };
        if let Some(preset) = provider.preset() {
            form.imap_host = preset.imap.host;
            form.imap_port = preset.imap.port.to_string();
            form.imap_security = preset.imap.security;
            form.smtp_host = preset.smtp.host;
            form.smtp_port = preset.smtp.port.to_string();
            form.smtp_security = preset.smtp.security;
        }
        form
    }

    /// The form of a connected account, with an empty password: the stored
    /// one is not shown, and stays unless another is typed.
    #[must_use]
    pub fn for_account(account: &Account) -> Self {
        Self {
            address: account.address.as_str().to_owned(),
            name: account.display_name.clone().unwrap_or_default(),
            login: account.login.clone().unwrap_or_default(),
            imap_host: account.imap.host.clone(),
            imap_port: account.imap.port.to_string(),
            imap_security: account.imap.security,
            smtp_host: account.smtp.host.clone(),
            smtp_port: account.smtp.port.to_string(),
            smtp_security: account.smtp.security,
            history: HistoryDepth::covering(account.history_days),
            others: OtherAddresses {
                listed: account.aliases.clone(),
                typed: String::new(),
            },
            signature: account.signature.clone().unwrap_or_default(),
            ..Self::for_provider(account.provider)
        }
    }

    /// Stores what the user typed into `input`. A security that is not
    /// `tls` or `starttls` and a history that is not on offer (they come
    /// from fixed selects) are ignored.
    pub fn set(&mut self, input: Input, value: String) {
        let security = || Security::parse(&value);
        match input {
            Input::Address => self.set_address(value),
            Input::Name => self.name = value,
            Input::Password => self.password = value,
            Input::Login => self.login = value,
            Input::ImapHost => self.imap_host = value,
            Input::ImapPort => self.imap_port = value,
            Input::SmtpHost => self.smtp_host = value,
            Input::SmtpPort => self.smtp_port = value,
            Input::OtherAddress => self.others.typed = value,
            Input::Signature => self.signature = value,
            Input::ImapSecurity => self.imap_security = security().unwrap_or(self.imap_security),
            Input::SmtpSecurity => self.smtp_security = security().unwrap_or(self.smtp_security),
            Input::History => {
                let chosen = value
                    .parse()
                    .ok()
                    .and_then(|index: usize| HistoryDepth::CHOICES.get(index).copied());
                self.history = chosen.unwrap_or(self.history);
            }
        }
    }

    /// The account to add, or what is wrong with the form.
    ///
    /// # Errors
    ///
    /// Every field that is wrong, with why.
    pub fn validate(&self) -> Result<NewAccount, FieldErrors> {
        let mut errors = FieldErrors::new();
        let address = check_address(&self.address, &mut errors);
        if self.password.is_empty() {
            errors.insert(Field::Password, FieldError::Required);
        }
        let (imap, smtp) = self.endpoints(&mut errors);
        let (Some(address), Some(imap), Some(smtp), true) =
            (address, imap, smtp, errors.is_empty())
        else {
            return Err(errors);
        };
        Ok(NewAccount {
            address,
            display_name: optional(&self.name),
            provider: self.provider,
            imap: Some(imap),
            smtp: Some(smtp),
            login: optional(&self.login),
            history_days: self.history.days(),
            sign_in: SignIn::Password(Secret::from(self.password.clone())),
        })
    }

    /// The change to the connected `account`, or what is wrong with the
    /// form.
    ///
    /// # Errors
    ///
    /// Every field that is wrong, with why.
    pub fn change(&self, account: AccountId) -> Result<AccountChange, FieldErrors> {
        let mut errors = FieldErrors::new();
        let aliases = self.others.all();
        if let Err(error) = &aliases {
            errors.insert(Field::OtherAddress, *error);
        }
        let ((Some(imap), Some(smtp)), Ok(aliases)) = (self.endpoints(&mut errors), aliases) else {
            return Err(errors);
        };
        let password = Some(&self.password).filter(|typed| !typed.is_empty());
        Ok(AccountChange {
            account,
            display_name: optional(&self.name),
            imap,
            smtp,
            login: optional(&self.login),
            history_days: self.history.days(),
            aliases,
            signature: optional(&self.signature),
            password: password.map(|typed| Secret::from(typed.clone())),
        })
    }

    /// The IMAP and the SMTP server; `None` for one with an error.
    fn endpoints(&self, errors: &mut FieldErrors) -> (Option<Endpoint>, Option<Endpoint>) {
        let imap = endpoint(
            (&self.imap_host, Field::ImapHost),
            (&self.imap_port, Field::ImapPort),
            self.imap_security,
            errors,
        );
        let smtp = endpoint(
            (&self.smtp_host, Field::SmtpHost),
            (&self.smtp_port, Field::SmtpPort),
            self.smtp_security,
            errors,
        );
        (imap, smtp)
    }
}

impl fmt::Debug for AccountForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let filled = |value: &str| !value.trim().is_empty();
        f.debug_struct("AccountForm")
            .field("provider", &self.provider)
            .field("address", &filled(&self.address))
            .field("password", &!self.password.is_empty())
            .field("imap_host", &filled(&self.imap_host))
            .field("smtp_host", &filled(&self.smtp_host))
            .finish_non_exhaustive()
    }
}

/// A Gmail or Outlook account that signs in in the browser: only the
/// address and the history are asked; the servers are the provider's.
///
/// # Errors
///
/// When the address is empty or not an address.
pub fn oauth_account(form: &AccountForm) -> Result<NewAccount, FieldErrors> {
    let mut errors = FieldErrors::new();
    let Some(address) = check_address(&form.address, &mut errors) else {
        return Err(errors);
    };
    Ok(NewAccount {
        address,
        display_name: None,
        provider: form.provider,
        imap: None,
        smtp: None,
        login: None,
        history_days: form.history.days(),
        sign_in: SignIn::OAuth,
    })
}

fn check_address(value: &str, errors: &mut FieldErrors) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        errors.insert(Field::Address, FieldError::Required);
        return None;
    }
    if EmailAddress::parse(value).is_err() {
        errors.insert(Field::Address, FieldError::BadAddress);
        return None;
    }
    Some(value.to_owned())
}

fn endpoint(
    (host, host_field): (&str, Field),
    (port, port_field): (&str, Field),
    security: Security,
    errors: &mut FieldErrors,
) -> Option<Endpoint> {
    let host = host.trim();
    let host_ok = if host.is_empty() {
        errors.insert(host_field, FieldError::Required);
        false
    } else if host.len() > 253 || host.contains(|c: char| c.is_whitespace() || c == '/') {
        errors.insert(host_field, FieldError::BadHost);
        false
    } else {
        true
    };
    let port = match port.trim() {
        "" => {
            errors.insert(port_field, FieldError::Required);
            None
        }
        typed => match typed.parse::<u16>() {
            Ok(port) if port > 0 => Some(port),
            _ => {
                errors.insert(port_field, FieldError::BadPort);
                None
            }
        },
    };
    let port = port?;
    host_ok.then(|| Endpoint {
        host: host.to_owned(),
        port,
        security,
    })
}

fn optional(value: &str) -> Option<String> {
    Some(value.trim().to_owned()).filter(|value| !value.is_empty())
}

#[cfg(test)]
#[path = "account_form_tests.rs"]
mod tests;
