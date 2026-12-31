//! Whether somebody who writes from a new address goes by the name of a person
//! the user knows (ADR 0039): the sender chooses the name, so it proves
//! nothing, and people read it before the address.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::EmailAddress;
use crate::model::{Account, Conversation, PeopleBook};
use crate::rules::fold_accents;

/// The people the user knows, by name. Holds names and addresses, so it has no
/// `Debug`.
pub struct KnownPeople {
    /// Addresses that are not new.
    addresses: HashSet<EmailAddress>,
    /// Whom each name belongs to, by [`name_key`].
    names: HashMap<String, EmailAddress>,
}

impl KnownPeople {
    /// Those the user has written to in the direct `conversations`, and those
    /// in the address `book`. The `confirmed` addresses are not new either, but
    /// give nobody a name. The user of the `accounts` is known, but their own
    /// name is not looked for: people write to themselves from many places.
    #[must_use]
    pub fn new(
        mut conversations: Vec<Conversation>,
        book: &PeopleBook,
        confirmed: Vec<EmailAddress>,
        accounts: &[Account],
    ) -> Self {
        conversations.retain(|chat| chat.stats.user_sent);
        // Of two people with one name, the one the user talked to last.
        conversations.sort_by_key(|chat| Reverse(chat.last_message_at));
        let own: HashSet<_> = accounts.iter().flat_map(Account::own_addresses).collect();
        let own_names = accounts
            .iter()
            .filter_map(|a| name_key(a.display_name.as_deref()?));
        let mut own_names: HashSet<_> = own_names.collect();
        let mut addresses: HashSet<_> = confirmed.into_iter().collect();
        let mut names = HashMap::new();
        let mut name = |address: &EmailAddress, name: &str| {
            let Some(key) = name_key(name) else { return };
            if own.contains(address) {
                own_names.insert(key);
            } else {
                names.entry(key).or_insert_with(|| address.clone());
            }
        };
        for chat in &conversations {
            if let Some(peer) = chat.key.peer() {
                addresses.insert(peer.clone());
                name(peer, chat.title.as_deref().unwrap_or_default());
            }
        }
        let mut in_book: Vec<_> = book.named().collect();
        in_book.sort_unstable();
        for (address, book_name) in in_book {
            addresses.insert(address.clone());
            name(address, book_name);
        }
        names.retain(|name, _| !own_names.contains(name));
        addresses.extend(own);
        Self { addresses, names }
    }

    /// Whose name somebody goes by who writes from `address` and calls
    /// themselves `name`: the address under which the user knows that person.
    /// `None` if `address` is not new, or nobody known has the name.
    ///
    /// A single word is no name here: there are many Annas.
    #[must_use]
    pub fn namesake(&self, address: &EmailAddress, name: &str) -> Option<&EmailAddress> {
        if self.addresses.contains(address) {
            return None;
        }
        self.names.get(&name_key(name)?)
    }
}

/// `name` in a form that is the same however its words are ordered, accented,
/// written in capitals or set apart. `None` for fewer than two words, and for an
/// address, which stands for the name of a person who has none.
fn name_key(name: &str) -> Option<String> {
    if name.contains('@') {
        return None;
    }
    let folded: String = fold_accents(name)
        .chars()
        .filter(|c| !is_unseen(*c))
        .collect();
    // "Anne-Marie" is one word here, though it has two parts.
    let is_word = |word: &&str| word.contains(char::is_alphanumeric);
    if folded.split_whitespace().filter(is_word).count() < 2 {
        return None;
    }
    let parts = folded.split(|c: char| !c.is_alphanumeric());
    let mut parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.sort_unstable();
    Some(parts.join(" "))
}

