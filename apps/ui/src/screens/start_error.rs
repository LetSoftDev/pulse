//! Why Pulse cannot start (plan U15): one screen per cause, with *Quit*.

use dioxus::prelude::*;

use crate::components::{Logo, PrimaryButton};
use crate::context::use_strings;

/// Why Pulse cannot start; the client maps `pulse-runtime`'s start error
/// onto this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartProblem {
    /// Another Pulse holds the data folder.
    AlreadyRunning,
    /// The keychain refused access.
    KeychainUnavailable,
    /// The data exists but its key is gone.
    MasterKeyMissing,
    /// The stored key is not a key.
    MasterKeyDamaged,
    /// The key does not open the data, or the data is damaged.
    WrongKey,
    /// The database is empty or gone, its files are still there.
    DatabaseLost,
    /// Anything else (the log says what).
    Other,
}

/// The start-error screen.
#[component]
pub fn StartErrorScreen(problem: StartProblem, onquit: EventHandler<()>) -> Element {
    let s = use_strings();
    let (title, text) = match problem {
        StartProblem::AlreadyRunning => {
            (s.start_already_running_title, s.start_already_running_text)
        }
        StartProblem::KeychainUnavailable => (s.start_keychain_title, s.start_keychain_text),
        StartProblem::MasterKeyMissing => (s.start_key_missing_title, s.start_key_missing_text),
        StartProblem::MasterKeyDamaged => (s.start_key_damaged_title, s.start_key_damaged_text),
        StartProblem::WrongKey => (s.start_wrong_key_title, s.start_wrong_key_text),
        StartProblem::DatabaseLost => (s.start_lost_title, s.start_lost_text),
        StartProblem::Other => (s.start_other_title, s.start_other_text),
    };
    rsx! {
        main { class: "centered",
            div { class: "centered-card",
                Logo { size: 120 }
                h1 { class: "screen-title", {title} }
                p { class: "lead", {text} }
                PrimaryButton { label: s.quit, onclick: move |()| onquit.call(()) }
            }
        }
    }
}
