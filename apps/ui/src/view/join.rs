//! Joining the chats of one person who writes from several addresses
//! (ADR 0036): whom to pick from, and the question.

use pulse_core::EmailAddress;
use pulse_core::model::PeopleBook;
use pulse_core::views::PersonView;

use super::people::{PersonRowView, listed_person};
use crate::i18n::Strings;

/// How many people the list shows; the search finds the rest.
pub const SHOWN: usize = 50;

/// Whom `person` can be joined with, of the `people` found: not themselves,
/// and not the user's `own` addresses. The first [`SHOWN`], and whether that
/// left somebody out. The `book` names them.
#[must_use]
pub fn candidates(
    people: &[PersonView],
    person: &PersonRowView,
    own: &[EmailAddress],
    book: &PeopleBook,
) -> (Vec<PersonRowView>, bool) {
    let mut others = people.iter().filter(|other| {
        let address = &other.contact.address;
        address.as_str() != person.address && !own.contains(address)
    });
    let shown = others
        .by_ref()
        .take(SHOWN)
        .map(|who| listed_person(who, book))
        .collect();
    (shown, others.next().is_some())
}

/// The question before two people become one. No `Debug`: it names them.
#[derive(Clone, PartialEq, Eq)]
pub struct JoinQuestion {
    /// Its title.
    pub title: String,
    /// What happens.
    pub text: String,
    /// Every address that ends up in the chat.
    pub addresses: String,
    /// That one of them is blocked, and will not be.
    pub unblocks: Option<&'static str>,
}

/// The question about joining `other` to `person`, with the addresses the
/// user `blocked`.
#[must_use]
pub fn join_question(
    person: &PersonRowView,
    other: &PersonRowView,
    blocked: &[EmailAddress],
    s: &Strings,
) -> JoinQuestion {
    let is_blocked = |person: &PersonRowView| {
        let mut blocked = blocked.iter();
        blocked.any(|address| address.as_str() == person.address)
    };
    let addresses = [person.addresses(), other.addresses()].concat();
    JoinQuestion {
        title: (s.join_question)(&person.title, &other.title),
        text: (s.join_question_text)(&person.title),
        addresses: (s.join_addresses)(&addresses.join(", ")),
        unblocks: (is_blocked(person) != is_blocked(other)).then_some(s.join_unblocks),
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::testing::fixtures::addr;

    use super::*;
    use crate::i18n::EN;
    use crate::preview::fixtures::people_views;

    fn row(address: &str, title: &str, joined: &[&str]) -> PersonRowView {
        let joined = joined.iter().map(|&address| address.to_owned());
        PersonRowView::new(address.into(), Some(title.into()), joined.collect())
    }

    #[test]
    fn nobody_is_joined_with_themselves_or_with_the_user() {
        let people = people_views();
        let anna = listed_person(&people[0], &PeopleBook::default());
        let (all, more) = candidates(&people, &anna, &[], &PeopleBook::default());
        assert!(all.len() == people.len() - 1 && !more);
        assert!(all.iter().all(|other| other.address != anna.address));
        let own = people[1].contact.address.clone();
        let (others, _) = candidates(&people, &anna, &[own], &PeopleBook::default());
        assert_eq!(others.len(), people.len() - 2);
        let many = vec![people[1].clone(); SHOWN + 1];
        let (first, more) = candidates(&many, &anna, &[], &PeopleBook::default());
        assert!(first.len() == SHOWN && more);
    }

    #[test]
    fn the_question_names_every_address_and_an_ended_block() {
        let anna = row("anna@work.example", "Anna", &["anna@old.example"]);
        let home = row("anna@home.example", "Anna N.", &[]);
        let blocked = [addr("anna@home.example")];
        let asked = join_question(&anna, &home, &blocked, &EN);
        assert!(asked.title.contains("Anna") && asked.title.contains("Anna N."));
        for address in ["anna@work.example", "anna@old.example", "anna@home.example"] {
            assert!(asked.addresses.contains(address), "{address}");
        }
        assert_eq!(asked.unblocks, Some(EN.join_unblocks));
        let asked = join_question(&anna, &home, &[], &EN);
        assert_eq!(asked.unblocks, None);
    }
}
