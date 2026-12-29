//! `Date.parse` as V8 implements it, for the date strings Vega-Lite data may hold.
//!
//! Vega reads a temporal field with `Date.parse`, so real specs carry dates such as
//! `2001/01/14 21:55`, `Jun 12 1998` or `01/31/2015`. ECMAScript only specifies the ISO
//! form and leaves the rest to the engine; the engine behind Chrome and Node.js (V8,
//! `src/date/dateparser*`) is the reference here, quirks included: `Jun 12` falls in
//! 2001, two-digit years pivot at 50, and February 30 rolls over into March.
//!
//! One deliberate difference: a date with no time zone is UTC. JavaScript reads it in the
//! machine's local time zone, which would make the chart depend on where it is rendered.
//! No locale or time zone of the environment is ever consulted.

const JS_DATE_LIMIT_MILLIS: i64 = 8_640_000_000_000_000;
const MILLIS_PER_DAY: i64 = 86_400_000;
/// Digits of a numeral that count; V8 skips the rest.
const MAX_SIGNIFICANT_DIGITS: usize = 9;

/// Milliseconds since the Unix epoch, or `None` where `Date.parse` yields `NaN`.
pub(crate) fn parse(raw: &str) -> Option<i64> {
    let mut scanner = Scanner::new(raw);
    let mut day = Day::default();
    let mut time = Time::default();
    let mut zone = Zone::default();

    let mut token = match parse_iso(&mut scanner, &mut day, &mut time, &mut zone) {
        Iso::Complete => Token::End,
        Iso::Invalid => return None,
        Iso::Legacy(token) => token,
    };
    let mut has_read_number = day.len > 0;
    while token != Token::End {
        match token {
            Token::Number { value, .. } => {
                has_read_number = true;
                read_number(value, &mut scanner, &mut day, &mut time, &mut zone)?;
            }
            Token::Word { word, .. } => match word {
                Word::HalfDay(offset) if time.len > 0 => time.half_day = Some(offset),
                Word::Month(month) => {
                    day.named_month = Some(month);
                    scanner.skip(b'-');
                }
                Word::Zone(hours) if has_read_number => zone.set(hours),
                // Any other word is ignored before the first number only, and must not
                // touch that number.
                _ if has_read_number || scanner.peek_number().is_some() => return None,
                _ => {}
            },
            Token::Symbol(sign @ (b'+' | b'-')) if zone.is_utc() || time.len > 0 => {
                has_read_number = true;
                read_offset(sign, &mut scanner, &mut zone)?;
            }
            Token::Symbol(b'+' | b'-' | b')') if has_read_number => return None,
            _ => {}
        }
        token = scanner.next();
    }

    let millis = day.days()? * MILLIS_PER_DAY + time.millis()? - zone.offset_seconds()? * 1_000;
    (millis.abs() <= JS_DATE_LIMIT_MILLIS).then_some(millis)
}

/// A number of a legacy date: part of the time, of the zone or of the day.
fn read_number(
    value: i32,
    scanner: &mut Scanner<'_>,
    day: &mut Day,
    time: &mut Time,
    zone: &mut Zone,
) -> Option<()> {
    if scanner.skip(b':') {
        if scanner.skip(b':') {
            // `n::` stands for `n:00:`.
            if time.len > 0 {
                return None;
            }
            time.add(value)?;
            time.add(0)?;
        } else {
            time.add(value)?;
            scanner.skip(b'.');
        }
    } else if scanner.skip(b'.') && time.expects(value) {
        time.add(value)?;
        let (fraction, digits) = scanner.peek_number()?;
        scanner.next();
        // After a fourth part (`1:2:3:4.5`) V8 drops the fraction instead of failing.
        let _ = time.add_final(milliseconds(fraction, digits));
    } else if zone.expects_minute(value) {
        zone.minute = Some(value);
    } else if time.expects(value) {
        time.add_final(value)?;
        let ends = match scanner.peeked {
            Token::End | Token::Space | Token::Symbol(b'+' | b'-') => true,
            token => token.is_z(),
        };
        if !ends {
            return None;
        }
    } else {
        day.add(value)?;
        scanner.skip(b'-');
    }
    Some(())
}

