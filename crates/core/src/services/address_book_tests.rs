use super::*;
use crate::CoreError;
use crate::model::Settings;
use crate::ports::SettingsRepo;
use crate::testing::fixtures::addr;
use crate::testing::{FakeAddressBook, InMemoryStore};

struct World {
    system: Arc<FakeAddressBook>,
    store: Arc<InMemoryStore>,
    events: EventBus,
    service: Arc<AddressBookService>,
}

impl World {
    async fn new(wanted: bool) -> Self {
        let (system, store) = (
            Arc::new(FakeAddressBook::new()),
            Arc::new(InMemoryStore::new()),
        );
        let events = EventBus::default();
        system.add("Anna", &["anna@pulse.example"]);
        let service = AddressBookService::new(system.clone(), store.clone(), events.clone());
        let world = Self {
            system,
            store,
            events,
            service: Arc::new(service),
        };
        world.want(wanted).await;
        world
    }

    async fn want(&self, show_contacts: bool) {
        let settings = Settings {
            show_contacts,
            ..Settings::default()
        };
        self.store.save_settings(&settings).await.unwrap();
    }

    fn anna(&self) -> Option<String> {
        let book = self.service.book();
        book.name(&addr("anna@pulse.example")).map(str::to_owned)
    }
}

/// Asking for the book may make macOS ask the user.
#[tokio::test]
async fn the_book_is_not_touched_until_the_user_wants_it() {
    let world = World::new(false).await;
    assert_eq!(world.service.read().await.unwrap(), BookAccess::Off);
    assert_eq!((world.system.reads(), world.anna()), (0, None));
}

#[tokio::test]
async fn it_is_shown_and_forgotten_as_the_user_says() {
    let world = World::new(true).await;
    let mut events = world.events.subscribe();
    assert_eq!(world.service.read().await.unwrap(), BookAccess::Shown);
    assert_eq!(world.anna().as_deref(), Some("Anna"));
    assert_eq!(events.try_recv(), Some(CoreEvent::AddressBookChanged));
    // Nothing new: nothing to draw again.
    world.service.read().await.unwrap();
    assert_eq!(events.try_recv(), None);

    world.want(false).await;
    assert_eq!(world.service.read().await.unwrap(), BookAccess::Off);
    assert_eq!(world.anna(), None);
    assert_eq!(events.try_recv(), Some(CoreEvent::AddressBookChanged));
}

#[tokio::test]
async fn a_refusal_empties_it_and_an_error_does_not() {
    let world = World::new(true).await;
    world.service.read().await.unwrap();
    world
        .system
        .fail_next(CoreError::Storage("the book is busy".into()));
    assert!(world.service.read().await.is_err());
    assert_eq!(world.anna().as_deref(), Some("Anna"));
    world.system.refuse(true);
    assert_eq!(world.service.read().await.unwrap(), BookAccess::Refused);
    assert_eq!(world.anna(), None);
}

/// macOS asks, the user turns the switch off again and only then answers.
#[tokio::test]
async fn turning_it_off_while_the_system_asks_counts() {
    let world = World::new(true).await;
    world.system.hold(true);
    let service = world.service.clone();
    let reading = tokio::spawn(async move { service.read().await });
    while world.system.reads() == 0 {
        tokio::task::yield_now().await;
    }
    world.want(false).await;
    world.system.hold(false);
    assert_eq!(reading.await.unwrap().unwrap(), BookAccess::Off);
    assert_eq!(world.anna(), None);
}

/// And again once that read is over.
#[tokio::test]
async fn turning_it_off_does_not_wait_for_a_read() {
    let world = World::new(true).await;
    world.service.read().await.unwrap();
    world.system.hold(true);
    let (reader, switch) = (world.service.clone(), world.service.clone());
    let reading = tokio::spawn(async move { reader.read().await });
    while world.system.reads() < 2 {
        tokio::task::yield_now().await;
    }
    world.want(false).await;
    let off = tokio::spawn(async move { switch.read().await });
    while world.anna().is_some() {
        assert!(!off.is_finished() && !reading.is_finished());
        tokio::task::yield_now().await;
    }
    world.system.hold(false);
    assert_eq!(reading.await.unwrap().unwrap(), BookAccess::Off);
    assert_eq!(off.await.unwrap().unwrap(), BookAccess::Off);
    assert_eq!(world.anna(), None);
}
