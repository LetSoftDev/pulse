//! People (plan U38): contacts as the *People* tab and P11 *New chat* list
//! them, a person's card, and what the *New chat* field may start a chat
//! with.

use jiff::tz::TimeZone;
use pulse_core::model::{BookPhoto, PeopleBook};
use pulse_core::views::{ChatListItem, ContactKind, Correspondence, PersonView};
use pulse_core::{AttachmentId, EmailAddress, Mailbox, Timestamp};

use crate::i18n::Strings;
use crate::view::chat_rows::{AvatarTone, initial, tone_for};
use crate::view::files::type_badge;
use crate::view::format::{date, file_size, recent_day};

/// A person in a list. No `Debug`: it holds a name and an address.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonRowView {
    /// The address a chat with them goes to.
    pub address: String,
    /// The other addresses the user joined to it.
    pub joined: Vec<String>,
    /// The name seen in their mail, if any: the one a new chat starts with.
    pub name: Option<String>,
    /// What the row shows in bold: their name in the user's address book, else
    /// in mail, else the address. Only to be shown (ADR 0037).
    pub title: String,
    /// The avatar's letter.
    pub initial: String,
    /// The avatar's tone, the same for them every time.
    pub tone: AvatarTone,
    /// The photo in its place, from the address book.
    pub photo: Option<BookPhoto>,
}

impl PersonRowView {
    /// The person with `address` and the ones `joined` to it.
    #[must_use]
    pub fn new(address: String, name: Option<String>, joined: Vec<String>) -> Self {
        let name = name.map(|name| name.trim().to_owned());
        let name = name.filter(|name| !name.is_empty());
        let title = name.clone().unwrap_or_else(|| address.clone());
        Self {
            initial: initial(&title),
            tone: tone_for(&address),
            address,
            joined,
            name,
            title,
            photo: None,
        }
    }

    /// The person, as `book` knows the one with `address`.
    fn in_book(mut self, address: &EmailAddress, book: &PeopleBook) -> Self {
        if let Some(name) = book.name(address) {
            self.title = name.to_owned();
            self.initial = initial(name);
        }
        self.photo = book.photo(address).cloned();
        self
    }

    /// Every address of theirs, the main one first.
    #[must_use]
    pub fn addresses(&self) -> Vec<String> {
        let main = std::iter::once(&self.address);
        main.chain(&self.joined).cloned().collect()
    }
}

/// The row of `person`, as the `book` knows them.
#[must_use]
pub fn person_row(person: &Mailbox, book: &PeopleBook) -> PersonRowView {
    let row = PersonRowView::new(person.address.to_string(), person.name.clone(), Vec::new());
    row.in_book(&person.address, book)
}

/// The row of `person`, with every address of theirs, as the `book` knows them.
#[must_use]
pub fn listed_person(person: &PersonView, book: &PeopleBook) -> PersonRowView {
    let joined = person.joined.iter().map(ToString::to_string).collect();
    let contact = &person.contact;
    let row = PersonRowView::new(contact.address.to_string(), contact.name.clone(), joined);
    row.in_book(&contact.address, book)
}

/// The person `chat` is with, as the `book` knows them, else by the name the
/// chat has; `None` for a thread.
#[must_use]
pub fn chat_person(chat: &ChatListItem, book: &PeopleBook) -> Option<PersonRowView> {
    let peer = chat.peer.as_ref()?;
    let joined = chat.joined.iter().map(ToString::to_string).collect();
    let row = PersonRowView::new(peer.to_string(), chat.title.clone(), joined);
    Some(row.in_book(peer, book))
}

/// The most rows the *People* tab shows of a section: a mailbox can hold
/// thousands of addresses, and the search finds the rest.
pub const SHOWN: usize = 300;

/// A person in the *People* tab. No `Debug`: see [`PersonRowView`].
#[derive(Clone, PartialEq, Eq)]
pub struct ListedPerson {
    /// Who.
    pub person: PersonRowView,
    /// The day of the last message: *Today*, `Tue`, `2 Dec`.
    pub last: Option<String>,
}

