//! How much of the mailbox's history an account downloads: the choices on
//! offer and how they are stored.

use pulse_core::model::Account;

use crate::i18n::Strings;

/// A history depth on offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryDepth {
    /// The last 30 days.
    Month,
    /// The last 90 days: what a new account starts with.
    Quarter,
    /// The last year.
    Year,
    /// Everything.
    All,
}

impl HistoryDepth {
    /// Every choice, shallowest first, as the list shows them.
    pub const CHOICES: [Self; 4] = [Self::Month, Self::Quarter, Self::Year, Self::All];

    /// The days, as [`Account::history_days`] stores them.
    #[must_use]
    pub const fn days(self) -> Option<u32> {
        match self {
            Self::Month => Some(30),
            Self::Quarter => Some(Account::DEFAULT_HISTORY_DAYS),
            Self::Year => Some(365),
            Self::All => None,
        }
    }

    /// The shallowest choice that covers `days`: a stored value that is not
    /// on offer still shows, and saving it downloads no less.
    #[must_use]
    pub fn covering(days: Option<u32>) -> Self {
        Self::CHOICES
            .into_iter()
            .find(|choice| match (choice.days(), days) {
                (None, _) => true,
                (Some(offered), Some(stored)) => offered >= stored,
                (Some(_), None) => false,
            })
            .unwrap_or(Self::All)
    }

    /// The choice as the list names it.
    #[must_use]
    pub const fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Month => s.history_month,
            Self::Quarter => s.history_quarter,
            Self::Year => s.history_year,
            Self::All => s.history_all,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_depth_shows_as_the_choice_that_covers_it() {
        for choice in HistoryDepth::CHOICES {
            assert_eq!(HistoryDepth::covering(choice.days()), choice);
        }
        assert_eq!(HistoryDepth::covering(Some(45)), HistoryDepth::Quarter);
        assert_eq!(HistoryDepth::covering(Some(1_000)), HistoryDepth::All);
    }
}
