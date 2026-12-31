//! Dates and times of calendar files (RFC 5545 §3.3.4, §3.3.5, §3.3.6).

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp as Instant};
use pulse_core::Timestamp;
use pulse_core::model::MeetingTime;

use super::lines::{Component, Property};
use super::zone;

/// What a date property says.
#[derive(Clone, Copy)]
enum At {
    /// A day, without a time.
    Day(Date),
    /// A moment, the same everywhere.
    Moment(Instant),
    /// The time on a clock somewhere.
    Clock(DateTime),
}

/// When `event` of `calendar` is; `None` if it does not say so clearly.
pub(super) fn meeting_time(calendar: &Component, event: &Component) -> Option<MeetingTime> {
    let begins = event.property("DTSTART")?;
    let start = At::read(begins, calendar)?;
    let end = match (event.property("DTEND"), event.value("DURATION")) {
        (None, None) => None,
        (Some(end), None) => Some(At::read(end, calendar)?),
        (None, Some(text)) => Some(start.after(text, begins, calendar)?),
        (Some(_), Some(_)) => return None,
    };
    Some(match (start, end) {
        (At::Day(first), end) => {
            let last = match end {
                // The day it ends is the first one after it.
                Some(At::Day(end)) => end.yesterday().ok()?.max(first),
                _ => first,
            };
            MeetingTime::Days {
                first: as_utc(first.to_datetime(Time::midnight()))?,
                last: as_utc(last.to_datetime(Time::midnight()))?,
            }
        }
        (At::Moment(start), end) => {
            let end = match end {
                Some(At::Moment(end)) => end.max(start),
                _ => start,
            };
            MeetingTime::Moments {
                start: Timestamp::from_millis(start.as_millisecond()),
                end: Timestamp::from_millis(end.as_millisecond()),
            }
        }
        (At::Clock(start), end) => {
            let end = match end {
                Some(At::Clock(end)) => end.max(start),
                _ => start,
            };
            MeetingTime::UnknownZone {
                start: as_utc(start)?,
                end: as_utc(end)?,
            }
        }
    })
}

impl At {
    fn read(property: &Property, calendar: &Component) -> Option<Self> {
        let value = property.value.trim();
        if let Some(day) = date(value) {
            return Some(Self::Day(day));
        }
        if let Some(utc) = value.strip_suffix(['Z', 'z']) {
            return Some(Self::Moment(
                TimeZone::UTC.to_timestamp(date_time(utc)?).ok()?,
            ));
        }
        Some(Self::on_clock(date_time(value)?, property, calendar))
    }

    /// When the clock `property` means shows `clock`.
    fn on_clock(clock: DateTime, property: &Property, calendar: &Component) -> Self {
        let zone = property.parameter("TZID");
        let moment = zone.and_then(|zone| zone::moment(clock, zone, calendar));
        moment.map_or(Self::Clock(clock), Self::Moment)
    }

    /// The end of what begins at this moment, as `begins` says it, and takes
    /// `text`. A day more is the same time on the clock, also when the clocks
    /// change in between; an hour more is an hour.
    fn after(self, text: &str, begins: &Property, calendar: &Component) -> Option<Self> {
        let (days, rest) = duration(text)?;
        let next = match (self, date_time(begins.value.trim())) {
            (Self::Moment(_), Some(clock)) => {
                Self::on_clock(clock.checked_add(days).ok()?, begins, calendar)
            }
            _ => self.plus(days)?,
        };
        next.plus(rest)
    }

    fn plus(self, duration: SignedDuration) -> Option<Self> {
        Some(match self {
            Self::Day(day) => Self::Day(day.checked_add(duration).ok()?),
            Self::Moment(moment) => Self::Moment(moment.checked_add(duration).ok()?),
            Self::Clock(clock) => Self::Clock(clock.checked_add(duration).ok()?),
        })
    }
}

/// Whether a rule can end with `text`: a day or a time.
pub(super) fn is_date(text: &str) -> bool {
    date(text).is_some() || date_time(text.trim_end_matches('Z')).is_some()
}

/// `20270107`.
fn date(text: &str) -> Option<Date> {
    if text.len() != 8 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Date::new(
        text[..4].parse().ok()?,
        text[4..6].parse().ok()?,
        text[6..].parse().ok()?,
    )
    .ok()
}

/// `20270107T150000`.
pub(super) fn date_time(text: &str) -> Option<DateTime> {
    let (day, time) = text.split_once(['T', 't'])?;
    if time.len() != 6 || !time.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // A leap second is not on any other clock.
    let second: i8 = time[4..].parse().ok()?;
    let time = Time::new(
        time[..2].parse().ok()?,
        time[2..4].parse().ok()?,
        second.min(59),
        0,
    );
    Some(date(day)?.to_datetime(time.ok()?))
}

