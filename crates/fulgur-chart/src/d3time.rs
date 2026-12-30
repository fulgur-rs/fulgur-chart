//! d3-time-format specifiers in UTC with the en-US locale, and Vega's formats that depend on
//! how round a date is.

use time::{Month, OffsetDateTime};

/// The longest specifier that is read.
const MAX_SPECIFIER_BYTES: usize = 256;

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// What fills a number up to its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pad {
    Zero,
    Space,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    Directive(char, Option<Pad>),
}

/// A d3 time format such as `%b %-d, %Y`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeFormat(Vec<Part>);

impl TimeFormat {
    /// Read a specifier as d3 does, which writes what it does not know.
    pub fn parse(specifier: &str) -> Result<Self, String> {
        if specifier.len() > MAX_SPECIFIER_BYTES {
            return Err(format!(
                "a time format must have at most {MAX_SPECIFIER_BYTES} bytes"
            ));
        }
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut chars = specifier.chars();
        while let Some(character) = chars.next() {
            if character != '%' {
                text.push(character);
                continue;
            }
            let mut directive = chars.next();
            let pad = match directive {
                Some('-') => Some(Pad::None),
                Some('_') => Some(Pad::Space),
                Some('0') => Some(Pad::Zero),
                _ => None,
            };
            if pad.is_some() {
                directive = chars.next();
            }
            match directive {
                None => break,
                Some(name) if is_known(name) => {
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    parts.push(Part::Directive(name, pad));
                }
                Some(other) => text.push(other),
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(Self(parts))
    }

    /// Write a date in Unix milliseconds. `None` outside of the years -9999 to 9999.
    pub fn format(&self, millis: i64) -> Option<String> {
        let nanos = i128::from(millis) * 1_000_000;
        let date = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
        let mut out = String::new();
        for part in &self.0 {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Directive(name, pad) => write(&mut out, *name, *pad, date, millis),
            }
        }
        Some(out)
    }
}

fn is_known(name: char) -> bool {
    "aAbBcdefgGHIjLmMpqQsSuUVwWxXyYZ%".contains(name)
}

fn write(out: &mut String, name: char, pad: Option<Pad>, date: OffsetDateTime, millis: i64) {
    let mut number = |value: i64, default: Pad, width: usize| {
        let digits = value.unsigned_abs().to_string();
        if value < 0 {
            out.push('-');
        }
        let fill = match pad.unwrap_or(default) {
            Pad::Zero => Some('0'),
            Pad::Space => Some(' '),
            Pad::None => None,
        };
        if let Some(fill) = fill {
            out.extend(std::iter::repeat_n(
                fill,
                width.saturating_sub(digits.len()),
            ));
        }
        out.push_str(&digits);
    };
    let weekday = i64::from(date.weekday().number_days_from_sunday());
    let monday_based = i64::from(date.weekday().number_days_from_monday());
    let ordinal = i64::from(date.ordinal());
    let month = i64::from(u8::from(date.month()));
    let year = i64::from(date.year());
    let zero = Pad::Zero;
    match name {
        'a' => out.push_str(&DAYS[weekday as usize][..3]),
        'A' => out.push_str(DAYS[weekday as usize]),
        'b' => out.push_str(&MONTHS[month as usize - 1][..3]),
        'B' => out.push_str(MONTHS[month as usize - 1]),
        'd' => number(date.day().into(), zero, 2),
        'e' => number(date.day().into(), Pad::Space, 2),
        'f' => {
            number(date.millisecond().into(), zero, 3);
            out.push_str("000");
        }
        'g' => number(iso_year(date) % 100, zero, 2),
        'G' => number(iso_year(date) % 10_000, zero, 4),
        'H' => number(date.hour().into(), zero, 2),
        'I' => number(i64::from((date.hour() + 11) % 12 + 1), zero, 2),
        'j' => number(ordinal, zero, 3),
        'L' => number(date.millisecond().into(), zero, 3),
        'm' => number(month, zero, 2),
        'M' => number(date.minute().into(), zero, 2),
        'p' => out.push_str(if date.hour() < 12 { "AM" } else { "PM" }),
        'q' => number((month - 1) / 3 + 1, zero, 1),
        'Q' => number(millis, Pad::None, 0),
        's' => number(millis.div_euclid(1_000), Pad::None, 0),
        'S' => number(date.second().into(), zero, 2),
        'u' => number(monday_based + 1, zero, 1),
        // Weeks start on Sunday (`U`) or Monday (`W`); the first one is that of the first
        // such day.
        'U' => number((ordinal - 1 + 7 - weekday) / 7, zero, 2),
        'W' => number((ordinal - 1 + 7 - monday_based) / 7, zero, 2),
        'V' => number(date.iso_week().into(), zero, 2),
        'w' => number(weekday, zero, 1),
        'y' => number(year % 100, zero, 2),
        'Y' => number(year % 10_000, zero, 4),
        'Z' => out.push_str("+0000"),
        '%' => out.push('%'),
        'c' | 'x' | 'X' => {
            let specifier = match name {
                'c' => "%-m/%-d/%Y, %-I:%M:%S %p",
                'x' => "%-m/%-d/%Y",
                _ => "%-I:%M:%S %p",
            };
            let format = TimeFormat::parse(specifier).ok();
            out.push_str(
                &format
                    .and_then(|format| format.format(millis))
                    .unwrap_or_default(),
            );
        }
        _ => {}
    }
}

fn iso_year(date: OffsetDateTime) -> i64 {
    i64::from(date.to_iso_week_date().0)
}

/// How round a date is, which decides how Vega writes it on a time axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Precision {
    Milliseconds,
    Seconds,
    Minutes,
    Hours,
    Date,
    Week,
    Month,
    Quarter,
    Year,
}

