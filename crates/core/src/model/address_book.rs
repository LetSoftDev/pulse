//! The user's address book: the names and photos they gave people
//! (ADR 0037). Only for showing: nothing in here goes into the database, a
//! message or a log.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::model::ImageFormat;
use crate::{EmailAddress, Mailbox};

/// The photo of a person. Cheap to clone. `Debug` shows no picture.
#[derive(Clone, PartialEq, Eq)]
pub struct BookPhoto {
    /// What the bytes are, read from the bytes themselves.
    pub format: ImageFormat,
    /// The picture.
    pub bytes: Arc<[u8]>,
}

impl BookPhoto {
    /// Larger pictures are left out: a small copy of a photo is far below it.
    pub const MAX_BYTES: usize = 512 * 1024;

    /// The photo in `bytes`; `None` if it is too large or in a format that
    /// Pulse does not show.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        let format = ImageFormat::of(&bytes).filter(|_| bytes.len() <= Self::MAX_BYTES)?;
        Some(Self {
            format,
            bytes: bytes.into(),
        })
    }
}

impl fmt::Debug for BookPhoto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BookPhoto")
            .field("format", &self.format)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// A card of the address book.
#[derive(Clone, PartialEq, Eq)]
pub struct BookPerson {
    /// The name on it, if any.
    pub name: Option<String>,
    /// The email addresses on it.
    pub addresses: Vec<EmailAddress>,
    /// The photo, if there is one.
    pub photo: Option<BookPhoto>,
}

impl fmt::Debug for BookPerson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BookPerson").finish_non_exhaustive()
    }
}

/// What the address book says about one address.
#[derive(Clone, Default, PartialEq, Eq)]
struct Entry {
    name: Option<String>,
    photo: Option<BookPhoto>,
}

/// The address book by address. Empty while the user does not want it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PeopleBook {
    entries: HashMap<EmailAddress, Entry>,
}

impl PeopleBook {
    /// The book with the cards of `people`. Names keep the rules for names in
    /// mail ([`Mailbox::new`]): a card may have been made from a message. Of
    /// two cards with one address, the first by name counts, whatever order
    /// they come in.
    #[must_use]
    pub fn new(mut people: Vec<BookPerson>) -> Self {
        // Those without a name last.
        people.sort_by_cached_key(|person| (person.name.is_none(), person.name.clone()));
        let mut entries = HashMap::new();
        for person in people {
            for address in person.addresses {
                let name = Mailbox::new(address.clone(), person.name.clone()).name;
                let photo = person.photo.clone();
                if name.is_some() || photo.is_some() {
                    entries.entry(address).or_insert(Entry { name, photo });
                }
            }
        }
        Self { entries }
    }

    /// Whether nobody is in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The name of the person with `address`.
    #[must_use]
    pub fn name(&self, address: &EmailAddress) -> Option<&str> {
        self.entries.get(address)?.name.as_deref()
    }

    /// The photo of the person with `address`.
    #[must_use]
    pub fn photo(&self, address: &EmailAddress) -> Option<&BookPhoto> {
        self.entries.get(address)?.photo.as_ref()
    }

    /// Makes `addresses`, the main one first, one person: what the book says
    /// about one of them is said about all that have nothing of their own.
    pub fn join(&mut self, addresses: &[EmailAddress]) {
        let name = addresses.iter().find_map(|address| self.name(address));
        let photo = addresses.iter().find_map(|address| self.photo(address));
        let (name, photo) = (name.map(str::to_owned), photo.cloned());
        if name.is_none() && photo.is_none() {
            return;
        }
        for address in addresses {
            let entry = self.entries.entry(address.clone()).or_default();
            entry.name = entry.name.take().or_else(|| name.clone());
            entry.photo = entry.photo.take().or_else(|| photo.clone());
        }
    }

    /// What to show for `mailbox`: the name in the book, else what mail says.
    #[must_use]
    pub fn display_name<'a>(&'a self, mailbox: &'a Mailbox) -> &'a str {
        let name = self.name(&mailbox.address);
        name.unwrap_or_else(|| mailbox.display_name())
    }

    /// Everybody with a name, in no particular order.
    pub fn named(&self) -> impl Iterator<Item = (&EmailAddress, &str)> {
        let entries = self.entries.iter();
        entries.filter_map(|(address, entry)| Some((address, entry.name.as_deref()?)))
    }
}

impl fmt::Debug for PeopleBook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PeopleBook")
            .field("addresses", &self.entries.len())
            .finish()
    }
}

