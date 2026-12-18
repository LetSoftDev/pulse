//! Turning port arguments into IMAP syntax: UID sets, dates, quoted
//! strings.

use std::ops::RangeInclusive;

use pulse_core::Timestamp;

use crate::EmailError;

/// `start:end`, or `start:*` when the range ends at `u32::MAX`. `None` for
/// an empty range (nothing to ask). UID 0 does not exist, so a range from
/// 0 starts at 1.
pub(crate) fn uid_range(range: &RangeInclusive<u32>) -> Option<String> {
    let start = (*range.start()).max(1);
    let end = *range.end();
    if start > end {
        return None;
    }
    Some(if end == u32::MAX {
        format!("{start}:*")
    } else {
        format!("{start}:{end}")
    })
}

/// `1,5,9`. `InvalidInput` for an empty list or UID 0.
pub(crate) fn uid_list(uids: &[u32]) -> Result<String, EmailError> {
    if uids.is_empty() || uids.contains(&0) {
        return Err(EmailError::InvalidInput("no valid message UIDs"));
    }
    Ok(uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(","))
}

/// An IMAP `date` (`17-Dec-2026`), the UTC day of `timestamp`.
pub(crate) fn imap_date(timestamp: Timestamp) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (year, month, day) = civil_from_days(timestamp.as_millis().div_euclid(86_400_000));
    let month = MONTHS
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("Jan");
    format!("{day}-{month}-{year}")
}

/// Year, month (1–12) and day of the days since 1970-01-01 (Howard
/// Hinnant's `civil_from_days`, valid for every `i64` day here).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

/// An IMAP quoted string. `InvalidInput` for CR, LF or NUL, which no
/// quoted string can carry; anything else is escaped, so the value cannot
/// end the command (no command injection through a Message-ID).
pub(crate) fn quote(value: &str) -> Result<String, EmailError> {
    if value.bytes().any(|byte| matches!(byte, b'\r' | b'\n' | 0)) {
        return Err(EmailError::InvalidInput(
            "a line break cannot be searched for",
        ));
    }
    Ok(format!(
        "\"{}\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uid_ranges() {
        assert_eq!(uid_range(&(5..=11)).as_deref(), Some("5:11"));
        assert_eq!(uid_range(&(12..=u32::MAX)).as_deref(), Some("12:*"));
        assert_eq!(uid_range(&(0..=3)).as_deref(), Some("1:3"));
        // A start past the end asks for nothing: the port returns an empty
        // batch for such a range.
        let (start, end) = (9, 3);
        assert_eq!(uid_range(&(start..=end)), None);
        assert_eq!(uid_list(&[1, 5, 9]).unwrap(), "1,5,9");
        assert!(uid_list(&[]).is_err());
    }

    #[test]
    fn imap_dates() {
        assert_eq!(imap_date(Timestamp::from_millis(0)), "1-Jan-1970");
        // 2026-12-17T10:00:00Z
        assert_eq!(
            imap_date(Timestamp::from_millis(1_797_501_600_000)),
            "17-Dec-2026"
        );
        // 2024-02-29T23:59:59Z, a leap day
        assert_eq!(
            imap_date(Timestamp::from_millis(1_709_251_199_000)),
            "29-Feb-2024"
        );
        // 1969-12-31T12:00:00Z, before the epoch
        assert_eq!(
            imap_date(Timestamp::from_millis(-43_200_000)),
            "31-Dec-1969"
        );
    }

    #[test]
    fn quoting_escapes_and_refuses_line_breaks() {
        assert_eq!(quote("<a\"b\\c@x>").unwrap(), "\"<a\\\"b\\\\c@x>\"");
        assert!(quote("a\r\nA1 LOGOUT").is_err());
    }
}
