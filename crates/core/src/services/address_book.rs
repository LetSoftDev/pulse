//! The names and photos of the user's address book, while they want them
//! (ADR 0037). They stay in memory: turning them off leaves nothing behind.

use std::collections::HashSet;
use std::sync::{Arc, PoisonError, RwLock};

use tokio::sync::Mutex;

use crate::CoreResult;
use crate::events::{CoreEvent, EventBus};
use crate::model::{BookAccess, PeopleBook};
use crate::ports::{AddressBook, Store};
use crate::rules::addresses_of;

/// Holds what was read last. One for the facade and the sync workers, whose
/// notices name people too.
pub struct AddressBookService {
    system: Arc<dyn AddressBook>,
    store: Arc<dyn Store>,
    events: EventBus,
    /// What the system gave, by the addresses on the cards. Not held while the
    /// system is asked.
    cards: Mutex<PeopleBook>,
    /// The same with the joined addresses: what is given out.
    book: RwLock<Arc<PeopleBook>>,
    /// Held while the book is read, so an older answer never comes last.
    reading: Mutex<()>,
}

impl AddressBookService {
    /// An empty book, until [`read`](Self::read) fills it.
    #[must_use]
    pub fn new(system: Arc<dyn AddressBook>, store: Arc<dyn Store>, events: EventBus) -> Self {
        Self {
            system,
            store,
            events,
            cards: Mutex::default(),
            book: RwLock::default(),
            reading: Mutex::new(()),
        }
    }

    /// What was read last.
    #[must_use]
    pub fn book(&self) -> Arc<PeopleBook> {
        let book = self.book.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&book)
    }

    /// Reads the book again if the user wants it, else forgets it; says
    /// [`CoreEvent::AddressBookChanged`] if that made a difference. The system
    /// may ask the user first.
    ///
    /// # Errors
    ///
    /// `Storage` if the book or the settings cannot be read; what was read
    /// last stays.
    pub async fn read(&self) -> CoreResult<BookAccess> {
        if !self.is_wanted().await? {
            // At once, not after a read that is under way.
            self.replace(PeopleBook::default()).await?;
        }
        let _reading = self.reading.lock().await;
        if !self.is_wanted().await? {
            self.replace(PeopleBook::default()).await?;
            return Ok(BookAccess::Off);
        }
        let people = self.system.people().await?;
        // The user may have thought about it for long.
        if !self.is_wanted().await? {
            self.replace(PeopleBook::default()).await?;
            return Ok(BookAccess::Off);
        }
        let access = match people {
            Some(_) => BookAccess::Shown,
            None => BookAccess::Refused,
        };
        self.replace(PeopleBook::new(people.unwrap_or_default()))
            .await?;
        Ok(access)
    }

    /// The user joined or separated addresses (ADR 0036): those of one person
    /// share what the book says. Does not read the book again.
    ///
    /// # Errors
    ///
    /// `Storage` if the store cannot be read.
    pub async fn follow_joins(&self) -> CoreResult<()> {
        let cards = self.cards.lock().await;
        self.show(&cards).await
    }

    async fn is_wanted(&self) -> CoreResult<bool> {
        Ok(self.store.settings().await?.show_contacts)
    }

    async fn replace(&self, new: PeopleBook) -> CoreResult<()> {
        let mut cards = self.cards.lock().await;
        *cards = new;
        self.show(&cards).await
    }

    /// Gives out `cards`, with the joined addresses.
    async fn show(&self, cards: &PeopleBook) -> CoreResult<()> {
        let mut new = cards.clone();
        // Forgetting the book needs nothing that could fail.
        if !new.is_empty() {
            let joined = self.store.joined_addresses().await?;
            let mains: HashSet<_> = joined.iter().map(|one| &one.main).collect();
            for main in mains {
                new.join(&addresses_of(&joined, main));
            }
        }
        {
            let mut book = self.book.write().unwrap_or_else(PoisonError::into_inner);
            if **book == new {
                return Ok(());
            }
            *book = Arc::new(new);
        }
        self.events.publish(CoreEvent::AddressBookChanged);
        Ok(())
    }
}

#[cfg(test)]
#[path = "address_book_tests.rs"]
mod tests;
