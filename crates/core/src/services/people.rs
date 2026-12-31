//! The *People* tab: contacts, told apart from the programs that send
//! mail.

use std::collections::{HashMap, HashSet};

use crate::model::{Contact, Conversation, PeopleBook, holds};
use crate::ports::Store;
use crate::rules::addresses_of;
use crate::views::{ContactKind, PersonView};
use crate::{CoreResult, EmailAddress, Mailbox};

/// See [`Pulse::people`](crate::facade::Pulse::people). `book` names some of
/// them.
///
/// # Errors
///
/// `Storage` if the store cannot be read.
pub async fn people(
    store: &dyn Store,
    book: &PeopleBook,
    query: &str,
) -> CoreResult<Vec<PersonView>> {
    let joined = store.joined_addresses().await?;
    // All of them: one found by another address or name of theirs is not among
    // those the store finds.
    let contacts = store.contacts("", u32::MAX).await?;
    let found = contacts.iter().filter(|who| is_found(who, book, query));
    let found: HashSet<_> = found.map(|contact| contact.address.clone()).collect();
    let conversations = store.direct_conversations().await?;
    let mut by_peer: HashMap<&EmailAddress, Vec<&Conversation>> = HashMap::new();
    for conversation in &conversations {
        if let Some(peer) = conversation.key.peer() {
            by_peer.entry(peer).or_default().push(conversation);
        }
    }
    let people = contacts.into_iter().filter_map(|contact| {
        let addresses = addresses_of(&joined, &contact.address);
        // Any of their addresses, or the names it goes by, may match.
        if !addresses.iter().any(|address| found.contains(address)) {
            return None;
        }
        // None: only on an account that is being removed, or an address
        // joined to another.
        let with_them = by_peer.get(&contact.address)?;
        let service = with_them.iter().all(|chat| chat.is_with_a_service());
        Some(PersonView {
            kind: if service {
                ContactKind::Service
            } else {
                ContactKind::Person
            },
            last_message_at: with_them.iter().filter_map(|c| c.last_message_at).max(),
            joined: addresses.into_iter().skip(1).collect(),
            contact,
        })
    });
    let mut people: Vec<_> = people.collect();
    people.sort_by_cached_key(|person| {
        let name = book.name(&person.contact.address);
        let name = name.unwrap_or_else(|| person.contact.display_name());
        (name.to_lowercase(), person.contact.address.clone())
    });
    Ok(people)
}

/// See [`Pulse::contacts`](crate::facade::Pulse::contacts): at most `limit`
/// of them.
///
/// # Errors
///
/// `Storage` if the store cannot be read.
pub async fn contacts(
    store: &dyn Store,
    book: &PeopleBook,
    query: &str,
    limit: u32,
) -> CoreResult<Vec<Mailbox>> {
    let known = store.contacts("", u32::MAX).await?;
    let accounts = store.accounts().await?;
    let own = accounts.iter().flat_map(|account| account.own_addresses());
    let mut skipped: HashSet<EmailAddress> = own.collect();
    skipped.extend(known.iter().map(|contact| contact.address.clone()));
    let known = known.into_iter().filter(|who| is_found(who, book, query));
    let known = known.map(|contact| Mailbox::new(contact.address, contact.name));
    // Nobody from the book gets the name in it here: this one goes into mail.
    let others = book.named().filter(|(address, name)| {
        !skipped.contains(address) && (holds(address.as_str(), query) || holds(name, query))
    });
    let others = others.map(|(address, _)| Mailbox::new(address.clone(), None));
    let mut found: Vec<_> = known.chain(others).collect();
    found.sort_by_cached_key(|who| (book.display_name(who).to_lowercase(), who.address.clone()));
    found.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    Ok(found)
}

