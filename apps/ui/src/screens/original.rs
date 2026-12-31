//! *Show original* (spec §3.2, plan U30): the message as its sender wrote
//! it, in a sandboxed frame over the conversation.

use dioxus::prelude::*;

use crate::components::{IconButton, IconName, TextButton};
use crate::context::use_strings;
use crate::view::original::{PicturesNote, RemoteNote};

/// The original's pane: *Back*, *Print…* (while there is a frame), *Save original*, the line about remote
/// images, and the frame. `document` is the frame's
/// whole `srcdoc` (`None` while it loads, or when it cannot be shown:
/// `note` then says why); `remote` is the line about remote images, whose
/// choice for the sender `onremember` gets (`true`: always load);
/// `pictures` is the line about the message's own pictures; `notice`
/// is the conversation's notice line (*Saved to…*).
#[component]
pub fn OriginalPane(
    document: Option<String>,
    note: Option<String>,
    remote: Option<RemoteNote>,
    pictures: Option<PicturesNote>,
    notice: Option<String>,
    onback: EventHandler<()>,
    onload_images: EventHandler<()>,
    onremember: EventHandler<bool>,
    onload_pictures: EventHandler<()>,
    onprint: EventHandler<()>,
    onsave: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "conversation original", "aria-label": s.original_title,
            header { class: "conversation-header",
                IconButton { icon: IconName::Back, label: s.back, onclick: onback }
                h2 { class: "conversation-title", {s.original_title} }
                if document.is_some() {
                    TextButton { label: s.print, onclick: onprint }
                }
                TextButton { label: s.save_original, onclick: onsave }
            }
            if let Some(remote) = remote {
                RemoteLine { remote, onload_images, onremember }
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

/// The line about remote images with its buttons.
#[component]
fn RemoteLine(
    remote: RemoteNote,
    onload_images: EventHandler<()>,
    onremember: EventHandler<bool>,
) -> Element {
    let s = use_strings();
    // The images are shown, and these are not.
    let and_trackers = |text: String, trackers| match trackers {
        0 => text,
        _ => format!("{text} {}", (s.trackers_removed)(trackers)),
    };
    let (text, load, always, stop) = match remote {
        RemoteNote::Blocked {
            count,
            trackers,
            sender,
        } => {
            let text = (s.remote_images_blocked)(count, trackers);
            (text, true, sender, false)
        }
        RemoteNote::Trackers { count } => ((s.trackers_removed)(count), false, None, false),
        RemoteNote::Loaded { trackers, sender } => {
            let text = and_trackers(s.remote_images_loaded.to_owned(), trackers);
            (text, false, Some(sender), false)
        }
        RemoteNote::Remembered { trackers, sender } => {
            let text = and_trackers((s.remote_images_remembered)(&sender), trackers);
            (text, false, None, true)
        }
    };
    rsx! {
        div { class: "original-images",
            span { class: "muted", role: "status", {text} }
            if load {
                TextButton { label: s.load_remote_images, onclick: onload_images }
            }
            if let Some(sender) = always {
                TextButton {
                    label: (s.always_load_images_from)(&sender),
                    onclick: move |()| onremember.call(true),
                }
            }
            if stop {
                TextButton {
                    label: s.stop_loading_images,
                    onclick: move |()| onremember.call(false),
                }
            }
        }
    }
}
