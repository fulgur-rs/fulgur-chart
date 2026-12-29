//! JavaScript dates in UTC, for Vega expressions (vegalite_expr.rs).

use crate::temporal::{MAX_TIME_VALUE_BYTES, bounded_error_fragment, format_timestamp};
use time::{Month, OffsetDateTime, Weekday};

const MILLIS_PER_DAY: f64 = 86_400_000.0;
/// The range of a JavaScript date.
const MAX_MILLIS: f64 = 8.64e15;

/// The calendar fields of a date, months counted from 0 and Sunday as day 0.
pub(super) struct Fields {
    pub(super) year: f64,
    pub(super) month: f64,
    pub(super) date: f64,
    pub(super) day: f64,
    pub(super) hours: f64,
    pub(super) minutes: f64,
    pub(super) seconds: f64,
    pub(super) milliseconds: f64,
    /// Counted from 1.
    pub(super) day_of_year: f64,
}

/// Days from the epoch to the first of `month` (from 0, any size) in the proleptic
/// Gregorian calendar (Howard Hinnant's algorithm).
fn days_from_civil(year: f64, month: f64) -> f64 {
    let year = year + (month / 12.0).floor();
    let month = month.rem_euclid(12.0) + 1.0;
    let year = if month <= 2.0 { year - 1.0 } else { year };
    let era = (year / 400.0).floor();
    let year_of_era = year - era * 400.0;
    let shifted = if month > 2.0 {
        month - 3.0
    } else {
        month + 9.0
    };
    let day_of_year = ((153.0 * shifted + 2.0) / 5.0).floor();
    let day_of_era = year_of_era * 365.0 + (year_of_era / 4.0).floor()
        - (year_of_era / 100.0).floor()
        + day_of_year;
    era * 146_097.0 + day_of_era - 719_468.0
}

/// `new Date(year, month, date, hours, minutes, seconds, milliseconds)`; missing parts
/// take their defaults and overflowing ones carry.
pub(super) fn from_parts(parts: &[f64]) -> f64 {
    if parts.iter().any(|part| !part.is_finite()) {
        return f64::NAN;
    }
    let part = |index: usize, default: f64| parts.get(index).map_or(default, |part| part.trunc());
    let mut year = part(0, f64::NAN);
    if (0.0..=99.0).contains(&year) {
        year += 1900.0;
    }
    let days = days_from_civil(year, part(1, 0.0)) + part(2, 1.0) - 1.0;
    let time =
        part(3, 0.0) * 3_600_000.0 + part(4, 0.0) * 60_000.0 + part(5, 0.0) * 1000.0 + part(6, 0.0);
    clip(days * MILLIS_PER_DAY + time)
}

/// Whole milliseconds within the range of a date, NaN outside.
pub(super) fn clip(millis: f64) -> f64 {
    if millis.abs() <= MAX_MILLIS {
        millis.trunc() + 0.0
    } else {
        f64::NAN
    }
}

/// `Date.parse`. What it cannot read is an error: a chart with silently missing dates would
/// be worse.
pub(super) fn parse(text: &str) -> Result<f64, String> {
    Some(text)
        .filter(|text| text.len() <= MAX_TIME_VALUE_BYTES)
        .and_then(crate::js_date::parse)
        .map(|millis| millis as f64)
        .ok_or_else(|| format!("cannot read {:?} as a date", bounded_error_fragment(text)))
}

/// The date in the range the `time` crate covers (years -9999 to 9999).
pub(super) fn to_offset(millis: f64) -> Option<OffsetDateTime> {
    if !millis.is_finite() {
        return None;
    }
    OffsetDateTime::from_unix_timestamp_nanos(millis as i128 * 1_000_000).ok()
}

/// `None` for an invalid date.
pub(super) fn fields(millis: f64) -> Result<Option<Fields>, String> {
    if millis.is_nan() {
        return Ok(None);
    }
    let date = to_offset(millis).ok_or("a date is outside the supported range")?;
    Ok(Some(Fields {
        year: f64::from(date.year()),
        month: f64::from(u8::from(date.month()) - 1),
        date: f64::from(date.day()),
        day: f64::from(date.weekday().number_days_from_sunday()),
        hours: f64::from(date.hour()),
        minutes: f64::from(date.minute()),
        seconds: f64::from(date.second()),
        milliseconds: f64::from(date.millisecond()),
        day_of_year: f64::from(date.ordinal()),
    }))
}

pub(super) fn to_iso(millis: f64) -> Option<String> {
    let date = to_offset(millis)?;
    Some(super::timeunit::rfc3339(time::PrimitiveDateTime::new(
        date.date(),
        date.time(),
    )))
}

/// `String(date)`.
pub(super) fn to_js_string(millis: f64) -> String {
    let Some(date) = to_offset(millis) else {
        return "Invalid Date".into();
    };
    let year = date.year();
    let year = if year < 0 {
        format!("-{:04}", -year)
    } else {
        format!("{year:04}")
    };
    format!(
        "{} {year} {:02}:{:02}:{:02} GMT+0000 (Coordinated Universal Time)",
        format_timestamp(millis as i64, "%a %b %d").unwrap_or_default(),
        date.hour(),
        date.minute(),
        date.second(),
    )
}

pub(super) fn month_name(month: f64, abbreviated: bool) -> String {
    // Beyond the range of a date.
    if month.abs() > 3_000_000.0 {
        return String::new();
    }
    let date = (1..=12)
        .find(|index| f64::from(*index) == month.rem_euclid(12.0) + 1.0)
        .and_then(|index| Month::try_from(index).ok());
    // Vega formats a date of that month, so 12 is January again.
    date.map_or(String::new(), |month| {
        shorten(&month.to_string(), abbreviated)
    })
}

pub(super) fn day_name(day: f64, abbreviated: bool) -> String {
    const DAYS: [Weekday; 7] = [
        Weekday::Sunday,
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
    ];
    if day.fract() != 0.0 || day.abs() > 90_000_000.0 {
        return String::new();
    }
    shorten(&DAYS[day.rem_euclid(7.0) as usize].to_string(), abbreviated)
}

fn shorten(name: &str, abbreviated: bool) -> String {
    name[..if abbreviated { 3 } else { name.len() }].to_string()
}
