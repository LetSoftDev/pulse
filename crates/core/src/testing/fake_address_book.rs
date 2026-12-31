//! An [`AddressBook`] with the cards a test puts in.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::events::EventBus;
use crate::model::{BookPerson, BookPhoto};
use crate::ports::{AddressBook, Store};
use crate::services::AddressBookService;
use crate::testing::fixtures::addr;
use crate::{CoreError, CoreResult};

/// For what needs an address book and has nothing to do with one.
#[must_use]
pub fn no_address_book(store: Arc<dyn Store>) -> Arc<AddressBookService> {
    let system = Arc::new(FakeAddressBook::new());
    Arc::new(AddressBookService::new(system, store, EventBus::default()))
}

/// Empty and allowed to be read, until told otherwise.
#[derive(Debug, Default)]
pub struct FakeAddressBook {
    state: Mutex<State>,
    released: Notify,
}

#[derive(Debug, Default)]
struct State {
    people: Vec<BookPerson>,
    reads: u32,
    refused: bool,
    held: bool,
    fail_next: Option<CoreError>,
}

impl FakeAddressBook {
    /// An empty book.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a card without a photo.
    pub fn add(&self, name: &str, addresses: &[&str]) {
        self.add_card(name, addresses, None);
    }

    /// Adds a card with a photo: any bytes that start as a JPEG.
    pub fn add_with_photo(&self, name: &str, addresses: &[&str]) {
        let photo = BookPhoto::new(b"\xff\xd8\xff\xe0 a face".to_vec());
        self.add_card(name, addresses, photo);
    }

    fn add_card(&self, name: &str, addresses: &[&str], photo: Option<BookPhoto>) {
        self.state().people.push(BookPerson {
            name: Some(name.to_owned()),
            addresses: addresses.iter().map(|address| addr(address)).collect(),
            photo,
        });
    }

    /// Whether the user lets nobody read it.
    pub fn refuse(&self, refused: bool) {
        self.state().refused = refused;
    }

    /// The next read fails with `error`.
    pub fn fail_next(&self, error: CoreError) {
        self.state().fail_next = Some(error);
    }

    /// While `held`, a read waits: the system asks the user.
    pub fn hold(&self, held: bool) {
        self.state().held = held;
        self.released.notify_waiters();
    }

    /// How many times it was read.
    #[must_use]
    pub fn reads(&self) -> u32 {
        self.state().reads
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl AddressBook for FakeAddressBook {
    async fn people(&self) -> CoreResult<Option<Vec<BookPerson>>> {
        self.state().reads += 1;
        loop {
            // Created before the check, so a release in between is seen.
            let released = self.released.notified();
            if !self.state().held {
                break;
            }
            released.await;
        }
        let mut state = self.state();
        if let Some(error) = state.fail_next.take() {
            return Err(error);
        }
        Ok((!state.refused).then(|| state.people.clone()))
    }
}
