//! The *Your data* group (plan U26–U29): the export form and why import
//! is not offered here (U27: only while Pulse has no account); and the
//! *Danger zone*, deleting all local data (U34).

use dioxus::prelude::*;

use crate::components::{FieldKind, IconName, SettingRow, SettingsGroup, SoftButton, TextField};
use crate::context::use_strings;
use crate::view::export::{ExportForm, PassphraseProblem};

/// What the user does in the export form. No `Debug`: it carries the
/// passphrase.
#[derive(Clone, PartialEq, Eq)]
pub enum ExportInput {
    /// *Export…*: show or hide the form.
    Toggle,
    /// *Save a copy…* of an encryption key: show the form.
    Open,
    /// The passphrase changed.
    Passphrase(String),
    /// The second copy changed.
    Again(String),
    /// *Export*.
    Submit,
}

/// Export with its form and the saved file's name, and the note on import.
#[component]
pub(super) fn DataGroup(export: ExportForm, onexport: EventHandler<ExportInput>) -> Element {
    let s = use_strings();
    let saved = export.saved.clone();
    // The open form shows its own.
    let warning = export.error.clone().filter(|_| !export.open);
    rsx! {
        SettingsGroup { id: "settings-data", title: s.your_data,
            div { class: "settings-card",
                SettingRow { title: s.export_title, note: s.export_about,
                    SoftButton {
                        label: s.export_open,
                        icon: IconName::Upload,
                        expanded: export.open,
                        disabled: export.busy,
                        controls: "export-form",
                        onclick: move |()| onexport.call(ExportInput::Toggle),
                    }
                    if export.open {
                        ExportFields { export, onexport }
                    }
                    if let Some(saved) = saved {
                        p { class: "settings-saved", role: "status", {saved} }
                    }
                    if let Some(warning) = warning {
                        div { class: "form-error", role: "alert", p { {warning} } }
                    }
                }
                SettingRow { title: s.import_title, note: s.import_about }
            }
        }
    }
}

/// *Delete all data on this Mac* (`onwipe`: the root asks first); not
/// while an export (`busy`) reads that data.
#[component]
pub(super) fn DangerGroup(busy: bool, onwipe: EventHandler<()>) -> Element {
    let s = use_strings();
    rsx! {
        SettingsGroup { id: "settings-danger", title: s.danger_zone,
            div { class: "settings-card",
                SettingRow { title: s.wipe_row_title, note: s.wipe_about,
                    SoftButton { label: s.wipe_open, danger: true, disabled: busy, onclick: onwipe }
                }
            }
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
            p { class: "settings-note", {s.export_note} }
            TextField {
                id: "export-passphrase",
                label: s.passphrase,
                value: export.passphrase.clone(),
                kind: FieldKind::NewPassword,
                // Also brings the form into view, from another group.
                autofocus: true,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, Language};
    use crate::preview::dom;
    use pulse_core::model::Theme;

    /// The form closes after an export; what it warned about must stay.
    #[test]
    fn a_warning_outlasts_the_form() {
        let html = dioxus_ssr::render(&dom(Language::English, Theme::Light, || {
            let export = ExportForm {
                saved: Some("Saved".into()),
                error: Some(EN.export_key_missing.into()),
                ..ExportForm::default()
            };
            rsx! {
                DataGroup { export, onexport: |_| {} }
            }
        }));
        assert!(html.contains("Saved"), "{html}");
        assert!(html.contains("The key of your encrypted mail"), "{html}");
    }
}
