//! Who is one person, by the addresses the user joined (ADR 0036). Every
//! function takes the whole list, which is short: it is made by hand.

use crate::EmailAddress;
use crate::model::{Direction, JoinedAddress, Message};

/// The address the chats of the person with `address` are kept under: itself
/// if it is not joined to another.
#[must_use]
pub fn main_address<'a>(
    joined: &'a [JoinedAddress],
    address: &'a EmailAddress,
) -> &'a EmailAddress {
    let mut joined = joined.iter();
    let found = joined.find(|entry| entry.address == *address);
    found.map_or(address, |entry| &entry.main)
}

/// The other addresses of the person whose [`main_address`] is `main`, in the
/// order they were joined.
#[must_use]
pub fn joined_to(joined: &[JoinedAddress], main: &EmailAddress) -> Vec<EmailAddress> {
    let theirs = joined.iter().filter(|entry| entry.main == *main);
    theirs.map(|entry| entry.address.clone()).collect()
}

/// Every address of the person with `address`, the main one first.
#[must_use]
pub fn addresses_of(joined: &[JoinedAddress], address: &EmailAddress) -> Vec<EmailAddress> {
    let main = main_address(joined, address);
    let mut all = vec![main.clone()];
    all.extend(joined_to(joined, main));
    all
}

/// `joined` once the person with `other` is the one with `address`, under
/// whose main address all of them go.
#[must_use]
pub fn join_addresses(
    mut joined: Vec<JoinedAddress>,
    address: &EmailAddress,
    other: &EmailAddress,
) -> Vec<JoinedAddress> {
    let main = main_address(&joined, address).clone();
    let theirs = addresses_of(&joined, other);
    if theirs.contains(&main) {
        return joined;
    }
    joined.retain(|entry| !theirs.contains(&entry.address));
    joined.extend(theirs.into_iter().map(|address| JoinedAddress {
        address,
        main: main.clone(),
    }));
    joined
}

/// `joined` once `address` is a person of its own. If it was the main one, the
/// others go under the first of them.
#[must_use]
pub fn separate_address(
    mut joined: Vec<JoinedAddress>,
    address: &EmailAddress,
) -> Vec<JoinedAddress> {
    joined.retain(|entry| entry.address != *address);
    if let Some(next) = joined_to(&joined, address).into_iter().next() {
        joined.retain(|entry| entry.address != next);
        for entry in joined.iter_mut().filter(|entry| entry.main == *address) {
            entry.main = next.clone();
        }
    }
    joined
}

/// Which address of a `person` `message`, in the chat with them, is from or
/// went to. `None` if it names none of them.
#[must_use]
pub fn correspondent<'a>(
    message: &Message,
    person: &'a [EmailAddress],
) -> Option<&'a EmailAddress> {
    let theirs = |address: &EmailAddress| person.iter().find(|known| *known == address);
    match message.direction {
        Direction::Incoming => theirs(&message.from.address),
        Direction::Outgoing => {
            let mut named = message.to.iter().chain(&message.cc);
            named.find_map(|mailbox| theirs(&mailbox.address))
        }
    }
}

/// Which address of a `person` a message to them goes to: the one the user
/// `chose`, else the one the conversation goes on with, else the main one.
/// `answered` is the message it answers, or the newest one of the chat.
///
/// A chosen address that is not the person's any more counts as none. `None`
/// only for nobody.
#[must_use]
pub fn receiver(
    person: &[EmailAddress],
    answered: Option<&Message>,
    chosen: Option<&EmailAddress>,
) -> Option<EmailAddress> {
    chosen
        .filter(|address| person.contains(address))
        .or_else(|| answered.and_then(|message| correspondent(message, person)))
        .or(person.first())
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FiledMessage;
    use crate::testing::fixtures::{OWNER, addr, incoming};
    use crate::{AccountId, ConversationId};

    const WORK: &str = "anna@work.example";
    const HOME: &str = "anna@home.example";
    const OLD: &str = "anna@old.example";
    const BEN: &str = "ben@pulse.example";

    fn entry(address: &str, main: &str) -> JoinedAddress {
        JoinedAddress {
            address: addr(address),
            main: addr(main),
        }
    }

    fn message(from: &str, to: &[&str]) -> Message {
        let message = incoming("m@pulse.example", from, to, 1);
        let filed = FiledMessage::new(&[addr(OWNER)], message);
        Message::from_filed(&filed, AccountId::new(), ConversationId::new())
    }

    #[test]
    fn a_person_is_known_by_any_of_their_addresses() {
        let joined = [entry(HOME, WORK), entry(OLD, WORK)];
        for address in [WORK, HOME, OLD] {
            assert_eq!(*main_address(&joined, &addr(address)), addr(WORK));
            let all = addresses_of(&joined, &addr(address));
            assert_eq!(all, [addr(WORK), addr(HOME), addr(OLD)]);
        }
        assert_eq!(addresses_of(&joined, &addr(BEN)), [addr(BEN)]);
    }

    /// Whichever addresses the two are named by, nobody is left behind.
    #[test]
    fn joining_brings_every_address_along() {
        let two = vec![entry(HOME, WORK), entry(OLD, BEN)];
        let joined = join_addresses(two, &addr(HOME), &addr(OLD));
        assert_eq!(
            joined,
            [entry(HOME, WORK), entry(BEN, WORK), entry(OLD, WORK)]
        );
        let again = join_addresses(joined.clone(), &addr(OLD), &addr(HOME));
        assert_eq!(again, joined, "they are one person already");
        assert_eq!(join_addresses(Vec::new(), &addr(BEN), &addr(BEN)), []);
    }

    #[test]
    fn separating_leaves_the_others_together() {
        let three = vec![entry(HOME, WORK), entry(OLD, WORK)];
        let without_home = separate_address(three.clone(), &addr(HOME));
        assert_eq!(without_home, [entry(OLD, WORK)]);
        let without_main = separate_address(three.clone(), &addr(WORK));
        assert_eq!(without_main, [entry(OLD, HOME)]);
        assert_eq!(separate_address(without_main, &addr(HOME)), []);
        assert_eq!(separate_address(three.clone(), &addr(BEN)), three);
    }

    #[test]
    fn an_answer_goes_to_the_address_that_wrote() {
        let person = [addr(WORK), addr(HOME)];
        let to = |answered: Option<&Message>, chosen: Option<&str>| {
            receiver(&person, answered, chosen.map(addr).as_ref()).unwrap()
        };
        let received = message(HOME, &[OWNER]);
        let sent = message(OWNER, &[HOME]);
        assert_eq!(to(Some(&received), None), addr(HOME));
        assert_eq!(to(Some(&sent), None), addr(HOME));
        assert_eq!(to(Some(&received), Some(WORK)), addr(WORK));
        assert_eq!(to(Some(&received), Some(BEN)), addr(HOME));
        assert_eq!(to(None, None), addr(WORK));
        assert_eq!(receiver(&[], None, None), None);
    }
}
