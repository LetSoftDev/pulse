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

#[test]
fn the_chat_menu_lists_archive_and_categories() {
    use crate::view::chat_menu::ChatAction;
    use pulse_core::model::Category;

    let open = render(|| {
        rsx! {
            ChatMenu {
                actions: vec![
                    ChatAction::Unarchive,
                    ChatAction::MoveTo(Category::Chat),
                    ChatAction::MoveTo(Category::OtherMail),
                    ChatAction::SortAutomatically,
                    ChatAction::Delete,
                ],
                open: true,
                onaction: |_| {},
            }
        }
    });
    assert!(open.contains(r#"aria-label="Chat actions""#), "{open}");
    assert!(open.contains(r#"aria-expanded="true""#), "{open}");
    for item in [
        ">Unarchive<",
        ">Move to Chats<",
        ">Move to Other mail<",
        ">Sort automatically<",
        r#"class="danger">Delete chat from server…<"#,
    ] {
        assert!(open.contains(item), "{item}: {open}");
    }
    // Every item is a real button.
    assert_eq!(open.matches("<button").count(), 6, "{open}");

    let closed = render(|| {
        rsx! {
            ChatMenu { actions: vec![ChatAction::Archive], onaction: |_| {} }
        }
    });
    assert!(closed.contains(r#"aria-expanded="false""#), "{closed}");
    assert!(!closed.contains(">Archive<"), "{closed}");
}

#[test]
fn an_open_menu_shows_its_items_and_marks_dangerous_ones() {
    let html = render(|| {
        rsx! {
            Menu { label: "Message actions", class: "message-actions", open: true,
                MenuItem { onclick: |()| {}, "Reply" }
                MenuItem { danger: true, onclick: |()| {}, "Delete from server…" }
            }
        }
    });
    assert!(html.contains(r#"class="message-actions open""#), "{html}");
    assert!(html.contains(r#"aria-expanded="true""#), "{html}");
    assert!(html.contains(">Reply<"), "{html}");
    let danger = html.split("<button").nth(3).unwrap_or_default();
    assert!(
        danger.contains("danger") && danger.contains("Delete from server"),
        "{html}"
    );
}

/// The way from the button to the items crosses a gap: the pointer leaving
/// the menu must not close it. A click beside it does.
#[test]
fn an_open_menu_stays_until_a_click_beside_it() {
    fn body() -> Element {
        rsx! {
            Menu { label: "Chat actions", class: "chat-menu", open: true,
                MenuItem { onclick: |()| {}, "Archive" }
            }
        }
    }
    let dom = crate::preview::dom(
        crate::i18n::Language::English,
        pulse_core::model::Theme::Light,
        body,
    );
    // Rendered for hydration, the page names every element's listeners.
    let html = dioxus_ssr::pre_render(&dom);
    assert!(!html.contains("mouseleave"), "{html}");
    let backdrop = html.split("menu-backdrop").nth(1).unwrap_or_default();
    let backdrop = backdrop.split('>').next().unwrap_or_default();
    assert!(backdrop.contains("click:"), "{html}");
}

#[test]
fn a_context_menu_opens_at_the_pointer_and_takes_the_focus() {
    let html = render(|| {
        rsx! {
            ContextMenu { label: "Chat actions", at: MenuPoint { x: 12.0, y: 34.5 }, items: 1, onclose: |()| {},
                MenuItem { onclick: |()| {}, "Archive" }
            }
        }
    });
    assert!(
        html.contains("--menu-x: 12px; --menu-y: 34.5px; --menu-items: 1"),
        "{html}"
    );
    assert!(html.contains(r#"tabindex="-1""#), "{html}");
    assert!(html.contains(r#"aria-label="Chat actions""#), "{html}");
    assert!(html.contains("menu-backdrop"), "{html}");
}