/// The people whose names start with one letter. No `Debug`: see
/// [`PersonRowView`].
#[derive(Clone, PartialEq, Eq)]
pub struct LetterGroup {
    /// The letter.
    pub letter: String,
    /// Who, by name.
    pub people: Vec<ListedPerson>,
}

/// The *People* tab's list. No `Debug`: see [`PersonRowView`].
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PeopleSections {
    /// The first [`SHOWN`] people, by letter.
    pub people: Vec<LetterGroup>,
    /// How many people there are.
    pub people_count: usize,
    /// The first [`SHOWN`] programs that send mail.
    pub services: Vec<PersonRowView>,
    /// How many there are.
    pub service_count: usize,
}

impl PeopleSections {
    /// The person with `address`, if shown.
    #[must_use]
    pub fn person(&self, address: &str) -> Option<&PersonRowView> {
        self.all().find(|person| person.address == address)
    }

    /// The first person.
    #[must_use]
    pub fn first(&self) -> Option<&PersonRowView> {
        self.all().next()
    }

    fn all(&self) -> impl Iterator<Item = &PersonRowView> {
        let listed = self.people.iter().flat_map(|group| &group.people);
        listed.map(|listed| &listed.person)
    }
}

/// `views` (by the name to show) as the *People* tab lists them, with the names
/// of `book`.
#[must_use]
pub fn people_sections(
    views: &[PersonView],
    book: &PeopleBook,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> PeopleSections {
    let (people, services): (Vec<_>, Vec<_>) = views
        .iter()
        .partition(|view| view.kind == ContactKind::Person);
    let mut groups: Vec<LetterGroup> = Vec::new();
    for view in people.iter().take(SHOWN) {
        let listed = ListedPerson {
            person: listed_person(view, book),
            last: view.last_message_at.map(|at| recent_day(at, now, tz, s)),
        };
        let letter = listed.person.initial.clone();
        match groups.last_mut() {
            Some(group) if group.letter == letter => group.people.push(listed),
            _ => groups.push(LetterGroup {
                letter,
                people: vec![listed],
            }),
        }
    }
    PeopleSections {
        people: groups,
        people_count: people.len(),
        services: services
            .iter()
            .take(SHOWN)
            .map(|view| listed_person(view, book))
            .collect(),
        service_count: services.len(),
    }
}

/// A person's card. No `Debug`: see [`PersonRowView`].
#[derive(Clone, PartialEq, Eq)]
pub struct PersonCardView {
    /// Who.
    pub person: PersonRowView,
    /// *Messages since 2 Dec*; `None` before the first message.
    pub since: Option<String>,
    /// The newest files.
    pub files: Vec<PersonFileView>,
}

/// A file on a person's card. No `Debug`: it holds the file's name.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonFileView {
    /// The attachment.
    pub id: AttachmentId,
    /// Its name.
    pub name: String,
    /// The type on its tile: `PDF`.
    pub badge: String,
    /// *Today, 1.1 MB*.
    pub about: String,
}

