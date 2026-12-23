//! The files of a message bubble (P13): photos alone as pictures, anything
//! else as cards; all of a few, the first of many with *Show more*.

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::{AttachmentId, OutboxJobId};

use super::file_card::{FileAction, FileCard, FileRequest, FileState};
use super::photo_grid::PhotoGrid;
use crate::context::use_strings;
use crate::view::photos::PhotoState;
use crate::view::timeline::FileView;

/// More files than this fold.
const UNFOLDED: usize = 3;
/// How many show while folded.
const FOLDED: usize = 2;
/// Photos are looked at, not read: more of them show, and as many while
/// folded.
const PHOTOS: usize = 4;

/// The photos or file cards, and with many of them the button that shows the rest
/// or hides it again (it stays, so the focus does too).
#[component]
pub fn BubbleFiles(
    files: Vec<FileView>,
    on_accent: bool,
    file_states: HashMap<AttachmentId, FileState>,
    onfile: EventHandler<FileRequest>,
    onstop: EventHandler<OutboxJobId>,
) -> Element {
    let s = use_strings();
    let mut all = use_signal(|| false);
    // Being sent, photos are cards too: those have the bar.
    let photos = files
        .iter()
        .all(|file| file.photo != PhotoState::None && file.upload.is_none());
    let (unfolded, folded) = if photos {
        (PHOTOS, PHOTOS)
    } else {
        (UNFOLDED, FOLDED)
    };
    let folds = files.len() > unfolded;
    let shown = if folds && !all() { folded } else { files.len() };
    let more = files.len() - shown;
    let files: Vec<FileView> = files.into_iter().take(shown).collect();
    rsx! {
        if photos {
            PhotoGrid { photos: files, file_states, onfile }
        } else {
            for file in files {
                FileCard {
                    key: "{file.id}",
                    name: file.name,
                    size: file.size,
                    badge: file.badge,
                    photo: file.photo,
                    on_accent,
                    state: file_states.get(&file.id).cloned().unwrap_or_default(),
                    percent: file.upload.and_then(|upload| upload.percent),
                    action: if file.upload.is_some() { FileAction::StopSending } else { FileAction::Download },
                    disabled: file.upload.is_some_and(|upload| !upload.stoppable),
                    onaction: move |()| match file.upload {
                        Some(upload) => onstop.call(upload.job),
                        None => onfile.call(FileRequest::Download(file.id)),
                    },
                    onopen: (file.opens && file.upload.is_none()).then(|| EventHandler::new(move |()| onfile.call(FileRequest::Open(file.id)))),
                }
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
