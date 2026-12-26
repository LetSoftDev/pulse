//! Removing an account (plan U35, I15): the question before it and the
//! progress after it.

use std::fmt;

use pulse_core::views::UnfinishedSends;
use pulse_core::{AccountId, CoreError};

use crate::i18n::{Strings, error_text};

/// An account being removed, with the progress the core reported in its
/// `AccountDeletion` events (a recorded exception to M3.1 decision 5:
/// the counts are shown as they come, no view is rebuilt from them).
#[derive(Clone, PartialEq, Eq)]
pub struct Removal {
    /// The account.
    pub account: AccountId,
    /// Its address, for the row (the account has left `accounts()`).
    pub address: String,
    /// Messages deleted so far.
    pub deleted: u32,
    /// Messages it had when the deletion began; 0 until the first batch.
    pub total: u32,
}

impl Removal {
    /// A removal that has not reported progress yet.
    #[must_use]
    pub const fn new(account: AccountId, address: String) -> Self {
        Self {
            account,
            address,
            deleted: 0,
            total: 0,
        }
    }
}

/// Ids and counts only: the address stays out of logs (ENGINEERING §2).
impl fmt::Debug for Removal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Removal")
            .field("account", &self.account)
            .field("deleted", &self.deleted)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

/// The question before removing an account.
#[derive(Clone, PartialEq, Eq)]
pub struct RemovalQuestion {
    /// The account.
    pub account: AccountId,
    /// Its address, for the title.
    pub address: String,
    /// What of its outgoing mail would be lost.
    pub unfinished: UnfinishedSends,
    /// Whether it has an encryption key, which goes with it.
    pub has_key: bool,
}

/// Ids and counts only: the address stays out of logs (ENGINEERING §2).
impl fmt::Debug for RemovalQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemovalQuestion")
            .field("account", &self.account)
            .field("unfinished", &self.unfinished)
            .field("has_key", &self.has_key)
            .finish_non_exhaustive()
    }
}

/// What the question warns of, if anything.
#[must_use]
pub fn removal_warning(asked: &RemovalQuestion, s: &Strings) -> Option<String> {
    let UnfinishedSends {
        uncertain,
        scheduled,
    } = asked.unfinished;
    let lines = [
        (uncertain > 0).then(|| (s.uncertain_sends_warning)(uncertain)),
        (scheduled > 0).then(|| (s.scheduled_sends_warning)(scheduled)),
        asked.has_key.then(|| s.remove_key_warning.to_owned()),
    ];
    let lines: Vec<_> = lines.into_iter().flatten().collect();
    (!lines.is_empty()).then(|| lines.join(" "))
}

/// "Removing… 120 of 500", or "Removing…" before the first batch.
#[must_use]
pub fn removal_progress(removal: &Removal, s: &Strings) -> String {
    if removal.total == 0 {
        s.removing.to_owned()
    } else {
        (s.removing_progress)(removal.deleted, removal.total)
    }
}

/// Applies an `AccountDeletion` event: moves the account's removal on,
/// and drops it when the last batch is done. Events for an account with
/// no removal here (one resumed at start) are ignored.
pub fn track_deletion(removals: &mut Vec<Removal>, account: AccountId, deleted: u32, total: u32) {
    let Some(index) = removals.iter().position(|r| r.account == account) else {
        return;
    };
    if deleted >= total {
        removals.remove(index);
    } else {
        let removal = &mut removals[index];
        removal.deleted = deleted;
        removal.total = total;
    }
}

