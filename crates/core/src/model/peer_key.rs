//! The keys of the people the user writes with, and what happens when one
//! changes (ADR 0028).

use std::fmt;

use super::{Fingerprint, PublicKey};
use crate::{AccountId, EmailAddress, Timestamp};

/// The key someone the user writes with uses, as `account_id` learnt it.
///
/// Anybody can write someone else's address into a message with a key of
/// their own. So another key never takes the place of a known one by itself:
/// it is [offered](Self::offered), and nothing goes out encrypted until the
/// user says which one is right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerKey {
    /// The account whose mail brought it.
    pub account_id: AccountId,
    /// Whose it is, by their word only.
    pub address: EmailAddress,
    /// The key in use.
    pub public: PublicKey,
    /// When it came.
    pub first_seen: Timestamp,
    /// The date of what brought it: an older message with another key tells
    /// about the past. Later mail does not move it, or a forged message with
    /// this key could hide the owner's new one.
    pub since: Timestamp,
    /// Whether they ever asked for encrypted mail (`prefer-encrypt=mutual`).
    /// Kept once it is true, with another key too: anybody can write a header
    /// that does not ask, and the lock closes by this.
    pub asks: bool,
    /// Whether the user compared its number with the owner.
    pub verified: bool,
    /// Other keys that came later, until the user decides, one after the
    /// other: the question is about the first. No mail changes it, the user may
    /// be asking the owner right now. The others wait, or a forged key would
    /// hide the real one.
    pub offered: Vec<PublicKey>,
    /// The keys the user decided against last, up to a limit. Mail
    /// does not offer them again: someone with two mail programs would bring
    /// the question back with every message.
    pub declined: Vec<Fingerprint>,
}

/// So many keys can wait for an answer. One more comes again with the next
/// message that brings it.
const MOST_OFFERED: usize = 8;

/// So many declined keys are remembered for a person.
const MOST_DECLINED: usize = 32;

impl PeerKey {
    /// The first key known for `address`; it came at `now` with something
    /// dated `at`.
    #[must_use]
    pub const fn first(
        account_id: AccountId,
        address: EmailAddress,
        public: PublicKey,
        (now, at): (Timestamp, Timestamp),
    ) -> Self {
        Self {
            account_id,
            address,
            public,
            first_seen: now,
            since: at,
            asks: false,
            verified: false,
            offered: Vec::new(),
            declined: Vec::new(),
        }
    }

    /// A message dated `at` brought another key.
    pub fn heard_another(&mut self, public: PublicKey, at: Timestamp) {
        let number = &public.fingerprint;
        let asked = self.offered.iter().any(|key| key.fingerprint == *number)
            || self.declined.contains(number);
        if at > self.since && !asked && self.offered.len() < MOST_OFFERED {
            self.offered.push(public);
        }
    }

    /// The user brought another key in a file: that one is asked about first,
    /// whatever they said before. If it waits already, the copy there stays.
    pub fn ask_about(&mut self, public: PublicKey) {
        let mut waiting = self.offered.iter();
        let public = match waiting.position(|key| key.fingerprint == public.fingerprint) {
            Some(at) => self.offered.remove(at),
            None => public,
        };
        self.offered.insert(0, public);
        self.offered.truncate(MOST_OFFERED);
    }

    /// The owner revoked `key`, which is not the one in use: it is not in
    /// question any more, and mail with an older copy does not bring it back.
    pub fn withdraw(&mut self, key: &Fingerprint) {
        self.offered.retain(|offered| offered.fingerprint != *key);
        self.decline(key.clone());
    }

    /// What the user decided. `false`, and nothing changes, if the key they
    /// saw is not the one in question any more.
    #[must_use]
    pub fn decide(&mut self, decision: &KeyDecision, now: Timestamp) -> bool {
        let offered = |key: &Self, seen: &Fingerprint| {
            let offered = key.offered.first();
            offered.is_some_and(|key| key.fingerprint == *seen)
        };
        match decision {
            KeyDecision::Accept(seen) if offered(self, seen) => {
                let new = self.offered.remove(0);
                let old = std::mem::replace(&mut self.public, new);
                self.declined.retain(|key| key != seen);
                self.decline(old.fingerprint);
                (self.first_seen, self.since) = (now, now);
                self.verified = false;
            }
            KeyDecision::Keep(seen) if offered(self, seen) => {
                self.offered.remove(0);
                self.decline(seen.clone());
            }
            KeyDecision::Verified(seen) if self.public.fingerprint == *seen => {
                self.verified = true;
            }
            KeyDecision::NotVerified(seen) if self.public.fingerprint == *seen => {
                self.verified = false;
            }
            _ => return false,
        }
        true
    }

