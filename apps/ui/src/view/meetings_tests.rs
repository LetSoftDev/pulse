use jiff::tz::Offset;
use pulse_core::Mailbox;
use pulse_core::model::{Attachment, AttachmentMeta};
use pulse_core::testing::MEETING_START;

use super::*;
use crate::i18n::{EN, RU};
use crate::view::test_support::message;
use crate::view::timeline::{BubbleView, build};

const HOUR: i64 = 3_600_000;
/// A day before the meetings.
const NOW: Timestamp = Timestamp::from_millis(MEETING_START.as_millis() - 24 * HOUR);

/// Warsaw in winter.
fn zone() -> TimeZone {
    TimeZone::fixed(Offset::constant(1))
}

/// So many hours after 14:00 UTC, 15:00 in [`zone`], on Thursday 7 January.
fn later(hours: i64) -> Timestamp {
    Timestamp::from_millis(MEETING_START.as_millis() + hours * HOUR)
}

fn invitation(uid: &str, sequence: u32) -> Invitation {
    let anna = EmailAddress::parse("anna@pulse.example").unwrap();
    Invitation {
        uid: uid.into(),
        occurrence: None,
        sequence,
        cancelled: false,
        title: Some("Plan".into()),
        place: Some("Room 4".into()),
        organizer: Some(Mailbox::new(anna, Some("Anna Novak".into()))),
        time: MeetingTime::Moments {
            start: later(0),
            end: later(1),
        },
        repeats: None,
        file: b"copy".as_slice().into(),
    }
}

/// A chat, one message for each of `sent`: its sender and its files, each
/// with what was found in it.
fn bubbles(sent: &[(&str, &[Option<Invitation>])]) -> Vec<BubbleView> {
    let mut invitations = Invitations::new();
    let messages: Vec<_> = (0..)
        .zip(sent)
        .map(|(at, (from, files))| {
            let date = Timestamp::from_millis(NOW.as_millis() + at);
            let mut view = message(&format!("{at}@x.example"), date, false);
            view.message.from = Mailbox::new(EmailAddress::parse(from).unwrap(), None);
            for found in *files {
                let meta = AttachmentMeta {
                    part_path: "2".into(),
                    file_name: "invite.ics".into(),
                    mime_type: "text/calendar".into(),
                    size: 900,
                };
                let file = Attachment::from_meta(meta, view.message.id);
                if let Some(found) = found {
                    invitations.insert(file.id, found.clone());
                }
                view.message.attachments.push(file);
            }
            view
        })
        .collect();
    let mut items = build(&messages, None, NOW, &zone(), &EN);
    fill(&mut items, &messages, &invitations, NOW, &zone(), &EN);
    let bubbles = items.into_iter().filter_map(|item| match item {
        TimelineItem::Message(bubble) => Some(*bubble),
        _ => None,
    });
    bubbles.collect()
}

/// What stands on the last card of each message of Anna.
fn over(sent: &[Invitation]) -> Vec<Option<&'static str>> {
    let files: Vec<_> = sent.iter().map(|one| [Some(one.clone())]).collect();
    let sent: Vec<_> = files
        .iter()
        .map(|files| ("anna@pulse.example", files.as_slice()))
        .collect();
    let bubbles = bubbles(&sent);
    bubbles
        .iter()
        .map(|bubble| bubble.meetings[0].over)
        .collect()
}

#[test]
fn a_card_takes_the_place_of_the_file() {
    let bubbles = bubbles(&[(
        "anna@pulse.example",
        &[Some(invitation("1", 0)), Some(invitation("1", 0)), None],
    )]);
    let bubble = &bubbles[0];
    assert_eq!(bubble.files.len(), 1, "what is no invitation stays a file");
    assert_eq!(bubble.meetings.len(), 1, "the same twice is one card");
    let card = &bubble.meetings[0];
    assert_eq!(card.title, "Plan");
    assert_eq!(card.when, "Thu, 7 Jan, 15:00–16:00");
    assert_eq!(card.place.as_deref(), Some("Room 4"));
    assert_eq!(
        card.organizer.as_deref(),
        Some("Invited by Anna Novak (anna@pulse.example)")
    );
    assert_eq!(
        (card.repeats, card.time_note, card.over),
        (None, None, None)
    );
}

