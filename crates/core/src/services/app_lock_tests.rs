//! Tests of [`AppLockService`](super::AppLockService).

use std::time::Duration;

use super::*;
use crate::CoreError;
use crate::events::EventStream;
use crate::ports::SettingsRepo;
use crate::testing::{FakeOwnerCheck, FixedClock, InMemoryStore, RecordingNotifier};

const MINUTE: Duration = Duration::from_secs(60);

struct Fixture {
    owner: Arc<FakeOwnerCheck>,
    store: Arc<InMemoryStore>,
    notifier: Arc<RecordingNotifier>,
    clock: Arc<FixedClock>,
    events: EventStream,
    lock: Arc<AppLockService>,
}

/// As Pulse starts with `auto` stored.
async fn started(auto: AutoLock) -> Fixture {
    let owner = Arc::new(FakeOwnerCheck::new());
    let store = Arc::new(InMemoryStore::new());
    store.save_auto_lock(auto).await.unwrap();
    let notifier = Arc::new(RecordingNotifier::new());
    let clock = Arc::new(FixedClock::new(Timestamp::from_millis(1_000_000)));
    let bus = EventBus::default();
    let events = bus.subscribe();
    let lock = Arc::new(AppLockService::new(
        owner.clone(),
        store.clone(),
        notifier.clone(),
        clock.clone(),
        bus,
        auto,
    ));
    Fixture {
        owner,
        store,
        notifier,
        clock,
        events,
        lock,
    }
}

impl Fixture {
    /// Started with `auto`, then unlocked by the owner.
    async fn open(auto: AutoLock) -> Self {
        let mut f = started(auto).await;
        f.lock.unlock("open").await.unwrap();
        assert_eq!(f.events.try_recv(), Some(CoreEvent::AppLockChanged));
        f
    }

    fn is_locked(&self) -> bool {
        self.lock.current().locked
    }
}

#[tokio::test]
async fn it_starts_locked_unless_it_is_off() {
    assert!(!started(AutoLock::Off).await.is_locked());
    assert!(started(AutoLock::Hour).await.is_locked());
}

#[tokio::test]
async fn only_a_yes_opens_it() {
    let mut f = started(AutoLock::Hour).await;
    f.owner.answer(OwnerAnswer::Refused);
    let answer = f.lock.unlock("open Pulse").await.unwrap();
    assert_eq!(answer, OwnerAnswer::Refused);
    f.owner.fail_next(CoreError::Auth("broken".into()));
    assert!(f.lock.unlock("open Pulse").await.is_err());
    assert!(f.is_locked());
    assert_eq!(f.events.try_recv(), None);

    f.owner.answer(OwnerAnswer::Confirmed);
    f.lock.unlock("open Pulse").await.unwrap();
    assert!(!f.is_locked());
    assert_eq!(f.events.try_recv(), Some(CoreEvent::AppLockChanged));
    assert_eq!(f.owner.reasons(), ["open Pulse"; 3]);
    // Open already: nobody is asked.
    f.lock.unlock("open Pulse").await.unwrap();
    assert_eq!(f.owner.reasons().len(), 3);
}

#[tokio::test]
async fn a_computer_that_lost_its_password_does_not_keep_the_mail_in() {
    let f = started(AutoLock::Hour).await;
    f.owner.answer(OwnerAnswer::Unavailable);
    let answer = f.lock.unlock("open").await.unwrap();
    assert_eq!(answer, OwnerAnswer::Unavailable);
    assert!(!f.is_locked());
    // The choice stays: it works again with the next password.
    assert_eq!(f.lock.current().auto, AutoLock::Hour);
}

#[tokio::test]
async fn locking_takes_the_notices_back_and_says_so() {
    let mut f = Fixture::open(AutoLock::Hour).await;
    f.lock.lock().await.unwrap();
    assert!(f.is_locked());
    assert_eq!(f.events.try_recv(), Some(CoreEvent::AppLockChanged));
    assert_eq!(f.notifier.withdrawals(), 1);
    // Locked already.
    f.lock.lock().await.unwrap();
    assert_eq!(f.events.try_recv(), None);
    assert_eq!(f.notifier.withdrawals(), 1);
}

#[tokio::test]
async fn without_a_lock_nothing_locks() {
    let mut f = started(AutoLock::Off).await;
    f.lock.lock().await.unwrap();
    f.clock.advance(MINUTE * 600);
    f.lock.lock_if_unused().await.unwrap();
    f.lock.used().await.unwrap();
    assert!(!f.is_locked());
    assert_eq!(f.events.try_recv(), None);
    assert_eq!(f.notifier.withdrawals(), 0);
}

