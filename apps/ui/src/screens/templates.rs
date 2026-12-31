//! The dialogs of the user's templates: the list to take one from, and the
//! form of one.

use std::rc::Rc;

use dioxus::html::{ScrollBehavior, ScrollLogicalPosition, ScrollToOptions};
use dioxus::prelude::*;
use pulse_core::TemplateId;

use crate::components::typed::TypedInput;
use crate::components::{ConfirmDialog, FieldKind, TextArea, TextButton, TextField};
use crate::context::use_strings;
use crate::view::keys::NavKey;
use crate::view::templates::{TemplateForm, TemplatePick, TemplateRow};

/// The id of the list, which the search field names.
const LIST: &str = "template-list";

/// A modal dialog: the templates that match the search, `rows`. The arrows
/// move the mark, Enter takes the marked one, Escape cancels.
#[component]
pub fn TemplatePicker(
    pick: TemplatePick,
    rows: Vec<TemplateRow>,
    onsearch: EventHandler<String>,
    onstep: EventHandler<NavKey>,
    onchoose: EventHandler<TemplateId>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let marked = pick.marked;
    rsx! {
        div {
            class: "dialog-backdrop",
            // Keeps Escape heard after a click beside the controls.
            tabindex: "-1",
            onkeydown: move |event| {
                if event.key() == Key::Escape && !event.is_composing() {
                    event.prevent_default();
                    oncancel.call(());
                }
            },
            div {
                class: "dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "dialog-title",
                h2 { id: "dialog-title", class: "dialog-title", {s.template_insert} }
                PickerSearch { search: pick.search, marked: rows.get(marked).map(|row| row.id), onsearch, onstep, onchoose }
                if rows.is_empty() {
                    p { class: "empty", role: "status", {s.search_no_results} }
                }
                ul { id: LIST, class: "template-list", role: "listbox", "aria-label": s.templates,
                    for (index, row) in rows.into_iter().enumerate() {
                        PickerRow { key: "{row.id}", marked: index == marked, onchoose, row }
                    }
                }
                div { class: "dialog-actions",
                    TextButton { label: s.cancel, onclick: oncancel }
                }
            }
        }
    }
}

fn option_id(id: TemplateId) -> String {
    format!("template-{id}")
}

/// The field that keeps the focus while the arrows move through the list.
#[component]
fn PickerSearch(
    search: String,
    marked: Option<TemplateId>,
    onsearch: EventHandler<String>,
    onstep: EventHandler<NavKey>,
    onchoose: EventHandler<TemplateId>,
) -> Element {
    let s = use_strings();
    rsx! {
        div {
            class: "field",
            onkeydown: move |event| {
                if event.is_composing() {
                    return;
                }
                let step = match event.key() {
                    Key::ArrowUp => NavKey::Up,
                    Key::ArrowDown => NavKey::Down,
                    Key::Enter => {
                        event.prevent_default();
                        if let Some(marked) = marked {
                            onchoose.call(marked);
                        }
                        return;
                    }
                    _ => return,
                };
                event.prevent_default();
                onstep.call(step);
            },
            label { class: "field-label", r#for: "template-search", {s.template_search} }
            TypedInput {
                id: "template-search",
                class: "field-input",
                r#type: "text",
                autocomplete: "off",
                role: "combobox",
                "aria-expanded": if marked.is_some() { "true" } else { "false" },
                "aria-controls": LIST,
                "aria-activedescendant": marked.map(option_id),
                value: search,
                onmounted: move |event: MountedEvent| async move {
                    let _ = event.data().set_focus(true).await;
                },
                oninput: move |text| onsearch.call(text),
            }
        }
    }
}

/// A template to take; scrolled to when it gets the mark.
#[component]
fn PickerRow(row: TemplateRow, marked: bool, onchoose: EventHandler<TemplateId>) -> Element {
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    use_effect(use_reactive!(|marked| {
        let Some(element) = element().filter(|_| marked) else {
            return;
        };
        spawn(async move {
            let options = ScrollToOptions {
                behavior: ScrollBehavior::Instant,
                vertical: ScrollLogicalPosition::Nearest,
                horizontal: ScrollLogicalPosition::Nearest,
            };
            let _ = element.scroll_to_with_options(options).await;
        });
    }));
    let id = row.id;
    rsx! {
        li {
            id: option_id(id),
            role: "option",
            "aria-selected": if marked { "true" } else { "false" },
            onmounted: move |event| element.set(Some(event.data())),
            onclick: move |_| onchoose.call(id),
            TemplateText { row }
        }
    }
}

/// The name of a template and how its text begins.
#[component]
pub fn TemplateText(row: TemplateRow) -> Element {
    rsx! {
        div { class: "setting-text template-row",
            span { class: "setting-title", {row.name} }
            span { class: "setting-about", {row.start} }
        }
    }
}

/// A modal dialog with the form of a template, and the question before it is
/// deleted. Escape cancels only while nothing was changed.
#[component]
pub fn TemplateDialog(
    form: TemplateForm,
    onname: EventHandler<String>,
    ontext: EventHandler<String>,
    onsave: EventHandler<()>,
    /// Asks before deleting, or takes that back.
    onasking: EventHandler<bool>,
    ondelete: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let (ready, busy, escapes) = (form.is_ready(), form.busy, !form.changed && !form.busy);
    if form.deleting {
        return rsx! {
            ConfirmDialog {
                title: (s.template_delete_title)(&form.name),
                text: s.template_delete_text,
                warning: form.error.map(str::to_owned),
                confirm: s.delete,
                danger: true,
                busy,
                onconfirm: ondelete,
                oncancel: move |()| onasking.call(false),
            }
        };
    }
    rsx! {
        div {
            class: "dialog-backdrop",
            tabindex: "-1",
            onkeydown: move |event| {
                if event.key() == Key::Escape && escapes {
                    event.prevent_default();
                    oncancel.call(());
                }
            },
            form {
                class: "dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "dialog-title",
                onsubmit: move |event| {
                    event.prevent_default();
                    if ready {
                        onsave.call(());
                    }
                },
                h2 { id: "dialog-title", class: "dialog-title",
                    if form.id.is_some() { {s.template_edit} } else { {s.template_new} }
                }
                TextField {
                    id: "template-name",
                    label: s.template_name,
                    value: form.name,
                    kind: FieldKind::Text,
                    disabled: busy,
                    autofocus: true,
                    error: form.error.map(str::to_owned),
                    announce: true,
                    oninput: onname,
                }
                TextArea {
                    id: "template-text",
                    label: s.template_text,
                    value: form.text,
                    disabled: busy,
                    oninput: ontext,
                }
                div { class: "dialog-actions",
                    if form.id.is_some() {
                        button {
                            r#type: "button",
                            class: "btn-text danger template-delete",
                            disabled: busy,
                            onclick: move |_| onasking.call(true),
                            {s.template_delete}
                        }
                    }
                    button {
                        r#type: "button",
                        class: "btn-text",
                        disabled: busy,
                        onclick: move |_| oncancel.call(()),
                        {s.cancel}
                    }
                    button {
                        r#type: "submit",
                        class: "btn-primary",
                        disabled: !ready,
                        "aria-busy": if busy { "true" },
                        {s.save}
                    }
                }
            }
        }
    }
}
