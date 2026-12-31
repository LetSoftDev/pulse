use super::*;

fn file(method: &str, event: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\n{method}\nBEGIN:VEVENT\nUID:plan@pulse.example\n\
         DTSTART:20270107T140000Z\n{event}\nEND:VEVENT\nEND:VCALENDAR\n"
    )
}

fn read(method: &str, event: &str) -> Option<Invitation> {
    read_invitation(file(method, event).as_bytes())
}

fn request(event: &str) -> Invitation {
    read("METHOD:REQUEST", event).unwrap()
}

#[test]
fn an_invitation_says_what_where_and_who() {
    let found = request(
        "SEQUENCE:2\nSUMMARY:Plan\\, part 2\\nand more\nLOCATION:  Room 4\\; left \n\
         ORGANIZER;CN=Anna Novak:MAILTO:Anna@pulse.example",
    );
    assert_eq!(found.uid, "plan@pulse.example");
    assert_eq!((found.sequence, found.cancelled), (2, false));
    assert_eq!(found.title.as_deref(), Some("Plan, part 2 and more"));
    assert_eq!(found.place.as_deref(), Some("Room 4; left"));
    let organizer = found.organizer.unwrap();
    assert_eq!(organizer.name.as_deref(), Some("Anna Novak"));
    assert_eq!(organizer.address.as_str(), "anna@pulse.example");
    assert_eq!((found.occurrence, found.repeats), (None, None));
}

#[test]
fn what_is_missing_is_left_out() {
    let found = request("SUMMARY: \nORGANIZER:urn:uuid:1\nSEQUENCE:many");
    assert_eq!((found.title, found.place), (None, None));
    assert_eq!(request("SUMMARY:\u{200B}\u{3164}").title, None);
    assert_eq!((found.organizer, found.sequence), (None, 0));
}

#[test]
fn a_cancelled_meeting_is_known_by_the_method_or_the_status() {
    assert!(read("METHOD:CANCEL", "").unwrap().cancelled);
    assert!(request("STATUS:CANCELLED").cancelled);
    assert!(!request("STATUS:CONFIRMED").cancelled);
    assert!(!read("", "").unwrap().cancelled);
}

#[test]
fn an_answer_of_a_guest_is_no_invitation() {
    for method in ["REPLY", "COUNTER", "REFRESH", "ADD", "DECLINECOUNTER"] {
        assert!(read(&format!("METHOD:{method}"), "").is_none(), "{method}");
    }
}

#[test]
fn only_one_meeting_is_an_invitation() {
    let two = |uid: &str, more: &str| {
        let second =
            format!("END:VEVENT\nBEGIN:VEVENT\nUID:{uid}\nDTSTART:20270114T160000Z\n{more}");
        read("METHOD:REQUEST", &second)
    };
    assert!(two("other@pulse.example", "").is_none());
    // A date that differs belongs to the meeting.
    let found = two("plan@pulse.example", "RECURRENCE-ID:20270114T140000Z").unwrap();
    assert_eq!(found.occurrence, None);
    let copied = String::from_utf8(found.file.to_vec()).unwrap();
    assert_eq!(copied.matches("BEGIN:VEVENT").count(), 2);

    // Two that are the whole meeting, or two dates without it: which one?
    assert!(two("plan@pulse.example", "").is_none());
    let dates = "RECURRENCE-ID:20270107T140000Z\nEND:VEVENT\nBEGIN:VEVENT\n\
         UID:plan@pulse.example\nDTSTART:20270115T140000Z\nRECURRENCE-ID:20270114T140000Z";
    assert!(read("", dates).is_none());
    // One date is unreadable, and would go to the calendar app.
    let odd = two(
        "plan@pulse.example",
        "RECURRENCE-ID:20270114T140000Z\nDTSTART:soon",
    );
    assert!(odd.is_none());

    let one_date = request("RECURRENCE-ID:20270114T140000Z");
    assert_eq!(one_date.occurrence.as_deref(), Some("20270114T140000Z"));
}

#[test]
fn what_is_said_twice_is_not_clear() {
    for more in ["DTSTART:20270108T140000Z", "SUMMARY:a\nSUMMARY:b"] {
        assert!(read("", more).is_none(), "{more}");
    }
    assert!(read("", "COMMENT:a\nCOMMENT:b").is_some());
}

