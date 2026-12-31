//! The app lock in Settings (ADR 0041): the choices, and what is said about
//! them.

use pulse_core::model::AutoLock;

use crate::i18n::Strings;

/// When Pulse may lock, never first.
pub const AUTO_LOCKS: [AutoLock; 5] = [
    AutoLock::Off,
    AutoLock::Minute,
    AutoLock::FiveMinutes,
    AutoLock::QuarterHour,
    AutoLock::Hour,
];

/// The system's question whether the user is the owner of this Mac.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OwnerQuestion {
    /// Not asked, or answered; a no needs no words.
    #[default]
    Idle,
    /// The system asks.
    Asking,
    /// It could not ask, or the answer could not be kept: why.
    Failed(&'static str),
    /// The lock was to be turned on, but this Mac has no password.
    NoPassword,
    /// The lock opened without a check: this Mac has no password any more.
    Unprotected,
}

/// A choice as the list names it.
#[must_use]
pub const fn auto_lock_label(auto: AutoLock, s: &Strings) -> &'static str {
    match auto {
        AutoLock::Off => s.app_lock_never,
        AutoLock::Minute => s.app_lock_minute,
        AutoLock::FiveMinutes => s.app_lock_five_minutes,
        AutoLock::QuarterHour => s.app_lock_quarter_hour,
        AutoLock::Hour => s.app_lock_hour,
    }
}

/// What is under the setting: why it did not change, else what it does.
#[must_use]
pub const fn lock_note(question: OwnerQuestion, s: &Strings) -> &'static str {
    match question {
        OwnerQuestion::Failed(why) => why,
        OwnerQuestion::NoPassword => s.app_lock_no_password,
        OwnerQuestion::Idle | OwnerQuestion::Asking | OwnerQuestion::Unprotected => {
            s.app_lock_about
        }
    }
}