/// The UTC offset after a sign: `+9`, `+09`, `+0900` or `+09:00`.
fn read_offset(sign: u8, scanner: &mut Scanner<'_>, zone: &mut Zone) -> Option<()> {
    zone.negative = Some(sign == b'-');
    let (value, digits) = scanner.peek_number().unwrap_or((0, 0));
    if digits > 0 {
        scanner.next();
    }
    (zone.hour, zone.minute) = if scanner.peeked == Token::Symbol(b':') {
        (Some(value), None)
    } else {
        match digits {
            1 | 2 => (Some(value), Some(0)),
            3 | 4 => (Some(value / 100), Some(value % 100)),
            _ => return None,
        }
    };
    Some(())
}

enum Iso {
    Complete,
    Invalid,
    /// Not (only) an ISO date: carry on with the legacy rules from this token.
    Legacy(Token),
}

/// `[(+|-)yy]yyyy[-MM[-DD]][THH:mm[:ss[.sss]][Z|(+|-)hh[:]mm]]`
fn parse_iso(scanner: &mut Scanner<'_>, day: &mut Day, time: &mut Time, zone: &mut Zone) -> Iso {
    if let Token::Symbol(sign @ (b'+' | b'-')) = scanner.peeked {
        scanner.next();
        let Some(year) = scanner.fixed_number(6) else {
            return Iso::Legacy(Token::Symbol(sign));
        };
        if sign == b'-' && year == 0 {
            return Iso::Legacy(Token::Symbol(sign));
        }
        day.push(if sign == b'-' { -year } else { year });
    } else if let Some(year) = scanner.fixed_number(4) {
        day.push(year);
    } else {
        return Iso::Legacy(scanner.next());
    }
    for range in [1..=12, 1..=31] {
        if !scanner.skip(b'-') {
            break;
        }
        match scanner.peek_number() {
            Some((value, 2)) if range.contains(&value) => {
                scanner.next();
                day.push(value);
            }
            _ => return Iso::Legacy(scanner.next()),
        }
    }
    let has_time = matches!(
        scanner.peeked,
        Token::Word {
            word: Word::TimeSeparator,
            ..
        }
    );
    if has_time {
        scanner.next();
        if parse_iso_time(scanner, time, zone).is_none() || scanner.peeked != Token::End {
            return Iso::Invalid;
        }
    } else if scanner.peeked != Token::End {
        return Iso::Legacy(scanner.next());
    }
    day.iso = true;
    Iso::Complete
}

/// What follows the `T` of an ISO date. Nothing falls back to the legacy rules here.
fn parse_iso_time(scanner: &mut Scanner<'_>, time: &mut Time, zone: &mut Zone) -> Option<()> {
    let hour = scanner.fixed_number(2).filter(|hour| *hour <= 24)?;
    // 24:00 is the end of the day, and the only time that starts with 24.
    let last = if hour == 24 { 0 } else { 59 };
    time.add(hour)?;
    if !scanner.skip(b':') {
        return None;
    }
    time.add(scanner.fixed_number(2).filter(|minute| *minute <= last)?)?;
    if scanner.skip(b':') {
        time.add(scanner.fixed_number(2).filter(|second| *second <= last)?)?;
        if scanner.skip(b'.') {
            let (fraction, digits) = scanner
                .peek_number()
                .filter(|(fraction, _)| hour != 24 || *fraction == 0)?;
            scanner.next();
            time.add(milliseconds(fraction, digits))?;
        }
    }
    if scanner.peeked.is_z() {
        scanner.next();
        zone.set(0);
    } else if let Token::Symbol(sign @ (b'+' | b'-')) = scanner.peeked {
        scanner.next();
        zone.negative = Some(sign == b'-');
        let (hour, minute) = if let Some(both) = scanner.fixed_number(4) {
            (both / 100, both % 100)
        } else {
            let hour = scanner.fixed_number(2)?;
            if !scanner.skip(b':') {
                return None;
            }
            (hour, scanner.fixed_number(2)?)
        };
        if hour > 23 || minute > 59 {
            return None;
        }
        (zone.hour, zone.minute) = (Some(hour), Some(minute));
    }
    Some(())
}

/// The first three digits of a fraction, given its value and its number of digits.
fn milliseconds(value: i32, digits: usize) -> i32 {
    match digits {
        0..=3 => value * 10_i32.pow(3 - digits as u32),
        _ => value / 10_i32.pow(digits.min(MAX_SIGNIFICANT_DIGITS) as u32 - 3),
    }
}

