//! The card of a person: who they are, *Message*, their addresses, the
//! encryption keys and the files the two have sent each other.

use std::collections::HashMap;

use dioxus::prelude::*;
use pulse_core::{AccountId, AttachmentId};

use crate::components::{
    Avatar, AvatarSize, FileAction, FileCard, FileRequest, FileState, Icon, IconName, SoftButton,
    TextButton,
};
use crate::context::use_strings;
use crate::view::files::opens_safely;
use crate::view::key_check::PersonKeyRow;
use crate::view::people::{PersonCardView, PersonRowView};

/// The card. `notice` repeats the pane's line, for the narrow window
/// where the list is hidden.
#[component]
pub(super) fn PersonCard(
    card: PersonCardView,
    notice: Option<String>,
    busy: bool,
    copied: Option<String>,
    keys: Vec<PersonKeyRow>,
    file_states: HashMap<AttachmentId, FileState>,
    onback: EventHandler<()>,
    onmessage: EventHandler<PersonRowView>,
    oncopy: EventHandler<String>,
    onkey: EventHandler<(AccountId, String)>,
    onjoin: EventHandler<PersonRowView>,
    onseparate: EventHandler<String>,
    onfile: EventHandler<FileRequest>,
) -> Element {
    let s = use_strings();
    let person = card.person;
    let (addresses, joined) = (person.addresses(), person.clone());
    let several = addresses.len() > 1;
    rsx! {
        aside { class: "person-aside", "aria-label": "{person.title}",
            button { r#type: "button", class: "btn-text people-back", onclick: move |_| onback.call(()),
                Icon { name: IconName::Back, size: 20 }
                {s.people}
            }
            if let Some(notice) = notice {
                p { class: "notice people-back-notice", role: "status", {notice} }
            }
            div { class: "person-card",
                Avatar { initial: person.initial.clone(), tone: person.tone, photo: person.photo.clone(), size: AvatarSize::Large }
                div { class: "person-who",
                    h3 { {person.title.clone()} }
                    if let Some(since) = card.since {
                        p { {since} }
                    }
                }
                button {
                    r#type: "button",
                    class: "btn-primary person-message",
                    disabled: busy,
                    "aria-busy": if busy { "true" },
                    onclick: move |_| onmessage.call(person.clone()),
                    Icon { name: IconName::Chats, size: 20 }
                    {s.write_to_person}
                }
            }
            for address in addresses {
                Address {
                    key: "{address}",
                    copied: copied.as_ref() == Some(&address),
                    address,
                    several,
                    oncopy,
                    onseparate,
                }
            }
            div { class: "person-join",
                TextButton { label: s.join_with, onclick: move |()| onjoin.call(joined.clone()) }
            }
            for row in keys {
                PersonKey { key: "{row.account}-{row.address}", row, onkey }
            }
            if !card.files.is_empty() {
                section { class: "people-section", "aria-labelledby": "person-files",
                    h4 { id: "person-files", class: "people-count", {s.files} }
                    ul { class: "person-files",
                        for file in card.files {
                            li { key: "{file.id}",
                                FileCard {
                                    onopen: opens_safely(&file.name)
                                        .then(|| EventHandler::new(move |()| onfile.call(FileRequest::Open(file.id)))),
                                    name: file.name,
                                    size: file.about,
                                    badge: file.badge,
                                    state: file_states.get(&file.id).cloned().unwrap_or_default(),
                                    action: FileAction::Download,
                                    onaction: move |()| onfile.call(FileRequest::Download(file.id)),
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// How things stand with the person's encryption key, and a button to see
/// it.
#[component]
fn PersonKey(row: PersonKeyRow, onkey: EventHandler<(AccountId, String)>) -> Element {
    let s = use_strings();
    let of = (row.account, row.address.clone());
    rsx! {
        div { class: "person-contact",
            div { class: "person-text",
                span { class: "person-label", {s.key_label} }
                span { class: "person-key", "data-attention": if row.attention { "true" }, {row.status} }
                if row.names_address {
                    span { class: "person-address", {row.address} }
                }
                if let Some(address) = row.account_address {
                    span { class: "person-label", {address} }
                }
            }
            SoftButton {
                label: s.key_open,
                aria_label: (s.key_open_named)(&of.1),
                onclick: move |()| onkey.call(of.clone()),
            }
        }
    }
}

/// An address with a button that copies it, and one that takes it off a person
/// with `several`.
#[component]
fn Address(
    address: String,
    copied: bool,
    several: bool,
    oncopy: EventHandler<String>,
    onseparate: EventHandler<String>,
) -> Element {
    let s = use_strings();
    let (shown, separated) = (address.clone(), address.clone());
    rsx! {
        div { class: "person-contact",
            div { class: "person-text",
                span { class: "person-label", {s.email_label} }
                span { class: "person-email", {shown} }
            }
            button {
                r#type: "button",
                class: "person-copy",
                "aria-label": if several { (s.copy_named)(&address) } else { s.copy_address.to_owned() },
                title: s.copy_address,
                onclick: move |_| oncopy.call(address.clone()),
                Icon { name: if copied { IconName::Check } else { IconName::Copy }, size: 20 }
            }
            if several {
                SoftButton {
                    label: s.separate,
                    aria_label: (s.separate_named)(&separated),
                    onclick: move |()| onseparate.call(separated.clone()),
                }
            }
            span { class: "visually-hidden", role: "status", if copied { {s.copied} } }
        }
    }
}
