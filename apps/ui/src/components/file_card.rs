//! A file on a bubble or in the composer (P13).

use dioxus::prelude::*;

use super::icon::{Icon, IconName};
use crate::context::use_strings;

/// Where a download of the file stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FileState {
    /// Nothing happened yet.
    #[default]
    Idle,
    /// Downloading or saving.
    Working,
    /// Saved to Downloads.
    Saved,
    /// It failed; the text says why.
    Failed(String),
}

/// What the card's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAction {
    /// Save it to Downloads (a received or sent file).
    Download,
    /// Take it off the draft (the composer).
    Remove,
}

/// A file card.
#[component]
pub fn FileCard(
    #[props(into)] name: String,
    #[props(into)] size: String,
    #[props(into)] badge: String,
    #[props(default)] on_accent: bool,
    #[props(default)] state: FileState,
    action: FileAction,
    onaction: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let (label, icon) = match action {
        FileAction::Download => ((s.download_file)(&name), IconName::Download),
        FileAction::Remove => ((s.remove_file)(&name), IconName::Close),
    };
    let (status, icon) = match &state {
        FileState::Idle => (size, icon),
        FileState::Working => (s.saving.to_owned(), icon),
        FileState::Saved => (s.saved.to_owned(), IconName::Check),
        FileState::Failed(reason) => (reason.clone(), icon),
    };
    let failed = matches!(state, FileState::Failed(_));
    rsx! {
        div { class: if on_accent { "file-card on-accent" } else { "file-card" },
            span { class: "file-tile", "aria-hidden": "true", {badge} }
            span { class: "file-text",
                span { class: "file-name", {name} }
                span {
                    class: if failed { "file-size danger" } else { "file-size" },
                    role: if state != FileState::Idle { "status" },
                    {status}
                }
            }
            button {
                r#type: "button",
                class: "file-action",
                "aria-label": "{label}",
                title: "{label}",
                disabled: state == FileState::Working,
                onclick: move |_| onaction.call(()),
                Icon { name: icon, size: 20 }
            }
        }
    }
}