impl Precision {
    /// The keys of Vega's format objects with their defaults.
    const FORMATS: [(&'static str, &'static str); 9] = [
        ("milliseconds", ".%L"),
        ("seconds", ":%S"),
        ("minutes", "%I:%M"),
        ("hours", "%I %p"),
        ("date", "%a %d"),
        ("week", "%b %d"),
        ("month", "%B"),
        ("quarter", "%B"),
        ("year", "%Y"),
    ];

    fn of(date: OffsetDateTime) -> Self {
        if date.millisecond() != 0 {
            Self::Milliseconds
        } else if date.second() != 0 {
            Self::Seconds
        } else if date.minute() != 0 {
            Self::Minutes
        } else if date.hour() != 0 {
            Self::Hours
        } else if date.day() != 1 {
            if date.weekday() == time::Weekday::Sunday {
                Self::Week
            } else {
                Self::Date
            }
        } else if date.month() == Month::January {
            Self::Year
        } else if u8::from(date.month()) % 3 == 1 {
            Self::Quarter
        } else {
            Self::Month
        }
    }
}

/// How the labels of an axis write dates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VegaTimeFormat {
    One(TimeFormat),
    /// One format for each [`Precision`].
    Multi(Box<[TimeFormat; 9]>),
}

impl VegaTimeFormat {
    /// Vega's default formats, some of which `given` replaces by their name.
    pub fn multi<'a>(given: impl Fn(&str) -> Option<&'a str>) -> Result<Self, String> {
        let mut formats = Vec::with_capacity(9);
        for (name, default) in Precision::FORMATS {
            formats.push(TimeFormat::parse(given(name).unwrap_or(default))?);
        }
        let formats: Result<Box<[TimeFormat; 9]>, _> = formats.into_boxed_slice().try_into();
        formats
            .map(Self::Multi)
            .map_err(|_| "a time format is missing".to_owned())
    }

    /// Whether `name` is a precision that a format object can set.
    pub fn is_precision(name: &str) -> bool {
        Precision::FORMATS.iter().any(|(known, _)| *known == name)
    }

    /// [`TimeFormat::format`], with the milliseconds themselves for a date out of its range.
    pub fn format(&self, millis: i64) -> String {
        let format = match self {
            Self::One(format) => format,
            Self::Multi(formats) => {
                let nanos = i128::from(millis) * 1_000_000;
                match OffsetDateTime::from_unix_timestamp_nanos(nanos) {
                    Ok(date) => &formats[Precision::of(date) as usize],
                    Err(_) => return millis.to_string(),
                }
            }
        };
        format.format(millis).unwrap_or_else(|| millis.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(specifier: &str, millis: i64) -> String {
        TimeFormat::parse(specifier)
            .unwrap()
            .format(millis)
            .unwrap()
    }

    /// Expected texts are those of d3-time-format 4 (`utcFormat`).
    #[test]
    fn writes_every_directive() {
        // 2021-01-03T04:05:06.007Z, a Sunday that ISO 8601 counts to 2020.
        let date = 1_609_646_706_007;
        for (specifier, expected) in [
            ("%a %A %b %B", "Sun Sunday Jan January"),
            ("%d|%e|%-d|%_d|%0e", "03| 3|3| 3|03"),
            ("%f %L", "007000 007"),
            ("%g %G %V", "20 2020 53"),
            ("%H %I %p %-H", "04 04 AM 4"),
            ("%j %m %M %S", "003 01 05 06"),
            ("%q %Q %s", "1 1609646706007 1609646706"),
            ("%u %w %U %W", "7 0 01 00"),
            ("%y %Y %Z %%", "21 2021 +0000 %"),
            ("%c", "1/3/2021, 4:05:06 AM"),
            ("%x %X", "1/3/2021 4:05:06 AM"),
            ("%k %-k %", "k k "),
        ] {
            assert_eq!(write(specifier, date), expected, "{specifier}");
        }
        assert_eq!(
            write(
                "%I %p %q %U",
                1_609_646_706_007 + 300 * 86_400_000 + 43_200_000
            ),
            "04 PM 4 43"
        );
        assert!(TimeFormat::parse(&"%Y".repeat(200)).is_err());
    }

    #[test]
    fn multi_formats_follow_the_precision_of_the_date() {
        let default = VegaTimeFormat::multi(|_| None).unwrap();
        for date in [
            "2021-01-01",
            "2021-04-01",
            "2021-05-01",
            "2021-05-02",
            "2021-05-03",
            "2021-05-03T04:00:00Z",
            "2021-05-03T04:05:00Z",
            "2021-05-03T04:05:06Z",
            "2021-05-03T04:05:06.007Z",
        ] {
            let millis = crate::js_date::parse(date).unwrap();
            let label = crate::temporal::tick_label(millis);
            assert_eq!(default.format(millis), label, "{date}");
        }
        let given = VegaTimeFormat::multi(|name| (name == "quarter").then_some("Q%q")).unwrap();
        let april = crate::js_date::parse("2021-04-01").unwrap();
        assert_eq!(given.format(april), "Q2");
        assert!(VegaTimeFormat::is_precision("week") && !VegaTimeFormat::is_precision("day"));
    }
}