    fn decline(&mut self, key: Fingerprint) {
        self.declined.retain(|known| *known != key);
        self.declined.push(key);
        if self.declined.len() > MOST_DECLINED {
            self.declined.remove(0);
        }
    }
}

/// What the user says about someone's key, always with the number they saw:
/// another key may have come since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyDecision {
    /// The offered key is theirs: use it from now on.
    Accept(Fingerprint),
    /// The offered key is not: stay with the one in use.
    Keep(Fingerprint),
    /// The number of the key in use is the one its owner sees.
    Verified(Fingerprint),
    /// Take that back.
    NotVerified(Fingerprint),
}

/// Whether a key can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// It can.
    Usable,
    /// Its owner withdrew it.
    Revoked,
    /// It expired, or is of a kind Pulse does not accept.
    Unusable,
}

/// A key found in a file or in a message.
#[derive(Clone, PartialEq, Eq)]
pub struct FoundKey {
    /// The key.
    pub public: PublicKey,
    /// Whose it says it is.
    pub addresses: Vec<EmailAddress>,
    /// When its owner last said something about it.
    pub said_at: Timestamp,
    /// Whether it can be used.
    pub state: KeyState,
}

impl FoundKey {
    /// Whether this copy of a key takes the place of `known`, a copy of the
    /// same key: its owner prolonged or revoked it since. A key that was
    /// revoked stays so, whatever older copy comes along.
    #[must_use]
    pub fn updates(&self, known: &Self) -> bool {
        self.public.fingerprint == known.public.fingerprint
            && match (known.state, self.state) {
                (KeyState::Revoked, _) => false,
                (_, KeyState::Revoked) => true,
                (_, KeyState::Usable) => self.said_at > known.said_at,
                (_, KeyState::Unusable) => false,
            }
    }
}

