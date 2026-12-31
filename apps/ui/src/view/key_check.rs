//! Someone's encryption key as the user looks at it (ADR 0028): the line in
//! the person's card, and the dialog with the numbers to compare.
//!
//! The words promise no more than Pulse knows: a key came with mail that
//! says it is from this person, and only the user can ask them.

use pulse_core::AccountId;
use pulse_core::model::{Fingerprint, KeyState};
use pulse_core::views::PersonKeys;

use super::encryption::grouped;
use crate::i18n::Strings;

/// The number of a key, for the user and for the core. No `Debug`, like
/// everything here: it tells whose key it is.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyNumber {
    /// As the core knows it.
    pub fingerprint: Fingerprint,
    /// In groups, as people read it out.
    pub shown: String,
}

impl From<&Fingerprint> for KeyNumber {
    fn from(fingerprint: &Fingerprint) -> Self {
        Self {
            fingerprint: fingerprint.clone(),
            shown: grouped(fingerprint.as_str()),
        }
    }
}

/// The key of a person in their card, for one account of the user.
#[derive(Clone, PartialEq, Eq)]
pub struct PersonKeyRow {
    /// The address of theirs it is about.
    pub address: String,
    /// Whether they have several, to tell apart.
    pub names_address: bool,
    /// The account.
    pub account: AccountId,
    /// Its address, if there are several to tell apart.
    pub account_address: Option<String>,
    /// How things stand.
    pub status: &'static str,
    /// Whether the user has to do something about it.
    pub attention: bool,
}

/// The rows of a person's card, from the keys of each address of theirs.
#[must_use]
pub fn person_key_rows(person: &[(String, Vec<PersonKeys>)], s: &Strings) -> Vec<PersonKeyRow> {
    let several = person.len() > 1;
    let rows = person.iter().flat_map(|(address, keys)| {
        let rows = address_key_rows(address, keys, s).into_iter();
        rows.map(move |row| PersonKeyRow {
            names_address: several,
            ..row
        })
    });
    rows.collect()
}

fn address_key_rows(address: &str, keys: &[PersonKeys], s: &Strings) -> Vec<PersonKeyRow> {
    let rows = keys.iter().map(|key| {
        let (status, attention) = match &key.known {
            _ if key.offered.is_some() => (s.key_changed, true),
            None => (s.key_unknown, false),
            Some(known) if known.state != KeyState::Usable => (s.key_unusable, true),
            Some(known) if known.verified => (s.key_verified, false),
            Some(_) => (s.key_not_compared, false),
        };
        PersonKeyRow {
            address: address.to_owned(),
            names_address: false,
            account: key.account,
            account_address: (keys.len() > 1).then(|| key.account_address.as_str().to_owned()),
            status,
            attention,
        }
    });
    rows.collect()
}

/// The dialog about someone's key.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyCheckView {
    /// The number of the user's own key.
    pub own: KeyNumber,
    /// The key in use, if one is known.
    pub known: Option<KnownKey>,
    /// Another key that came, to decide about.
    pub offered: Option<KeyNumber>,
}

/// The key in use for a person.
#[derive(Clone, PartialEq, Eq)]
pub struct KnownKey {
    /// Its number.
    pub number: KeyNumber,
    /// Whether the user compared it.
    pub verified: bool,
    /// Why it cannot be used any more.
    pub problem: Option<&'static str>,
}

/// The dialog about `keys`.
#[must_use]
pub fn key_check(keys: &PersonKeys, s: &Strings) -> KeyCheckView {
    KeyCheckView {
        own: (&keys.own).into(),
        known: keys.known.as_ref().map(|known| KnownKey {
            number: (&known.fingerprint).into(),
            verified: known.verified,
            problem: match known.state {
                KeyState::Usable => None,
                KeyState::Revoked => Some(s.key_revoked_text),
                KeyState::Unusable => Some(s.key_unusable_text),
            },
        }),
        offered: keys.offered.as_ref().map(Into::into),
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::testing::fixtures::addr;
    use pulse_core::views::KnownKeyView;

    use super::*;
    use crate::i18n::EN;

    fn keys(state: KeyState, verified: bool, offered: bool) -> PersonKeys {
        PersonKeys {
            account: AccountId::new(),
            account_address: addr("me@pulse.example"),
            own: Fingerprint::new("AAAABBBB"),
            known: Some(KnownKeyView {
                fingerprint: Fingerprint::new("CCCCDDDD"),
                verified,
                state,
            }),
            offered: offered.then(|| Fingerprint::new("EEEEFFFF")),
        }
    }

    #[test]
    fn the_card_says_how_things_stand() {
        let rows = |keys: &[PersonKeys], addresses: &[&str]| {
            let of = |address: &&str| ((*address).to_owned(), keys.to_vec());
            let person: Vec<_> = addresses.iter().map(of).collect();
            person_key_rows(&person, &EN)
        };
        let (anna, home) = ("anna@pulse.example", "anna@home.example");
        let row = |keys: &PersonKeys| {
            let rows = rows(std::slice::from_ref(keys), &[anna]);
            assert!(rows[0].account_address.is_none(), "one account");
            assert!(!rows[0].names_address, "one address");
            (rows[0].status, rows[0].attention)
        };
        let nobody = PersonKeys {
            known: None,
            ..keys(KeyState::Usable, false, false)
        };
        assert_eq!(row(&nobody), (EN.key_unknown, false));
        let usable = |verified, offered| row(&keys(KeyState::Usable, verified, offered));
        assert_eq!(usable(false, false), (EN.key_not_compared, false));
        assert_eq!(usable(true, false), (EN.key_verified, false));
        assert_eq!(usable(true, true), (EN.key_changed, true));
        for state in [KeyState::Revoked, KeyState::Unusable] {
            assert_eq!(row(&keys(state, true, false)), (EN.key_unusable, true));
        }
        let two = rows(&[nobody.clone(), nobody.clone()], &[anna]);
        let named = two.iter().all(|row| row.account_address.is_some());
        assert!(named, "which account it is about");
        let two = rows(&[nobody], &[anna, home]);
        let named: Vec<_> = two.iter().map(|row| row.address.as_str()).collect();
        assert_eq!(named, [anna, home]);
        assert!(two.iter().all(|row| row.names_address));
    }

    #[test]
    fn the_dialog_shows_every_number() {
        let shown = key_check(&keys(KeyState::Usable, true, true), &EN);
        assert_eq!(shown.own.shown, "AAAA BBBB");
        let known = shown.known.unwrap();
        assert!(known.verified && known.problem.is_none());
        assert_eq!(known.number.shown, "CCCC DDDD");
        assert_eq!(known.number.fingerprint, Fingerprint::new("CCCCDDDD"));
        assert_eq!(shown.offered.unwrap().shown, "EEEE FFFF");
        let problem = |state| {
            let shown = key_check(&keys(state, false, false), &EN);
            shown.known.unwrap().problem
        };
        assert_eq!(problem(KeyState::Revoked), Some(EN.key_revoked_text));
        assert_eq!(problem(KeyState::Unusable), Some(EN.key_unusable_text));
    }
}
