//! macOS: the Contacts framework (ADR 0037).
//!
//! macOS ends a program that asks for the contacts without saying why in its
//! `Info.plist`, so nothing here asks unless that text is there. It is in the
//! app bundle; `cargo run` and tests have none and get no contacts.

mod framework;

use async_trait::async_trait;
use pulse_core::model::{BookPerson, BookPhoto};
use pulse_core::ports::AddressBook;
use pulse_core::{CoreError, CoreResult, EmailAddress};
use tokio::sync::oneshot;
use tokio::task::spawn_blocking;

use framework::{Access, Card};

/// The contacts of the Mac, from every account the user added to them.
#[derive(Debug, Default)]
pub struct SystemAddressBook;

#[async_trait]
impl AddressBook for SystemAddressBook {
    async fn people(&self) -> CoreResult<Option<Vec<BookPerson>>> {
        if !framework::may_ask() || !is_allowed().await {
            return Ok(None);
        }
        let cards = spawn_blocking(framework::cards).await;
        let cards = cards.map_err(|_| CoreError::Storage("reading the contacts failed".into()))?;
        let cards = cards.map_err(|failed| {
            CoreError::Storage(format!("macOS did not give the contacts ({failed:?})"))
        })?;
        Ok(Some(cards.into_iter().filter_map(person).collect()))
    }
}

/// Whether the user lets Pulse read the contacts; macOS asks them the first
/// time.
async fn is_allowed() -> bool {
    match framework::access() {
        Access::Allowed => true,
        Access::Refused => false,
        Access::NotAsked => {
            let (answer, answered) = oneshot::channel();
            framework::ask(answer);
            // No answer at all is not a yes.
            answered.await.unwrap_or(false)
        }
    }
}

/// `card` as the core knows it; `None` without a usable email address.
fn person(card: Card) -> Option<BookPerson> {
    let addresses = card.emails.iter();
    let addresses: Vec<_> = addresses
        .filter_map(|address| EmailAddress::parse(address).ok())
        .collect();
    (!addresses.is_empty()).then(|| BookPerson {
        name: card.name,
        addresses,
        photo: card.photo.and_then(BookPhoto::new),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests are no app with a reason to ask: neither the user's contacts nor
    /// the question of macOS may come up here.
    #[tokio::test]
    async fn outside_the_app_nothing_is_asked_or_read() {
        assert!(!framework::may_ask());
        assert!(SystemAddressBook.people().await.unwrap().is_none());
    }

    #[test]
    fn a_card_counts_by_its_usable_addresses() {
        let card = |emails: &[&str]| Card {
            name: Some("Anna Weber".into()),
            emails: emails.iter().map(|&email| email.to_owned()).collect(),
            photo: Some(b"not a picture".to_vec()),
        };
        let anna = person(card(&["Anna@Pulse.Example", "at home"])).unwrap();
        assert_eq!(anna.name.as_deref(), Some("Anna Weber"));
        let anna_at = EmailAddress::parse("anna@pulse.example").unwrap();
        assert!(anna.addresses == [anna_at]);
        assert!(anna.photo.is_none());
        assert!(person(card(&["at home"])).is_none());
        assert!(person(card(&[])).is_none());
    }
}