/// Up to three numbers, which year, month and day they are being settled at the end.
#[derive(Default)]
struct Day {
    parts: [i32; 3],
    len: usize,
    named_month: Option<i32>,
    iso: bool,
}

impl Day {
    /// `None` when all three numbers are already known.
    fn add(&mut self, value: i32) -> Option<()> {
        *self.parts.get_mut(self.len)? = value;
        self.len += 1;
        Some(())
    }

    /// `add` for the ISO form, which reads three numbers at most.
    fn push(&mut self, value: i32) {
        let added = self.add(value);
        debug_assert!(added.is_some());
    }

    /// Days since the Unix epoch.
    fn days(mut self) -> Option<i64> {
        if self.len == 0 {
            return None;
        }
        self.parts[self.len..].fill(1);
        let [first, second, third] = self.parts;
        let is_day = |value: i32| (1..=31).contains(&value);
        let (mut year, month, day) = match self.named_month {
            None if self.iso || !is_day(first) => (first, second, third),
            None => (third, first, second),
            Some(month) if !is_day(first) => (first, month, second),
            Some(month) => (second, month, first),
        };
        if !self.iso {
            year += match year {
                0..=49 => 2000,
                50..=99 => 1900,
                _ => 0,
            };
        }
        let month = time::Month::try_from(u8::try_from(month).ok()?).ok()?;
        if !is_day(day) {
            return None;
        }
        // Years past the date type's range are far outside JavaScript's as well.
        let first_of_month = time::Date::from_calendar_date(year, month, 1).ok()?;
        const EPOCH_JULIAN_DAY: i64 = 2_440_588;
        Some(i64::from(first_of_month.to_julian_day()) - EPOCH_JULIAN_DAY + i64::from(day) - 1)
    }
}

/// Hour, minute, second and millisecond, in that order.
#[derive(Default)]
struct Time {
    parts: [i32; 4],
    len: usize,
    /// 0 for AM, 12 for PM.
    half_day: Option<i32>,
}

impl Time {
    /// Whether a number with no `:` after it can still continue the time.
    fn expects(&self, value: i32) -> bool {
        match self.len {
            1 | 2 => (0..=59).contains(&value),
            3 => (0..=999).contains(&value),
            _ => false,
        }
    }

    fn add(&mut self, value: i32) -> Option<()> {
        *self.parts.get_mut(self.len)? = value;
        self.len += 1;
        Some(())
    }

    /// Add the last number of the time; the rest is zero.
    fn add_final(&mut self, value: i32) -> Option<()> {
        self.add(value)?;
        self.len = self.parts.len();
        Some(())
    }

    fn millis(self) -> Option<i64> {
        let [mut hour, minute, second, millisecond] = self.parts;
        if let Some(offset) = self.half_day {
            if !(0..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + offset;
        }
        let in_range = (0..=23).contains(&hour)
            && (0..=59).contains(&minute)
            && (0..=59).contains(&second)
            && (0..=999).contains(&millisecond);
        if !in_range && (hour, minute, second, millisecond) != (24, 0, 0, 0) {
            return None;
        }
        Some(
            ((i64::from(hour) * 60 + i64::from(minute)) * 60 + i64::from(second)) * 1_000
                + i64::from(millisecond),
        )
    }
}

#[derive(Default)]
struct Zone {
    negative: Option<bool>,
    hour: Option<i32>,
    minute: Option<i32>,
}

impl Zone {
    fn set(&mut self, hours: i32) {
        self.negative = Some(hours < 0);
        self.hour = Some(hours.abs());
        self.minute = Some(0);
    }

    fn is_utc(&self) -> bool {
        self.hour == Some(0) && self.minute == Some(0)
    }

    fn expects_minute(&self, value: i32) -> bool {
        self.hour.is_some() && self.minute.is_none() && (0..=59).contains(&value)
    }

