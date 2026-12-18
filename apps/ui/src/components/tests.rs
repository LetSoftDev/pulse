//! The components rendered to HTML: what screen readers and the tests
//! rely on (labels, states, roles).

use dioxus::prelude::*;
use pulse_core::model::Theme;
use pulse_core::{AttachmentId, ConversationId, MessageId, OutboxJobId};

use super::*;
use crate::i18n::Language;
use crate::preview::dom;
use crate::view::chat_rows::{AvatarTone, ChatRowView, PreviewTone, UnreadBadge};
use crate::view::timeline::{BubbleView, FileView, QuoteView, SendProblem};

fn render(body: fn() -> Element) -> String {
    dioxus_ssr::render(&dom(Language::English, Theme::Light, body))
}

fn row(unread: bool) -> ChatRowView {
    ChatRowView {
        id: ConversationId::new(),
        title: "Lunch".into(),
        initial: "L".into(),
        tone: AvatarTone::Accent,
        time: "14:52".into(),
        preview: "See you".into(),
        preview_tone: PreviewTone::Normal,
        unread: unread.then(|| UnreadBadge {
            count: "2".into(),
            label: "2 new".into(),
        }),
    }
}

fn bubble(outgoing: bool) -> BubbleView {
    BubbleView {
        id: MessageId::new(),
        outgoing,
        text: "Quiet is all I need".into(),
        time_line: "14:31, sent".into(),
        quote: None,
        files: Vec::new(),
        problem: None,
        can_reply: true,
    }
}

/// Every `<button` that has no text of its own carries an `aria-label`.
fn unlabelled_icon_buttons(html: &str) -> Vec<String> {
    html.split("<button")
        .skip(1)
        .map(|rest| rest.split("</button>").next().unwrap_or_default())
        .filter(|button| {
            let text_after_svg = button.rsplit("</svg>").next().unwrap_or_default();
            button.contains("<svg")
                && text_after_svg.trim().is_empty()
                && !button.contains("aria-label=")
        })
        .map(str::to_owned)
        .collect()
}