/// `PT1H30M`, `P1D`, `P2W`, as the days in it and the rest; none that goes
/// back.
fn duration(text: &str) -> Option<(SignedDuration, SignedDuration)> {
    let text = text.strip_prefix('+').unwrap_or(text).strip_prefix('P')?;
    let (mut days, mut seconds) = (0_i64, 0_i64);
    let mut number = String::new();
    for c in text.chars() {
        let (sum, unit) = match c {
            '0'..='9' => {
                number.push(c);
                continue;
            }
            'T' if number.is_empty() => continue,
            'W' => (&mut days, 7 * 86_400),
            'D' => (&mut days, 86_400),
            'H' => (&mut seconds, 3_600),
            'M' => (&mut seconds, 60),
            'S' => (&mut seconds, 1),
            _ => return None,
        };
        let count: i64 = std::mem::take(&mut number).parse().ok()?;
        *sum = sum.checked_add(count.checked_mul(unit)?)?;
    }
    let [days, seconds] = [days, seconds].map(SignedDuration::from_secs);
    number.is_empty().then_some((days, seconds))
}

/// The moment a clock in UTC shows `clock`.
fn as_utc(clock: DateTime) -> Option<Timestamp> {
    let moment = TimeZone::UTC.to_timestamp(clock).ok()?;
    Some(Timestamp::from_millis(moment.as_millisecond()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::lines::calendar;

    /// Seconds since 1970 of 2027-01-07 00:00 in UTC.
    const JAN_7: i64 = 1_799_280_000;

    fn time(properties: &str) -> Option<MeetingTime> {
        let file =
            format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\n{properties}\nEND:VEVENT\nEND:VCALENDAR");
        let calendar = calendar(file.as_bytes()).unwrap();
        meeting_time(&calendar, &calendar.children[0])
    }

    fn at(hours: i64) -> Timestamp {
        Timestamp::from_millis((JAN_7 + hours * 3_600) * 1_000)
    }

    #[test]
    fn times_in_utc_are_moments() {
        let expected = MeetingTime::Moments {
            start: at(14),
            end: at(15),
        };
        for end in ["DTEND:20270107T150000Z", "DURATION:PT1H", "DURATION:+PT60M"] {
            let found = time(&format!("DTSTART:20270107T140000Z\n{end}"));
            assert_eq!(found, Some(expected), "{end}");
        }
    }

    #[test]
    fn without_an_end_or_with_one_before_it_a_meeting_is_a_moment() {
        let expected = MeetingTime::Moments {
            start: at(14),
            end: at(14),
        };
        for end in ["", "DTEND:20270107T130000Z", "DTEND:20270108"] {
            let found = time(&format!("DTSTART:20270107T140000Z\n{end}"));
            assert_eq!(found, Some(expected), "{end}");
        }
    }

    #[test]
    fn an_end_that_is_not_clear_is_refused() {
        for end in [
            "DTEND:soon",
            "DURATION:-PT1H",
            "DURATION:PT99999999999999999H",
            "DTEND:20270107T150000Z\nDURATION:PT2H",
        ] {
            let found = time(&format!("DTSTART:20270107T140000Z\n{end}"));
            assert_eq!(found, None, "{end}");
        }
    }

    /// The clocks change on 28 March: that day has 23 hours.
    #[test]
    fn a_day_later_the_clock_shows_the_same() {
        let hours = |length: &str| {
            let found = time(&format!(
                "DTSTART;TZID=Europe/Warsaw:20270327T150000\nDURATION:{length}"
            ));
            let Some(MeetingTime::Moments { start, end }) = found else {
                panic!("two moments");
            };
            (end.as_millis() - start.as_millis()) / 3_600_000
        };
        assert_eq!((hours("P1D"), hours("P1DT2H")), (23, 25));
        assert_eq!((hours("P1W"), hours("PT24H")), (167, 24));
    }

    #[test]
    fn a_day_ends_before_the_day_the_file_names() {
        let days = |last| {
            Some(MeetingTime::Days {
                first: at(0),
                last: at(last),
            })
        };
        assert_eq!(time("DTSTART;VALUE=DATE:20270107"), days(0));
        let start = "DTSTART;VALUE=DATE:20270107\n";
        assert_eq!(time(&format!("{start}DTEND:20270108")), days(0));
        assert_eq!(time(&format!("{start}DTEND:20270110")), days(48));
        assert_eq!(time(&format!("{start}DTEND:20270107")), days(0));
        assert_eq!(time(&format!("{start}DURATION:P2D")), days(24));
    }

    #[test]
    fn a_time_without_a_known_zone_stays_the_time_on_the_clock() {
        let expected = Some(MeetingTime::UnknownZone {
            start: at(14),
            end: at(15),
        });
        assert_eq!(
            time("DTSTART:20270107T140000\nDTEND:20270107T150000"),
            expected
        );
        assert_eq!(
            time("DTSTART;TZID=Somewhere:20270107T140000\nDTEND;TZID=Somewhere:20270107T150000"),
            expected
        );
    }

    #[test]
    fn what_is_no_date_is_refused() {
        for start in [
            "",
            "DTSTART:",
            "DTSTART:soon",
            "DTSTART:20271307",
            "DTSTART:20270107T14",
            "DTSTART:20270107T250000Z",
            "DTSTART:2027010яT140000",
        ] {
            assert_eq!(time(start), None, "{start}");
        }
    }
}