    /// UTC when the string names no zone (JavaScript: the local time zone).
    fn offset_seconds(self) -> Option<i64> {
        let Some(negative) = self.negative else {
            return Some(0);
        };
        let seconds =
            i64::from(self.hour.unwrap_or(0)) * 3_600 + i64::from(self.minute.unwrap_or(0)) * 60;
        if seconds > i64::from(i32::MAX) {
            return None;
        }
        Some(if negative { -seconds } else { seconds })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    Month(i32),
    HalfDay(i32),
    /// Hours east of UTC.
    Zone(i32),
    TimeSeparator,
    Other,
}

impl Word {
    /// `prefix` holds the first three characters in lower case, zero-padded.
    fn new(prefix: [u16; 3], len: usize) -> Self {
        let mut bytes = [0_u8; 3];
        for (byte, unit) in bytes.iter_mut().zip(prefix) {
            let Ok(ascii) = u8::try_from(unit) else {
                return Self::Other;
            };
            *byte = ascii;
        }
        // Month names may go on (`September`); every other word must match in full.
        let month = match &bytes {
            b"jan" => 1,
            b"feb" => 2,
            b"mar" => 3,
            b"apr" => 4,
            b"may" => 5,
            b"jun" => 6,
            b"jul" => 7,
            b"aug" => 8,
            b"sep" => 9,
            b"oct" => 10,
            b"nov" => 11,
            b"dec" => 12,
            _ => 0,
        };
        if month > 0 {
            return Self::Month(month);
        }
        if len > 3 {
            return Self::Other;
        }
        match &bytes {
            b"am\0" => Self::HalfDay(0),
            b"pm\0" => Self::HalfDay(12),
            b"ut\0" | b"utc" | b"z\0\0" | b"gmt" => Self::Zone(0),
            b"edt" => Self::Zone(-4),
            b"cdt" | b"est" => Self::Zone(-5),
            b"cst" | b"mdt" => Self::Zone(-6),
            b"mst" | b"pdt" => Self::Zone(-7),
            b"pst" => Self::Zone(-8),
            b"t\0\0" => Self::TimeSeparator,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    End,
    Number {
        value: i32,
        digits: usize,
    },
    /// `:`, `-`, `+`, `.` or `)`.
    Symbol(u8),
    Word {
        word: Word,
        len: usize,
    },
    Space,
    /// Any other character, or text in parentheses.
    Ignored,
}

impl Token {
    fn is_z(self) -> bool {
        matches!(
            self,
            Self::Word {
                word: Word::Zone(0),
                len: 1
            }
        )
    }
}

/// Splits the string into tokens, one token ahead. Characters are UTF-16 code units, as in
/// JavaScript.
struct Scanner<'a> {
    units: std::str::EncodeUtf16<'a>,
    /// The character to scan next; 0 at the end, so a NUL ends the string as it does in V8.
    unit: u16,
    peeked: Token,
}

impl<'a> Scanner<'a> {
    fn new(raw: &'a str) -> Self {
        let mut scanner = Self {
            units: raw.encode_utf16(),
            unit: 0,
            peeked: Token::End,
        };
        scanner.advance();
        scanner.peeked = scanner.scan();
        scanner
    }

    fn next(&mut self) -> Token {
        let next = self.scan();
        std::mem::replace(&mut self.peeked, next)
    }

    /// Take the next token if it is `symbol`.
    fn skip(&mut self, symbol: u8) -> bool {
        let found = self.peeked == Token::Symbol(symbol);
        if found {
            self.next();
        }
        found
    }

    /// The value and digit count of the next token if it is a number.
    fn peek_number(&self) -> Option<(i32, usize)> {
        match self.peeked {
            Token::Number { value, digits } => Some((value, digits)),
            _ => None,
        }
    }

    /// Take the next token if it is a number written with `digits` digits.
    fn fixed_number(&mut self, digits: usize) -> Option<i32> {
        let (value, _) = self.peek_number().filter(|(_, count)| *count == digits)?;
        self.next();
        Some(value)
    }

    fn advance(&mut self) {
        self.unit = self.units.next().unwrap_or(0);
    }

    fn scan(&mut self) -> Token {
        let Ok(ascii) = u8::try_from(self.unit) else {
            return self.scan_word_or_space();
        };
        match ascii {
            0 => Token::End,
            b'0'..=b'9' => self.scan_number(),
            b':' | b'-' | b'+' | b'.' | b')' => {
                self.advance();
                Token::Symbol(ascii)
            }
            b'(' => {
                let mut depth = 0_usize;
                loop {
                    match self.unit {
                        0x28 => depth += 1,
                        0x29 => depth -= 1,
                        _ => {}
                    }
                    self.advance();
                    if depth == 0 || self.unit == 0 {
                        return Token::Ignored;
                    }
                }
            }
            _ => self.scan_word_or_space(),
        }
    }

