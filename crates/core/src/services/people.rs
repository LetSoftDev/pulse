//! The *People* tab: contacts, told apart from the programs that send
//! mail.

use std::collections::HashMap;

use crate::model::Conversation;
use crate::ports::Store;
use crate::views::{ContactKind, PersonView};
use crate::{CoreResult, EmailAddress};

/// See [`Pulse::people`](crate::facade::Pulse::people).
///
/// # Errors
///
/// `Storage` if the store cannot be read.
pub async fn people(store: &dyn Store, query: &str) -> CoreResult<Vec<PersonView>> {
    let contacts = store.contacts(query, u32::MAX).await?;
    let conversations = store.direct_conversations().await?;
    let mut by_peer: HashMap<&EmailAddress, Vec<&Conversation>> = HashMap::new();
    for conversation in &conversations {
        if let Some(peer) = conversation.key.peer() {
            by_peer.entry(peer).or_default().push(conversation);
        }
    }
    Ok(contacts
        .into_iter()
        .filter_map(|contact| {
            // None: only on an account that is being removed.
            let with_them = by_peer.get(&contact.address)?;
            let service = with_them.iter().all(|chat| chat.is_with_a_service());
            Some(PersonView {
                kind: if service {
                    ContactKind::Service
                } else {
                    ContactKind::Person
                },
                last_message_at: with_them.iter().filter_map(|c| c.last_message_at).max(),
                contact,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timestamp;
    use crate::model::Category;
    use crate::ports::{AccountRepo, ConversationRepo, MessageRepo};
    use crate::testing::InMemoryStore;
    use crate::testing::fixtures::{OWNER, account, account_at, batch, incoming, mailbox};

    async fn list(store: &InMemoryStore, query: &str) -> Vec<(String, ContactKind, Option<i64>)> {
        let people = people(store, query).await.unwrap();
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
}
