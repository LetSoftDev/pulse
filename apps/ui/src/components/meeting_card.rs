//! A meeting invitation on a bubble (ADR 0035).

use dioxus::prelude::*;

use super::file_card::{FileRequest, FileState};
use super::icon::{Icon, IconName};
use crate::context::use_strings;
use crate::view::meetings::MeetingView;

/// The meeting, and the button that gives it to the user's calendar app; not
/// for one that is cancelled or out of date. `state`: how far that got.
#[component]
pub fn MeetingCard(
    meeting: MeetingView,
    on_accent: bool,
    #[props(default)] state: FileState,
    onfile: EventHandler<FileRequest>,
) -> Element {
    let s = use_strings();
    let (message, file) = meeting.file;
    let label = format!("{}: {}", s.meeting_open, meeting.title);
    rsx! {
        div {
            class: if on_accent { "meeting-card on-accent" } else { "meeting-card" },
            class: if meeting.over.is_some() { "over" },
            role: "group",
            "aria-label": "{meeting.title}",
            div { class: "meeting-head",
                span { class: "file-tile", Icon { name: IconName::Calendar, size: 20 } }
                div { class: "meeting-text",
                    p { class: "meeting-title", {meeting.title.clone()} }
                    p { class: "meeting-when", {meeting.when} }
                    if let Some(repeats) = meeting.repeats {
                        p { {repeats} }
                    }
                    if let Some(note) = meeting.time_note {
                        p { {note} }
                    }
                    if let Some(place) = meeting.place {
                        p { {place} }
                    }
                    if let Some(organizer) = meeting.organizer {
                        p { {organizer} }
                    }
                }
            }
            if let Some(over) = meeting.over {
                p { class: "meeting-over", {over} }
            } else {
                button {
                    r#type: "button",
                    class: "btn-soft small",
                    "aria-label": "{label}",
                    disabled: state.is_busy(),
                    onclick: move |_| onfile.call(FileRequest::OpenMeeting(message, file)),
                    if state.is_busy() { {s.opening} } else { {s.meeting_open} }
                }
                if let FileState::Failed(reason) = &state {
                    p { class: "meeting-failed", role: "status", "{reason}" }
                }
            }
        }
    }
}