    fn scan_number(&mut self) -> Token {
        let mut value = 0;
        let mut digits = 0;
        let mut significant = 0;
        while let Some(digit) = (0x30..=0x39)
            .contains(&self.unit)
            .then(|| i32::from(self.unit - 0x30))
        {
            digits += 1;
            // Leading zeros are not significant.
            if value > 0 || digit > 0 {
                if significant < MAX_SIGNIFICANT_DIGITS {
                    value = value * 10 + digit;
                }
                significant += 1;
            }
            self.advance();
        }
        Token::Number { value, digits }
    }

    fn scan_word_or_space(&mut self) -> Token {
        if !is_word_unit(self.unit) {
            let space = is_white_space(self.unit) || matches!(self.unit, 0x0A | 0x0D);
            self.advance();
            return if space { Token::Space } else { Token::Ignored };
        }
        let mut prefix = [0; 3];
        let mut len = 0;
        while is_word_unit(self.unit) {
            if let Some(slot) = prefix.get_mut(len) {
                *slot = self.unit | 0x20;
            }
            len += 1;
            self.advance();
        }
        Token::Word {
            word: Word::new(prefix, len),
            len,
        }
    }
}

/// V8 counts every character from `A` up as part of a word, punctuation included.
fn is_word_unit(unit: u16) -> bool {
    unit >= u16::from(b'A') && !is_white_space(unit)
}

/// ECMAScript's `WhiteSpace`, which leaves out the line terminators.
fn is_white_space(unit: u16) -> bool {
    matches!(
        unit,
        0x09 | 0x0B | 0x0C | 0x20 | 0xA0 | 0x1680 | 0x2000
            ..=0x200A | 0x202F | 0x205F | 0x3000 | 0xFEFF
    )
}
#[cfg(test)]
mod tests {
    use super::parse;

    /// Expected values are what `Date.parse` returns in Node.js 22 with `TZ=UTC`.
    #[test]
    fn reads_dates_as_v8_does_in_utc() {
        for (raw, millis) in [
            ("2001/01/14 21:55", 979_509_300_000),
            ("2015/01/01 01:00:00", 1_420_074_000_000),
            ("Jun 12 1998", 897_609_600_000),
            ("Jan 1, 2000", 946_684_800_000),
            ("01/31/2015", 1_422_662_400_000),
            ("1933", -1_167_609_600_000),
            ("2001-01", 978_307_200_000),
            ("2001-1-5", 978_652_800_000),
            ("12 June 1998", 897_609_600_000),
            ("Mon, 25 Dec 1995 13:30:00 GMT", 819_898_200_000),
            ("Mon Dec 25 1995 13:30:00 GMT+0900 (JST)", 819_865_800_000),
            ("2024-01-01 00:00:00+09:00", 1_704_034_800_000),
            ("2024-01-01T00:00:00-0530", 1_704_087_000_000),
            ("1/2/49", 2_493_158_400_000),
            ("1/2/50", -631_065_600_000),
            ("6/1/2020 1:05 PM", 1_591_016_700_000),
            ("6/1/2020 12:05 am", 1_590_969_900_000),
            ("Jun 12", 992_304_000_000),
            ("Jun 1998", 896_659_200_000),
            ("2023-02-30", 1_677_715_200_000),
            ("2024-12-31T24:00:00", 1_735_689_600_000),
            ("2024-01-01T00:00:00.123456789Z", 1_704_067_200_123),
            ("2024-01-01 00:00:00.5", 1_704_067_200_500),
            ("1/2/2003 1:2:3:4.5", 1_041_469_323_004),
            ("+012024-01-01", 317_273_587_200_000),
            ("-000001-01-01", -62_198_755_200_000),
            ("Dec 25 1995 EST", 819_867_600_000),
            ("275760-09-13", 8_640_000_000_000_000),
            ("+275760-09-13", 8_640_000_000_000_000),
        ] {
            assert_eq!(parse(raw), Some(millis), "{raw:?}");
        }
    }

    #[test]
    fn rejects_what_v8_rejects() {
        for raw in [
            "+275760-09-14",
            "",
            "hello",
            "2024-13-01",
            "31/12/2020",
            "2024-01-01T25:00",
            "2024-01-01T10",
            "2024-01-01 JST",
            "20240101",
            "Q1 2024",
            "13:30",
            "2024年1月1日",
        ] {
            assert_eq!(parse(raw), None, "{raw:?}");
        }
    }
}