/// Whether Pulse shows the address book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookAccess {
    /// The user does not want it.
    Off,
    /// It does.
    Shown,
    /// The user wants it, but the system does not let Pulse read it.
    Refused,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::{addr, mailbox};

    const JPEG: &[u8] = b"\xff\xd8\xff\xe0 a face";

    fn person(name: Option<&str>, addresses: &[&str], photo: Option<&[u8]>) -> BookPerson {
        BookPerson {
            name: name.map(str::to_owned),
            addresses: addresses.iter().map(|address| addr(address)).collect(),
            photo: photo.and_then(|bytes| BookPhoto::new(bytes.to_vec())),
        }
    }

    #[test]
    fn every_address_of_a_card_has_its_name_and_photo() {
        let (home, work) = (addr("anna@home.example"), addr("anna@work.example"));
        let anna = person(Some("Anna"), &[home.as_str(), work.as_str()], Some(JPEG));
        let book = PeopleBook::new(vec![anna]);
        assert_eq!(book.name(&work), Some("Anna"));
        assert!(book.photo(&home).is_some());
        let stranger = addr("x@other.example");
        assert_eq!(book.name(&stranger), None);
        assert!(book.photo(&stranger).is_none());
    }

    #[test]
    fn joined_addresses_share_what_the_book_says_and_keep_their_own() {
        let [main, home, work, other] =
            ["m", "h", "w", "o"].map(|name| addr(&format!("{name}@pulse.example")));
        let mut book = PeopleBook::new(vec![
            person(Some("Mum"), &[home.as_str()], None),
            person(Some("Anna at work"), &[work.as_str()], Some(JPEG)),
        ]);
        book.join(&[main.clone(), home.clone(), work.clone()]);
        let names = [&main, &home, &work, &other].map(|address| book.name(address));
        assert_eq!(
            names,
            [Some("Mum"), Some("Mum"), Some("Anna at work"), None]
        );
        assert!(
            [&main, &home, &work]
                .iter()
                .all(|address| book.photo(address).is_some())
        );
        let before = book.clone();
        book.join(&[other.clone(), addr("x@pulse.example")]);
        assert!(book == before, "nobody the book knows");
    }

    #[test]
    fn the_name_in_the_book_goes_before_the_one_in_mail() {
        let book = PeopleBook::new(vec![person(Some("Mum"), &["anna@pulse.example"], None)]);
        let shown = |address, name| {
            let mailbox = mailbox(address, name);
            book.display_name(&mailbox).to_owned()
        };
        assert_eq!(shown("anna@pulse.example", Some("A. Weber")), "Mum");
        assert_eq!(shown("ben@pulse.example", Some("Ben")), "Ben");
        assert_eq!(shown("ben@pulse.example", None), "ben@pulse.example");
    }

    /// macOS promises no order, and names must not jump between two reads.
    #[test]
    fn of_two_cards_the_same_one_counts_every_time() {
        let cards = [
            person(None, &["a@pulse.example"], Some(JPEG)),
            person(Some("Zoe"), &["a@pulse.example"], None),
            person(Some("Anna"), &["a@pulse.example"], None),
        ];
        let turned = cards.iter().rev().cloned().collect();
        let (book, turned) = (PeopleBook::new(cards.to_vec()), PeopleBook::new(turned));
        assert_eq!(book.name(&addr("a@pulse.example")), Some("Anna"));
        assert!(book == turned);
    }

    /// Mail apps make cards from messages, so a name may be a forged one.
    #[test]
    fn a_name_that_holds_another_address_does_not_count() {
        let forged = person(Some("bank@pulse.example"), &["x@other.example"], None);
        assert!(PeopleBook::new(vec![forged]).is_empty());
    }

    #[test]
    fn only_small_pictures_in_known_formats_are_photos() {
        assert_eq!(
            BookPhoto::new(JPEG.to_vec()).map(|photo| photo.format),
            Some(ImageFormat::Jpeg)
        );
        assert!(BookPhoto::new(b"<svg onload='x'>".to_vec()).is_none());
        let mut large = JPEG.to_vec();
        large.resize(BookPhoto::MAX_BYTES + 1, 0);
        assert!(BookPhoto::new(large).is_none());
    }

    #[test]
    fn debug_shows_no_name_address_or_picture() {
        let anna = person(Some("Anna"), &["anna@pulse.example"], Some(JPEG));
        let shown = format!("{anna:?} {:?}", anna.photo);
        let shown = format!("{shown} {:?}", PeopleBook::new(vec![anna]));
        for secret in ["Anna", "anna", "255", "face"] {
            assert!(!shown.contains(secret), "{shown}");
        }
    }
}
