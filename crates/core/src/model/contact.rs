//! People the user corresponds with.

use std::fmt;

use crate::{ContactId, EmailAddress};

/// A person known by address. Created when a direct conversation with them
/// appears; the name is the latest non-empty display name seen.
#[derive(Clone, PartialEq, Eq)]
pub struct Contact {
    /// Identifier.
    pub id: ContactId,
    /// Normalized address (unique).
    pub address: EmailAddress,
    /// Display name, if any was seen.
    pub name: Option<String>,
}

impl Contact {
    /// What to show for this person.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(self.address.as_str())
    }

    /// Whether the name or address contains `query`, ignoring case and
    /// surrounding whitespace. An empty query matches everyone.
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        let name = self.name.as_deref();
        holds(self.address.as_str(), query) || name.is_some_and(|name| holds(name, query))
    }

    /// Ordering for contact lists: display name, then address.
    #[must_use]
    pub fn sort_key(&self) -> (String, String) {
        (
            self.display_name().to_lowercase(),
            self.address.as_str().to_owned(),
        )
    }
}

/// Whether `text` contains `query`, ignoring case and the space around it.
pub(crate) fn holds(text: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    text.to_lowercase().contains(&query)
}

impl fmt::Debug for Contact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Contact")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(address: &str, name: Option<&str>) -> Contact {
        Contact {
            id: ContactId::new(),
            address: EmailAddress::parse(address).unwrap(),
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn matches_name_or_address_ignoring_case() {
        let anna = contact("anna@pulse.example", Some("Анна Новак"));
        assert!(anna.matches("АННА"));
        assert!(anna.matches("pulse.EXAMPLE"));
        assert!(anna.matches("  "));
        assert!(!anna.matches("marek"));
    }

    #[test]
    fn sort_key_uses_display_name() {
        let julia = contact("julia@pulse.example", Some("Julia"));
        let anna = contact("anna@pulse.example", None);
        assert!(anna.sort_key() < julia.sort_key());
    }
}
