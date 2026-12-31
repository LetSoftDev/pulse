//! The composer (P10, P12 Quote, P13 Draft and Files): attach, text,
//! send; the recipients, the reply chip and the attached files above.

use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::EmailAddress;

use super::buttons::SoftButton;
use super::fields::use_focus_on_change;
use super::file_card::{FileAction, FileCard};
use super::icon::{Icon, IconName};
use super::sender::{AddressPicker, SignatureLine};
use super::typed::TypedTextArea;
use crate::context::use_strings;
use crate::view::address_choice::AddressChoice;
use crate::view::keys::{ComposerKey, composer_action, is_plain};
use crate::view::lock::LockView;
use crate::view::photos::PhotoState;
use crate::view::picked::{ANY_FILE, in_order};
use crate::view::recipients::RecipientsView;
use crate::view::timeline::QuoteView;

/// A file attached to the draft, as the composer shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct ComposerFile {
    /// Its name.
    pub name: String,
    /// Its size, formatted.
    pub size: String,
    /// Its type badge.
    pub badge: String,
    /// Its picture, when it is a photo.
    pub photo: PhotoState,
}

/// The composer. Enter sends, Shift+Enter adds a line, nothing happens
/// while an input method composes; Escape drops the reply. `answers_encrypted`
/// warns that the answer goes out in the clear, unless the `lock` is closed;
/// a lock that holds the message back says why, and nothing can be sent;
/// `onkey` shows the key of the person it waits for. `sender` is there when
/// the user has several addresses, `receiver` when the person has; the `signature` shows once there is
/// something to send, and `onunsign` drops it. Each change of `focus`
/// moves the keyboard focus to the text. A slash calls `onslash`,
/// and is typed only if that returns false.
#[component]
pub fn Composer(
    #[props(into)] text: String,
    files: Vec<ComposerFile>,
    reply: Option<QuoteView>,
    #[props(default)] recipients: Option<RecipientsView>,
    #[props(default)] sender: Option<AddressChoice>,
    #[props(default)] receiver: Option<AddressChoice>,
    #[props(default)] signature: Option<String>,
    #[props(default)] answers_encrypted: bool,
    #[props(default)] lock: Option<LockView>,
    can_send: bool,
    #[props(default)] busy: bool,
    #[props(default)] focus: u64,
    oninput: EventHandler<String>,
    onsend: EventHandler<()>,
    onsend_later: EventHandler<()>,
    onattach: EventHandler<Vec<FileData>>,
    onremove_file: EventHandler<usize>,
    onclear_reply: EventHandler<()>,
    onlock: EventHandler<()>,
    onkey: EventHandler<EmailAddress>,
    #[props(default)] onfrom: EventHandler<usize>,
    #[props(default)] onto: EventHandler<usize>,
    #[props(default)] onunsign: EventHandler<()>,
    #[props(default)] onslash: Callback<(), bool>,
) -> Element {
    let s = use_strings();
    let signature = signature.filter(|_| !text.trim().is_empty() || !files.is_empty());
    let ask_about = lock.as_ref().and_then(|lock| lock.ask_about.clone());
    let closed = lock.as_ref().is_some_and(|lock| lock.closed);
    let held = lock.as_ref().and_then(|lock| lock.held.clone());
    let can_send = can_send && held.is_none();
    let note =
        held.or_else(|| (answers_encrypted && !closed).then(|| s.reply_not_encrypted.to_owned()));
    rsx! {
        div { class: "composer",
            if let Some(choice) = sender {
                AddressPicker { label: s.from_address, choice, busy, onpick: onfrom }
            }
            if let Some(choice) = receiver {
                AddressPicker { label: s.to_address, choice, busy, onpick: onto }
            }
            if let Some(recipients) = recipients {
                RecipientList { recipients }
            }
            if let Some(reply) = reply {
                ReplyChip { reply, onclear_reply }
            }
            if let Some(note) = note {
                p { class: "composer-note", role: "status", {note} }
            }
            if let Some(address) = ask_about {
                div { class: "composer-ask",
                    SoftButton {
                        label: s.lock_look_at_key,
                        onclick: move |()| onkey.call(address.clone()),
                    }
                }
            }
            if !files.is_empty() {
                AttachedFiles { files, onremove_file }
            }
            div { class: "composer-row",
                label { class: "btn-icon attach", title: s.attach,
                    input {
                        r#type: "file",
                        accept: ANY_FILE,
                        multiple: true,
                        class: "visually-hidden",
                        "aria-label": s.attach,
                        disabled: busy,
                        onchange: move |event| onattach.call(in_order(event.files())),
                    }
                    Icon { name: IconName::Plus }
                }
                MessageText { text, encrypted: closed, can_send, busy, focus, oninput, onsend, onclear_reply, onslash }
                if lock.is_some() {
                    LockButton { closed, busy, onclick: onlock }
                }
                if can_send {
                    button {
                        r#type: "button",
                        class: "btn-icon",
                        "aria-label": s.send_later,
                        title: s.send_later,
                        disabled: busy,
                        onclick: move |_| onsend_later.call(()),
                        Icon { name: IconName::Clock }
                    }
                }
                button {
                    r#type: "button",
                    class: "btn-icon accent",
                    "aria-label": s.send,
                    title: s.send,
                    disabled: !can_send || busy,
                    onclick: move |_| onsend.call(()),
                    Icon { name: IconName::Send }
                }
            }
            if let Some(text) = signature {
                SignatureLine { text, busy, onremove: onunsign }
            }
        }
    }
}