/// `Debug` shows no address.
impl fmt::Debug for FoundKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FoundKey")
            .field("addresses", &self.addresses.len())
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::addr;

    fn key(name: &str) -> PublicKey {
        PublicKey {
            bytes: name.as_bytes().to_vec(),
            fingerprint: Fingerprint::new(name),
        }
    }

    const fn at(millis: i64) -> Timestamp {
        Timestamp::from_millis(millis)
    }

    fn anna() -> PeerKey {
        let address = addr("anna@pulse.example");
        PeerKey::first(AccountId::new(), address, key("old"), (at(100), at(10)))
    }

    #[test]
    fn a_newer_message_with_another_key_raises_the_question() {
        let mut anna = anna();
        anna.heard_another(key("new"), at(10));
        assert_eq!(anna.offered, [], "not newer");
        anna.heard_another(key("new"), at(11));
        assert_eq!(anna.offered, [key("new")]);
        assert_eq!(anna.public, key("old"), "it stays in use");

        anna.heard_another(key("third"), at(12));
        anna.heard_another(key("new"), at(13));
        assert_eq!(
            anna.offered,
            ["new", "third"].map(key),
            "one after the other"
        );
        let forged = KeyDecision::Keep(Fingerprint::new("new"));
        assert!(anna.decide(&forged, at(200)));
        assert_eq!(anna.offered, [key("third")], "the real one is not lost");
    }

    #[test]
    fn a_key_that_was_accepted_replaces_the_old_one() {
        let mut anna = anna();
        (anna.asks, anna.verified) = (true, true);
        anna.heard_another(key("new"), at(11));

        assert!(anna.decide(&KeyDecision::Accept(Fingerprint::new("new")), at(200)));

        assert_eq!((&anna.public, &anna.offered), (&key("new"), &Vec::new()));
        assert!(!anna.verified, "said about the old one");
        assert!(anna.asks, "or the lock would open by itself");
        assert_eq!((anna.first_seen, anna.since), (at(200), at(200)));
        anna.heard_another(key("old"), at(300));
        assert_eq!(anna.offered, [], "another of her programs still has it");
    }

    #[test]
    fn a_key_that_was_declined_does_not_come_back() {
        let mut anna = anna();
        anna.verified = true;
        anna.heard_another(key("new"), at(11));

        assert!(anna.decide(&KeyDecision::Keep(Fingerprint::new("new")), at(200)));

        assert!(anna.verified && anna.public == key("old"));
        anna.heard_another(key("new"), at(300));
        assert_eq!(anna.offered, []);
        anna.heard_another(key("third"), at(300));
        assert_eq!(anna.offered, [key("third")], "that is another question");
        assert!(anna.decide(&KeyDecision::Accept(Fingerprint::new("third")), at(300)));
        for known in ["old", "new"] {
            anna.heard_another(key(known), at(400));
            assert_eq!(anna.offered, [], "{known} was declined");
        }
        // From a file: the user changed their mind.
        anna.ask_about(key("new"));
        assert!(anna.decide(&KeyDecision::Accept(Fingerprint::new("new")), at(500)));
        assert_eq!(anna.declined, ["old", "third"].map(Fingerprint::new));
    }

    #[test]
    fn a_key_from_a_file_is_asked_about_first() {
        let mut anna = anna();
        for number in 0..=MOST_OFFERED {
            anna.heard_another(key(&number.to_string()), at(11));
        }
        assert_eq!(anna.offered.len(), MOST_OFFERED);
        anna.ask_about(key("3"));
        assert_eq!(anna.offered.len(), MOST_OFFERED, "it was among them");
        anna.ask_about(key("file"));
        assert_eq!(anna.offered.len(), MOST_OFFERED);
        assert_eq!(anna.offered[..3], ["file", "3", "0"].map(key));
    }

    #[test]
    fn only_so_many_declined_keys_are_remembered() {
        let mut anna = anna();
        for number in 0..=MOST_DECLINED {
            let number = number.to_string();
            anna.ask_about(key(&number));
            assert!(anna.decide(&KeyDecision::Keep(Fingerprint::new(&number)), at(200)));
        }
        assert_eq!(anna.declined.len(), MOST_DECLINED);
        assert_eq!(anna.declined[0], Fingerprint::new("1"));
    }

    #[test]
    fn an_answer_about_another_key_changes_nothing() {
        let mut anna = anna();
        anna.heard_another(key("new"), at(11));
        let before = anna.clone();
        let (old, new) = (Fingerprint::new("old"), Fingerprint::new("new"));
        for decision in [
            KeyDecision::Accept(old.clone()),
            KeyDecision::Keep(old.clone()),
            KeyDecision::Verified(new.clone()),
            KeyDecision::NotVerified(new),
        ] {
            assert!(!anna.decide(&decision, at(200)), "{decision:?}");
            assert_eq!(anna, before);
        }
        assert!(anna.decide(&KeyDecision::Verified(old.clone()), at(200)) && anna.verified);
        assert!(anna.decide(&KeyDecision::NotVerified(old), at(200)) && !anna.verified);
    }

    #[test]
    fn the_newer_copy_of_a_key_counts_and_a_revoked_one_for_good() {
        let copy = |said_at, state| FoundKey {
            public: key("old"),
            addresses: vec![addr("anna@pulse.example")],
            said_at: at(said_at),
            state,
        };
        let known = copy(5, KeyState::Usable);
        assert!(copy(6, KeyState::Usable).updates(&known));
        assert!(!copy(5, KeyState::Usable).updates(&known));
        assert!(!copy(6, KeyState::Unusable).updates(&known));
        assert!(copy(1, KeyState::Revoked).updates(&known));
        assert!(copy(6, KeyState::Usable).updates(&copy(5, KeyState::Unusable)));
        assert!(!copy(6, KeyState::Usable).updates(&copy(5, KeyState::Revoked)));
        let mut other = copy(6, KeyState::Usable);
        other.public = key("new");
        assert!(!other.updates(&known));
        assert!(!format!("{known:?}").contains("anna"));
    }
}