/// Whether `c` takes no room, so that a name with it looks like one without:
/// the soft hyphen, zero-width spaces and joiners, variation selectors.
const fn is_unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BookPerson, ConversationKey, Direction, MessageKind};
    use crate::testing::fixtures::{account_at, addr};
    use crate::{AccountId, Timestamp};

    const ANNA: &str = "anna@work.example";
    const STRANGER: &str = "x@other.example";

    /// A chat with `peer`, called `name`; `sent` if the user wrote in it.
    fn chat(peer: &str, name: &str, sent: bool, at: i64) -> Conversation {
        let key = ConversationKey::Direct { peer: addr(peer) };
        let now = Timestamp::from_millis(at);
        let mut chat = Conversation::new(AccountId::new(), key, Some(name.into()), now);
        let direction = if sent {
            Direction::Outgoing
        } else {
            Direction::Incoming
        };
        chat.record_message(direction, MessageKind::Direct, true, now);
        chat
    }

    fn known(chats: Vec<Conversation>) -> KnownPeople {
        KnownPeople::new(chats, &PeopleBook::default(), Vec::new(), &[])
    }

    fn book(cards: &[(&str, &str)]) -> PeopleBook {
        let cards = cards.iter().map(|(name, address)| BookPerson {
            name: Some((*name).to_owned()),
            addresses: vec![addr(address)],
            photo: None,
        });
        PeopleBook::new(cards.collect())
    }

    #[test]
    fn a_new_address_with_the_name_of_somebody_the_user_wrote_to_is_noticed() {
        let known = known(vec![chat(ANNA, "Anna Novák", true, 1)]);
        let stranger = addr(STRANGER);
        for name in [
            "Anna Novák",
            "ANNA  NOVÁK",
            "Novák, Anna",
            "«anna novák»",
            "Anna Novak",
            "Anna Nova\u{301}k",
            "An\u{ad}na No\u{200b}vák",
        ] {
            assert_eq!(known.namesake(&stranger, name), Some(&addr(ANNA)), "{name}");
        }
        for name in ["Anna", "Anna B. Novák", "Anya Novák", "", ANNA] {
            assert_eq!(known.namesake(&stranger, name), None, "{name}");
        }
        assert_eq!(known.namesake(&addr(ANNA), "Anna Novák"), None);
    }

    #[test]
    fn russian_names_are_compared_like_in_search() {
        let known = known(vec![chat(ANNA, "Алёна Королёва", true, 1)]);
        let found = known.namesake(&addr(STRANGER), "АЛЕНА КОРОЛЕВА");
        assert_eq!(found, Some(&addr(ANNA)));
    }

    /// Mail somebody sent does not make them known, or the first forged letter
    /// would vouch for the second.
    #[test]
    fn those_who_only_wrote_to_the_user_are_not_known() {
        let known = known(vec![chat(ANNA, "Anna Novak", false, 1)]);
        assert_eq!(known.namesake(&addr(STRANGER), "Anna Novak"), None);
        // Two people the user answered may share a name.
        let both = vec![
            chat(ANNA, "Anna Novak", true, 1),
            chat(STRANGER, "Anna Novak", true, 2),
        ];
        let known = self::known(both);
        assert_eq!(known.namesake(&addr(STRANGER), "Anna Novak"), None);
        let third = known.namesake(&addr("y@third.example"), "Anna Novak");
        assert_eq!(third, Some(&addr(STRANGER)), "the last one written to");
    }

    #[test]
    fn a_name_of_one_word_is_not_compared() {
        for name in ["Anna", "Anne-Marie", "O’Brien", "Anna !", "Анна"] {
            let known = known(vec![chat(ANNA, name, true, 1)]);
            assert_eq!(known.namesake(&addr(STRANGER), name), None, "{name}");
        }
        let known = known(vec![chat(ANNA, "Anne-Marie Novak", true, 1)]);
        let found = known.namesake(&addr(STRANGER), "Anne Marie Novak");
        assert_eq!(found, Some(&addr(ANNA)));
    }

    #[test]
    fn a_person_without_a_name_gives_none() {
        let known = known(vec![chat(ANNA, ANNA, true, 1)]);
        let name = "anna work example";
        assert_eq!(known.namesake(&addr(STRANGER), name), None);
    }

    #[test]
    fn the_address_book_knows_people_too() {
        let book = book(&[("Anna Novak", ANNA)]);
        let own = [account_at("me@pulse.example")];
        let known = KnownPeople::new(Vec::new(), &book, vec![addr("ok@pulse.example")], &own);
        let found = |address: &str, name| known.namesake(&addr(address), name).cloned();
        assert_eq!(found(STRANGER, "Anna Novak"), Some(addr(ANNA)));
        assert_eq!(found(ANNA, "Anna Novak"), None, "in the book");
        assert_eq!(found("ok@pulse.example", "Anna Novak"), None, "confirmed");
        assert_eq!(found("me@pulse.example", "Anna Novak"), None);
    }

    /// Also when they have an address that Pulse does not know as theirs.
    #[test]
    fn the_users_own_name_warns_of_nobody() {
        let mut own = account_at("me@pulse.example");
        let old = [
            ("Me Myself", "me@pulse.example"),
            ("Me Myself", "me@old.example"),
        ];
        let none = PeopleBook::default();
        let found = |chats, book: &PeopleBook, own: &Account| {
            let known = KnownPeople::new(chats, book, Vec::new(), std::slice::from_ref(own));
            known.namesake(&addr(STRANGER), "Me Myself").cloned()
        };
        assert_eq!(found(Vec::new(), &book(&old), &own), None);
        let old = || vec![chat("me@old.example", "Me Myself", true, 1)];
        assert_eq!(found(old(), &none, &own), Some(addr("me@old.example")));
        own.display_name = Some("Me Myself".to_owned());
        assert_eq!(found(old(), &none, &own), None);
    }
}
