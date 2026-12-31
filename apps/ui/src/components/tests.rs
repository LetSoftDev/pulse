//! The components rendered to HTML: what screen readers and the tests
//! rely on (labels, states, roles).

use dioxus::prelude::*;
use pulse_core::model::{MessageStatus, Theme};
use pulse_core::{ConversationId, MessageId, OutboxJobId};

use super::copy_code::CopyCode;
use super::*;
use crate::i18n::EN;
use crate::i18n::Language;
use crate::preview::dom;
use crate::view::chat_rows::{AvatarTone, ChatRowView, PreviewTone, UnreadBadge};
use crate::view::encryption::{Decrypt, EncryptionView};
use crate::view::forward::ForwardView;
use crate::view::lock::LockView;
use crate::view::photos::PhotoState;
use crate::view::reactions::Reactions;
use crate::view::timeline::{BubbleView, QuoteView, SendProblem};

pub(super) fn render(body: fn() -> Element) -> String {
    dioxus_ssr::render(&dom(Language::English, Theme::Light, body))
}

pub(super) fn row(unread: bool) -> ChatRowView {
    ChatRowView {
        id: ConversationId::new(),
        title: "Lunch".into(),
        address: Some("lunch@pulse.example".into()),
        initial: "L".into(),
        tone: AvatarTone::Accent,
        photo: None,
        time: "14:52".into(),
        preview: "See you".into(),
        tag: None,
        preview_tone: PreviewTone::Normal,
        unread: unread.then(|| UnreadBadge {
            count: "2".into(),
            label: "2 new".into(),
        }),
        pinned: false,
        muted: false,
        blocked: false,
    }
}

