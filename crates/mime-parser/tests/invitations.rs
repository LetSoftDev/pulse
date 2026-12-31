//! Invitations as Google Calendar, Outlook and Apple's Calendar mail them:
//! from the message to what the chat shows.

#![allow(clippy::unwrap_used, missing_docs)]

use pulse_core::Timestamp;
use pulse_core::model::{Invitation, MeetingTime, Repeats};
use pulse_mime::{attachment_content, parse_message, read_invitation};

/// The invitations in the files of `name`, each with its file name.
fn invitations(name: &str) -> Vec<(String, Invitation)> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let raw = std::fs::read(path).unwrap();
    let message = parse_message(&raw, Timestamp::from_millis(0)).unwrap();
    assert!(!message.body_text.contains("VCALENDAR"));
    let files = message.attachments.iter();
    let calendars = files.filter(|file| file.is_invitation());
    calendars
        .map(|file| {
            let content = attachment_content(&raw, &file.part_path).unwrap();
            (file.file_name.clone(), read_invitation(&content).unwrap())
        })
        .collect()
}

/// `minutes` after 2027-01-07 00:00 in UTC.
fn at(minutes: i64) -> Timestamp {
    Timestamp::from_millis((1_799_280_000 + minutes * 60) * 1_000)
}

#[test]
fn google_sends_the_same_invitation_twice() {
    let found = invitations("invitation_google.eml");
    let names: Vec<_> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["attachment", "invite.ics"]);
    assert!(found[0].1 == found[1].1);

    let meeting = &found[0].1;
    assert_eq!(meeting.title.as_deref(), Some("Move to the new office"));
    assert_eq!(meeting.place.as_deref(), Some("Room 4, second floor"));
    let organizer = meeting.organizer.as_ref().unwrap();
    assert_eq!(organizer.name.as_deref(), Some("Anna Novak"));
    assert_eq!(meeting.repeats, Some(Repeats::Weekly));
    // 15:00 in Warsaw, in winter.
    let time = MeetingTime::Moments {
        start: at(14 * 60),
        end: at(15 * 60),
    };
    assert_eq!(meeting.time, time);
}

#[test]
fn outlook_names_time_zones_its_own_way() {
    let found = invitations("invitation_outlook.eml");
    let [(_, meeting)] = &found[..] else {
        panic!("one invitation");
    };
    assert_eq!(meeting.title.as_deref(), Some("Планёрка"));
    let organizer = meeting.organizer.as_ref().unwrap();
    assert_eq!(organizer.name.as_deref(), Some("Пётр Орлов"));
    // 7 July, 10:00 to 10:30 in summer time: 181 days later.
    let time = MeetingTime::Moments {
        start: at(181 * 1_440 + 8 * 60),
        end: at(181 * 1_440 + 8 * 60 + 30),
    };
    assert_eq!(meeting.time, time);
    let file = String::from_utf8(meeting.file.to_vec()).unwrap();
    assert!(!file.contains("VALARM") && !file.contains("me@pulse.example"));
}

#[test]
fn apple_cancels_whole_days() {
    let found = invitations("invitation_apple.eml");
    let [(name, meeting)] = &found[..] else {
        panic!("one invitation");
    };
    assert_eq!(name, "iCal-20261231.ics");
    assert!(meeting.cancelled);
    let time = MeetingTime::Days {
        first: at(3 * 1_440),
        last: at(4 * 1_440),
    };
    assert_eq!(meeting.time, time);
}
