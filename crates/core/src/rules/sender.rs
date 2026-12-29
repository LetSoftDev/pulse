//! Which of the user's addresses a message goes out from (ADR 0031).

use crate::EmailAddress;
use crate::model::{Account, Message};

/// The address a message of `account` goes out from: the one the user
/// `chose`, else the one the conversation goes on with, else the main one.
/// `answered` is the message it answers or forwards, or the newest one of
/// the conversation: people get the answer from the address they wrote to,
/// and a message of the user's is followed by one from the same address.
///
/// A chosen address that is not the user's any more counts as none.
#[must_use]
pub fn sender(
    account: &Account,
    answered: Option<&Message>,
    chosen: Option<&EmailAddress>,
) -> EmailAddress {
    let used = answered.and_then(|message| {
        let named = std::iter::once(&message.from)
            .chain(&message.to)
            .chain(&message.cc);
        named
            .map(|mailbox| &mailbox.address)
            .find(|address| account.is_own(address))
    });
    chosen
        .filter(|address| account.is_own(address))
        .or(used)
        .unwrap_or(&account.address)
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConversationId;
    use crate::model::FiledMessage;
    use crate::testing::fixtures::{OWNER, account, addr, incoming};

    const WORK: &str = "work@pulse.example";
    const SHOP: &str = "shop@pulse.example";
    const ANNA: &str = "anna@pulse.example";

    fn mailbox() -> Account {
        Account {
            aliases: vec![addr(WORK), addr(SHOP)],
            ..account()
        }
    }

    fn message(from: &str, to: &[&str]) -> Message {
        let account = mailbox();
        let message = incoming("m@pulse.example", from, to, 1);
        let filed = FiledMessage::new(&account.own_addresses(), message);
        Message::from_filed(&filed, account.id, ConversationId::new())
    }

    fn sent_from(answered: Option<&Message>, chosen: Option<&str>) -> String {
        let chosen = chosen.map(addr);
        let from = sender(&mailbox(), answered, chosen.as_ref());
        from.as_str().to_owned()
    }

    #[test]
    fn an_answer_goes_from_the_address_that_was_written_to() {
        let received = message(ANNA, &["ben@pulse.example", SHOP, WORK]);
        assert_eq!(sent_from(Some(&received), None), SHOP);
        let sent = message(WORK, &[ANNA, SHOP]);
        assert_eq!(sent_from(Some(&sent), None), WORK);
    }

    #[test]
    fn without_a_hint_it_goes_from_the_main_address() {
        assert_eq!(sent_from(None, None), OWNER);
        let hidden_copy = message(ANNA, &["list@pulse.example"]);
        assert_eq!(sent_from(Some(&hidden_copy), None), OWNER);
    }

    #[test]
    fn the_users_choice_wins_while_the_address_is_theirs() {
        let received = message(ANNA, &[SHOP]);
        assert_eq!(sent_from(Some(&received), Some(WORK)), WORK);
        assert_eq!(sent_from(Some(&received), Some("old@pulse.example")), SHOP);
    }
}
