//! The *Files* tab: the files of every chat, with a search field and the
//! choice between photos and documents.

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::{AttachmentId, ConversationId, MessageId};

use crate::components::{
    FileAction, FileCard, FileRequest, FileState, NothingFound, SearchField, Segmented,
};
use crate::context::use_strings;
use crate::view::file_list::{FileMonth, FileRowView, KINDS, kind_names};
use crate::view::files::opens_safely;

/// The files pane. `months` match `search` and the `kind` chosen (its place
/// in [`KINDS`]); `None` until they are read. `onmore`, when there are
/// older files, lists more of them.
#[component]
pub fn FilesPane(
    search: String,
    kind: usize,
    months: Option<Vec<FileMonth>>,
    #[props(default)] file_states: HashMap<AttachmentId, FileState>,
    notice: Option<String>,
    onsearch: EventHandler<String>,
    onkind: EventHandler<usize>,
    onfile: EventHandler<FileRequest>,
    onshow: EventHandler<(ConversationId, MessageId)>,
    onmore: Option<EventHandler<()>>,
) -> Element {
    let s = use_strings();
    let narrowed = !search.trim().is_empty() || KINDS.get(kind).is_some_and(Option::is_some);
    rsx! {
        section { class: "conversation people", "aria-label": s.files,
            div { class: "people-main",
                h2 { class: "people-title", {s.files} }
                SearchField { value: search, label: s.search_files, oninput: move |text| onsearch.call(text) }
                Segmented {
                    label: s.files_kind,
                    options: kind_names(s),
                    selected: kind,
                    onselect: move |index| onkind.call(index),
                }
                if let Some(notice) = notice {
                    p { class: "notice", role: "status", {notice} }
                }
                if months.as_ref().is_some_and(Vec::is_empty) {
                    if narrowed {
                        NothingFound {}
                    } else {
                        p { class: "empty", {s.no_files} }
                    }
                }
                for (index, month) in months.into_iter().flatten().enumerate() {
                    section { key: "{month.title}", class: "people-section", "aria-labelledby": "files-{index}",
                        h3 { id: "files-{index}", class: "people-count", {month.title} }
                        ul { class: "person-files",
                            for file in month.files {
                                li { key: "{file.id}",
                                    FileRow {
                                        state: file_states.get(&file.id).cloned().unwrap_or_default(),
                                        file,
                                        onfile,
                                        onshow,
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(onmore) = onmore {
                    button { r#type: "button", class: "btn-text files-more", onclick: move |_| onmore.call(()), {s.show_more} }
                }
            }
        }
    }
}

#[component]
fn FileRow(
    file: FileRowView,
    state: FileState,
    onfile: EventHandler<FileRequest>,
    onshow: EventHandler<(ConversationId, MessageId)>,
) -> Element {
    let (id, message) = (file.id, file.message);
    let onopen = opens_safely(&file.name)
        .then(|| EventHandler::new(move |()| onfile.call(FileRequest::Open(id))));
    rsx! {
        FileCard {
            name: file.name,
            size: file.about,
            badge: file.badge,
            state,
            action: FileAction::Download,
            onshow: move |()| onshow.call(message),
            onopen,
            onaction: move |()| onfile.call(FileRequest::Download(id)),
        }
    }
}
