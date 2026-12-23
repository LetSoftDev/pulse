//! The photos of a message that has nothing but photos (P13): tiles two in
//! a row, or one photo as wide as the bubble. A click opens the photo; the
//! corner button saves it.

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::AttachmentId;

use super::file_card::{FileRequest, FileState};
use super::icon::{Icon, IconName};
use crate::context::use_strings;
use crate::view::photos::tile_ratio;
use crate::view::timeline::FileView;

/// The tiles of `photos`.
#[component]
pub fn PhotoGrid(
    photos: Vec<FileView>,
    file_states: HashMap<AttachmentId, FileState>,
    onfile: EventHandler<FileRequest>,
) -> Element {
    let lone = photos.len() == 1;
    rsx! {
        div { class: if lone { "photo-grid lone" } else { "photo-grid" },
            for photo in photos {
                PhotoTile {
                    key: "{photo.id}",
                    state: file_states.get(&photo.id).cloned().unwrap_or_default(),
                    lone,
                    photo,
                    onfile,
                }
            }
        }
    }
}

/// One photo; a quiet field until its preview is there.
#[component]
fn PhotoTile(
    photo: FileView,
    lone: bool,
    state: FileState,
    onfile: EventHandler<FileRequest>,
) -> Element {
    let s = use_strings();
    let id = photo.id;
    let (open_label, save_label) = ((s.open_file)(&photo.name), (s.download_file)(&photo.name));
    let ratio = lone.then(|| {
        let (width, height) = tile_ratio(photo.photo.ready());
        format!("aspect-ratio: {width} / {height}")
    });
    let busy = matches!(state, FileState::Working | FileState::Opening);
    let status = match &state {
        FileState::Idle => None,
        FileState::Working => Some(s.saving.to_owned()),
        FileState::Opening => Some(s.opening.to_owned()),
        FileState::Saved => Some(s.saved.to_owned()),
        FileState::Failed(reason) => Some(reason.clone()),
    };
    rsx! {
        div { class: "photo", style: ratio,
            // The button's label names the photo.
            if photo.opens {
                button {
                    r#type: "button",
                    class: "photo-open",
                    "aria-label": "{open_label}",
                    title: "{photo.name}",
                    disabled: busy,
                    onclick: move |_| onfile.call(FileRequest::Open(id)),
                    if let Some(ready) = photo.photo.ready() {
                        img { src: "{ready.src}", alt: "" }
                    }
                }
            } else if let Some(ready) = photo.photo.ready() {
                img { src: "{ready.src}", alt: "{photo.name}" }
            }
            button {
                r#type: "button",
                class: "photo-save",
                "aria-label": "{save_label}",
                title: "{save_label}",
                disabled: busy,
                onclick: move |_| onfile.call(FileRequest::Download(id)),
                Icon { name: IconName::Download, size: 20 }
            }
            if let Some(status) = status {
                span { class: "photo-status", role: "status", {status} }
            }
        }
    }
}
