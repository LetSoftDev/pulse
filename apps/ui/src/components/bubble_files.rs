//! The files of a message bubble (P13): all of a few, the first two of
//! many with *Show more*.

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::AttachmentId;

use super::file_card::{FileAction, FileCard, FileRequest, FileState};
use crate::context::use_strings;
use crate::view::timeline::FileView;

/// More files than this fold.
const UNFOLDED: usize = 3;
/// How many show while folded.
const FOLDED: usize = 2;

/// The file cards, and with many of them the button that shows the rest
/// or hides it again (it stays, so the focus does too).
#[component]
pub fn BubbleFiles(
    files: Vec<FileView>,
    on_accent: bool,
    file_states: HashMap<AttachmentId, FileState>,
    onfile: EventHandler<FileRequest>,
) -> Element {
    let s = use_strings();
    let mut all = use_signal(|| false);
    let folds = files.len() > UNFOLDED;
    let shown = if folds && !all() { FOLDED } else { files.len() };
    let more = files.len() - shown;
    rsx! {
        for file in files.into_iter().take(shown) {
            FileCard {
                key: "{file.id}",
                name: file.name,
                size: file.size,
                badge: file.badge,
                on_accent,
                state: file_states.get(&file.id).cloned().unwrap_or_default(),
                action: FileAction::Download,
                onaction: move |()| onfile.call(FileRequest::Download(file.id)),
                onopen: file.opens.then(|| EventHandler::new(move |()| onfile.call(FileRequest::Open(file.id)))),
            }
        }
        if folds {
            button {
                r#type: "button",
                class: "more-files",
                "aria-expanded": if all() { "true" } else { "false" },
                onclick: move |_| all.toggle(),
                if all() { {s.show_fewer_files} } else { {(s.show_more_files)(more)} }
            }
        }
    }
}
