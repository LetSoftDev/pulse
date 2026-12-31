//! The names of the user's address book over a conversation (ADR 0037).

use pulse_core::model::PeopleBook;
use pulse_core::views::MessageView;

use crate::i18n::Strings;
use crate::view::timeline::{TimelineItem, quote, quoted};

/// Puts the names of `book` on the authors and the quotes of `messages` in
/// `items`. The address of an author stays.
pub fn fill(items: &mut [TimelineItem], messages: &[MessageView], book: &PeopleBook, s: &Strings) {
    if book.is_empty() {
        return;
    }
    for item in items {
        let TimelineItem::Message(bubble) = item else {
            continue;
        };
        let shown = messages.iter().find(|view| view.message.id == bubble.id);
        let Some(view) = shown else {
            continue;
        };
        if let Some(author) = &mut bubble.author
            && let Some(name) = book.name(&view.message.from.address)
        {
            author.name = Some(name.to_owned());
        }
        if let Some(parent) = quoted(view, messages) {
            bubble.quote = Some(quote(parent, book, s));
        }
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::Mailbox;

    use super::*;
    use crate::i18n::EN;
    use crate::preview::address_book::book;
    use crate::preview::fixtures::{NOW, address, at, message, zone};
    use crate::view::{authors, timeline};

    #[test]
    fn authors_and_quotes_have_the_names_of_the_address_book() {
        let from = |header, email, name: &str| {
            let mut view = message(header, "Hi", at(0, 9, 0), false);
            view.message.from = Mailbox::new(address(email), Some(name.to_owned()));
            view
        };
        let anna = from("1@pulse.example", "anna@pulse.example", "A. Weber");
        let mut ben = from("2@pulse.example", "ben@pulse.example", "Ben");
        ben.message.in_reply_to = Some(anna.message.message_id_header.clone());
        let messages = [anna, ben];
        let shown = |book: &PeopleBook| {
            let mut items = timeline::build(&messages, None, NOW, &zone(), &EN);
            authors::fill(&mut items, &messages, &[]);
            fill(&mut items, &messages, book, &EN);
            let bubbles = items.into_iter().filter_map(|item| match item {
                TimelineItem::Message(bubble) => Some(bubble),
                _ => None,
            });
            let names = bubbles.map(|bubble| {
                let author = bubble.author.map(|author| (author.name, author.address));
                (author, bubble.quote.map(|quote| quote.author))
            });
            names.collect::<Vec<_>>()
        };
        let author = |name: &str, address: &str| Some((Some(name.into()), address.into()));
        let ben = author("Ben", "ben@pulse.example");
        let mum = author("Mum", "anna@pulse.example");
        assert!(shown(&book()) == [(mum, None), (ben.clone(), Some("Mum".into()))]);
        let anna = author("A. Weber", "anna@pulse.example");
        let in_mail = [(anna, None), (ben, Some("A. Weber".into()))];
        assert!(shown(&PeopleBook::default()) == in_mail);
    }
}