#[test]
fn a_pinned_and_muted_row_says_so() {
    let html = render(|| {
        let mut set = row(true);
        set.pinned = true;
        set.muted = true;
        rsx! {
            ChatRow { row: set, selected: false, focusable: true, onopen: |()| {}, onmenu: |_| {}, onkey: |_| {} }
        }
    });
    assert!(html.contains(EN.pinned), "{html}");
    assert!(html.contains(EN.muted), "{html}");
    assert!(html.contains(r#"class="badge muted""#), "{html}");
}

pub(super) fn bubble(outgoing: bool) -> BubbleView {
    BubbleView {
        id: MessageId::new(),
        outgoing,
        text: "Quiet is all I need".into(),
        code: None,
        meetings: Vec::new(),
        time_line: "14:31, sent".into(),
        status: if outgoing {
            MessageStatus::Sent
        } else {
            MessageStatus::Received
        },
        cancel: None,
        quote: None,
        quoted_text: None,
        files: Vec::new(),
        author: None,
        problem: None,
        problem_reason: None,
        reactions: Reactions::default(),
        is_reaction: false,
        can_reply: true,
        star: Some(false),
        can_delete: true,
        block: None,
        can_forward: true,
        encryption: None,
        forwarded: None,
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

/// Both are silent: the mark says the stronger one.
#[test]
fn a_blocked_row_says_so() {
    let html = render(|| {
        let mut blocked = row(false);
        (blocked.muted, blocked.blocked) = (true, true);
        rsx! {
            ChatRow { row: blocked, selected: false, focusable: true, onopen: |()| {}, onmenu: |_| {}, onkey: |_| {} }
        }
    });
    assert!(
        html.contains(EN.blocked) && !html.contains(EN.muted),
        "{html}"
    );
}

#[test]
fn icon_buttons_have_labels() {
    let html = render(|| {
        rsx! {
                           IconButton { icon: IconName::Plus, label: "New chat", onclick: |()| {} }
                           Bubble {
                               bubble: bubble(true),
                               onreply: |()| {},
               onforward: |()| {},
                               onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {},
        onblock: |_| {},
                               ondelete: |()| {},
                               ondecrypt: |()| {},
                               onfile: |_| {},
                               onretry: |_| {},
                               onedit: |_| {},
                               onconfirm: |_| {},
                           }
                           Composer {
                               text: "",
                               files: vec![ComposerFile { name: "a.pdf".into(), size: "1 KB".into(), badge: "PDF".into(), photo: PhotoState::None }],
                               reply: Some(QuoteView { author: "Anna".into(), text: "Hi".into() }),
                               can_send: false,
                               oninput: |_| {},
                               onsend: |()| {},
                               onsend_later: |()| {},
                               onattach: |_| {},
                               onremove_file: |_| {},
                               lock: Some(LockView { closed: true, held: None, ask_about: None }),
                               onclear_reply: |()| {},
                               onlock: |()| {},
                               onkey: |_| {},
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
            ChatRow { row: row(true), selected: true, focusable: true, onopen: |()| {}, onmenu: |_| {}, onkey: |_| {} }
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
            ChatRow { row: row(false), selected: false, focusable: true, onopen: |()| {}, onmenu: |_| {}, onkey: |_| {} }
            ChatRow { row: row(false), selected: false, focusable: false, onopen: |()| {}, onmenu: |_| {}, onkey: |_| {} }
        }
    });
    assert_eq!(html.matches(r#"tabindex="0""#).count(), 1, "{html}");
    assert_eq!(html.matches(r#"tabindex="-1""#).count(), 1, "{html}");
    assert!(!html.contains("aria-current"), "{html}");
    assert!(!html.contains("badge"), "{html}");
}

fn forwarded(outgoing: bool, author: &str) -> BubbleView {
    BubbleView {
        text: "Here is what he wrote".into(),
        forwarded: Some(Box::new(ForwardView {
            author: author.into(),
            initial: "K".into(),
            date: "Wed".into(),
            text: "Friday at 10 is fine.".into(),
        })),
        ..bubble(outgoing)
    }
}

#[test]
fn a_forwarded_bubble_shows_the_card() {
    let html = render(|| {
        rsx! {
            Bubble { bubble: forwarded(false, "<b>Karol</b>"), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
            Bubble { bubble: forwarded(true, "Julia"), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert_eq!(html.matches(r#"class="forward""#).count(), 1, "{html}");
    assert_eq!(
        html.matches(r#"class="forward on-accent""#).count(),
        1,
        "{html}"
    );
    assert!(
        html.contains(r#"aria-label="Forwarded from Julia""#),
        "{html}"
    );
    // Mail text stays text.
    assert!(html.contains("&#60;b&#62;Karol&#60;/b&#62;"), "{html}");
    assert!(!html.contains("<b>"), "{html}");
    // The card comes first, the sender's own text under it (F-P12).
    let card = html.find("Friday at 10 is fine.");
    let typed = html.find("Here is what he wrote");
    assert!(card.is_some() && card < typed, "{html}");
    assert!(html.contains(">Wed<"), "{html}");
}

#[test]
fn outgoing_bubbles_use_the_accent_class() {
    let html = render(|| {
        rsx! {
            Bubble { bubble: bubble(true), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
            Bubble { bubble: bubble(false), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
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
            Bubble { bubble: failed, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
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
fn a_send_that_has_not_begun_offers_undo() {
    let html = render(|| {
        let mut waiting = bubble(true);
        waiting.time_line = "14:31, sending".into();
        waiting.cancel = Some(OutboxJobId::new());
        rsx! {
            Bubble { bubble: waiting, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert!(html.contains("14:31, sending"), "{html}");
    assert!(html.contains(">Undo</button>"), "{html}");
}

/// The icon stands next to the words; it does not replace them.
#[test]
fn the_status_has_a_clock_until_sent_then_a_check_mark() {
    let html = render(|| {
        let bubbles = [MessageStatus::Sending, MessageStatus::Sent].map(|status| {
            let mut bubble = bubble(true);
            bubble.status = status;
            bubble
        });
        rsx! {
            for bubble in bubbles.into_iter().chain([bubble(false)]) {
                Bubble { bubble, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
            }
        }
    });
    let lines: Vec<_> = html
        .split(r#"class="send-status">"#)
        .skip(1)
        .filter_map(|rest| rest.split("</span>").next())
        .collect();
    let [sending, sent, received] = lines[..] else {
        panic!("{html}");
    };
    for line in [sending, sent] {
        assert!(line.starts_with("14:31, sent<svg"), "{line}");
    }
    assert!(sending.contains("<circle"), "a clock face: {sending}");
    assert!(!sent.contains("<circle"), "a check mark: {sent}");
    assert_eq!(received, "14:31, sent");
}

#[test]
fn an_uncertain_send_asks_before_sending_again() {
    let html = render(|| {
        let mut uncertain = bubble(true);
        uncertain.problem = Some(SendProblem::Uncertain(OutboxJobId::new()));
        rsx! {
            Bubble { bubble: uncertain, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert!(html.contains("Status unknown"), "{html}");
    assert!(html.contains("It arrived"), "{html}");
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
            Bubble { bubble: reply, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert!(html.contains(r#"class="quote on-accent""#), "{html}");
    assert!(html.contains("It is bright"), "{html}");
}

#[test]
fn quoted_mail_is_folded_and_stays_text() {
    let html = render(|| {
        let mut reply = bubble(false);
        reply.quoted_text = Some("On Monday Karol wrote:\n> <b>Keys</b>".into());
        rsx! {
            Bubble { bubble: reply, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert!(html.contains(r#"<details class="quoted-text">"#), "{html}");
    assert!(html.contains("<summary>Quoted text</summary>"), "{html}");
    assert!(html.contains("&#60;b&#62;Keys"), "{html}");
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
                onsend_later: |()| {},
                onattach: |_| {},
                onremove_file: |_| {},
                onclear_reply: |()| {},
                onlock: |()| {},
                onkey: |_| {},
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
fn several_files_of_any_type_can_be_attached() {
    let html = render(|| {
        rsx! {
            Composer {
                text: "",
                files: Vec::new(),
                reply: None,
                can_send: false,
                oninput: |_| {},
                onsend: |()| {},
                onsend_later: |()| {},
                onattach: |_| {},
                onremove_file: |_| {},
                onclear_reply: |()| {},
                onlock: |()| {},
                onkey: |_| {},
            }
        }
    });
    let input = html.split("<input").nth(1).unwrap_or_default();
    // Without `accept` macOS's dialog lets nothing be chosen.
    assert!(input.contains(r#"accept=".public.data""#), "{input}");
    assert!(input.contains("multiple"), "{input}");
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
                onsend_later: |()| {},
                onattach: |_| {},
                onremove_file: |_| {},
                onclear_reply: |()| {},
                onlock: |()| {},
                onkey: |_| {},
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
fn password_fields_tell_password_managers_what_they_hold() {
    let html = render(|| {
        rsx! {
            TextField { id: "new", label: "Passphrase", value: "", kind: FieldKind::NewPassword, oninput: |_| {} }
            TextField { id: "old", label: "Password", value: "", kind: FieldKind::Password, oninput: |_| {} }
        }
    });
    assert_eq!(html.matches(r#"type="password""#).count(), 2, "{html}");
    assert!(html.contains(r#"autocomplete="new-password""#), "{html}");
    assert!(
        html.contains(r#"autocomplete="current-password""#),
        "{html}"
    );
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
fn the_message_being_answered_is_marked() {
    let html = render(|| {
        rsx! {
            Bubble { bubble: bubble(false), replying: true, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
            Bubble { bubble: bubble(false), onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    });
    assert_eq!(html.matches(r#"data-replying="true""#).count(), 1, "{html}");
}

#[test]
fn a_locked_bubble_offers_decrypt_instead_of_its_text() {
    fn screen() -> Element {
        let mut locked = bubble(false);
        locked.text.clear();
        locked.can_forward = false;
        locked.encryption = Some(EncryptionView::Locked {
            reason: EN.locked_not_loaded,
            decrypt: Decrypt::Offered,
        });
        rsx! {
            Bubble { bubble: locked, onreply: |()| {}, onforward: |()| {}, onshow_original: |()| {}, onprint: |()| {}, onsave_original: |()| {}, onblock: |_| {}, ondelete: |()| {}, ondecrypt: |()| {}, onfile: |_| {}, onretry: |_| {}, onedit: |_| {}, onconfirm: |_| {} }
        }
    }
    let html = render(screen);
    assert!(html.contains(EN.encrypted_message), "{html}");
    assert!(html.contains(EN.locked_not_loaded), "{html}");
    assert!(html.contains(EN.decrypt), "{html}");
    assert!(!html.contains("encryption-line"), "{html}");
}

#[test]
fn the_code_button_says_what_it_copies() {
    let before = render(|| {
        rsx! { CopyCode { code: "482913", copied: false, oncopy: |_| {} } }
    });
    let after = render(|| {
        rsx! { CopyCode { code: "482913", copied: true, oncopy: |_| {} } }
    });
    assert!(before.contains("Copy code 482913"), "{before}");
    assert!(!before.contains("Copied"), "{before}");
    // On the button, and for a screen reader; the name of the button stays.
    assert_eq!(after.matches("Copied").count(), 2, "{after}");
    assert!(
        after.contains(r#"aria-label="Copy code 482913""#),
        "{after}"
    );
}
