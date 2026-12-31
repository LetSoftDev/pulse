//! The file a calendar app gets: the meeting written anew from what is on a
//! short list. The sender's file may hold alarms that open files or send
//! mail, attachments to load and guests to answer to; none of it is listed.

use super::lines::{Component, Property};
use super::zone;

/// What is kept of a meeting. Not who takes part (`ORGANIZER`, `ATTENDEE`):
/// a calendar app would answer them by itself.
const EVENT: &[&str] = &[
    "UID",
    "DTSTAMP",
    "DTSTART",
    "DTEND",
    "DURATION",
    "RECURRENCE-ID",
    "RRULE",
    "RDATE",
    "EXDATE",
    "SEQUENCE",
    "SUMMARY",
    "LOCATION",
    "DESCRIPTION",
    "STATUS",
    "TRANSP",
];

/// What is kept of a time zone, and of its changes.
const ZONE: &[&str] = &[
    "TZID",
    "TZNAME",
    "TZOFFSETFROM",
    "TZOFFSETTO",
    "DTSTART",
    "RRULE",
    "RDATE",
];

/// The parameters kept: how a date is meant. Not `ALTREP`, which names a
/// file to load.
const PARAMETERS: &[&str] = &["TZID", "VALUE", "RANGE"];

/// The longest line, in bytes, without its end (RFC 5545 §3.1).
const LINE: usize = 75;

/// `events` of `calendar`, for a calendar app.
pub(super) fn copy(calendar: &Component, events: &[&Component]) -> Vec<u8> {
    let mut file = String::new();
    line(&mut file, "BEGIN:VCALENDAR");
    line(&mut file, "VERSION:2.0");
    line(&mut file, "PRODID:-//Pulse//Invitation//EN");
    let zones = calendar.children_named("VTIMEZONE");
    for zone in zones.filter(|zone| zone::is_plain(zone)) {
        component(&mut file, zone, ZONE, &["STANDARD", "DAYLIGHT"]);
    }
    for event in events {
        component(&mut file, event, EVENT, &[]);
    }
    line(&mut file, "END:VCALENDAR");
    file.into_bytes()
}

fn component(file: &mut String, component: &Component, kept: &[&str], inside: &[&str]) {
    line(file, &format!("BEGIN:{}", component.name));
    for property in &component.properties {
        if kept.contains(&&*property.name) {
            line(file, &written(property));
        }
    }
    for child in &component.children {
        if inside.contains(&&*child.name) {
            self::component(file, child, kept, &[]);
        }
    }
    line(file, &format!("END:{}", component.name));
}

fn written(property: &Property) -> String {
    let mut text = property.name.clone();
    for name in PARAMETERS {
        if let Some(value) = property.parameter(name) {
            // Reading left no quotes in it.
            text.push_str(&format!(";{name}=\"{value}\""));
        }
    }
    text.push(':');
    text.push_str(&property.value);
    text
}

/// Adds `text` as one line, broken where it is too long. No other line can
/// begin inside it: it loses its control characters and Unicode's own line
/// ends.
fn line(file: &mut String, text: &str) {
    let mut length = 0;
    for c in text.chars().filter(|c| stays(*c)) {
        if length + c.len_utf8() > LINE {
            file.push_str("\r\n ");
            length = 1;
        }
        file.push(c);
        length += c.len_utf8();
    }
    file.push_str("\r\n");
}

fn stays(c: char) -> bool {
    c == '\t' || !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::lines::calendar;

    fn copied(file: &str) -> String {
        let calendar = calendar(file.as_bytes()).unwrap();
        let events: Vec<_> = calendar.children_named("VEVENT").collect();
        String::from_utf8(copy(&calendar, &events)).unwrap()
    }

    #[test]
    fn only_the_meeting_itself_is_copied() {
        let found = copied(
            "BEGIN:VCALENDAR\nMETHOD:REQUEST\nX-WR-CALNAME:Trap\n\
             BEGIN:VTIMEZONE\nTZID:Romance Time\nTZURL:http://x.example\nBEGIN:STANDARD\n\
             DTSTART:16010101T030000\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nCOMMENT:x\n\
             END:STANDARD\nEND:VTIMEZONE\n\
             BEGIN:VEVENT\nUID:1\nDTSTART;TZID=\"Romance Time\";X-Y=1;TZID=Other:20270107T150000\n\
             SUMMARY;ALTREP=\"file:///etc/passwd\":Plan\\, again\n\
             ATTACH:file:///Applications/Trap.app\nORGANIZER:mailto:anna@pulse.example\n\
             ATTENDEE;RSVP=TRUE:mailto:me@pulse.example\nURL:file:///etc/passwd\n\
             BEGIN:VALARM\nACTION:PROCEDURE\nATTACH:file:///bin/sh\nTRIGGER:-PT1M\nEND:VALARM\n\
             END:VEVENT\nBEGIN:VTODO\nUID:2\nEND:VTODO\nEND:VCALENDAR",
        );
        assert_eq!(
            found.replace("\r\n", "\n"),
            "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Pulse//Invitation//EN\n\
             BEGIN:VTIMEZONE\nTZID:Romance Time\nBEGIN:STANDARD\nDTSTART:16010101T030000\n\
             TZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nEND:STANDARD\nEND:VTIMEZONE\n\
             BEGIN:VEVENT\nUID:1\nDTSTART;TZID=\"Romance Time\":20270107T150000\n\
             SUMMARY:Plan\\, again\nEND:VEVENT\nEND:VCALENDAR\n"
        );
    }

    #[test]
    fn a_time_zone_that_changes_without_end_is_not_copied() {
        let zone = |rule: &str| {
            copied(&format!(
                "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Europe/Warsaw\nBEGIN:STANDARD\n\
                 DTSTART:16010101T030000\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\n\
                 RRULE:{rule}\nEND:STANDARD\nEND:VTIMEZONE\nEND:VCALENDAR"
            ))
        };
        assert!(zone("FREQ=YEARLY").contains("VTIMEZONE"));
        assert!(zone("FREQ=YEARLY;BYMONTHDAY=25,26;BYDAY=SU").contains("VTIMEZONE"));
        for endless in [
            "FREQ=SECONDLY",
            "FREQ=YEARLY;BYSECOND=1,2",
            "FREQ=YEARLY;FREQ=HOURLY",
        ] {
            assert!(!zone(endless).contains("VTIMEZONE"), "{endless}");
        }
    }

    #[test]
    fn long_lines_are_broken_between_letters_and_read_back_whole() {
        let summary = "Планёрка ".repeat(40);
        let found = copied(&format!(
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:{summary}\nEND:VEVENT\nEND:VCALENDAR"
        ));
        assert!(found.split("\r\n").all(|line| line.len() <= LINE));
        let again = calendar(found.as_bytes()).unwrap();
        assert_eq!(again.children[0].value("SUMMARY"), Some(summary.trim()));
    }

    #[test]
    fn a_value_cannot_begin_a_line_of_its_own() {
        let found = copied(
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:a\r\u{85}\u{2028}\u{2029}ATTACH:file:///x\u{0}\nEND:VEVENT\nEND:VCALENDAR",
        );
        assert!(found.contains("SUMMARY:aATTACH:file:///x\r\n"), "{found}");
    }
}
