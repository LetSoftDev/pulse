//! *Remind me…* (ADR 0021): the times the dialog offers, in the user's
//! time zone. The core gets the moment, not the words.

use std::time::Duration;

use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use pulse_core::Timestamp;

use super::format::{local, moment};
use crate::i18n::Strings;

/// The hour of a reminder on another day.
const MORNING: i8 = 9;
/// The hour of a reminder on the same day.
const EVENING: i8 = 18;
/// How long before the evening it is still offered.
const EVENING_NOTICE: Duration = Duration::from_secs(60 * 60);

/// One offered time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemindChoice {
    /// What it is called.
    pub label: &'static str,
    /// The exact date and time.
    pub when: String,
    /// The same for the core.
    pub at: Timestamp,
}

/// The day the user picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemindDay {
    /// What the date field holds.
    pub value: String,
    /// The exact date and time, once the day is a possible one.
    pub choice: Option<(Timestamp, String)>,
    /// Why it is not.
    pub error: Option<&'static str>,
}

/// The dialog. No `Debug`: it holds a chat's title.
#[derive(Clone, PartialEq, Eq)]
pub struct RemindView {
    /// The question, with the chat's title.
    pub title: String,
    /// The times one click chooses.
    pub choices: Vec<RemindChoice>,
    /// The day picked by hand.
    pub day: RemindDay,
}

/// The dialog for the chat called `title`, at `now`, with `day` (ISO, as a
/// date field gives it) picked.
#[must_use]
pub fn remind_view(
    title: &str,
    day: &str,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> RemindView {
    RemindView {
        title: (s.remind_about)(title),
        choices: choices(now, tz, s),
        day: picked(day, now, tz, s),
    }
}

fn choices(now: Timestamp, tz: &TimeZone, s: &Strings) -> Vec<RemindChoice> {
    let today = local(now, tz).date();
    let evening = at_hour(today, EVENING, tz).filter(|at| now.plus(EVENING_NOTICE) < *at);
    let morning = |days: i64| at_hour(today.saturating_add(days.days()), MORNING, tz);
    [
        (s.remind_evening, evening),
        (s.remind_tomorrow, morning(1)),
        (s.remind_in_3_days, morning(3)),
        (s.remind_in_a_week, morning(7)),
    ]
    .into_iter()
    .filter_map(|(label, at)| {
        let at = at?;
        let when = moment(at, now, tz, s);
        Some(RemindChoice { label, when, at })
    })
    .collect()
}

fn picked(value: &str, now: Timestamp, tz: &TimeZone, s: &Strings) -> RemindDay {
    // While the year is being typed the field holds a year like 0002.
    let date = value
        .parse::<Date>()
        .ok()
        .filter(|date| date.year() >= 1_000);
    let at = date.and_then(|date| at_hour(date, MORNING, tz));
    let choice = at.filter(|at| *at > now);
    RemindDay {
        value: value.to_owned(),
        choice: choice.map(|at| (at, moment(at, now, tz, s))),
        error: (at.is_some() && choice.is_none()).then_some(s.remind_passed),
    }
}

/// `hour` on `date`; where the clocks skip it, the hour after.
fn at_hour(date: Date, hour: i8, tz: &TimeZone) -> Option<Timestamp> {
    let at = date.at(hour, 0, 0, 0).to_zoned_datetime(tz.clone()).ok()?;
    Some(Timestamp::from_millis(at.timestamp().as_millisecond()))
}

#[cfg(test)]
mod tests {
    use jiff::tz::Offset;

    use super::*;
    use crate::i18n::{EN, RU};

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
            (EN.remind_evening, "16 Dec, 18:00".to_owned()),
            (EN.remind_tomorrow, "17 Dec, 09:00".to_owned()),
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
        assert_eq!(first(on(16, 16, 59)), EN.remind_evening);
        assert_eq!(first(on(16, 17, 0)), EN.remind_tomorrow);
        assert_eq!(first(on(16, 23, 30)), EN.remind_tomorrow);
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
            assert_eq!(day(passed).error, Some(EN.remind_passed));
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
