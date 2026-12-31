//! The time zones of calendar files: by their usual name (`Europe/Warsaw`),
//! else by the rules the file brings along (RFC 5545 §3.6.5), as for
//! Outlook's `Central European Standard Time`.

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp as Instant};

use super::lines::Component;
use super::time::date_time;

/// The moment a clock in the zone `name` shows `clock`; `None` if neither
/// this computer nor the file knows the zone.
pub(super) fn moment(clock: DateTime, name: &str, calendar: &Component) -> Option<Instant> {
    // The computer's rules come first: the file's are often cut down.
    let known = TimeZone::get(name.trim()).ok();
    if let Some(zone) = known.filter(|zone| !zone.is_unknown()) {
        return zone.to_timestamp(clock).ok();
    }
    let name = name.trim().replace('\\', "");
    let mut zones = calendar.children_named("VTIMEZONE");
    let zone = zones.find(|zone| {
        // The zone's own name is a text, which has its commas escaped.
        let own = zone.value("TZID").unwrap_or_default().replace('\\', "");
        !own.is_empty() && own == name
    })?;
    offset(clock, zone).ok()??.to_timestamp(clock).ok()
}

/// How much there is to read about the zones of `calendar`, in bytes: all of
/// it is looked through for each time in the file.
pub(super) fn size(calendar: &Component) -> usize {
    fn of(component: &Component) -> usize {
        let properties = component.properties.iter();
        let own: usize = properties.map(|p| p.name.len() + p.value.len()).sum();
        component.name.len() + own + component.children.iter().map(of).sum::<usize>()
    }
    calendar.children_named("VTIMEZONE").map(of).sum()
}

/// Whether the rules of `zone` go by the year, not by the second. Others are
/// not passed on: a calendar app could follow them without end.
pub(super) fn is_plain(zone: &Component) -> bool {
    let changes = zone.children.iter().flat_map(|change| &change.properties);
    changes
        .filter(|property| property.name == "RRULE")
        .all(|rule| {
            let rule = rule.value.to_ascii_uppercase();
            let count = |name| rule.matches(name).count();
            rule.contains("FREQ=YEARLY")
                && count("FREQ") == 1
                && ["BYHOUR", "BYMINUTE", "BYSECOND"].map(count) == [0; 3]
        })
}

/// A rule Pulse does not read: better no moment than a wrong one.
struct Unclear;

/// How far the clocks of `zone` are from UTC when they show `clock`: what
/// the last change of the clocks before it set. `None` before the first.
fn offset(clock: DateTime, zone: &Component) -> Result<Option<Offset>, Unclear> {
    let mut last: Option<(DateTime, Offset)> = None;
    let changes = zone.children.iter();
    for change in changes.filter(|change| matches!(&*change.name, "STANDARD" | "DAYLIGHT")) {
        let to = change.value("TZOFFSETTO").and_then(utc_offset);
        let to = to.ok_or(Unclear)?;
        if let Some(at) = last_change(clock, change)?
            && last.is_none_or(|(latest, _)| at > latest)
        {
            last = Some((at, to));
        }
    }
    Ok(last.map(|(_, offset)| offset))
}

/// The last time up to `clock` that `change` took place.
fn last_change(clock: DateTime, change: &Component) -> Result<Option<DateTime>, Unclear> {
    let first = change.value("DTSTART").and_then(date_time);
    let first = first.ok_or(Unclear)?;
    let mut found = vec![first];
    for more in change.properties.iter().filter(|more| more.name == "RDATE") {
        for value in more.value.split(',') {
            found.push(date_time(value.trim()).ok_or(Unclear)?);
        }
    }
    if let Some(rule) = change.value("RRULE") {
        let rule = Yearly::read(rule, first).ok_or(Unclear)?;
        // The last one is this year's or, if that is still to come, the one
        // before; the same if the rule has ended.
        let last = rule.until.map_or(clock, |until| until.min(clock)).year();
        let years = [last, last.saturating_sub(1)];
        found.extend(years.into_iter().filter_map(|year| rule.of(year, first)));
    }
    Ok(found.into_iter().filter(|at| *at <= clock).max())
}