#[test]
fn of_two_that_read_the_same_the_later_one_can_be_opened() {
    let bubbles = bubbles(&[(
        "anna@pulse.example",
        &[Some(invitation("1", 0)), Some(invitation("1", 1))],
    )]);
    let [card] = &bubbles[0].meetings[..] else {
        panic!("one card");
    };
    assert_eq!(card.over, None);
}

#[test]
fn a_meeting_without_a_name_is_called_one() {
    let mut found = invitation("1", 0);
    found.title = None;
    let bubbles = bubbles(&[("anna@pulse.example", &[Some(found)])]);
    assert_eq!(bubbles[0].meetings[0].title, "Meeting");
}

#[test]
fn a_change_marks_what_came_before_it() {
    let mut moved = invitation("1", 1);
    moved.place = Some("Room 5".into());
    let mut cancelled = invitation("1", 2);
    cancelled.cancelled = true;
    let (changed, off) = (Some(EN.meeting_changed), Some(EN.meeting_cancelled));
    assert_eq!(over(&[invitation("1", 0), moved.clone()]), [changed, None]);
    assert_eq!(
        over(&[invitation("1", 0), moved, cancelled, invitation("2", 0)]),
        [changed, changed, off, None]
    );
    assert_eq!(
        over(&[invitation("1", 0), invitation("1", 0)]),
        [None, None]
    );
}

#[test]
fn nobody_else_can_call_a_meeting_off() {
    let mut forged = invitation("1", 9);
    forged.cancelled = true;
    let bubbles = bubbles(&[
        ("anna@pulse.example", &[Some(invitation("1", 0))]),
        ("eve@other.example", &[Some(forged)]),
    ]);
    assert_eq!(bubbles[0].meetings[0].over, None);
}

#[test]
fn times_are_the_users_and_days_are_everybodys() {
    let shown = |time, s| when(time, NOW, &zone(), s);
    let moments = |end| MeetingTime::Moments {
        start: later(0),
        end,
    };
    assert_eq!(shown(moments(later(0)), &EN), "Thu, 7 Jan, 15:00");
    assert_eq!(
        shown(moments(later(10)), &EN),
        "Thu, 7 Jan, 15:00 – Fri, 8 Jan, 01:00"
    );
    assert_eq!(shown(moments(later(1)), &RU), "чт, 7 янв., 15:00–16:00");
    // Outlook's whole days are times, from one midnight to another.
    assert_eq!(
        shown(
            MeetingTime::Moments {
                start: later(9),
                end: later(33)
            },
            &EN
        ),
        "Fri, 8 Jan, all day"
    );
    let unknown = MeetingTime::UnknownZone {
        start: later(0),
        end: later(1),
    };
    assert_eq!(shown(unknown, &EN), "Thu, 7 Jan, 14:00–15:00");
    let days = |last| MeetingTime::Days {
        first: later(-14),
        last,
    };
    assert_eq!(shown(days(later(-14)), &EN), "Thu, 7 Jan, all day");
    assert_eq!(shown(days(later(10)), &EN), "Thu, 7 Jan – Fri, 8 Jan");
}

#[test]
fn repeated_meetings_and_unknown_zones_say_so() {
    let mut found = invitation("1", 0);
    found.repeats = Some(Repeats::Weekly);
    found.time = MeetingTime::UnknownZone {
        start: later(0),
        end: later(1),
    };
    let bubbles = bubbles(&[("anna@pulse.example", &[Some(found)])]);
    let card = &bubbles[0].meetings[0];
    assert_eq!(card.repeats, Some("Every week"));
    assert_eq!(card.time_note, Some(EN.meeting_unknown_zone));
}
