//! Who put which emoji, in words, and what a click on one does.

use pulse_core::Mailbox;

use super::*;
use crate::i18n::EN;
use crate::preview::address_book::book;
use crate::preview::fixtures::{NOW, address, at, message, put, with_job, zone};
use crate::view::timeline::build;

fn job(state: OutboxState) -> Option<OutboxJob> {
    with_job(message("r@x.example", "👍", at(0, 9, 0), true), state).outbox
}

fn view(reactions: Vec<ReactionView>) -> MessageView {
    MessageView {
        reactions,
        ..message("m@x.example", "Friday?", at(0, 9, 0), false)
    }
}

fn shown(view: &MessageView, book: &PeopleBook, thread: bool) -> Reactions {
    let language = Language::English;
    reactions(
        view,
        Wording {
            book,
            thread,
            language,
        },
    )
}

/// The user's 👍 with its job in `state`.
fn own_in(state: OutboxState) -> MessageView {
    view(vec![ReactionView {
        outbox: job(state),
        ..put("👍", true)
    }])
}

#[test]
fn people_with_the_same_emoji_share_a_chip() {
    let mut ben = put("👍", false);
    ben.from = Mailbox::new(address("ben@pulse.example"), None);
    let view = view(vec![
        put("👍", false),
        put("🎉", false),
        ben,
        put("👍", true),
    ]);
    let chips = |book: &PeopleBook| {
        let chips = shown(&view, book, false).chips.into_iter();
        chips
            .map(|chip| (chip.emoji, chip.count, chip.label, chip.own))
            .collect::<Vec<_>>()
    };
    let sent = Some(OwnReaction::Sent);
    let expected = |anna: &str| {
        let stays = EN.reaction_stays;
        let thumbs = format!("Thumbs up: {anna}, ben@pulse.example, You. {stays}");
        let party = format!("Party popper: {anna}");
        [
            ("👍".to_owned(), Some(3), thumbs, sent),
            ("🎉".to_owned(), None, party, None),
        ]
    };
    assert_eq!(chips(&book()), expected("Mum"));
    assert_eq!(chips(&PeopleBook::default()), expected("Anna"));
}

/// Anybody can call themselves Anna, or "You".
#[test]
fn in_a_thread_the_address_is_there() {
    let from = |address_of: &str, name: &str| ReactionView {
        from: Mailbox::new(address(address_of), Some(name.into())),
        ..put("👍", false)
    };
    let view = view(vec![
        from("anna@pulse.example", "Anna"),
        from("anna@other.example", "Anna"),
        from("x@other.example", "You"),
    ]);
    let chips = shown(&view, &PeopleBook::default(), true).chips;
    assert_eq!(
        chips[0].label,
        "Thumbs up: Anna (anna@pulse.example), Anna (anna@other.example), You (x@other.example)"
    );
}

#[test]
fn a_click_puts_an_emoji_or_takes_it_off() {
    let tap = |view: &MessageView, emoji: &str| {
        let tap = shown(view, &book(), false).tap(emoji);
        tap.map(|tap| match tap {
            ReactionTap::Put(emoji) => format!("put {emoji}"),
            ReactionTap::TakeOff(_) => "take off".to_owned(),
        })
    };
    let mut hers = view(vec![put("👍", false)]);
    assert_eq!(tap(&hers, "👍"), None, "not to be reacted to");
    hers.can_react = true;
    assert_eq!(
        tap(&hers, "👍").as_deref(),
        Some("put 👍"),
        "the same as Anna"
    );
    for (state, expected) in [
        (OutboxState::Queued, Some("take off")),
        (OutboxState::Failed, Some("take off")),
        (OutboxState::Sending, None),
        (OutboxState::Uncertain, None),
        (OutboxState::Accepted, None),
    ] {
        let mut own = own_in(state);
        own.can_react = true;
        assert_eq!(tap(&own, "👍").as_deref(), expected, "{state:?}");
        assert_eq!(tap(&own, "🎉").as_deref(), Some("put 🎉"));
    }
}

#[test]
fn a_blocked_chat_takes_none() {
    let mut view = own_in(OutboxState::Queued);
    view.can_react = true;
    let messages = [view];
    let mut items = build(&messages, None, NOW, &zone(), &EN);
    let wording = Wording {
        book: &PeopleBook::default(),
        thread: false,
        language: Language::English,
    };
    fill(&mut items, &messages, wording);
    let line = items.iter().find_map(|item| match item {
        TimelineItem::Message(bubble) => Some(bubble.time_line.clone()),
        _ => None,
    });
    assert!(line.unwrap().ends_with(", sending"));
    let taps = |items: &[TimelineItem]| {
        let reactions = on_message(items, messages[0].message.id).unwrap();
        ["🎉", "👍"].map(|emoji| reactions.tap(emoji).is_some())
    };
    assert_eq!(taps(&items), [true, true]);
    close(&mut items);
    assert_eq!(taps(&items), [false, true], "it can still be taken off");
}

#[test]
fn the_users_own_says_how_far_it_got() {
    let problem = |state| {
        let problems = shown(&own_in(state), &book(), false).problems;
        problems.into_iter().next()
    };
    assert!(problem(OutboxState::Queued).is_none());
    assert!(problem(OutboxState::Sending).is_none());
    assert!(matches!(
        problem(OutboxState::Failed),
        Some((SendProblem::Failed(_), _))
    ));
    assert!(matches!(
        problem(OutboxState::Uncertain),
        Some((SendProblem::Uncertain(_), None))
    ));
}

/// Nobody can say that it was sent, or that it is being sent offline.
#[test]
fn the_label_promises_nothing() {
    let label = |view: &MessageView| shown(view, &book(), false).chips.remove(0).label;
    assert!(label(&own_in(OutboxState::Sending)).ends_with(EN.status_sending));
    assert!(label(&own_in(OutboxState::Uncertain)).ends_with(EN.reaction_uncertain));
    assert!(label(&own_in(OutboxState::Failed)).ends_with(EN.reaction_failed));
    let mut offline = own_in(OutboxState::Queued);
    let job = offline.reactions[0].outbox.as_mut().unwrap();
    job.last_error = Some("no network".into());
    assert!(label(&offline).ends_with(EN.status_waiting));
}

#[test]
fn the_last_one_that_waits_can_be_undone() {
    let held = |seconds: u64, emoji: &str| {
        let mut job = job(OutboxState::Queued).unwrap();
        job.next_attempt_at = Some(NOW.plus(std::time::Duration::from_secs(seconds)));
        view(vec![ReactionView {
            outbox: Some(job),
            ..put(emoji, true)
        }])
    };
    let messages = [held(5, "👍"), held(2, "🎉"), view(vec![put("👀", true)])];
    let latest = HeldReaction::latest(&messages, NOW).unwrap();
    assert_eq!(latest.emoji, "👍");
    let after = |millis| {
        let now = NOW.plus(std::time::Duration::from_millis(millis));
        latest.seconds_left(now)
    };
    assert_eq!(after(0), Some(5));
    assert_eq!(after(4_001), Some(1));
    assert_eq!(after(5_000), None);
    let later = NOW.plus(std::time::Duration::from_secs(5));
    assert!(HeldReaction::latest(&messages, later).is_none());
}
