//! The add-account form: what the user typed, server suggestions (plan
//! U12) and validation into a [`NewAccount`].

use std::collections::BTreeMap;
use std::fmt;

use pulse_core::facade::{NewAccount, SignIn};
use pulse_core::model::{Account, Endpoint, ProviderKind, Security};
use pulse_core::{EmailAddress, Secret};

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
}

impl Field {
    /// Whether the field is under *Server settings*.
    #[must_use]
    pub const fn is_server(self) -> bool {
        match self {
            Self::Address | Self::Password => false,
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
            Self::Name | Self::Login | Self::ImapSecurity | Self::SmtpSecurity => None,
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

    /// Stores what the user typed into `input`. A security value that is
    /// not `tls` or `starttls` (it comes from a fixed select) is ignored.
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
            Input::ImapSecurity => self.imap_security = security().unwrap_or(self.imap_security),
            Input::SmtpSecurity => self.smtp_security = security().unwrap_or(self.smtp_security),
        }
    }

    /// Changes the address. Hosts suggested for the old one are emptied,
    /// so the new one gets its own; hosts the user typed stay.
    fn set_address(&mut self, value: String) {
        if let Some((imap, smtp)) = self.suggested_hosts() {
            if self.imap_host == imap {
                self.imap_host.clear();
            }
            if self.smtp_host == smtp {
                self.smtp_host.clear();
            }
        }
        self.address = value;
    }

    /// Fills empty host fields from the address's domain for another
    /// server (`imap.<domain>`, `smtp.<domain>`); never overwrites what
    /// the user typed.
    pub fn suggest_servers(&mut self) {
        let Some((imap, smtp)) = self.suggested_hosts() else {
            return;
        };
        if self.imap_host.trim().is_empty() {
            self.imap_host = imap;
        }
        if self.smtp_host.trim().is_empty() {
            self.smtp_host = smtp;
        }
    }

    fn suggested_hosts(&self) -> Option<(String, String)> {
        if self.provider != ProviderKind::Generic {
            return None;
        }
        let address = EmailAddress::parse(self.address.trim()).ok()?;
        let domain = address.domain();
        Some((format!("imap.{domain}"), format!("smtp.{domain}")))
    }

    /// The IMAP and SMTP hosts signing in would use now, suggested ones
    /// included; `None` while one is missing.
    #[must_use]
    pub fn servers(&self) -> Option<(String, String)> {
        let mut form = self.clone();
        form.suggest_servers();
        let hosts = (form.imap_host.trim(), form.smtp_host.trim());
        (!hosts.0.is_empty() && !hosts.1.is_empty())
            .then(|| (hosts.0.to_owned(), hosts.1.to_owned()))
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
        let imap = endpoint(
            (&self.imap_host, Field::ImapHost),
            (&self.imap_port, Field::ImapPort),
            self.imap_security,
            &mut errors,
        );
        let smtp = endpoint(
            (&self.smtp_host, Field::SmtpHost),
            (&self.smtp_port, Field::SmtpPort),
            self.smtp_security,
            &mut errors,
        );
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
            history_days: Some(Account::DEFAULT_HISTORY_DAYS),
            sign_in: SignIn::Password(Secret::from(self.password.clone())),
        })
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
/// address is asked; the servers are the provider's.
///
/// # Errors
///
/// When the address is empty or not an address.
pub fn oauth_account(provider: ProviderKind, address: &str) -> Result<NewAccount, FieldErrors> {
    let mut errors = FieldErrors::new();
    let Some(address) = check_address(address, &mut errors) else {
        return Err(errors);
    };
    Ok(NewAccount {
        address,
        display_name: None,
        provider,
        imap: None,
        smtp: None,
        login: None,
        history_days: Some(Account::DEFAULT_HISTORY_DAYS),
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
