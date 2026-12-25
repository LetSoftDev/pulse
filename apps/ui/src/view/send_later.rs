//! *Send later* (ADR 0022): the times the dialog offers.

use jiff::civil::Weekday;
use jiff::tz::TimeZone;
use pulse_core::Timestamp;

use super::format::local;
use super::when::{WhenView, choices, evening, morning, picked};
use crate::i18n::Strings;

/// The time the time field starts with.
pub const FIRST_TIME: &str = "09:00";

/// The dialog at `now`, with `day` and `time` (as a date and a time field
/// give them) picked.
#[must_use]
pub fn send_later_view(
    day: &str,
    time: &str,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> WhenView {
    let offers = [
        (s.when_evening, evening(now, tz)),
        (s.when_tomorrow, morning(1, now, tz)),
        (s.when_monday, monday(now, tz)),
    ];
    WhenView {
        title: s.send_later.to_owned(),
        choices: choices(offers, now, tz, s),
        day: picked(day, Some(time), now, tz, s),
        confirm: s.send_later_set,
        note: s.send_later_note,
    }
}

/// The next Monday's morning, unless that is tomorrow.
fn monday(now: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
    let today = local(now, tz).date().weekday();
    let days = i64::from(today.until(Weekday::Monday));
    match days {
        0 => morning(7, now, tz),
        1 => None,
        days => morning(days, now, tz),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::Date;
    use jiff::tz::Offset;

    use super::*;
    use crate::i18n::EN;

    /// Warsaw in winter.
    fn zone() -> TimeZone {
        TimeZone::fixed(Offset::constant(1))
    }

    /// 2026-12-`day` at `hour` in [`zone`]; the 14th is a Monday.
    fn on(day: i8, hour: i8) -> Timestamp {
        let at = Date::constant(2026, 12, day).at(hour, 0, 0, 0);
        let at = at.to_zoned_datetime(zone()).unwrap();
        Timestamp::from_millis(at.timestamp().as_millisecond())
    }

    fn labels(now: Timestamp) -> Vec<(&'static str, String)> {
        let view = send_later_view("", FIRST_TIME, now, &zone(), &EN);
        let choices = view.choices.into_iter();
        choices.map(|choice| (choice.label, choice.when)).collect()
    }

    #[test]
    fn monday_is_offered_unless_it_is_tomorrow() {
        let monday = |now| {
            let offered = labels(now).into_iter();
            offered
                .filter(|(label, _)| *label == EN.when_monday)
                .map(|(_, when)| when)
                .next()
        };
        let next = Some("21 Dec, 09:00".to_owned());
        assert_eq!(monday(on(14, 8)), next, "on a Monday: the next one");
        assert_eq!(monday(on(16, 12)), next);
        assert_eq!(monday(on(19, 12)), next);
        assert_eq!(monday(on(20, 12)), None, "on a Sunday");
    }

    #[test]
    fn the_evening_and_the_morning_come_first() {
        let expected = [
            (EN.when_evening, "16 Dec, 18:00".to_owned()),
            (EN.when_tomorrow, "17 Dec, 09:00".to_owned()),
            (EN.when_monday, "21 Dec, 09:00".to_owned()),
        ];
        assert_eq!(labels(on(16, 12)), expected);
        assert_eq!(labels(on(16, 17)), expected[1..]);
    }

    #[test]
    fn a_picked_day_and_time_must_be_ahead() {
        let day = |day, time| send_later_view(day, time, on(16, 12), &zone(), &EN).day;
        let evening = day("2026-12-16", "18:00").choice;
        assert_eq!(evening, Some((on(16, 18), "16 Dec, 18:00".to_owned())));
        assert_eq!(day("2026-12-16", "12:00").error, Some(EN.when_passed));
        for unfinished in [("", "18:00"), ("2026-12-24", "")] {
            let day = day(unfinished.0, unfinished.1);
            assert_eq!((day.choice, day.error), (None, None));
        }
    }
}
