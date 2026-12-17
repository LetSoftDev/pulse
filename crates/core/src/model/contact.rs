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
}

impl fmt::Debug for Contact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Contact")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