/// Whether `query` is in the address of `contact`, or in a name they have, in
/// mail or in the `book`.
fn is_found(contact: &Contact, book: &PeopleBook, query: &str) -> bool {
    let name = book.name(&contact.address);
    contact.matches(query) || name.is_some_and(|name| holds(name, query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timestamp;
    use crate::model::{BookPerson, Category};
    use crate::ports::{AccountRepo, ConversationRepo, JoinedAddressRepo, MessageRepo};
    use crate::testing::InMemoryStore;
    use crate::testing::fixtures::{OWNER, account, account_at, addr, batch, incoming, mailbox};

    async fn list(store: &InMemoryStore, query: &str) -> Vec<(String, ContactKind, Option<i64>)> {
        let people = people(store, &PeopleBook::default(), query).await.unwrap();
        people
            .into_iter()
            .map(|person| {
                let last = person.last_message_at.map(Timestamp::as_millis);
                (
                    person.contact.address.as_str().to_owned(),
                    person.kind,
                    last,
                )
            })
            .collect()
    }

    /// Newsletters come from services, everyone else is a person; a shop
    /// the user moved to Chats counts as one too.
    #[tokio::test]
    async fn programs_are_told_apart_from_people() {
        let store = InMemoryStore::new();
        let me = account();
        store.insert_account(&me).await.unwrap();
        let anna = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        let shop = incoming("s1@pulse.example", "no-reply@shop.example", &[OWNER], 2_000);
        let bank = incoming("b1@pulse.example", "no-reply@bank.example", &[OWNER], 3_000);
        store
            .ingest(&batch(&me, vec![anna, shop], None))
            .await
            .unwrap();
        let bank = store.ingest(&batch(&me, vec![bank], None)).await.unwrap();
        let moved = bank.conversations[0];
        store
            .set_category(moved, Some(Category::Chat))
            .await
            .unwrap();
        let empty = mailbox("lena@pulse.example", None);
        store
            .open_direct(me.id, &empty, Timestamp::from_millis(9))
            .await
            .unwrap();

        use ContactKind::{Person, Service};
        assert_eq!(
            list(&store, "").await,
            [
                ("anna@pulse.example".to_owned(), Person, Some(1_000)),
                ("lena@pulse.example".to_owned(), Person, None),
                ("no-reply@bank.example".to_owned(), Person, Some(3_000)),
                ("no-reply@shop.example".to_owned(), Service, Some(2_000)),
            ]
        );
        assert_eq!(list(&store, "SHOP").await.len(), 1);
    }

    /// One address on two accounts is one person, with the newest date;
    /// an account being removed does not count.
    #[tokio::test]
    async fn accounts_share_their_people() {
        let store = InMemoryStore::new();
        let (me, work) = (account(), account_at("work@pulse.example"));
        store.insert_account(&me).await.unwrap();
        store.insert_account(&work).await.unwrap();
        for (account, id, date) in [(&me, "a1", 1_000), (&work, "a2", 5_000)] {
            let id = format!("{id}@pulse.example");
            let to = account.address.as_str();
            let mail = incoming(&id, "anna@pulse.example", &[to], date);
            store
                .ingest(&batch(account, vec![mail], None))
                .await
                .unwrap();
        }
        let anna = |last| [("anna@pulse.example".to_owned(), ContactKind::Person, last)];
        assert_eq!(list(&store, "").await, anna(Some(5_000)));
        store.begin_account_deletion(work.id).await.unwrap();
        assert_eq!(list(&store, "").await, anna(Some(1_000)));
        store.begin_account_deletion(me.id).await.unwrap();
        assert_eq!(list(&store, "").await, []);
    }
    /// Joined addresses are one person, found by any of them.
    #[tokio::test]
    async fn joined_addresses_are_one_person() {
        let store = InMemoryStore::new();
        let me = account();
        store.insert_account(&me).await.unwrap();
        let work = incoming("w@work.example", "anna@work.example", &[OWNER], 1_000);
        let home = incoming("h@home.example", "novak@home.example", &[OWNER], 2_000);
        let ben = incoming("b@pulse.example", "ben@pulse.example", &[OWNER], 3_000);
        let mail = batch(&me, vec![work, home, ben], None);
        store.ingest(&mail).await.unwrap();
        let (work, home) = (addr("anna@work.example"), addr("novak@home.example"));
        store.join_addresses(&work, &home).await.unwrap();

        assert_eq!(list(&store, "").await.len(), 2);
        for query in ["anna", "novak"] {
            let found = people(&store, &PeopleBook::default(), query).await.unwrap();
            assert_eq!(found.len(), 1, "{query}");
            assert_eq!(found[0].contact.address, work);
            assert_eq!(found[0].joined, std::slice::from_ref(&home));
            assert_eq!(
                found[0].last_message_at,
                Some(Timestamp::from_millis(2_000))
            );
        }
        assert_eq!(list(&store, "nobody").await, []);
    }

    fn book(cards: &[(&str, &str)]) -> PeopleBook {
        let cards = cards.iter().map(|(name, address)| BookPerson {
            name: Some((*name).to_owned()),
            addresses: vec![addr(address)],
            photo: None,
        });
        PeopleBook::new(cards.collect())
    }

    /// Anna and Zoe wrote; the address book calls Zoe "Aunt" and knows Karl,
    /// who never wrote, and the user.
    async fn with_a_book() -> (InMemoryStore, PeopleBook) {
        let store = InMemoryStore::new();
        let me = account();
        store.insert_account(&me).await.unwrap();
        let named = |id, address, name| {
            let mut message = incoming(id, address, &[OWNER], 1_000);
            message.from = mailbox(address, Some(name));
            message
        };
        let mail = vec![
            named("1@x.example", "anna@pulse.example", "Bella"),
            named("2@x.example", "zoe@pulse.example", "Zoe"),
        ];
        store.ingest(&batch(&me, mail, None)).await.unwrap();
        let book = book(&[
            ("Aunt", "zoe@pulse.example"),
            ("Karl", "karl@pulse.example"),
            ("Me", OWNER),
        ]);
        (store, book)
    }

    #[tokio::test]
    async fn people_are_found_and_sorted_by_the_name_in_the_address_book() {
        let (store, book) = with_a_book().await;
        let found = async |query| {
            let people = people(&store, &book, query).await.unwrap();
            let addresses = people
                .into_iter()
                .map(|who| who.contact.address.to_string());
            addresses.collect::<Vec<_>>()
        };
        // By "Aunt" and "Bella"; Karl never wrote.
        assert_eq!(found("").await, ["zoe@pulse.example", "anna@pulse.example"]);
        assert_eq!(found("aunt").await, ["zoe@pulse.example"]);
        assert_eq!(found("zoe").await, ["zoe@pulse.example"], "in mail");
        assert!(found("karl").await.is_empty());
    }

    /// The name goes with the first message, so it must not be the private one.
    #[tokio::test]
    async fn a_chat_can_start_with_somebody_from_the_book_without_their_name() {
        let (store, book) = with_a_book().await;
        let found = async |query, limit| {
            let people = contacts(&store, &book, query, limit).await.unwrap();
            let people = people
                .into_iter()
                .map(|who| (who.address.to_string(), who.name));
            people.collect::<Vec<_>>()
        };
        let zoe = ("zoe@pulse.example".to_owned(), Some("Zoe".to_owned()));
        let anna = ("anna@pulse.example".to_owned(), Some("Bella".to_owned()));
        let karl = ("karl@pulse.example".to_owned(), None);
        assert_eq!(found("", 9).await, [zoe.clone(), anna, karl.clone()]);
        assert_eq!(found("KARL", 9).await, [karl]);
        assert_eq!(found("", 1).await, [zoe]);
    }
}
