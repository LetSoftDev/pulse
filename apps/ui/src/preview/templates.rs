//! The screens of the gallery about the user's templates.

use dioxus::prelude::*;
use pulse_core::TemplateId;
use pulse_core::model::Template;

use super::conversations::conversation;
use crate::screens::{TemplateDialog, TemplatePicker};
use crate::view::templates::{TemplateForm, TemplatePick, template_rows};

/// A few templates.
#[must_use]
pub fn templates() -> Vec<Template> {
    let texts = [
        (
            "Address",
            "1 Forest Street, second floor. Call me if you get lost.",
        ),
        (
            "Invoice received",
            "Thank you, the invoice is here.\n\nWe will pay by Friday.",
        ),
        (
            "Thanks",
            "Thank you! I will have a look and answer tomorrow.",
        ),
    ];
    let templates = texts.map(|(name, text)| Template {
        id: TemplateId::new(),
        name: name.into(),
        text: text.into(),
    });
    templates.into()
}

/// The list over the message being written.
pub(super) fn template_picker() -> Element {
    let pick = TemplatePick {
        marked: 1,
        ..TemplatePick::default()
    };
    rsx! {
        {conversation()}
        TemplatePicker {
            pick,
            rows: template_rows(&templates()),
            onsearch: |_| {},
            onstep: |_| {},
            onchoose: |_| {},
            oncancel: |()| {},
        }
    }
}

/// The form of a stored template.
pub(super) fn template_form() -> Element {
    form(false)
}

/// The question before it is deleted.
pub(super) fn template_delete() -> Element {
    form(true)
}

fn form(deleting: bool) -> Element {
    let form = TemplateForm {
        deleting,
        ..TemplateForm::of(&templates()[1])
    };
    rsx! {
        {super::gallery::settings()}
        TemplateDialog {
            form,
            onname: |_| {},
            ontext: |_| {},
            onsave: |()| {},
            onasking: |_| {},
            ondelete: |()| {},
            oncancel: |()| {},
        }
    }
}
