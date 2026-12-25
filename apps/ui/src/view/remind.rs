//! *Remind me…* (ADR 0021): the times the dialog offers.

use jiff::tz::TimeZone;
use pulse_core::Timestamp;

use super::when::{WhenView, choices, evening, morning, picked};
use crate::i18n::Strings;

/// The dialog for the chat called `title`, at `now`, with `day` (ISO, as a
/// date field gives it) picked.
#[must_use]
pub fn remind_view(title: &str, day: &str, now: Timestamp, tz: &TimeZone, s: &Strings) -> WhenView {
    let offers = [
        (s.when_evening, evening(now, tz)),
        (s.when_tomorrow, morning(1, now, tz)),
        (s.remind_in_3_days, morning(3, now, tz)),
        (s.remind_in_a_week, morning(7, now, tz)),
    ];
    WhenView {
        title: (s.remind_about)(title),
        choices: choices(offers, now, tz, s),
        day: picked(day, None, now, tz, s),
        confirm: s.remind_set,
        note: s.remind_note,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::Date;
    use jiff::tz::Offset;

    use super::*;
    use crate::i18n::{EN, RU};
    use crate::view::format::local;

    /// Warsaw in winter.
    fn zone() -> TimeZone {
        TimeZone::fixed(Offset::constant(1))
    }

    /// 2026-12-`day` at `hour:minute` in [`zone`].
    fn on(day: i8, hour: i8, minute: i8) -> Timestamp {
        let at = Date::constant(2026, 12, day).at(hour, minute, 0, 0);
        let at = at.to_zoned_datetime(zone()).unwrap();
        Timestamp::from_millis(at.timestamp().as_millisecond())
    }

    fn whens(now: Timestamp) -> Vec<(&'static str, String)> {
        let view = remind_view("Anna", "", now, &zone(), &EN);
        view.choices
            .into_iter()
            .map(|choice| (choice.label, choice.when))
            .collect()
    }

    #[test]
    fn each_choice_says_its_exact_time() {
        let expected = [
            (EN.when_evening, "16 Dec, 18:00".to_owned()),
            (EN.when_tomorrow, "17 Dec, 09:00".to_owned()),
            (EN.remind_in_3_days, "19 Dec, 09:00".to_owned()),
            (EN.remind_in_a_week, "23 Dec, 09:00".to_owned()),
        ];
        assert_eq!(whens(on(16, 12, 0)), expected);
        let view = remind_view("Anna", "", on(16, 12, 0), &zone(), &RU);
        assert_eq!(view.choices[1].at, on(17, 9, 0));
        assert_eq!(view.choices[1].when, "17 дек., 09:00");
    }

    #[test]
    fn the_evening_is_offered_until_five() {
        let first = |now| whens(now)[0].0;
        assert_eq!(first(on(16, 16, 59)), EN.when_evening);
        assert_eq!(first(on(16, 17, 0)), EN.when_tomorrow);
        assert_eq!(first(on(16, 23, 30)), EN.when_tomorrow);
    }

    #[test]
    fn a_week_may_end_in_the_next_year() {
        assert_eq!(whens(on(29, 20, 0))[2].1, "5 Jan 2027, 09:00");
    }

    #[test]
    fn a_picked_day_must_be_ahead() {
        let day = |value| remind_view("Anna", value, on(16, 12, 0), &zone(), &EN).day;
        let good = day("2026-12-24").choice;
        assert_eq!(good, Some((on(24, 9, 0), "24 Dec, 09:00".to_owned())));
        for passed in ["2026-12-16", "2025-01-01"] {
            assert_eq!(day(passed).choice, None);
            assert_eq!(day(passed).error, Some(EN.when_passed));
        }
        for unfinished in ["", "0002-12-24", "24.12."] {
            assert_eq!(day(unfinished).choice, None);
            assert_eq!(day(unfinished).error, None);
        }
    }

    /// In a zone whose clocks change, 9:00 stays 9:00.
    #[test]
    fn the_hour_is_the_local_one_after_the_clocks_change() {
        let tz = TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let friday = Date::constant(2026, 3, 27).at(12, 0, 0, 0);
        let friday = friday.to_zoned_datetime(tz.clone()).unwrap().timestamp();
        let now = Timestamp::from_millis(friday.as_millisecond());
        let choices = remind_view("Anna", "", now, &tz, &EN).choices;
        assert_eq!(choices[2].when, "30 Mar, 09:00");
        assert_eq!(local(choices[2].at, &tz).hour(), 9);
    }
}
