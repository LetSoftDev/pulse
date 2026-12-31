//! The lock of a message being written (ADR 0027): the button beside the
//! text, and why nothing can be sent.

use pulse_core::model::PeopleBook;
use pulse_core::rules::{LockState, OwnKeyUse};
use pulse_core::views::Addressing;
use pulse_core::{EmailAddress, Mailbox};

use crate::i18n::Strings;

/// How many names the reason shows.
const NAMES: usize = 3;

/// The lock beside the composer. No `Debug`: the reason names people.
#[derive(Clone, PartialEq, Eq)]
pub struct LockView {
    /// Whether it is closed: the message goes out encrypted.
    pub closed: bool,
    /// Why nothing can be sent while it is closed.
    pub held: Option<String>,
    /// Whose key changed, if that is why: the user has to decide first.
    pub ask_about: Option<EmailAddress>,
}

/// The lock of a message with `addressing`. `None` when there is nothing to
/// choose: encryption is off, or somebody has no key and the lock is open. The
/// reason names the address of a person with `several`: another one may do.
#[must_use]
pub fn lock_view(
    addressing: &Addressing,
    book: &PeopleBook,
    several: bool,
    s: &Strings,
) -> Option<LockView> {
    let lock = addressing.lock.as_ref()?;
    let to = &addressing.recipients;
    let everyone = to.to.iter().chain(&to.cc).filter(|_| !several);
    let everyone: Vec<&Mailbox> = everyone.collect();
    // With a changed key too: closing the lock then brings the question.
    (lock.closed || lock.has_keys()).then(|| LockView {
        closed: lock.closed,
        held: held(lock, &everyone, book, s),
        ask_about: lock
            .readers
            .changed
            .first()
            .filter(|_| waits_for_user(lock))
            .cloned(),
    })
}

/// How a forward goes out. No `Debug`, like [`LockView`].
#[derive(Clone, PartialEq, Eq)]
pub enum ForwardLock {
    /// Encrypted.
    Sealed,
    /// In the clear.
    Open,
    /// Not at all, for this reason.
    Held(String),
}

/// How a forward to `address`, with `lock`, goes out. A message that
/// `was_encrypted` stays so wherever it can, without asking.
#[must_use]
pub fn forward_lock(
    lock: Option<&LockState>,
    address: &str,
    was_encrypted: bool,
    s: &Strings,
) -> ForwardLock {
    match lock {
        Some(lock) if lock.holds_back() && lock.own_key == OwnKeyUse::Missing => {
            ForwardLock::Held(s.forward_no_own_key.to_owned())
        }
        Some(lock) if lock.holds_back() && lock.own_key == OwnKeyUse::OtherAddress => {
            ForwardLock::Held(s.forward_other_address.to_owned())
        }
        Some(lock) if waits_for_user(lock) => ForwardLock::Held((s.forward_key_changed)(address)),
        Some(lock) if lock.holds_back() => ForwardLock::Held((s.forward_held)(address)),
        Some(lock) if lock.closed || (was_encrypted && lock.can_encrypt()) => ForwardLock::Sealed,
        _ => ForwardLock::Open,
    }
}

/// Whether nothing but a changed key holds the message back.
fn waits_for_user(lock: &LockState) -> bool {
    lock.holds_back() && lock.has_keys()
}

/// Why `lock` holds the message back; `people` and the `book` give names to the
/// addresses.
fn held(lock: &LockState, people: &[&Mailbox], book: &PeopleBook, s: &Strings) -> Option<String> {
    if !lock.holds_back() {
        return None;
    }
    match lock.own_key {
        OwnKeyUse::Missing => return Some(s.lock_no_own_key.to_owned()),
        OwnKeyUse::OtherAddress => return Some(s.lock_other_address.to_owned()),
        OwnKeyUse::Ready => {}
    }
    let (without, text) = if waits_for_user(lock) {
        (&lock.readers.changed, s.lock_key_changed)
    } else {
        (&lock.readers.without_key, s.lock_no_key)
    };
    if without.is_empty() {
        return Some(s.lock_hidden_copies.to_owned());
    }
    let names = without.iter().take(NAMES).map(|address| {
        let person = people.iter().find(|person| person.address == *address);
        person.map_or(address.as_str(), |person| book.display_name(person))
    });
    let names = names.collect::<Vec<_>>().join(", ");
    Some(text(&names, without.len().saturating_sub(NAMES)))
}

#[cfg(test)]
mod tests {
    use pulse_core::model::Lock;
    use pulse_core::rules::{Readers, Recipients};
    use pulse_core::testing::fixtures::{addr, mailbox};

    use super::*;
    use crate::i18n::{EN, RU};

    fn state(choice: Lock, without_key: &[&str]) -> LockState {
        let readers = Readers {
            without_key: without_key.iter().map(|address| addr(address)).collect(),
            ..Readers::default()
        };
        LockState::new(Some(choice), OwnKeyUse::Ready, readers)
    }

    fn view(lock: Option<LockState>) -> Option<LockView> {
        let recipients = Recipients {
            to: vec![mailbox("anna@pulse.example", Some("Anna"))],
            cc: vec![mailbox("ben@pulse.example", None)],
            bcc: Vec::new(),
        };
        let from = addr("me@pulse.example");
        let addressing = Addressing {
            recipients,
            lock,
            from,
            to: None,
            signature: None,
        };
        lock_view(&addressing, &PeopleBook::default(), false, &EN)
    }

