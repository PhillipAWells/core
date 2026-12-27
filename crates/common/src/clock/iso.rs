//! ISO-8601 UTC timestamp formatting from Unix milliseconds.

/// Formats Unix milliseconds as an ISO-8601 UTC string with millisecond precision.
///
/// Years 0 to 9999 give `YYYY-MM-DDTHH:mm:ss.sssZ`. Other years use a sign and at least six
/// digits (`+010000-01-01T00:00:00.000Z`, `-000001-12-31T23:59:59.999Z`), as
/// `Date.prototype.toISOString` does. Pre-epoch values use floor division, so `-1` is
/// `1969-12-31T23:59:59.999Z`. The proleptic Gregorian calendar is used and every `i64` is
/// accepted without overflow or panic.
///
/// # Examples
///
/// ```
/// use pawells_common::clock::format_iso8601_millis;
///
/// assert_eq!(format_iso8601_millis(0), "1970-01-01T00:00:00.000Z");
/// assert_eq!(format_iso8601_millis(1_700_000_000_123), "2023-11-14T22:13:20.123Z");
/// assert_eq!(format_iso8601_millis(-1), "1969-12-31T23:59:59.999Z");
/// ```
#[must_use]
pub fn format_iso8601_millis(unix_millis: i64) -> String {
    const MS_PER_DAY: i128 = 86_400_000;
    let ms = i128::from(unix_millis);
    let days = ms.div_euclid(MS_PER_DAY);
    let ms_of_day = ms.rem_euclid(MS_PER_DAY);
    let hour = ms_of_day / 3_600_000;
    let minute = ms_of_day / 60_000 % 60;
    let second = ms_of_day / 1000 % 60;
    let milli = ms_of_day % 1000;

    // Civil date from days since 1970-01-01 (Hinnant's algorithm), March-based years.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i128::from(month <= 2);

    let year_text = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        let sign = if year < 0 { '-' } else { '+' };
        format!("{sign}{:06}", year.unsigned_abs())
    };
    format!("{year_text}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z")
}
