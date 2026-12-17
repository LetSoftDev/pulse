//! Email addresses and mailboxes (an address with a display name).

use std::fmt;

/// Why a string is not a usable email address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    /// Nothing but whitespace.
    #[error("the address is empty")]
    Empty,
    /// No `@`, or more than one.
    #[error("the address must contain exactly one '@'")]
    MissingAt,
    /// Nothing before or after the `@`.
    #[error("the address has an empty local part or domain")]
    EmptyPart,
    /// Whitespace or control characters inside the address.
    #[error("the address contains spaces or control characters")]
    InvalidCharacter,
}

/// A normalized email address: trimmed, without angle brackets, lowercase.
///
/// Lowercasing the local part is technically lossy (RFC 5321 allows
/// case-sensitive local parts), but every major provider treats them
/// case-insensitively and one person must map to one conversation.
///
/// `Debug` is redacted so addresses cannot leak into logs by accident
/// (`docs/ENGINEERING.md` §2); `Display` shows the address for the UI.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EmailAddress(String);

impl EmailAddress {
    /// Parses and normalizes an address such as `Anna@Example.org` or
    /// `<anna@example.org>`. Display names are not accepted here; see
    /// [`Mailbox`].
    pub fn parse(input: &str) -> Result<Self, AddressError> {
        let trimmed = input.trim();
        let unbracketed = trimmed
            .strip_prefix('<')
            .and_then(|inner| inner.strip_suffix('>'))
            .unwrap_or(trimmed)
            .trim();
        if unbracketed.is_empty() {
            return Err(AddressError::Empty);
        }
        if unbracketed
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(AddressError::InvalidCharacter);
        }
        let mut parts = unbracketed.split('@');
        let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(AddressError::MissingAt);
        };
        if local.is_empty() || domain.is_empty() {
            return Err(AddressError::EmptyPart);
        }
        Ok(Self(unbracketed.to_lowercase()))
    }

    /// The normalized address.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The part before the `@`.
    #[must_use]
    pub fn local_part(&self) -> &str {
        self.0.split_once('@').map_or("", |(local, _)| local)
    }

    /// The part after the `@`.
    #[must_use]
    pub fn domain(&self) -> &str {
        self.0.split_once('@').map_or("", |(_, domain)| domain)
    }
}

impl fmt::Debug for EmailAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EmailAddress([redacted])")
    }
}

impl fmt::Display for EmailAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An address together with the display name it was seen with
/// (`"Anna" <anna@example.org>`).
#[derive(Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// The normalized address.
    pub address: EmailAddress,
    /// The display name, trimmed; `None` when absent or blank.
    pub name: Option<String>,
}

impl Mailbox {
    /// Creates a mailbox; blank names become `None`.
    #[must_use]
    pub fn new(address: EmailAddress, name: Option<String>) -> Self {
        let name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        Self { address, name }
    }

    /// What to show for this person: the name, or the address without one.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(self.address.as_str())
    }
}

impl fmt::Debug for Mailbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Mailbox([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_normalizes_case_whitespace_and_brackets() {
        let address = EmailAddress::parse("  <Anna.Nowak@Pulse.Example> ").unwrap();
        assert_eq!(address.as_str(), "anna.nowak@pulse.example");
        assert_eq!(address.local_part(), "anna.nowak");
        assert_eq!(address.domain(), "pulse.example");
    }

    #[test]
    fn parse_rejects_invalid_input() {
        assert_eq!(EmailAddress::parse("   "), Err(AddressError::Empty));
        assert_eq!(EmailAddress::parse("anna"), Err(AddressError::MissingAt));
        assert_eq!(EmailAddress::parse("a@b@c"), Err(AddressError::MissingAt));
        assert_eq!(
            EmailAddress::parse("@pulse.example"),
            Err(AddressError::EmptyPart)
        );
        assert_eq!(EmailAddress::parse("anna@"), Err(AddressError::EmptyPart));
        assert_eq!(
            EmailAddress::parse("an na@pulse.example"),
            Err(AddressError::InvalidCharacter)
        );
    }

    #[test]
    fn debug_output_is_redacted() {
        let mailbox = Mailbox::new(
            EmailAddress::parse("anna@pulse.example").unwrap(),
            Some("Anna".into()),
        );
        assert_eq!(format!("{:?}", mailbox.address), "EmailAddress([redacted])");
        assert_eq!(format!("{mailbox:?}"), "Mailbox([redacted])");
    }

    #[test]
    fn display_name_falls_back_to_address_and_ignores_blank_names() {
        let address = EmailAddress::parse("anna@pulse.example").unwrap();
        assert_eq!(
            Mailbox::new(address.clone(), Some("  Anna ".into())).display_name(),
            "Anna"
        );
        assert_eq!(
            Mailbox::new(address.clone(), Some("   ".into())).display_name(),
            "anna@pulse.example"
        );
        assert_eq!(
            Mailbox::new(address, None).display_name(),
            "anna@pulse.example"
        );
    }
}
