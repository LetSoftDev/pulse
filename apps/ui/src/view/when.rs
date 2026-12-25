//! The dialog that asks for a moment: when a chat comes back (ADR 0021),
//! when a message goes out (ADR 0022). It offers times in the user's time
//! zone; the core gets the moment, not the words.

use std::time::Duration;

use jiff::ToSpan;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use pulse_core::Timestamp;

use super::format::{local, moment};
use crate::i18n::Strings;

/// The time on another day.
pub const MORNING: Time = Time::constant(9, 0, 0, 0);
/// The time on the same day.
const EVENING: Time = Time::constant(18, 0, 0, 0);
/// How long before the evening it is still offered.
const EVENING_NOTICE: Duration = Duration::from_secs(60 * 60);

/// One offered time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhenChoice {
    /// What it is called.
    pub label: &'static str,
    /// The exact date and time.
    pub when: String,
    /// The same for the core.
    pub at: Timestamp,
}

/// The day the user picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhenDay {
    /// What the date field holds.
    pub value: String,
    /// What the time field holds; `None` where only the day is asked for.
    pub time: Option<String>,
    /// The exact date and time, once they are possible ones.
    pub choice: Option<(Timestamp, String)>,
    /// Why they are not.
    pub error: Option<&'static str>,
}

/// The dialog. No `Debug`: the title may be a chat's.
#[derive(Clone, PartialEq, Eq)]
pub struct WhenView {
    /// The question.
    pub title: String,
    /// The times one click chooses.
    pub choices: Vec<WhenChoice>,
    /// The day picked by hand.
    pub day: WhenDay,
    /// The button that takes it.
    pub confirm: &'static str,
    /// Under the times: what it depends on.
    pub note: &'static str,
}

/// This evening, while it is far enough ahead.
#[must_use]
pub fn evening(now: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
    at_time(local(now, tz).date(), EVENING, tz).filter(|at| now.plus(EVENING_NOTICE) < *at)
}

/// The morning in `days` days.
#[must_use]
pub fn morning(days: i64, now: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
    let today = local(now, tz).date();
    at_time(today.saturating_add(days.days()), MORNING, tz)
}

/// `offers` as the dialog shows them, without the impossible ones.
#[must_use]
pub fn choices(
    offers: impl IntoIterator<Item = (&'static str, Option<Timestamp>)>,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> Vec<WhenChoice> {
    let offers = offers.into_iter();
    offers
        .filter_map(|(label, at)| {
            let at = at?;
            let when = moment(at, now, tz, s);
            Some(WhenChoice { label, when, at })
        })
        .collect()
}

/// The day `value` (ISO, as a date field gives it), in the morning or at
/// `time` (`09:00`, as a time field gives it).
#[must_use]
pub fn picked(
    value: &str,
    time: Option<&str>,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> WhenDay {
    let date = typed_day(value);
    let hour = time.map_or(Some(MORNING), |time| time.parse().ok());
    let at = date
        .zip(hour)
        .and_then(|(date, hour)| at_time(date, hour, tz));
    let choice = at.filter(|at| *at > now);
    WhenDay {
        value: value.to_owned(),
        time: time.map(str::to_owned),
        choice: choice.map(|at| (at, moment(at, now, tz, s))),
        error: (at.is_some() && choice.is_none()).then_some(s.when_passed),
    }
}

/// The day in a date field (ISO). While the year is being typed the field
/// holds a year like 0002: no day yet.
#[must_use]
pub fn typed_day(value: &str) -> Option<Date> {
    let day = value.parse::<Date>().ok()?;
    (day.year() >= 1_000).then_some(day)
}

/// `time` on `date`; where the clocks skip it, the hour after.
pub(super) fn at_time(date: Date, time: Time, tz: &TimeZone) -> Option<Timestamp> {
    let at = date.to_datetime(time).to_zoned_datetime(tz.clone()).ok()?;
    Some(Timestamp::from_millis(at.timestamp().as_millisecond()))
}