    #[test]
    fn it_shows_when_there_is_something_to_choose() {
        assert!(view(None).is_none(), "encryption is off");
        assert!(view(Some(state(Lock::Open, &["anna@pulse.example"]))).is_none());
        for (choice, closed) in [(Lock::Open, false), (Lock::Closed, true)] {
            let shown = view(Some(state(choice, &[]))).unwrap();
            assert!(shown.closed == closed && shown.held.is_none());
        }
    }

    #[test]
    fn a_closed_lock_names_who_cannot_read_it() {
        let without = ["anna@pulse.example", "ben@pulse.example"];
        let shown = view(Some(state(Lock::Closed, &without))).unwrap();
        let reason = (EN.lock_no_key)("Anna, ben@pulse.example", 0);
        assert_eq!(shown.held, Some(reason));
        let many = ["a@x.example", "b@x.example", "c@x.example", "d@x.example"];
        let held = view(Some(state(Lock::Closed, &many))).unwrap().held;
        assert!(held.unwrap().contains("c@x.example and 1 more."));
    }

    /// Their name would not say which address has no key.
    #[test]
    fn the_reason_names_the_address_of_a_person_with_several() {
        let addressing = Addressing {
            recipients: Recipients {
                to: vec![mailbox("anna@pulse.example", Some("Anna"))],
                cc: Vec::new(),
                bcc: Vec::new(),
            },
            lock: Some(state(Lock::Closed, &["anna@pulse.example"])),
            from: addr("me@pulse.example"),
            to: Some(addr("anna@pulse.example")),
            signature: None,
        };
        let held = lock_view(&addressing, &PeopleBook::default(), true, &EN)
            .unwrap()
            .held;
        assert_eq!(held, Some((EN.lock_no_key)("anna@pulse.example", 0)));
    }

    #[test]
    fn a_missing_key_of_ones_own_is_the_first_reason() {
        let readers = state(Lock::Closed, &["anna@pulse.example"]).readers;
        let lock = LockState::new(Some(Lock::Closed), OwnKeyUse::Missing, readers);
        let held = view(Some(lock)).unwrap().held;
        assert_eq!(held.as_deref(), Some(EN.lock_no_own_key));
    }

    /// From another address nothing can be encrypted, whoever has a key.
    #[test]
    fn another_address_is_the_reason_before_the_readers() {
        let readers = state(Lock::Closed, &["anna@pulse.example"]).readers;
        let lock = LockState::new(Some(Lock::Closed), OwnKeyUse::OtherAddress, readers);
        let forward = forward_lock(Some(&lock), "anna@pulse.example", true, &EN);
        assert!(forward == ForwardLock::Held(EN.forward_other_address.into()));
        let shown = view(Some(lock)).unwrap();
        assert_eq!(shown.held.as_deref(), Some(EN.lock_other_address));
        assert_eq!(shown.ask_about, None);
    }

    /// Only the user can say which key is right.
    #[test]
    fn a_changed_key_is_asked_about() {
        let lena = addr("anna@pulse.example");
        let changed = |choice, without_key: &[&str]| {
            let mut lock = state(choice, without_key);
            lock.readers.changed = vec![lena.clone()];
            lock
        };
        let shown = view(Some(changed(Lock::Closed, &[]))).unwrap();
        assert_eq!(shown.held, Some((EN.lock_key_changed)("Anna", 0)));
        assert_eq!(shown.ask_about, Some(lena.clone()));
        let open = view(Some(changed(Lock::Open, &[]))).unwrap();
        assert!(open.held.is_none() && open.ask_about.is_none());
        // Deciding would not be enough.
        let both = view(Some(changed(Lock::Closed, &["ben@pulse.example"]))).unwrap();
        let reason = (EN.lock_no_key)("ben@pulse.example", 0);
        assert!(both.held == Some(reason) && both.ask_about.is_none());

        let lock = changed(Lock::Closed, &[]);
        let forward = forward_lock(Some(&lock), lena.as_str(), true, &EN);
        let reason = (EN.forward_key_changed)(lena.as_str());
        assert!(forward == ForwardLock::Held(reason));
    }

    #[test]
    fn hidden_copies_are_the_reason_when_everybody_has_a_key() {
        let readers = Readers {
            hidden: true,
            ..Readers::default()
        };
        let lock = LockState::new(Some(Lock::Closed), OwnKeyUse::Ready, readers);
        let held = view(Some(lock)).unwrap().held;
        assert_eq!(held.as_deref(), Some(EN.lock_hidden_copies));
    }

    #[test]
    fn an_encrypted_message_is_forwarded_encrypted_where_it_can_be() {
        let lena = &["lena@pulse.example"];
        let how = |lock: LockState, was| forward_lock(Some(&lock), lena[0], was, &RU);
        assert!(forward_lock(None, lena[0], true, &RU) == ForwardLock::Open);
        assert!(how(state(Lock::Open, &[]), true) == ForwardLock::Sealed);
        assert!(how(state(Lock::Open, &[]), false) == ForwardLock::Open);
        assert!(how(state(Lock::Closed, &[]), false) == ForwardLock::Sealed);
        assert!(how(state(Lock::Open, lena), true) == ForwardLock::Open);
        let no_key = LockState::new(Some(Lock::Closed), OwnKeyUse::Missing, Readers::default());
        let reason = RU.forward_no_own_key.to_owned();
        assert!(how(no_key, true) == ForwardLock::Held(reason));
        let reason = (RU.forward_held)("lena@pulse.example");
        assert!(how(state(Lock::Closed, lena), true) == ForwardLock::Held(reason));
    }
}
