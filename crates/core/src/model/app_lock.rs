//! The app lock (ADR 0041): Pulse shows no mail until the owner of the Mac
//! confirms that it is them.

use std::time::Duration;

string_enum! {
    /// Whether Pulse locks, and after how long without use. If it does, it is
    /// locked when it starts, too.
    pub enum AutoLock {
        /// Never: there is no lock.
        Off => "off",
        /// After a minute.
        Minute => "1",
        /// After five minutes.
        FiveMinutes => "5",
        /// After a quarter of an hour.
        QuarterHour => "15",
        /// After an hour.
        Hour => "60",
    }
}

impl Default for AutoLock {
    /// Off: the user chooses to have it.
    fn default() -> Self {
        Self::Off
    }
}

impl AutoLock {
    /// How long Pulse stays open without use; `None` if it does not lock.
    #[must_use]
    pub const fn after(self) -> Option<Duration> {
        let minutes = match self {
            Self::Off => return None,
            Self::Minute => 1,
            Self::FiveMinutes => 5,
            Self::QuarterHour => 15,
            Self::Hour => 60,
        };
        Some(Duration::from_secs(minutes * 60))
    }
}

/// The lock as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppLock {
    /// What the user chose.
    pub auto: AutoLock,
    /// Nothing of the mail may be shown.
    pub locked: bool,
}

/// What came of asking whether the user is the owner of the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerAnswer {
    /// They are.
    Confirmed,
    /// They did not prove it, or closed the question.
    Refused,
    /// There is nothing to prove it with: the computer has no password.
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_off_never_locks_and_the_words_are_the_minutes() {
        assert_eq!(AutoLock::Off.after(), None);
        for auto in [
            AutoLock::Minute,
            AutoLock::FiveMinutes,
            AutoLock::QuarterHour,
            AutoLock::Hour,
        ] {
            let minutes = auto.after().unwrap().as_secs() / 60;
            assert_eq!(auto.as_str(), minutes.to_string());
            assert_eq!(AutoLock::parse(auto.as_str()), Some(auto));
        }
    }
}
