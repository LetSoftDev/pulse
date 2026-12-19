//! People (plan U38): contacts as the *People* tab and P11 *New chat* list
//! them, and what the *New chat* field may start a chat with.

use pulse_core::EmailAddress;
use pulse_core::model::Contact;

use crate::view::chat_rows::{AvatarTone, initial, tone_for};

/// A person in a list. No `Debug`: it holds a name and an address.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonRowView {
    /// The address a chat with them goes to.
    pub address: String,
    /// The name seen in their mail, if any.
    pub name: Option<String>,
    /// What the row shows in bold: the name, else the address.
    pub title: String,
    /// The avatar's letter.
    pub initial: String,
    /// The avatar's tone, the same for them every time.
    pub tone: AvatarTone,
}

/// The row of `contact`.
#[must_use]
pub fn person_row(contact: &Contact) -> PersonRowView {
    let address = contact.address.as_str().to_owned();
    let name = contact
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let title = name.clone().unwrap_or_else(|| address.clone());
    PersonRowView {
        initial: initial(&title),
        tone: tone_for(&address),
        address,
        name,
        title,
    }
}

/// The address *Start chat* writes to: what was typed, when it is a valid
/// address (surrounding spaces ignored); `None` for a name or anything
/// else, which only filters the people list.
#[must_use]
pub fn new_chat_target(text: &str) -> Option<String> {
    EmailAddress::parse(text.trim())
        .ok()
        .map(|address| address.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use pulse_core::ContactId;

    use super::*;

    #[test]
    fn a_typed_address_is_a_target_and_a_name_is_not() {
        assert_eq!(
            new_chat_target("  lena@studio.example "),
            Some("lena@studio.example".to_owned())
        );
        for text in ["", "   ", "Lena", "lena@", "@studio.example", "Lena Novak"] {
            assert_eq!(new_chat_target(text), None, "{text}");
        }
    }

    #[test]
    fn a_person_shows_their_name_else_the_address() {
        let named = Contact {
            id: ContactId::new(),
            address: EmailAddress::parse("anna@northfold.example").unwrap_or_else(|_| panic!()),
            name: Some(" Anna ".into()),
        };
        let row = person_row(&named);
        assert_eq!(row.title, "Anna");
        assert_eq!(row.initial, "A");
        assert_eq!(row.address, "anna@northfold.example");
        let unnamed = Contact {
            name: Some("  ".into()),
            ..named
        };
        let row = person_row(&unnamed);
        assert_eq!(row.title, "anna@northfold.example");
        assert_eq!(row.name, None);
        assert_eq!(person_row(&unnamed).tone, row.tone);
    }
}
