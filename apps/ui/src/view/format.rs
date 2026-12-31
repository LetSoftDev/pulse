//! Dates, times and sizes as the user reads them (plan U8, U9): a 24-hour
//! clock in both languages, in the local time zone the client passes in.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp as Instant, ZonedDateTime};
use pulse_core::Timestamp;

use crate::i18n::Strings;

/// `at` in the zone `tz`. A timestamp outside jiff's range (it cannot come
/// from a real message) reads as the Unix epoch.
#[must_use]
pub fn local(at: Timestamp, tz: &TimeZone) -> ZonedDateTime {
    Instant::from_millisecond(at.as_millis())
        .unwrap_or(Instant::UNIX_EPOCH)
        .to_zoned_datetime(tz.clone())
}

/// The time on a chat-list row: `14:52` today, a weekday within the last
/// six days, else the date (with the year when it is not this year's).
/// A time in the future (a sender's clock ahead of ours) shows its date.
#[must_use]
pub fn list_time(at: Timestamp, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    let (at, today) = (local(at, tz), local(now, tz).date());
    let day = at.date();
    if day == today {
        clock(&at)
    } else if day < today && days_between(day, today) <= 6 {
        s.weekdays[weekday_index(day)].to_owned()
    } else {
        date_text(day, today, s)
    }
}

/// The day of something recent: *Today*, else as [`list_time`].
#[must_use]
pub fn recent_day(at: Timestamp, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    if local(at, tz).date() == local(now, tz).date() {
        s.today.to_owned()
    } else {
        list_time(at, now, tz, s)
    }
}

/// The date: `2 Dec`, with the year when it is not this year's.
#[must_use]
pub fn date(at: Timestamp, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    date_text(local(at, tz).date(), local(now, tz).date(), s)
}

/// The date and the time: `29 Dec, 09:00`.
#[must_use]
pub fn moment(at: Timestamp, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    format!("{}, {}", date(at, now, tz, s), bubble_time(at, tz))
}

/// The date with its year, and the time: `29 Dec 2026, 09:00`. For paper,
/// which is read in another year too.
#[must_use]
pub fn full_moment(at: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    let day = local(at, tz).date();
    format!("{}, {}", with_year(day, s), bubble_time(at, tz))
}

/// The short name of the weekday: `Thu`.
#[must_use]
pub fn weekday(at: Timestamp, tz: &TimeZone, s: &Strings) -> &'static str {
    s.weekdays[weekday_index(local(at, tz).date())]
}

/// The time under a bubble: `14:52`.
#[must_use]
pub fn bubble_time(at: Timestamp, tz: &TimeZone) -> String {
    clock(&local(at, tz))
}

/// A day separator: *Today*, *Yesterday*, the weekday within the last six
/// days, else the date.
#[must_use]
pub fn day_label(day: Date, today: Date, s: &Strings) -> String {
    if day == today {
        return s.today.to_owned();
    }
    if day < today {
        match days_between(day, today) {
            1 => return s.yesterday.to_owned(),
            2..=6 => return s.weekdays_long[weekday_index(day)].to_owned(),
            _ => {}
        }
    }
    date_text(day, today, s)
}

/// A file size in decimal units, as Finder shows it: `512 B`, `655 KB`,
/// `1.2 MB`, `2.0 GB` (`1,2 МБ` in Russian).
#[must_use]
pub fn file_size(bytes: u64, s: &Strings) -> String {
    let unit = SizeUnit::for_size(bytes);
    format!("{} {}", unit.count(bytes, s), unit.name(s))
}

/// `2 of 3.4 MB`: `done` of `bytes`, both in the unit of the whole.
#[must_use]
pub fn file_size_of(done: u64, bytes: u64, s: &Strings) -> String {
    let unit = SizeUnit::for_size(bytes);
    let count = unit.count(done, s);
    let whole = count.strip_suffix(&format!("{}0", s.decimal_separator));
    let done = whole.unwrap_or(&count);
    (s.part_of)(done, &file_size(bytes, s))
}

/// What a file size is counted in: whole bytes and kilobytes, tenths of
/// the rest.
#[derive(Clone, Copy)]
enum SizeUnit {
    Bytes,
    Kilobytes,
    Megabytes,
    Gigabytes,
}

impl SizeUnit {
    const fn bytes(self) -> u64 {
        match self {
            Self::Bytes => 1,
            Self::Kilobytes => 1_000,
            Self::Megabytes => 1_000_000,
            Self::Gigabytes => 1_000_000_000,
        }
    }

    /// The unit `bytes` reads best in, after rounding.
    const fn for_size(bytes: u64) -> Self {
        match bytes {
            0..1_000 => Self::Bytes,
            1_000..999_500 => Self::Kilobytes,
            999_500..999_950_000 => Self::Megabytes,
            _ => Self::Gigabytes,
        }
    }

    const fn name(self, s: &Strings) -> &'static str {
        match self {
            Self::Bytes => s.unit_bytes,
            Self::Kilobytes => s.unit_kb,
            Self::Megabytes => s.unit_mb,
            Self::Gigabytes => s.unit_gb,
        }
    }

    fn count(self, bytes: u64, s: &Strings) -> String {
        let unit = self.bytes();
        if matches!(self, Self::Bytes | Self::Kilobytes) {
            return ((bytes + unit / 2) / unit).to_string();
        }
        let tenths = (bytes + unit / 20) / (unit / 10);
        format!("{}{}{}", tenths / 10, s.decimal_separator, tenths % 10)
    }
}

