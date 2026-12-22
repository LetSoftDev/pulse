//! *Show original* (spec §3.2, plan U30): the message as its sender wrote
//! it, in a sandboxed frame over the conversation.

use dioxus::prelude::*;

use crate::components::{IconButton, IconName, TextButton};
use crate::context::use_strings;
use crate::view::original::PicturesNote;

/// The original's pane: *Back*, *Save original*, the remote-images note
/// with *Load remote images*, and the frame. `document` is the frame's
/// whole `srcdoc` (`None` while it loads, or when it cannot be shown:
/// `note` then says why); `remote_removed` counts the remote images left
/// out; `pictures` is the line about the message's own pictures; `notice`
/// is the conversation's notice line (*Saved to…*).
#[component]
pub fn OriginalPane(
    document: Option<String>,
    note: Option<String>,
    remote_removed: u32,
    pictures: Option<PicturesNote>,
    notice: Option<String>,
    onback: EventHandler<()>,
    onload_images: EventHandler<()>,
    onload_pictures: EventHandler<()>,
    onsave: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "conversation original", "aria-label": s.original_title,
            header { class: "conversation-header",
                IconButton { icon: IconName::Back, label: s.back, onclick: onback }
                h2 { class: "conversation-title", {s.original_title} }
                TextButton { label: s.save_original, onclick: onsave }
            }
            if remote_removed > 0 {
                div { class: "original-images",
                    span { class: "muted", {(s.remote_images_blocked)(remote_removed)} }
                    TextButton { label: s.load_remote_images, onclick: onload_images }
                }
            }
            if let Some(pictures) = pictures {
                div { class: "original-images",
                    span { class: "muted", role: "status", {pictures.text} }
                    if pictures.retry {
                        TextButton { label: s.try_again, onclick: onload_pictures }
                    }
                }
            }
            if let Some(note) = note {
                p { class: "notice", role: "status", {note} }
            }
            if let Some(document) = document {
                // `"sandbox": ""` is a literal attribute of the template
                // (dioxus-html has no typed `sandbox`), so it is on the
                // element before `srcdoc` is set. Empty: every restriction
                // on — no scripts, a unique origin, no forms, no popups,
                // no top navigation.
                iframe {
                    class: "original-frame",
                    title: s.original_title,
                    "sandbox": "",
                    srcdoc: document,
                }
            }
            if let Some(notice) = notice {
                p { class: "notice", role: "status", {notice} }
            }
        }
    }
}
