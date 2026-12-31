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
        group: false,
        sender: Some("Anna".into()),
        text: Some("Lunch at noon?".into()),
    };
    assert_eq!(english(&notice), rendered("Anna", "Lunch at noon?"));
}

#[test]
fn a_hidden_notice_says_only_new_message() {
    let notice = Notice::NewMessage {
        conversation: ConversationId::new(),
        group: false,
        sender: None,
        text: None,
    };
    assert_eq!(english(&notice), rendered("New message", ""));
    let sender_only = Notice::NewMessage {
        conversation: ConversationId::new(),
        group: false,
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
    assert_eq!(
        english(&Notice::NewMessages { count: 1 }),
        rendered("New message", "")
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
fn a_reminder_says_whether_an_answer_is_missing() {
    let reminder = |no_reply, person: Option<&str>, text: Option<&str>| Notice::Reminder {
        conversation: ConversationId::new(),
        no_reply,
        person: person.map(str::to_owned),
        text: text.map(str::to_owned),
    };
    let shown = english(&reminder(false, Some("Anna"), Some("See you")));
    assert_eq!(shown, rendered("Reminder", "Anna: See you"));
    let shown = english(&reminder(true, Some("Ben"), None));
    assert_eq!(shown, rendered("No reply", "Ben"));
    let shown = english(&reminder(true, None, None));
    assert_eq!(shown, rendered("No reply", ""));
    let several = english(&Notice::Reminders { count: 5 });
    assert_eq!(several, rendered("5 reminders", ""));
}

#[test]
fn long_or_multiline_text_is_kept_short() {
    let notice = Notice::NewMessage {
        conversation: ConversationId::new(),
        group: false,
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

/// Line and paragraph separators (Zl, Zp) and invisible format
/// characters (Cf) would break the one line or reorder the words around
/// them, in the title and in the body alike.
#[test]
fn separators_and_invisible_format_characters_become_spaces() {
    let hidden = [
        '\u{2028}',  // line separator (Zl)
        '\u{2029}',  // paragraph separator (Zp)
        '\u{00ad}',  // soft hyphen
        '\u{061c}',  // Arabic letter mark
        '\u{180e}',  // Mongolian vowel separator
        '\u{200b}',  // zero width space
        '\u{200d}',  // zero width joiner
        '\u{200f}',  // right-to-left mark
        '\u{202e}',  // right-to-left override
        '\u{2060}',  // word joiner
        '\u{2064}',  // invisible plus
        '\u{2067}',  // right-to-left isolate
        '\u{206f}',  // nominal digit shapes
        '\u{feff}',  // zero width no-break space
        '\u{fff9}',  // interlinear annotation anchor
        '\u{e0041}', // tag letter A
    ];
    for c in hidden {
        let notice = Notice::NewMessage {
            conversation: ConversationId::new(),
            group: false,
            sender: Some(format!("Bank{c}Support")),
            text: Some(format!("Your{c}password expired")),
        };
        let shown = english(&notice);
        assert_eq!(
            shown.title, "Bank Support",
            "U+{:04X} in the title",
            c as u32
        );
        assert_eq!(
            shown.body, "Your password expired",
            "U+{:04X} in the body",
            c as u32
        );
    }
}

/// Words a test can tell from English.
fn other_words() -> NoticeTexts {
    NoticeTexts {
        new_message: "Новое сообщение".into(),
        new_messages: |count| format!("Новых сообщений: {count}"),
        reminder: "Напоминание".into(),
        no_reply: "Нет ответа".into(),
        reminders: |count| format!("Напоминаний: {count}"),
        not_sent: "Не отправлено".into(),
        maybe_not_sent: "Возможно, не отправлено".into(),
        ..NoticeTexts::english()
    }
}

#[test]
fn a_text_change_applies_to_the_next_notice() {
    let shared = SharedNoticeTexts::new(NoticeTexts::english());
    let kept_by_the_app = shared.clone();
    let notice = Notice::NewMessages { count: 3 };
    assert_eq!(
        render(&notice, &shared.current()),
        rendered("3 new messages", "")
    );

    kept_by_the_app.set(other_words());

    assert_eq!(
        render(&notice, &shared.current()),
        rendered("Новых сообщений: 3", "")
    );
}

#[test]
fn a_poisoned_lock_still_gives_the_texts() {
    let shared = SharedNoticeTexts::new(NoticeTexts::english());
    let poisoner = shared.clone();
    let _ = std::thread::spawn(move || {
        let _guard = poisoner.0.write().unwrap();
        panic!("poisons the lock");
    })
    .join();

    shared.set(other_words());

    assert_eq!(shared.current().not_sent, "Не отправлено");
}