/// What the notice line says when `remove_account` failed. `hidden`:
/// the account already left the list, so the next start finishes it.
#[must_use]
pub fn removal_failure(error: &CoreError, hidden: bool, s: &Strings) -> String {
    let text = match error {
        _ if hidden => s.remove_finishes_later,
        // The one `Validation` it returns: a send is running.
        CoreError::Validation(_) => s.remove_while_sending,
        other => error_text(s, other).headline,
    };
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, RU};

    #[test]
    fn removal_progress_text() {
        let mut removal = Removal::new(AccountId::new(), "me@pulse.example".into());
        assert_eq!(removal_progress(&removal, &EN), "Removing…");
        removal.deleted = 120;
        removal.total = 500;
        assert_eq!(removal_progress(&removal, &EN), "Removing… 120 of 500");
        assert_eq!(removal_progress(&removal, &RU), "Удаление… 120 из 500");
    }

    #[test]
    fn deletion_events_move_known_removals_only() {
        let (known, other) = (AccountId::new(), AccountId::new());
        let mut removals = vec![Removal::new(known, "me@pulse.example".into())];
        track_deletion(&mut removals, other, 1, 2);
        assert_eq!(
            (removals.len(), removals[0].deleted, removals[0].total),
            (1, 0, 0),
            "a removal resumed at start has no row"
        );
        track_deletion(&mut removals, known, 120, 500);
        assert_eq!((removals[0].deleted, removals[0].total), (120, 500));
        track_deletion(&mut removals, known, 500, 500);
        assert!(removals.is_empty(), "done");
    }

    #[test]
    fn a_failed_removal_says_what_happens_next() {
        let busy = CoreError::Validation("a send is running".into());
        assert_eq!(removal_failure(&busy, false, &EN), EN.remove_while_sending);
        let keychain = CoreError::Storage("keychain refused".into());
        assert_eq!(
            removal_failure(&keychain, true, &EN),
            EN.remove_finishes_later
        );
        assert_eq!(removal_failure(&keychain, false, &EN), EN.error_storage);
    }

    #[test]
    fn the_warning_names_every_loss() {
        let mut asked = RemovalQuestion {
            account: AccountId::new(),
            address: "me@pulse.example".into(),
            unfinished: UnfinishedSends::default(),
            has_key: true,
        };
        let key = removal_warning(&asked, &RU);
        assert_eq!(key.as_deref(), Some(RU.remove_key_warning));
        asked.has_key = false;
        let mut warning = |uncertain, scheduled| {
            asked.unfinished = UnfinishedSends {
                uncertain,
                scheduled,
            };
            removal_warning(&asked, &RU).unwrap_or_default()
        };
        assert_eq!(warning(0, 0), "");
        assert_eq!(warning(1, 0), (RU.uncertain_sends_warning)(1));
        assert!(warning(0, 1).starts_with("1 сообщение ждёт"));
        assert!(warning(0, 3).starts_with("3 сообщения ждут"));
        assert!(warning(0, 5).starts_with("5 сообщений ждут"));
        let both = warning(1, 2);
        assert!(both.contains("ушло ли 1") && both.contains("2 сообщения ждут"));
        assert!((EN.scheduled_sends_warning)(1).starts_with("1 message is"));
        assert!((EN.scheduled_sends_warning)(2).starts_with("2 messages are"));
    }

    #[test]
    fn the_uncertain_warning_counts_sends() {
        assert!((EN.uncertain_sends_warning)(1).starts_with("1 message may"));
        assert!((EN.uncertain_sends_warning)(3).starts_with("3 messages may"));
        assert!((RU.uncertain_sends_warning)(1).contains("ушло ли 1 сообщение"));
        assert!((RU.uncertain_sends_warning)(3).contains("ушли ли 3 сообщения"));
        assert!((RU.uncertain_sends_warning)(5).contains("ушли ли 5 сообщений"));
    }

    #[test]
    fn debug_shows_no_address() {
        let account = AccountId::new();
        let removal = Removal::new(account, "me@pulse.example".into());
        let question = RemovalQuestion {
            account,
            address: "me@pulse.example".into(),
            unfinished: UnfinishedSends {
                uncertain: 2,
                scheduled: 0,
            },
            has_key: false,
        };
        for shown in [format!("{removal:?}"), format!("{question:?}")] {
            assert!(!shown.contains("pulse.example"), "{shown}");
            assert!(shown.contains(&format!("{account:?}")), "{shown}");
        }
    }
}