/// The lock: pressed while messages go out encrypted.
#[component]
fn LockButton(closed: bool, busy: bool, onclick: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        button {
            r#type: "button",
            class: "btn-icon",
            "aria-label": s.lock_label,
            "aria-pressed": if closed { "true" } else { "false" },
            title: if closed { s.lock_closed } else { s.lock_open },
            disabled: busy,
            onclick: move |_| onclick.call(()),
            Icon { name: if closed { IconName::Lock } else { IconName::Unlocked } }
        }
    }
}

/// Whom the message goes to; opens into everyone's address.
#[component]
fn RecipientList(recipients: RecipientsView) -> Element {
    rsx! {
        details { class: "recipients",
            summary { {recipients.summary} }
            ul {
                for person in recipients.people {
                    li { {person} }
                }
            }
        }
    }
}

/// The message replied to, above the text, with a button to drop it.
#[component]
fn ReplyChip(reply: QuoteView, onclear_reply: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "reply-chip",
            div { class: "quote",
                span { class: "quote-author", {(s.reply_to)(&reply.author)} }
                span { class: "quote-text", {reply.text} }
            }
            button {
                r#type: "button",
                class: "btn-icon",
                "aria-label": s.remove_reply,
                title: s.remove_reply,
                onclick: move |_| onclear_reply.call(()),
                Icon { name: IconName::Close }
            }
        }
    }
}

/// The files attached to the draft, each with a remove button.
#[component]
fn AttachedFiles(files: Vec<ComposerFile>, onremove_file: EventHandler<usize>) -> Element {
    rsx! {
        div { class: "composer-files",
            for (index, file) in files.into_iter().enumerate() {
                FileCard {
                    key: "{index}",
                    name: file.name,
                    size: file.size,
                    badge: file.badge,
                    photo: file.photo,
                    action: FileAction::Remove,
                    onaction: move |()| onremove_file.call(index),
                }
            }
        }
    }
}

/// The text field, growing up to six rows, with the keys of [`Composer`].
#[component]
fn MessageText(
    text: String,
    encrypted: bool,
    can_send: bool,
    busy: bool,
    focus: u64,
    oninput: EventHandler<String>,
    onsend: EventHandler<()>,
    onclear_reply: EventHandler<()>,
    onslash: Callback<(), bool>,
) -> Element {
    let s = use_strings();
    let mut field = use_focus_on_change(focus);
    let placeholder = if encrypted {
        s.encrypted_placeholder
    } else {
        s.message_placeholder
    };
    let rows = text.lines().count().clamp(1, 6).to_string();
    rsx! {
        TypedTextArea {
            "aria-label": s.message_placeholder,
            placeholder,
            rows: "{rows}",
            // Read-only while a send is in flight: what is sent
            // is what was shown.
            readonly: busy,
            value: "{text}",
            onmounted: move |event: MountedEvent| field.set(Some(event.data())),
            oninput: move |text| oninput.call(text),
            onkeydown: move |event: KeyboardEvent| {
                let key = event.key().to_string();
                match composer_action(&key, event.modifiers().shift(), event.is_composing()) {
                    ComposerKey::Send => {
                        event.prevent_default();
                        if can_send && !busy {
                            onsend.call(());
                        }
                    }
                    ComposerKey::Slash => {
                        if !busy && is_plain(event.modifiers()) && onslash.call(()) {
                            event.prevent_default();
                        }
                    }
                    ComposerKey::ClearReply => onclear_reply.call(()),
                    ComposerKey::Newline | ComposerKey::None => {}
                }
            },
        }
    }
}