/// `FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU`: the one kind of rule clocks are
/// changed by.
struct Yearly {
    month: i8,
    /// Which weekday of the month (`-1`: the last); the day of the first
    /// change without one.
    weekday: Option<(i8, Weekday)>,
    until: Option<DateTime>,
}

impl Yearly {
    fn read(rule: &str, first: DateTime) -> Option<Self> {
        let mut read = Self {
            month: first.month(),
            weekday: None,
            until: None,
        };
        let mut yearly = false;
        for part in rule.split(';').filter(|part| !part.is_empty()) {
            match part.split_once('=')? {
                ("FREQ", "YEARLY") => yearly = true,
                ("INTERVAL", "1") | ("WKST", _) => {}
                ("BYMONTH", month) => read.month = month.parse().ok()?,
                ("BYDAY", day) => {
                    let (nth, day) = day.split_at_checked(day.len().checked_sub(2)?)?;
                    read.weekday = Some((nth.parse().ok()?, weekday(day)?));
                }
                // Usually the last change itself, but in UTC. The next one is
                // a year away, so a day more does no harm.
                ("UNTIL", until) => {
                    let until = date_time(until.trim_end_matches('Z'))?;
                    read.until = until.checked_add(SignedDuration::from_hours(24)).ok();
                }
                _ => return None,
            }
        }
        yearly.then_some(read)
    }

    /// The change in `year`, if there is one.
    fn of(&self, year: i16, first: DateTime) -> Option<DateTime> {
        let month = Date::new(year, self.month, 1).ok()?;
        let day = match self.weekday {
            Some((nth, weekday)) => month.nth_weekday_of_month(nth, weekday).ok()?,
            None => Date::new(year, self.month, first.day()).ok()?,
        };
        let at = day.to_datetime(first.time());
        let applies = at >= first && self.until.is_none_or(|until| at <= until);
        applies.then_some(at)
    }
}

/// `+0100`, `-033000`.
fn utc_offset(text: &str) -> Option<Offset> {
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => return None,
    };
    if !matches!(digits.len(), 4 | 6) || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let part = |at: usize| digits.get(at..at + 2).map_or(Ok(0), str::parse::<i32>);
    let seconds = part(0).ok()? * 3_600 + part(2).ok()? * 60 + part(4).ok()?;
    Offset::from_seconds(sign * seconds).ok()
}

