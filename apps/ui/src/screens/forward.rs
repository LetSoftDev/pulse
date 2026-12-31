//! P12 *Forward message*: who to, an optional message, what is forwarded.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::components::{
    FieldKind, PeopleList, Quote, Select, Switch, TextArea, TextButton, TextField,
};
use crate::context::use_strings;
use crate::view::address_choice::AddressChoice;
use crate::view::people::PersonRowView;
use crate::view::timeline::QuoteView;

/// The forward pane. `sender` is there when the user has several addresses. `to` is the field; `people` match it, and choosing
/// one only fills it in. Mail leaves with the *Forward* button alone:
/// Enter in the field sends nothing, since what is typed so far can be a
/// valid address of someone else (`anna@pulse.co` on the way to `.com`).
/// `addressed` says whether `to` is an address; `quote` is the forwarded
/// message, `has_files` whether it has files (they go along); `sealed`
/// whether it goes out encrypted; `reveals` is there for a message that was
/// encrypted and would go out in the clear: whether the user agreed to that;
/// `can_send` whether everything is there to send it; `notice` is the
/// pane's notice line (a forward that could not be sent).
#[component]
pub fn ForwardPane(
    #[props(default)] sender: Option<AddressChoice>,
    to: String,
    addressed: bool,
    people: Vec<PersonRowView>,
    text: String,
    quote: QuoteView,
    has_files: bool,
    #[props(default)] sealed: bool,
    #[props(into)] reveals: Option<bool>,
    can_send: bool,
    #[props(default)] busy: bool,
    notice: Option<String>,
    #[props(default)] onfrom: EventHandler<usize>,
    onto: EventHandler<String>,
    ontext: EventHandler<String>,
    onreveal: EventHandler<bool>,
    onsend: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let searching = !to.trim().is_empty();
    // Offered until one is chosen; a new address needs no "nobody found".
    let chosen = people.iter().any(|person| person.address == to.trim());
    let offered = !chosen && !(addressed && people.is_empty());
    let mut text_field = use_signal(|| None::<Rc<MountedData>>);
    rsx! {
        section { class: "conversation new-chat", "aria-label": s.forward_title,
            header { class: "conversation-header",
                h2 { class: "pane-title", {s.forward_title} }
                TextButton { label: s.cancel, disabled: busy, onclick: oncancel }
            }
            form {
                class: "new-chat-body",
                "novalidate": true,
                onsubmit: |event| event.prevent_default(),
                div { class: "address-field",
                    TextField {
                        id: "forward-to",
                        label: s.new_chat_field,
                        value: to,
                        kind: FieldKind::Text,
                        disabled: busy,
                        autofocus: true,
                        oninput: move |to| onto.call(to),
                    }
                }
                if offered {
                    PeopleList {
                        people,
                        searching,
                        busy,
                        onchoose: move |person: PersonRowView| {
                            onto.call(person.address);
                            // The pressed button goes away: the focus
                            // moves on to the next field.
                            if let Some(field) = text_field() {
                                spawn(async move {
                                    let _ = field.set_focus(true).await;
                                });
                            }
                        },
                    }
                }
                if let Some(sender) = sender {
                    Select {
                        label: s.from_address,
                        options: sender.options,
                        selected: sender.selected,
                        disabled: busy,
                        onselect: onfrom,
                    }
                }
                TextArea {
                    id: "forward-text",
                    label: s.forward_text,
                    value: text,
                    disabled: busy,
                    onmounted: move |event: MountedEvent| text_field.set(Some(event.data())),
                    oninput: move |text| ontext.call(text),
                }
                div { class: "forward-source",
                    Quote { quote, on_accent: false }
                    span { class: "field-hint", {s.forward_plain} }
                    if has_files {
                        span { class: "field-hint", {s.forward_files} }
                    }
                    if sealed {
                        span { class: "field-hint", role: "status", {s.forward_sealed} }
                    }
                }
                if let Some(checked) = reveals {
                    Switch {
                        label: s.forward_reveal,
                        note: s.forward_reveal_note,
                        checked,
                        disabled: busy,
                        onchange: onreveal,
                    }
                }
                if let Some(notice) = notice {
                    p { class: "notice", role: "status", {notice} }
                }
                button {
                    r#type: "button",
                    class: "btn-primary",
                    disabled: !can_send || busy,
                    "aria-busy": if busy { "true" },
                    onclick: move |_| onsend.call(()),
                    {s.forward_send}
                }
            }
        }
    }
}