#[tokio::test]
async fn it_locks_after_the_chosen_time_without_use() {
    let f = Fixture::open(AutoLock::FiveMinutes).await;
    f.clock.advance(MINUTE * 4);
    f.lock.lock_if_unused().await.unwrap();
    assert!(!f.is_locked());
    // Looking does not count as use, using does.
    f.lock.used().await.unwrap();
    f.clock.advance(MINUTE * 4);
    f.lock.lock_if_unused().await.unwrap();
    assert!(!f.is_locked());
    f.clock.advance(MINUTE);
    f.lock.lock_if_unused().await.unwrap();
    assert!(f.is_locked());
}

/// The Mac slept: the first thing that happens is the mouse of whoever woke it.
#[tokio::test]
async fn use_after_the_time_ran_out_locks_instead_of_starting_it_again() {
    let f = Fixture::open(AutoLock::Minute).await;
    f.clock.advance(MINUTE * 60);
    f.lock.used().await.unwrap();
    assert!(f.is_locked());
    // Neither does use while it is locked open it.
    f.lock.used().await.unwrap();
    assert!(f.is_locked());
}

#[tokio::test]
async fn a_clock_set_back_does_not_keep_it_open() {
    let f = Fixture::open(AutoLock::Minute).await;
    f.clock.set(Timestamp::from_millis(0));
    f.lock.lock_if_unused().await.unwrap();
    assert!(!f.is_locked());
    f.clock.advance(MINUTE);
    f.lock.lock_if_unused().await.unwrap();
    assert!(f.is_locked());
}

#[tokio::test]
async fn unlocking_starts_the_time_again() {
    let f = Fixture::open(AutoLock::Minute).await;
    f.clock.advance(MINUTE);
    f.lock.lock_if_unused().await.unwrap();
    f.clock.advance(MINUTE * 60);
    f.lock.unlock("open").await.unwrap();
    f.lock.lock_if_unused().await.unwrap();
    assert!(!f.is_locked());
}

#[tokio::test]
async fn only_the_owner_changes_when_it_locks() {
    let mut f = started(AutoLock::Off).await;
    f.owner.answer(OwnerAnswer::Refused);
    f.lock.set_auto(AutoLock::Hour, "change").await.unwrap();
    f.owner.fail_next(CoreError::Auth("broken".into()));
    assert!(f.lock.set_auto(AutoLock::Hour, "change").await.is_err());
    assert_eq!(f.lock.current().auto, AutoLock::Off);
    assert_eq!(f.store.auto_lock().await.unwrap(), AutoLock::Off);
    assert_eq!(f.events.try_recv(), None);

    f.owner.answer(OwnerAnswer::Confirmed);
    f.lock.set_auto(AutoLock::Hour, "change").await.unwrap();
    let expected = AppLock {
        auto: AutoLock::Hour,
        locked: false,
    };
    assert_eq!(f.lock.current(), expected);
    assert_eq!(f.store.auto_lock().await.unwrap(), AutoLock::Hour);
    assert_eq!(f.events.try_recv(), Some(CoreEvent::AppLockChanged));
}

#[tokio::test]
async fn without_a_password_it_can_be_turned_off_but_not_on() {
    let f = started(AutoLock::Off).await;
    f.owner.answer(OwnerAnswer::Unavailable);
    let answer = f.lock.set_auto(AutoLock::Minute, "change").await.unwrap();
    assert_eq!(answer, OwnerAnswer::Unavailable);
    assert_eq!(f.lock.current().auto, AutoLock::Off);
    assert_eq!(f.store.auto_lock().await.unwrap(), AutoLock::Off);

    let f = Fixture::open(AutoLock::Minute).await;
    f.owner.answer(OwnerAnswer::Unavailable);
    f.lock.set_auto(AutoLock::Off, "change").await.unwrap();
    assert_eq!(f.lock.current().auto, AutoLock::Off);
    assert_eq!(f.store.auto_lock().await.unwrap(), AutoLock::Off);
}

/// The time runs out while the system's question is open.
#[tokio::test]
async fn the_owners_answer_opens_what_locked_meanwhile() {
    let f = Fixture::open(AutoLock::Minute).await;
    f.owner.hold();
    let lock = f.lock.clone();
    let change = tokio::spawn(async move { lock.set_auto(AutoLock::Off, "change").await });
    while f.owner.reasons().len() < 2 {
        tokio::task::yield_now().await;
    }
    f.clock.advance(MINUTE);
    f.lock.lock_if_unused().await.unwrap();
    assert!(f.is_locked());
    f.owner.release();
    change.await.unwrap().unwrap();
    assert!(!f.is_locked());
}