fn weekday(text: &str) -> Option<Weekday> {
    Some(match text {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::lines::calendar;

    /// As Outlook writes it.
    const CENTRAL_EUROPE: &str = "BEGIN:STANDARD\nDTSTART:16010101T030000\n\
        TZOFFSETFROM:+0200\nTZOFFSETTO:+0100\n\
        RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\n\
        BEGIN:DAYLIGHT\nDTSTART:16010101T020000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\n\
        RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\n";

    /// The moment, in UTC, when a clock in the zone described by `rules`
    /// shows `clock`.
    fn utc(clock: &str, rules: &str) -> Option<String> {
        let file = format!(
            "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Romance Time\n{rules}END:VTIMEZONE\nEND:VCALENDAR"
        );
        let calendar = calendar(file.as_bytes()).unwrap();
        let found = moment(date_time(clock).unwrap(), "Romance Time", &calendar)?;
        Some(TimeZone::UTC.to_datetime(found).to_string())
    }

    #[test]
    fn the_files_own_rules_know_summer_and_winter() {
        for (clock, expected) in [
            ("20270107T150000", "2027-01-07T14:00:00"),
            ("20270707T150000", "2027-07-07T13:00:00"),
            // The clocks change on 28 March and on 31 October.
            ("20270328T015959", "2027-03-28T00:59:59"),
            ("20270328T030000", "2027-03-28T01:00:00"),
            ("20271031T030000", "2027-10-31T02:00:00"),
            ("20271231T000000", "2027-12-30T23:00:00"),
        ] {
            let found = utc(clock, CENTRAL_EUROPE);
            assert_eq!(found.as_deref(), Some(expected), "{clock}");
        }
    }

    #[test]
    fn a_change_that_ended_no_longer_counts() {
        let rules = "BEGIN:DAYLIGHT\nDTSTART:19810329T020000\nTZOFFSETTO:+0400\n\
            RRULE:FREQ=YEARLY;UNTIL=20100327T230000Z;BYMONTH=3;BYDAY=-1SU\nEND:DAYLIGHT\n\
            BEGIN:STANDARD\nDTSTART:20141026T020000\nTZOFFSETTO:+0300\n\
            RDATE:20141026T020000\nEND:STANDARD\n";
        let found = utc("20270707T150000", rules);
        assert_eq!(found.as_deref(), Some("2027-07-07T12:00:00"));
    }

    /// `UNTIL` is the moment of the last change, in UTC: 03:00 here.
    #[test]
    fn the_last_change_still_counts() {
        let rules = CENTRAL_EUROPE.replace("BYMONTH=10", "BYMONTH=10;UNTIL=20261025T010000Z");
        let found = utc("20261210T150000", &rules);
        assert_eq!(found.as_deref(), Some("2026-12-10T14:00:00"));
        // Also years after both rules ended.
        let rules = rules.replace("BYMONTH=3", "BYMONTH=3;UNTIL=20260329T010000Z");
        for (clock, expected) in [
            ("20260710T150000", "2026-07-10T13:00:00"),
            ("20280110T150000", "2028-01-10T14:00:00"),
            ("20300710T150000", "2030-07-10T14:00:00"),
        ] {
            assert_eq!(utc(clock, &rules).as_deref(), Some(expected), "{clock}");
        }
    }

    #[test]
    fn a_zone_is_found_by_its_name_with_or_without_escapes() {
        let file = format!(
            "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:(UTC+01:00) Bern\\, Rome\n\
             {CENTRAL_EUROPE}END:VTIMEZONE\nEND:VCALENDAR"
        );
        let calendar = calendar(file.as_bytes()).unwrap();
        let clock = date_time("20270107T150000").unwrap();
        for name in ["(UTC+01:00) Bern, Rome", "(UTC+01:00) Bern\\, Rome"] {
            assert!(moment(clock, name, &calendar).is_some(), "{name}");
        }
    }

    #[test]
    fn a_rule_pulse_does_not_read_gives_no_moment() {
        let odd = CENTRAL_EUROPE.replace("BYDAY=-1SU;BYMONTH=3", "BYYEARDAY=80");
        assert_eq!(utc("20270107T150000", &odd), None);
        let no_offset = CENTRAL_EUROPE.replace("TZOFFSETTO:+0200", "TZOFFSETTO:2 hours");
        assert_eq!(utc("20270107T150000", &no_offset), None);
        assert_eq!(utc("20270107T150000", ""), None);
        assert_eq!(utc("15000107T150000", CENTRAL_EUROPE), None);
    }

    #[test]
    fn a_zone_known_by_its_name_needs_no_rules() {
        let calendar = calendar(b"BEGIN:VCALENDAR\nEND:VCALENDAR").unwrap();
        let clock = date_time("20270707T150000").unwrap();
        let found = moment(clock, "Europe/Warsaw", &calendar).unwrap();
        assert_eq!(found.to_string(), "2027-07-07T13:00:00Z");
        for unknown in ["Etc/Unknown", "", "../../etc/passwd", "Nowhere"] {
            assert!(moment(clock, unknown, &calendar).is_none(), "{unknown}");
        }
    }

    #[test]
    fn offsets_have_a_sign_and_whole_digits() {
        assert_eq!(utc_offset("-0330"), Offset::from_seconds(-12_600).ok());
        assert_eq!(utc_offset("+023015"), Offset::from_seconds(9_015).ok());
        for bad in ["", "+", "0100", "+01", "+01:00", "+9999", "+я1"] {
            assert_eq!(utc_offset(bad), None, "{bad}");
        }
    }
}
