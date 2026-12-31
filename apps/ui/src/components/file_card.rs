//! A file on a bubble or in the composer (P13).

use dioxus::prelude::*;
use pulse_core::{AttachmentId, MessageId};

use super::icon::{Icon, IconName};
use crate::context::use_strings;
use crate::view::photos::PhotoState;

/// Where a download of the file stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FileState {
    /// Nothing happened yet.
    #[default]
    Idle,
    /// Downloading or saving.
    Working,
    /// Downloading and handing it to another app.
    Opening,
    /// Saved to Downloads.
    Saved,
    /// It failed; the text says why.
    Failed(String),
}

impl FileState {
    /// Whether it is being downloaded.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Working | Self::Opening)
    }
}

/// What the card's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAction {
    /// Save it to Downloads (a received or sent file).
    Download,
    /// Take it off the draft (the composer).
    Remove,
    /// Take its message back while it is being sent.
    StopSending,
}

/// What the user asked of a received or sent file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRequest {
    /// Save it to Downloads.
    Download(AttachmentId),
    /// Open it in another app.
    Open(AttachmentId),
    /// Give the meeting in this calendar file of a message to the calendar
    /// app.
    OpenMeeting(MessageId, AttachmentId),
}

/// A file card; a photo's tile shows it in place of the badge. With
/// `onopen`, an *Open* button stands before the action (offered only for
/// documents and media); with `onshow`, one that shows it in its chat.
/// `percent` draws the bar of a file being sent.
#[component]
pub fn FileCard(
    #[props(into)] name: String,
    #[props(into)] size: String,
    #[props(into)] badge: String,
    #[props(default)] photo: PhotoState,
    #[props(default)] on_accent: bool,
    #[props(default)] state: FileState,
    #[props(default)] percent: Option<u8>,
    action: FileAction,
    #[props(default)] disabled: bool,
    onaction: EventHandler<()>,
    #[props(default)] onopen: Option<EventHandler<()>>,
    #[props(default)] onshow: Option<EventHandler<()>>,
) -> Element {
    let s = use_strings();
    let (label, icon) = match action {
        FileAction::Download => ((s.download_file)(&name), IconName::Download),
        FileAction::Remove => ((s.remove_file)(&name), IconName::Close),
        FileAction::StopSending => (s.cancel_sending.to_owned(), IconName::Close),
    };
    let open_label = (s.open_file)(&name);
    let show_label = format!("{}: {name}", s.show_in_chat);
    let (status, icon) = match &state {
        FileState::Idle => (size, icon),
        FileState::Working => (s.saving.to_owned(), icon),
        FileState::Opening => (s.opening.to_owned(), icon),
        FileState::Saved => (s.saved.to_owned(), IconName::Check),
        FileState::Failed(reason) => (reason.clone(), icon),
    };
    let failed = matches!(state, FileState::Failed(_));
    let busy = state.is_busy();
    rsx! {
        div { class: if on_accent { "file-card on-accent" } else { "file-card" },
            span { class: "file-tile", "aria-hidden": "true",
                if let Some(photo) = photo.ready() {
                    img { src: "{photo.src}", alt: "" }
                } else {
                    {badge}
                }
            }
            span { class: "file-text",
                span { class: "file-name", {name} }
                span {
                    class: if failed { "file-size danger" } else { "file-size" },
                    role: if state != FileState::Idle { "status" },
                    {status}
                }
                if let Some(percent) = percent {
                    span {
                        class: "file-progress",
                        role: "progressbar",
                        "aria-label": "{s.status_sending}",
                        "aria-valuenow": "{percent}",
                        "aria-valuemin": "0",
                        "aria-valuemax": "100",
                        span { style: "width: {percent}%" }
                    }
                }
            }
            if let Some(onshow) = onshow {
                button {
                    r#type: "button",
                    class: "file-action",
                    "aria-label": "{show_label}",
                    title: s.show_in_chat,
                    onclick: move |_| onshow.call(()),
                    Icon { name: IconName::Chats, size: 20 }
                }
            }
            if let Some(onopen) = onopen {
                button {
                    r#type: "button",
                    class: "file-action",
                    "aria-label": "{open_label}",
                    title: "{open_label}",
                    disabled: busy,
                    onclick: move |_| onopen.call(()),
                    Icon { name: IconName::Open, size: 20 }
                }
            }
            button {
                r#type: "button",
                class: "file-action",
                "aria-label": "{label}",
                title: "{label}",
                disabled: busy || disabled,
                onclick: move |_| onaction.call(()),
                Icon { name: icon, size: 20 }
            }
        }
    }
}
