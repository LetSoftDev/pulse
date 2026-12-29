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

/// Characters that can never appear in an address once the optional outer
/// angle brackets are removed.
const FORBIDDEN: &str = "<>\"(),;:\\[]";

/// A normalized email address: trimmed, without angle brackets, lowercase.
///
/// Lowercasing the local part is technically lossy (RFC 5321 allows
/// case-sensitive local parts), but every major provider treats them
/// case-insensitively and one person must map to one conversation.
///
/// Validation is deliberately lightweight (structure plus forbidden
/// characters); full RFC 5322 parsing is the MIME parser's job.
///
/// `Debug` is redacted so addresses cannot leak into logs by accident
/// (`docs/ENGINEERING.md` §2); `Display` shows the address for the UI.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EmailAddress(String);

impl EmailAddress {
    /// Parses and normalizes an address such as `Anna@Pulse.Example` or
    /// `<anna@pulse.example>`. Display names are not accepted here; see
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
            .any(|c| c.is_whitespace() || c.is_control() || FORBIDDEN.contains(c))
        {
            return Err(AddressError::InvalidCharacter);
        }
        let mut parts = unbracketed.split('@');
        let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(AddressError::MissingAt);
        };
        if local.is_empty() || domain.split('.').any(str::is_empty) {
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
/// (`"Anna" <anna@pulse.example>`).
///
/// [`Mailbox::new`] is the normalizing constructor; use it instead of a struct
/// literal. The fields stay public so callers can read them.
#[derive(Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// The normalized address.
    pub address: EmailAddress,
    /// The display name, trimmed; `None` when absent or blank.
    pub name: Option<String>,
}

impl Mailbox {
    /// Creates a mailbox; blank names become `None`, and so does one that is
    /// only the address again. So does a name that holds another address
    /// (`"bank@pulse.example" <x@other.example>`): it would pass for the
    /// sender. Characters that are not shown are dropped:
    /// they can turn the text around.
    #[must_use]
    pub fn new(address: EmailAddress, name: Option<String>) -> Self {
        let name = name
            .map(|name| without_hidden(&name).trim().to_owned())
            .filter(|name| !name.is_empty() && !repeats(name, &address))
            .filter(|name| !names_another(name, &address));
        Self { address, name }
    }

    /// What to show for this person: the name, or the address without one.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(self.address.as_str())
    }
}

/// `text` without the characters that are not shown. For what a sender
/// wrote next to Pulse's own words: they can turn the text around.
#[must_use]
pub fn without_hidden(text: &str) -> String {
    text.chars().filter(|c| !is_hidden(*c)).collect()
}

/// Control characters and those that change the direction of the text.
pub(crate) fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Whether `name` is `address` and nothing else.
fn repeats(name: &str, address: &EmailAddress) -> bool {
    EmailAddress::parse(name.trim_matches(['\'', '"'])).is_ok_and(|named| named == *address)
}

/// Whether a word of `name` is an address other than `address`.
fn names_another(name: &str, address: &EmailAddress) -> bool {
    name.split(|c: char| c.is_whitespace() || "<>()[]\"',;:".contains(c))
        .filter_map(|word| EmailAddress::parse(word).ok())
        .any(|named| named != *address)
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
    fn parse_rejects_forbidden_characters() {
        for input in [
            "<<a@b.example>>",
            "a<b@c.example",
            "a\"b@c.example",
            "<a@b.example",
            "a>b@c.example",
            "a(b)@c.example",
            "a,b@c.example",
            "a;b@c.example",
            "a:b@c.example",
            "a\\b@c.example",
            "a[b]@c.example",
        ] {
            assert_eq!(
                EmailAddress::parse(input),
                Err(AddressError::InvalidCharacter),
                "{input}"
            );
        }
    }

    #[test]
    fn parse_rejects_empty_domain_labels() {
        for input in ["a@.", "a@b..c", "a@b.", "a@.b"] {
            assert_eq!(
                EmailAddress::parse(input),
                Err(AddressError::EmptyPart),
                "{input}"
            );
        }
    }

    #[test]
    fn parse_accepts_common_real_world_shapes() {
        for input in [
            "do_not_reply@shop.example",
            "MAILER-DAEMON@shop.example",
            "anna.nowak@pulse.example",
            "a+tag@b.example",
        ] {
            assert!(EmailAddress::parse(input).is_ok(), "{input}");
        }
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

    /// Mail from a stranger must not show up under someone else's address
    /// (audit 2026-12-23, item 2).
    #[test]
    fn a_name_that_holds_another_address_is_not_shown() {
        let address = EmailAddress::parse("x@other.example").unwrap();
        for name in [
            "bank@pulse.example",
            "Bank <bank@pulse.example>",
            "bank@pulse.example via Help",
        ] {
            let mailbox = Mailbox::new(address.clone(), Some(name.into()));
            assert_eq!(mailbox.display_name(), "x@other.example", "{name}");
        }
        for name in ["X (x@other.example)", "Anna @ Studio", "@anna"] {
            let mailbox = Mailbox::new(address.clone(), Some(name.into()));
            assert_eq!(mailbox.display_name(), name);
        }
        let turned = Mailbox::new(address, Some("An\u{202E}na\u{0007}".into()));
        assert_eq!(turned.display_name(), "Anna");
    }

    /// Many mail programs write the address where they know no name. Taken for
    /// one, it would replace the name another message brought.
    #[test]
    fn an_address_is_no_name() {
        let address = EmailAddress::parse("anna@pulse.example").unwrap();
        for name in [
            "anna@pulse.example",
            "Anna@Pulse.Example",
            "'anna@pulse.example'",
            "<anna@pulse.example>",
        ] {
            assert_eq!(
                Mailbox::new(address.clone(), Some(name.into())).name,
                None,
                "{name}"
            );
        }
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
