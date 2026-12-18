//! Tests of [`render`](super::render).

use pulse_core::ConversationId;
use pulse_core::model::SendProblem;

use super::*;

fn english(notice: &Notice) -> Rendered {
    render(notice, &NoticeTexts::english())
}

fn rendered(title: &str, body: &str) -> Rendered {
    Rendered {
        title: title.into(),
        body: body.into(),
    }
}

#[test]
fn a_new_message_shows_its_sender_and_text() {
    let notice = Notice::NewMessage {
        conversation: ConversationId::new(),
        sender: Some("Anna".into()),
        text: Some("Lunch at noon?".into()),
    };
    assert_eq!(english(&notice), rendered("Anna", "Lunch at noon?"));
}

#[test]
fn a_hidden_notice_says_only_new_message() {
    let notice = Notice::NewMessage {
        conversation: ConversationId::new(),
        sender: None,
        text: None,
    };
    assert_eq!(english(&notice), rendered("New message", ""));
    let sender_only = Notice::NewMessage {
        conversation: ConversationId::new(),
        sender: Some("Anna".into()),
        text: None,
    };
    assert_eq!(english(&sender_only), rendered("Anna", ""));
}

#[test]
fn a_summary_counts() {
    assert_eq!(
        english(&Notice::NewMessages { count: 5 }),
        rendered("5 new messages", "")
    );
}

#[test]
fn send_problems_name_the_recipient() {
    let failed = Notice::SendProblem {
        conversation: ConversationId::new(),
        problem: SendProblem::Failed,
        recipient: Some("Ben".into()),
        text: Some("See you".into()),
    };
    assert_eq!(english(&failed), rendered("Not sent", "Ben: See you"));
    let uncertain = Notice::SendProblem {
        conversation: ConversationId::new(),
        problem: SendProblem::Uncertain,
        recipient: Some("Ben".into()),
        text: None,
    };
    assert_eq!(
        english(&uncertain),
        rendered("May not have been sent", "Ben")
    );
    let hidden = Notice::SendProblem {
        conversation: ConversationId::new(),
        problem: SendProblem::Failed,
        recipient: None,
        text: None,
    };
    assert_eq!(english(&hidden), rendered("Not sent", ""));
}

#[test]
fn long_or_multiline_text_is_kept_short() {
    let notice = Notice::NewMessage {
        conversation: ConversationId::new(),
        sender: Some(format!("An\nna\u{202e}{}", "x".repeat(300))),
        text: Some(format!("line one\r\nline\ttwo {}", "y".repeat(1_000))),
    };
    let shown = english(&notice);
    assert_eq!(shown.title.chars().count(), MAX_TITLE_CHARS);
    assert_eq!(shown.body.chars().count(), MAX_BODY_CHARS);
    assert!(shown.title.starts_with("An na "), "{}", shown.title);
    assert!(
        shown.body.starts_with("line one  line two y"),
        "{}",
        shown.body
    );
    assert!(shown.title.ends_with('…') && shown.body.ends_with('…'));
    assert!(
        !shown
            .title
            .chars()
            .chain(shown.body.chars())
            .any(char::is_control)
    );
}

#[test]
fn a_debug_rendered_hides_its_words() {
    let shown = format!("{:?}", rendered("Anna", "Lunch at noon?"));
    assert!(
        !shown.contains("Anna") && !shown.contains("Lunch"),
        "{shown}"
    );
    assert!(shown.contains("title_chars: 4"), "{shown}");
}
