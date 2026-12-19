//! *Import from a backup* on the welcome screen (plan U27, U29): a
//! `.pulse` file and its passphrase.

use dioxus::html::FileData;
use dioxus::prelude::*;

use crate::components::{FieldKind, TextButton, TextField};
use crate::context::use_strings;
use crate::view::export::ImportForm;

/// What the user does in the import form. No `Debug`: it carries the
/// passphrase and the picked file (whose name is the user's).
#[derive(Clone, PartialEq)]
pub enum ImportInput {
    /// *Import from a backup*: show or hide the form.
    Toggle,
    /// A file was picked (or the pick was cleared). Not read yet: its
    /// size is checked first.
    File(Option<FileData>),
    /// The passphrase changed.
    Passphrase(String),
    /// *Import*.
    Submit,
}

/// The button that opens the form, and the form.
#[component]
pub fn ImportPanel(import: ImportForm, onimport: EventHandler<ImportInput>) -> Element {
    let s = use_strings();
    rsx! {
        TextButton {
            label: s.import_open,
            expanded: Some(import.open),
            disabled: import.busy,
            controls: "import-form",
            onclick: move |()| onimport.call(ImportInput::Toggle),
        }
        if import.open {
            ImportFields { import, onimport }
        }
    }
}

/// The file picker, the passphrase and *Import*.
#[component]
fn ImportFields(import: ImportForm, onimport: EventHandler<ImportInput>) -> Element {
    let s = use_strings();
    let busy = import.busy;
    rsx! {
        form {
            id: "import-form",
            class: "data-form",
            "novalidate": true,
            onsubmit: move |event| {
                event.prevent_default();
                onimport.call(ImportInput::Submit);
            },
            div { class: "field",
                label { class: "field-label", r#for: "import-file", {s.import_file} }
                input {
                    id: "import-file",
                    class: "field-file",
                    r#type: "file",
                    accept: ".pulse",
                    disabled: busy,
                    onchange: move |event| {
                        onimport.call(ImportInput::File(event.files().into_iter().next()));
                    },
                }
            }
            TextField {
                id: "import-passphrase",
                label: s.import_passphrase,
                value: import.passphrase.clone(),
                kind: FieldKind::Password,
                error: import.problem.map(|problem| problem.text(s).to_owned()),
                disabled: busy,
                oninput: move |text| onimport.call(ImportInput::Passphrase(text)),
            }
            if let Some(error) = import.error.clone() {
                div { class: "form-error", role: "alert", p { {error} } }
            }
            button { r#type: "submit", class: "btn-primary", disabled: busy, "aria-busy": if busy { "true" },
                {s.import_submit}
            }
        }
    }
}