/// The card of `person`, who wrote and got `letters`.
#[must_use]
pub fn person_card(
    person: PersonRowView,
    letters: &Correspondence,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> PersonCardView {
    let files = letters.files.iter().map(|file| {
        let day = recent_day(file.date, now, tz, s);
        PersonFileView {
            id: file.id,
            name: file.meta.file_name.clone(),
            badge: type_badge(&file.meta.file_name, s),
            about: format!("{day}, {}", file_size(file.meta.size, s)),
        }
    });
    PersonCardView {
        person,
        since: letters
            .first_message_at
            .map(|at| (s.messages_since)(&date(at, now, tz, s))),
        files: files.collect(),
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
    use pulse_core::model::{AttachmentMeta, Contact};
    use pulse_core::views::SharedFile;

    use super::*;
    use crate::i18n::EN;
    use crate::preview::address_book::book;
    use crate::preview::fixtures::{NOW, address, at, zone};

    fn view(address: &str, name: &str, kind: ContactKind) -> PersonView {
        PersonView {
            contact: Contact {
                id: ContactId::new(),
                address: EmailAddress::parse(address).unwrap_or_else(|_| panic!()),
                name: (!name.is_empty()).then(|| name.to_owned()),
            },
            kind,
            last_message_at: Some(at(-14, 10, 0)),
            joined: Vec::new(),
        }
    }

    #[test]
    fn people_are_grouped_by_letter_and_services_listed_apart() {
        use ContactKind::{Person, Service};
        let mut anna = view("anna@pulse.example", "Anna", Person);
        anna.last_message_at = Some(NOW);
        let views = [
            view("alex@pulse.example", "", Person),
            anna,
            view("bank@bank.example", "Bank", Service),
            view("marek@pulse.example", "Marek", Person),
        ];
        let sections = people_sections(&views, &PeopleBook::default(), NOW, &zone(), &EN);
        let groups: Vec<_> = sections
            .people
            .iter()
            .map(|group| (group.letter.as_str(), group.people.len()))
            .collect();
        assert_eq!(groups, [("A", 2), ("M", 1)]);
        assert_eq!((sections.people_count, sections.service_count), (3, 1));
        let last = |group: usize, at: usize| sections.people[group].people[at].last.clone();
        assert_eq!(last(0, 1).as_deref(), Some("Today"));
        assert_eq!(last(1, 0).as_deref(), Some("2 Dec"));
        assert!(sections.person("marek@pulse.example").is_some());
        assert!(sections.person("bank@bank.example").is_none(), "no card");
        let first = sections.first().map(|person| person.address.as_str());
        assert_eq!(first, Some("alex@pulse.example"));
    }

    #[test]
    fn a_long_list_is_cut_but_counted() {
        let views: Vec<_> = (0..SHOWN + 5)
            .map(|n| view(&format!("p{n}@pulse.example"), "Ann", ContactKind::Person))
            .collect();
        let sections = people_sections(&views, &PeopleBook::default(), NOW, &zone(), &EN);
        assert_eq!(sections.people[0].people.len(), SHOWN);
        assert_eq!(sections.people_count, SHOWN + 5);
    }

    #[test]
    fn a_card_names_the_first_day_and_the_files() {
        let person = listed_person(
            &view("anna@pulse.example", "Anna", ContactKind::Person),
            &PeopleBook::default(),
        );
        let letters = Correspondence {
            first_message_at: Some(at(-14, 10, 0)),
            files: vec![SharedFile {
                id: AttachmentId::new(),
                meta: AttachmentMeta {
                    part_path: "2".into(),
                    file_name: "Plan.pdf".into(),
                    mime_type: "application/pdf".into(),
                    size: 1_100_000,
                },
                date: NOW,
            }],
        };
        let card = person_card(person.clone(), &letters, NOW, &zone(), &EN);
        assert_eq!(card.since.as_deref(), Some("Messages since 2 Dec"));
        assert_eq!(card.files[0].badge, "PDF");
        assert_eq!(card.files[0].about, "Today, 1.1 MB");
        let empty = person_card(person, &Correspondence::default(), NOW, &zone(), &EN);
        assert!(empty.since.is_none() && empty.files.is_empty());
    }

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
        let person = |name: Option<&str>| {
            let address = "anna@northfold.example".into();
            PersonRowView::new(address, name.map(str::to_owned), Vec::new())
        };
        let row = person(Some(" Anna "));
        assert_eq!(row.title, "Anna");
        assert_eq!(row.initial, "A");
        assert_eq!(row.address, "anna@northfold.example");
        let unnamed = person(Some("  "));
        assert_eq!(unnamed.title, "anna@northfold.example");
        assert_eq!(unnamed.name, None);
        assert_eq!(unnamed.tone, row.tone);
    }

    /// A chat starts with `name`, and then it goes out in `To`.
    #[test]
    fn the_name_in_the_address_book_is_only_shown() {
        let (book, anna) = (book(), "anna@pulse.example");
        let mailbox = |name: Option<&str>| Mailbox::new(address(anna), name.map(str::to_owned));
        let row = person_row(&mailbox(Some("A. Weber")), &book);
        assert_eq!((row.title.as_str(), row.initial.as_str()), ("Mum", "M"));
        assert_eq!(row.name.as_deref(), Some("A. Weber"));
        assert!(row.photo.is_some());
        assert_eq!(person_row(&mailbox(None), &book).name, None);
        let listed = listed_person(&view(anna, "A. Weber", ContactKind::Person), &book);
        assert!(listed == row);
    }
}
