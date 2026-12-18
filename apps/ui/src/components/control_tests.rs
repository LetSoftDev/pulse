//! The form controls and the dialog rendered to HTML: their roles,
//! labels and states.

use dioxus::prelude::*;

use super::tests::render;
use super::*;

#[test]
fn switch_is_a_labelled_checkbox_with_role_switch() {
    let html = render(|| {
        rsx! {
            Switch { label: "Newsletters", checked: true, onchange: |_| {} }
            Switch { label: "Chats", checked: false, onchange: |_| {} }
        }
    });
    let inputs: Vec<_> = html.split("<input").skip(1).collect();
    assert_eq!(inputs.len(), 2, "{html}");
    for input in &inputs {
        assert!(input.contains(r#"type="checkbox""#), "{input}");
        assert!(input.contains(r#"role="switch""#), "{input}");
    }
    assert!(inputs[0].contains("checked"), "{html}");
    assert!(
        !inputs[1]
            .split('>')
            .next()
            .unwrap_or_default()
            .contains("checked"),
        "{html}"
    );
    // The input sits inside its label, which names it.
    let label = html.split("<label").nth(1).unwrap_or_default();
    assert!(
        label.contains("<input") && label.contains("Newsletters"),
        "{html}"
    );
}

#[test]
fn select_marks_the_selected_option() {
    let html = render(|| {
        rsx! {
            Select {
                label: "Space for downloaded files",
                options: vec!["500 MB".into(), "1 GB".into(), "2 GB".into()],
                selected: 2,
                onselect: |_| {},
            }
        }
    });
    let label = html.split("<label").nth(1).unwrap_or_default();
    assert!(
        label.contains("Space for downloaded files") && label.contains("<select"),
        "{html}"
    );
    let options: Vec<_> = html.split("<option").skip(1).collect();
    assert_eq!(options.len(), 3, "{html}");
    let selected: Vec<_> = options.iter().filter(|o| o.contains("selected")).collect();
    assert_eq!(selected.len(), 1, "{html}");
    assert!(
        selected[0].contains("2 GB") && selected[0].contains(r#"value="2""#),
        "{html}"
    );
}

#[test]
fn confirm_dialog_is_an_alertdialog_with_labels() {
    let html = render(|| {
        rsx! {
            ConfirmDialog {
                title: "Remove me@pulse.example?",
                text: "Its mail is deleted from this Mac.",
                warning: "1 message may or may not have gone out.",
                confirm: "Remove",
                danger: true,
                onconfirm: |()| {},
                oncancel: |()| {},
            }
        }
    });
    assert!(html.contains(r#"role="alertdialog""#), "{html}");
    assert!(html.contains(r#"aria-modal="true""#), "{html}");
    let id_of = |attribute: &str| {
        html.split(&format!(r#"{attribute}=""#))
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default()
            .to_owned()
    };
    let (title, text) = (id_of("aria-labelledby"), id_of("aria-describedby"));
    let element = |id: &str| {
        html.split(&format!(r#"id="{id}""#))
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    };
    let title_text = element(&title);
    let title_text = title_text.split('<').next().unwrap_or_default();
    assert!(
        !title.is_empty() && title_text.ends_with(">Remove me@pulse.example?"),
        "{html}"
    );
    assert!(
        element(&text).contains("deleted from this Mac") && element(&text).contains("gone out"),
        "{html}"
    );
    assert!(html.contains(">Cancel<"), "{html}");
    assert!(html.contains(r#"class="btn-primary danger""#), "{html}");
    let busy = render(|| {
        rsx! {
            ConfirmDialog { title: "Delete?", text: "Gone for good.", confirm: "Delete", busy: true, onconfirm: |()| {}, oncancel: |()| {} }
        }
    });
    assert_eq!(
        busy.matches("disabled").count(),
        2,
        "both buttons wait: {busy}"
    );
    assert!(busy.contains(r#"aria-busy="true""#), "{busy}");
}
