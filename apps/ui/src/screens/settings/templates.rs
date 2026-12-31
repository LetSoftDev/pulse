//! The *Templates* group: the texts the user keeps for their messages.

use dioxus::prelude::*;
use pulse_core::TemplateId;

use crate::components::{Icon, IconName, SettingsGroup, SoftButton};
use crate::context::use_strings;
use crate::screens::TemplateText;
use crate::view::templates::TemplateRow;

/// The templates with *Edit*, and *New template*; `onedit` gets which one,
/// or `None` for a new one.
#[component]
pub(super) fn TemplatesGroup(
    templates: Vec<TemplateRow>,
    onedit: EventHandler<Option<TemplateId>>,
) -> Element {
    let s = use_strings();
    rsx! {
        SettingsGroup { id: "settings-templates", title: s.templates, note: s.templates_note,
            ul { class: "settings-card",
                for row in templates {
                    li { key: "{row.id}", class: "setting-row",
                        TemplateText { row: row.clone() }
                        SoftButton {
                            label: s.edit,
                            aria_label: (s.template_edit_named)(&row.name),
                            onclick: move |()| onedit.call(Some(row.id)),
                        }
                    }
                }
                li { class: "setting-row add-account",
                    button { r#type: "button", onclick: move |_| onedit.call(None),
                        span { class: "add-account-icon", Icon { name: IconName::Plus, size: 20 } }
                        {s.template_new}
                    }
                }
            }
        }
    }
}
