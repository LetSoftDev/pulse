//! The lock of a message being written (ADR 0027): whether it goes out
//! encrypted, and when it must not go out at all.

use std::fmt;

use crate::model::Lock;
use crate::{EmailAddress, EncryptionError};

/// What is known about the people a message goes to.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Readers {
    /// Those whose key Pulse does not have, or must not use any more.
    pub without_key: Vec<EmailAddress>,
    /// Those for whom another key came, until the user says which is right.
    pub changed: Vec<EmailAddress>,
    /// Whether all of them asked for encrypted mail, whatever became of the
    /// key that came with it.
    pub all_ask: bool,
    /// Whether some get a hidden copy. An encrypted message names the keys
    /// it is for, so they would not be hidden.
    pub hidden: bool,
}

/// `Debug` shows the counts only.
impl fmt::Debug for Readers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Readers")
            .field("without_key", &self.without_key.len())
            .field("changed", &self.changed.len())
            .field("all_ask", &self.all_ask)
            .field("hidden", &self.hidden)
            .finish()
    }
}

/// The lock beside the composer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockState {
    /// Whether the message is to be encrypted.
    pub closed: bool,
    /// Whether the account has a key of its own. Without one nothing can be
    /// encrypted, but a lock that is closed stays so: the user may have
    /// moved to a new computer without the key.
    pub own_key: bool,
    /// Whom it goes to.
    pub readers: Readers,
}

impl LockState {
    /// The lock of a conversation. What is stored for it stands
    /// ([`Conversation::lock`](crate::model::Conversation::lock)); an
    /// encrypted message closes it there. Without that it is closed if
    /// everybody asks for encryption. What becomes of their keys does not
    /// open it: another one came, say, or this one expired.
    #[must_use]
    pub fn new(stored: Option<Lock>, own_key: bool, readers: Readers) -> Self {
        let mut lock = Self {
            closed: stored == Some(Lock::Closed),
            own_key,
            readers,
        };
        if stored.is_none() {
            lock.closed = lock.readers.all_ask && own_key;
        }
        lock
    }

    /// Whether the message could be encrypted for everybody.
    #[must_use]
    pub fn can_encrypt(&self) -> bool {
        self.has_keys() && self.readers.changed.is_empty()
    }

    /// Whether there is a key for everybody, be it the right one or not.
    #[must_use]
    pub fn has_keys(&self) -> bool {
        self.own_key && self.readers.without_key.is_empty() && !self.readers.hidden
    }

    /// Whether nothing goes out: the lock is closed and somebody could not
    /// read the message. Pulse never opens it by itself.
    #[must_use]
    pub fn holds_back(&self) -> bool {
        self.closed && !self.can_encrypt()
    }

    /// Whether a message may go out as the user saw it when they pressed
    /// *Send*: `encrypted` or not.
    ///
    /// # Errors
    ///
    /// Why not, if it was to be encrypted and cannot be, or was not and the
    /// lock is closed by now.
    pub fn check(&self, encrypted: bool) -> Result<(), EncryptionError> {
        match encrypted {
            true if !self.own_key => Err(EncryptionError::OwnKeyMissing),
            true if !self.readers.changed.is_empty() => Err(EncryptionError::KeyChanged),
            true if !self.can_encrypt() => Err(EncryptionError::NotForEverybody),
            false if self.closed => Err(EncryptionError::LockClosed),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::addr;

    fn readers(all_ask: bool) -> Readers {
        Readers {
            all_ask,
            ..Readers::default()
        }
    }

    fn keyless() -> Readers {
        Readers {
            without_key: vec![addr("anna@pulse.example")],
            ..readers(true)
        }
    }

    #[test]
    fn what_is_stored_stands() {
        for (stored, closed) in [(Lock::Closed, true), (Lock::Open, false)] {
            for own_key in [false, true] {
                for who in [readers(true), readers(false), keyless()] {
                    let lock = LockState::new(Some(stored), own_key, who);
                    assert_eq!(lock.closed, closed, "{stored:?} {own_key}");
                }
            }
        }
    }

    #[test]
    fn it_closes_for_who_asks() {
        assert!(!LockState::new(None, true, readers(false)).closed);
        assert!(LockState::new(None, true, readers(true)).closed);
        assert!(!LockState::new(None, false, readers(true)).closed);
        let expired = LockState::new(None, true, keyless());
        assert!(expired.closed && expired.holds_back());
    }

    /// A key that went missing, anybody's, does not open a closed lock.
    #[test]
    fn a_closed_lock_holds_the_message_back() {
        let hidden = Readers {
            hidden: true,
            ..readers(false)
        };
        let for_all = EncryptionError::NotForEverybody;
        for (own_key, who, why) in [
            (true, keyless(), for_all),
            (true, hidden, for_all),
            (false, readers(false), EncryptionError::OwnKeyMissing),
        ] {
            let lock = LockState::new(Some(Lock::Closed), own_key, who);
            assert!(lock.closed && lock.holds_back(), "{lock:?}");
            assert_eq!(lock.check(true), Err(why));
            assert_eq!(lock.check(false), Err(EncryptionError::LockClosed));
        }
    }

    /// Only the user knows whether the new key is theirs.
    #[test]
    fn a_changed_key_holds_the_message_back_and_opens_nothing() {
        let changed = Readers {
            changed: vec![addr("anna@pulse.example")],
            ..readers(true)
        };
        for stored in [None, Some(Lock::Closed)] {
            let lock = LockState::new(stored, true, changed.clone());
            assert!(lock.closed && lock.holds_back(), "{stored:?}");
            assert_eq!(lock.check(true), Err(EncryptionError::KeyChanged));
            assert_eq!(lock.check(false), Err(EncryptionError::LockClosed));
        }
        let open = LockState::new(Some(Lock::Open), true, changed);
        assert!(open.check(false).is_ok() && !open.can_encrypt() && open.has_keys());
    }

    #[test]
    fn a_message_goes_out_as_the_user_saw_it() {
        let closed = LockState::new(Some(Lock::Closed), true, readers(false));
        assert!(closed.check(true).is_ok() && closed.check(false).is_err());
        assert!(!closed.holds_back());
        let open = LockState::new(None, true, readers(false));
        assert!(open.check(false).is_ok() && open.check(true).is_ok());
        let open = LockState::new(Some(Lock::Open), true, keyless());
        assert!(open.check(false).is_ok() && open.check(true).is_err());
    }

    #[test]
    fn debug_hides_addresses() {
        let debug = format!("{:?}", LockState::new(None, true, keyless()));
        assert!(!debug.contains("anna"), "{debug}");
    }
}