fn clock(at: &ZonedDateTime) -> String {
    format!("{:02}:{:02}", at.hour(), at.minute())
}

fn date_text(day: Date, today: Date, s: &Strings) -> String {
    if day.year() == today.year() {
        format!("{} {}", day.day(), month(day, s))
    } else {
        with_year(day, s)
    }
}

fn with_year(day: Date, s: &Strings) -> String {
    format!("{} {} {}", day.day(), month(day, s), day.year())
}

fn month(day: Date, s: &Strings) -> &'static str {
    s.months[usize::try_from(day.month() - 1).unwrap_or(0)]
}

/// Whole days from `earlier` to `later` (both civil dates, so DST does
/// not matter).
fn days_between(earlier: Date, later: Date) -> i64 {
    later.duration_since(earlier).as_secs() / 86_400
}

fn weekday_index(day: Date) -> usize {
    usize::try_from(day.weekday().to_monday_zero_offset()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use jiff::tz::Offset;

    use super::*;
    use crate::i18n::{EN, RU};

    /// Warsaw in winter, as a fixed offset (no tz database needed).
    fn zone() -> TimeZone {
        TimeZone::fixed(Offset::constant(1))
    }

    /// 2026-12-16 (a Wednesday) at `hh:mm` in `zone()`.
    fn on(day: i64, hh: i64, mm: i64) -> Timestamp {
        // 2026-12-16 00:00 UTC is 1_797_379_200 s.
        let midnight_utc = 1_797_379_200 + (day - 16) * 86_400;
        Timestamp::from_millis((midnight_utc + hh * 3_600 + mm * 60 - 3_600) * 1_000)
    }

    #[test]
    fn the_fixture_dates_are_right() {
        let at = local(on(16, 0, 0), &zone());
        assert_eq!(
            (at.year(), at.month(), at.day(), at.hour()),
            (2026, 12, 16, 0)
        );
        assert_eq!(at.weekday(), jiff::civil::Weekday::Wednesday);
    }

    #[test]
    fn today_shows_the_time() {
        assert_eq!(
            list_time(on(16, 9, 5), on(16, 14, 52), &zone(), &EN),
            "09:05"
        );
        assert_eq!(bubble_time(on(16, 14, 31), &zone()), "14:31");
    }

    #[test]
    fn this_week_shows_the_weekday() {
        let now = on(16, 12, 0);
        assert_eq!(list_time(on(15, 23, 59), now, &zone(), &EN), "Tue");
        assert_eq!(list_time(on(10, 8, 0), now, &zone(), &EN), "Thu");
    }

    #[test]
    fn older_shows_day_and_month() {
        assert_eq!(list_time(on(9, 8, 0), on(16, 12, 0), &zone(), &EN), "9 Dec");
    }

    #[test]
    fn another_year_shows_the_year() {
        let last_year = on(16 - 365, 8, 0);
        assert_eq!(
            list_time(last_year, on(16, 12, 0), &zone(), &EN),
            "16 Dec 2025"
        );
    }

    #[test]
    fn the_future_shows_the_date() {
        assert_eq!(
            list_time(on(17, 8, 0), on(16, 12, 0), &zone(), &EN),
            "17 Dec"
        );
    }

    #[test]
    fn midnight_belongs_to_the_new_day() {
        let now = on(16, 12, 0);
        assert_eq!(list_time(on(16, 0, 0), now, &zone(), &EN), "00:00");
        assert_eq!(list_time(on(15, 23, 59), now, &zone(), &EN), "Tue");
        // The same instant in UTC is still the 15th.
        assert_eq!(list_time(on(16, 0, 30), now, &TimeZone::UTC, &EN), "Tue");
    }

    #[test]
    fn russian_dates() {
        let now = on(16, 12, 0);
        assert_eq!(list_time(on(14, 8, 0), now, &zone(), &RU), "пн");
        assert_eq!(list_time(on(2, 8, 0), now, &zone(), &RU), "2 дек.");
    }

    #[test]
    fn day_labels() {
        let today = Date::constant(2026, 12, 16);
        let label = |y, m, d| day_label(Date::constant(y, m, d), today, &EN);
        assert_eq!(label(2026, 12, 16), "Today");
        assert_eq!(label(2026, 12, 15), "Yesterday");
        assert_eq!(label(2026, 12, 14), "Monday");
        assert_eq!(label(2026, 12, 10), "Thursday");
        assert_eq!(label(2026, 12, 9), "9 Dec");
        assert_eq!(label(2025, 1, 31), "31 Jan 2025");
        assert_eq!(label(2026, 12, 17), "17 Dec");
        assert_eq!(day_label(Date::constant(2026, 12, 15), today, &RU), "Вчера");
    }

    #[test]
    fn file_sizes() {
        assert_eq!(file_size(0, &EN), "0 B");
        assert_eq!(file_size(999, &EN), "999 B");
        assert_eq!(file_size(1_000, &EN), "1 KB");
        assert_eq!(file_size(655_360, &EN), "655 KB");
        assert_eq!(file_size(999_499, &EN), "999 KB");
        assert_eq!(file_size(999_500, &EN), "1.0 MB");
        assert_eq!(file_size(1_153_434, &EN), "1.2 MB");
        assert_eq!(file_size(24_900_000, &EN), "24.9 MB");
        assert_eq!(file_size(999_960_000, &EN), "1.0 GB");
        assert_eq!(file_size(2_000_000_000, &EN), "2.0 GB");
        assert_eq!(file_size(1_153_434, &RU), "1,2 МБ");
        assert_eq!(file_size(640_000, &RU), "640 КБ");
    }
}