#[test]
fn icon_buttons_have_labels() {
    let html = render(|| {
        rsx! {
            IconButton { icon: IconName::Plus, label: "New chat", onclick: |()| {} }
            Bubble {
                bubble: bubble(true),
                onreply: |()| {},
                onsave_original: |()| {},
                onfile: |_| {},
                onretry: |_| {},
                onedit: |_| {},
            }
            Composer {
                text: "",
                files: vec![ComposerFile { name: "a.pdf".into(), size: "1 KB".into(), badge: "PDF".into() }],
                reply: Some(QuoteView { author: "Anna".into(), text: "Hi".into() }),
                can_send: false,
                oninput: |_| {},
                onsend: |()| {},
                onattach: |_| {},
                onremove_file: |_| {},
                onclear_reply: |()| {},
            }
        }
    });
    assert!(html.contains(r#"aria-label="New chat""#), "{html}");
    assert_eq!(unlabelled_icon_buttons(&html), Vec::<String>::new());
}

#[test]
fn icons_are_hidden_from_screen_readers() {
    let html = render(|| rsx! { Icon { name: IconName::Send } });
    assert!(html.contains(r#"aria-hidden="true""#), "{html}");
}

#[test]
fn chat_row_marks_the_selected_row_and_shows_the_badge() {
    let html = render(|| {
        rsx! {
            ChatRow { row: row(true), selected: true, focusable: true, onopen: |()| {}, onkey: |_| {} }
        }
    });
    assert!(html.contains(r#"aria-current="true""#), "{html}");
    assert!(html.contains(r#"aria-label="2 new""#), "{html}");
    assert!(html.contains(">Lunch<"), "{html}");
}

#[test]
fn only_the_focusable_row_is_in_the_tab_order() {
    let html = render(|| {
        rsx! {
            ChatRow { row: row(false), selected: false, focusable: true, onopen: |()| {}, onkey: |_| {} }
            ChatRow { row: row(false), selected: false, focusable: false, onopen: |()| {}, onkey: |_| {} }
        }
    });
    assert_eq!(html.matches(r#"tabindex="0""#).count(), 1, "{html}");
    assert_eq!(html.matches(r#"tabindex="-1""#).count(), 1, "{html}");
    assert!(!html.contains("aria-current"), "{html}");
    assert!(!html.contains("badge"), "{html}");
}

#[test]
fn outgoing_bubbles_use_the_accent_class() {
    let html = render(|| {
        rsx! {
            Bubble { bubble: bubble(true), onreply: |()| {}, onsave_original: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {} }
            Bubble { bubble: bubble(false), onreply: |()| {}, onsave_original: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {} }
        }
    });
    assert!(html.contains(r#"class="bubble out""#), "{html}");
    assert!(html.contains(r#"class="bubble in""#), "{html}");
    assert!(html.contains("14:31, sent"), "{html}");
}

#[test]
fn a_failed_send_offers_try_again() {
    let html = render(|| {
        let mut failed = bubble(true);
        failed.problem = Some(SendProblem::Failed(OutboxJobId::new()));
        rsx! {
            Bubble { bubble: failed, onreply: |()| {}, onsave_original: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {} }
        }
    });
    assert!(html.contains("Not sent"), "{html}");
    assert!(html.contains("Try again"), "{html}");
    assert!(html.contains(">Edit<"), "{html}");
    assert!(
        !html.contains("14:31, sent"),
        "the problem row replaces the time line"
    );
}

#[test]
fn an_uncertain_send_asks_before_sending_again() {
    let html = render(|| {
        let mut uncertain = bubble(true);
        uncertain.problem = Some(SendProblem::Uncertain(OutboxJobId::new()));
        rsx! {
            Bubble { bubble: uncertain, onreply: |()| {}, onsave_original: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {} }
        }
    });
    assert!(html.contains("Status unknown"), "{html}");
    assert!(html.contains("Send again"), "{html}");
    assert!(
        !html.contains("may arrive twice"),
        "the warning comes on the first click"
    );
}

#[test]
fn a_reply_shows_its_quote() {
    let html = render(|| {
        let mut reply = bubble(true);
        reply.quote = Some(QuoteView {
            author: "Anna".into(),
            text: "It is bright".into(),
        });
        rsx! {
            Bubble { bubble: reply, onreply: |()| {}, onsave_original: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {} }
        }
    });
    assert!(html.contains(r#"class="quote on-accent""#), "{html}");
    assert!(html.contains("It is bright"), "{html}");
}

#[test]
fn file_card_download_button_names_the_file() {
    let html = render(|| {
        let mut with_file = bubble(false);
        with_file.files.push(FileView {
            id: AttachmentId::new(),
            name: "Contract.pdf".into(),
            size: "1.1 MB".into(),
            badge: "PDF".into(),
        });
        rsx! {
            Bubble { bubble: with_file, onreply: |()| {}, onsave_original: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {} }
        }
    });
    assert!(
        html.contains(r#"aria-label="Download Contract.pdf""#),
        "{html}"
    );
    assert!(html.contains("1.1 MB"), "{html}");
}

#[test]
fn a_saved_file_says_so() {
    let html = render(|| {
        rsx! {
            FileCard {
                name: "Contract.pdf",
                size: "1.1 MB",
                badge: "PDF",
                state: FileState::Saved,
                action: FileAction::Download,
                onaction: |()| {},
            }
        }
    });
    assert!(html.contains(">Saved<"), "{html}");
    assert!(html.contains(r#"role="status""#), "{html}");
}

#[test]
fn composer_send_is_disabled_when_empty() {
    let html = render(|| {
        rsx! {
            Composer {
                text: "",
                files: Vec::new(),
                reply: None,
                can_send: false,
                oninput: |_| {},
                onsend: |()| {},
                onattach: |_| {},
                onremove_file: |_| {},
                onclear_reply: |()| {},
            }
        }
    });
    let send = html
        .split("<button")
        .find(|button| button.contains(r#"aria-label="Send""#))
        .unwrap_or_default();
    assert!(send.contains("disabled"), "{send}");
}

#[test]
fn the_reply_chip_can_be_removed() {
    let html = render(|| {
        rsx! {
            Composer {
                text: "One month is fine",
                files: Vec::new(),
                reply: Some(QuoteView { author: "Anna".into(), text: "A deposit?".into() }),
                can_send: true,
                oninput: |_| {},
                onsend: |()| {},
                onattach: |_| {},
                onremove_file: |_| {},
                onclear_reply: |()| {},
            }
        }
    });
    assert!(html.contains("Reply to Anna"), "{html}");
    assert!(html.contains(r#"aria-label="Remove reply""#), "{html}");
}

#[test]
fn text_field_reports_its_error() {
    let html = render(|| {
        rsx! {
            TextField {
                id: "address",
                label: "Email address",
                value: "anna",
                kind: FieldKind::Email,
                oninput: |_| {},
                error: "Enter an address like name@example.com",
            }
        }
    });
    assert!(html.contains(r#"aria-invalid="true""#), "{html}");
    assert!(
        html.contains(r#"aria-describedby="address-error""#),
        "{html}"
    );
    assert!(html.contains(r#"id="address-error""#), "{html}");
    assert!(html.contains(r#"for="address""#), "{html}");
}

#[test]
fn segmented_marks_the_checked_option() {
    let html = render(|| {
        rsx! {
            Segmented {
                label: "Category",
                options: vec!["Chats".into(), "Other mail".into(), "Newsletters".into()],
                selected: 1,
                onselect: |_| {},
            }
        }
    });
    assert_eq!(html.matches(r#"aria-checked="true""#).count(), 1, "{html}");
    let checked = html
        .split("<button")
        .find(|b| b.contains(r#"aria-checked="true""#));
    assert!(checked.is_some_and(|b| b.contains("Other mail")), "{html}");
    assert!(html.contains(r#"role="radiogroup""#), "{html}");
}

#[test]
fn the_logo_is_an_image_only_with_a_label() {
    let html = render(|| rsx! { Logo { size: 120, label: "Pulse logo" } });
    assert!(
        html.contains(r#"role="img""#) && html.contains(r#"aria-label="Pulse logo""#),
        "{html}"
    );
    let decorative = render(|| rsx! { Logo { size: 40 } });
    assert!(
        decorative.contains(r#"aria-hidden="true""#) && !decorative.contains("role="),
        "{decorative}"
    );
}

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