/// Every time in the file is looked up in every zone of it.
#[test]
fn a_file_of_many_dates_or_long_zones_is_not_read() {
    let date = "END:VEVENT\nBEGIN:VEVENT\nUID:plan@pulse.example\n\
                DTSTART:20270114T160000Z\nRECURRENCE-ID:20270114T140000Z\n";
    assert!(read("", &date.repeat(MAX_EVENTS - 1)).is_some());
    assert!(read("", &date.repeat(MAX_EVENTS)).is_none());

    let zone = "BEGIN:VTIMEZONE\nTZID:Somewhere\nEND:VTIMEZONE\n";
    assert!(read(&zone.repeat(100), "").is_some());
    assert!(read(&zone.repeat(MAX_ZONES / 20), "").is_none());
}

#[test]
fn identifiers_have_an_end() {
    let long = "1".repeat(MAX_IDENTIFIER + 1);
    let whole = file("", "").replace("plan@pulse.example", &long);
    assert!(read_invitation(whole.as_bytes()).is_none());
    assert!(read("", &format!("RECURRENCE-ID:{long}")).is_none());
}

#[test]
fn what_holds_no_meeting_is_a_file() {
    let whole = file("", "");
    for (what, with) in [
        ("DTSTART:20270107T140000Z\n", ""),
        ("UID:plan@pulse.example\n", ""),
        ("UID:plan@pulse.example", "UID:"),
        ("VEVENT", "VTODO"),
        ("END:VCALENDAR", ""),
    ] {
        let broken = whole.replace(what, with);
        assert!(read_invitation(broken.as_bytes()).is_none(), "{broken}");
    }
    assert!(read_invitation(whole.as_bytes()).is_some());
    let large = file("", &format!("X-MORE:{}", "x".repeat(1024 * 1024)));
    assert!(read_invitation(large.as_bytes()).is_none());
}

#[test]
fn the_text_can_neither_turn_around_nor_go_on_for_ever() {
    let found = request(&format!("SUMMARY:a\u{202E}b{}", "c".repeat(400)));
    let title = found.title.unwrap();
    assert!(title.starts_with("abc") && title.ends_with("c…"), "{title}");
    assert_eq!(title.chars().count(), MAX_LINE + 1);
}

#[test]
fn simple_rules_have_words() {
    for (rule, expected) in [
        ("FREQ=DAILY", Repeats::Daily),
        ("FREQ=WEEKLY;INTERVAL=1;WKST=SU", Repeats::Weekly),
        ("freq=weekly;byday=th;count=10", Repeats::Weekly),
        ("FREQ=WEEKLY;BYDAY=TU,TH", Repeats::Otherwise),
        ("FREQ=WEEKLY;INTERVAL=2", Repeats::Otherwise),
        ("FREQ=MONTHLY;BYDAY=2TU", Repeats::Monthly),
        ("FREQ=MONTHLY;BYDAY=TU", Repeats::Otherwise),
        ("FREQ=MONTHLY;BYMONTHDAY=7", Repeats::Monthly),
        ("FREQ=DAILY;BYDAY=MO", Repeats::Otherwise),
        ("FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=7", Repeats::Yearly),
        ("FREQ=YEARLY;BYMONTHDAY=7", Repeats::Otherwise),
        ("FREQ=YEARLY;UNTIL=20300101", Repeats::Yearly),
    ] {
        let found = request(&format!("RRULE:{rule}"));
        assert_eq!(found.repeats, Some(expected), "{rule}");
    }
    let more = request("RRULE:FREQ=DAILY\nRDATE:20270201T140000Z");
    assert_eq!(more.repeats, Some(Repeats::Otherwise));
    assert_eq!(request("RRULE:FREQ=WEEKLY;COUNT=1").repeats, None);
}

#[test]
fn a_meeting_every_second_is_none() {
    for rule in [
        "FREQ=SECONDLY",
        "FREQ=MINUTELY",
        "FREQ=HOURLY",
        "COUNT=3",
        "FREQ=DAILY;FREQ=SECONDLY",
        "FREQ=DAILY;BYHOUR=1,2,3;BYMINUTE=1,2,3",
        "FREQ=DAILY;BYSECOND=1",
        "FREQ=DAILY;INTERVAL=0",
        "FREQ=DAILY;COUNT=abc",
        "FREQ=DAILY;UNTIL=soon",
    ] {
        assert!(read("", &format!("RRULE:{rule}")).is_none(), "{rule}");
    }
    // Dates the chat would not know are left out.
    assert!(read("", "RRULE:FREQ=DAILY\nEXRULE:FREQ=WEEKLY").is_none());
}
