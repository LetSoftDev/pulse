//! The *Your data* group (plan U26–U29, U34): the export form, why
//! import is not offered here (U27: only while Pulse has no account), and
//! deleting all local data.

use dioxus::prelude::*;

use crate::components::{FieldKind, TextButton, TextField};
use crate::context::use_strings;
use crate::view::export::{ExportForm, PassphraseProblem};

/// What the user does in the export form. No `Debug`: it carries the
/// passphrase.
#[derive(Clone, PartialEq, Eq)]
pub enum ExportInput {
    /// *Export…*: show or hide the form.
    Toggle,
    /// The passphrase changed.
    Passphrase(String),
    /// The second copy changed.
    Again(String),
    /// *Export*.
    Submit,
}

/// Export, the note on import, the saved file's name, and *Delete all
/// data on this Mac…* (`onwipe`: the root asks first).
#[component]
pub(super) fn DataGroup(
    export: ExportForm,
    onexport: EventHandler<ExportInput>,
    onwipe: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let saved = export.saved.clone();
    let busy = export.busy;
    rsx! {
        section { class: "settings-group", "aria-labelledby": "settings-data",
            h3 { id: "settings-data", {s.your_data} }
            TextButton {
                label: s.export_open,
                expanded: Some(export.open),
                disabled: export.busy,
                controls: "export-form",
                onclick: move |()| onexport.call(ExportInput::Toggle),
            }
            if export.open {
                ExportFields { export, onexport }
            }
            if let Some(saved) = saved {
                p { class: "setting-note", role: "status", {saved} }
            }
            p { class: "setting-note", {s.import_in_settings_note} }
            TextButton { label: s.wipe_open, danger: true, disabled: busy, onclick: onwipe }
        }
    }
}

/// The passphrase twice, the note on what is not exported, *Export*.
#[component]
fn ExportFields(export: ExportForm, onexport: EventHandler<ExportInput>) -> Element {
    let s = use_strings();
    let busy = export.busy;
    let problem = |which: PassphraseProblem| {
        (export.problem == Some(which)).then(|| which.text(s).to_owned())
    };
    rsx! {
        form {
            id: "export-form",
            class: "data-form",
            "novalidate": true,
            onsubmit: move |event| {
                event.prevent_default();
                onexport.call(ExportInput::Submit);
            },
            p { class: "setting-note", {s.export_note} }
            TextField {
                id: "export-passphrase",
                label: s.passphrase,
                value: export.passphrase.clone(),
                kind: FieldKind::NewPassword,
                error: problem(PassphraseProblem::TooShort),
                hint: s.passphrase_hint,
                disabled: busy,
                oninput: move |text| onexport.call(ExportInput::Passphrase(text)),
            }
            TextField {
                id: "export-again",
                label: s.passphrase_again,
                value: export.again.clone(),
                kind: FieldKind::NewPassword,
                error: problem(PassphraseProblem::Different),
                disabled: busy,
                oninput: move |text| onexport.call(ExportInput::Again(text)),
            }
            if let Some(error) = export.error.clone() {
                div { class: "form-error", role: "alert", p { {error} } }
            }
            button { r#type: "submit", class: "btn-primary", disabled: busy, "aria-busy": if busy { "true" },
                {s.export_submit}
            }
        }
    }
}
