//! A deterministic port of [d3-format](https://github.com/d3/d3-format) 3.x with its
//! default `en-US` locale (`,` thousands, `.` decimal, `$` currency, `−` minus), as used
//! by Vega-Lite `format` strings on quantitative axes.
//!
//! The specifier grammar is `[[fill]align][sign][symbol][0][width][,][.precision][~][type]`
//! and every d3 type is supported (`e f g r s % p b o d x X c n` and none). JavaScript's
//! `toFixed` / `toExponential` / `toPrecision` are reproduced from the exact decimal value
//! of the double, so ties round the way JavaScript does (away from zero).

/// The longest specifier accepted. d3 has no limit, but a longer one is never useful and
/// `width` drives an allocation.
const MAX_SPECIFIER_LEN: usize = 64;
/// Largest padded width honoured, so a specifier cannot request a huge string.
const MAX_WIDTH: usize = 256;

/// d3's precision when a specifier has none.
const DEFAULT_PRECISION: usize = 6;

const MINUS: &str = "\u{2212}";
const PREFIXES: [&str; 17] = [
    "y", "z", "a", "f", "p", "n", "\u{b5}", "m", "", "k", "M", "G", "T", "P", "E", "Z", "Y",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Right,
    Center,
    SignAware,
}

/// A parsed d3-format specifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberFormat {
    fill: char,
    align: Align,
    sign: char,
    symbol: Option<char>,
    zero: bool,
    width: Option<usize>,
    comma: bool,
    precision: usize,
    trim: bool,
    kind: char,
    /// The specifier left the precision out and `for_span` may choose it.
    default_precision: bool,
    /// The SI prefix every value gets (d3 `formatPrefix`), as a power of ten.
    si_exponent: Option<i32>,
}

impl NumberFormat {
    /// Parse a d3-format specifier, e.g. `",.2f"`, `".0%"`, `"~s"`.
    pub fn parse(specifier: &str) -> Result<Self, String> {
        if specifier.len() > MAX_SPECIFIER_LEN {
            return Err("format specifier is too long".to_owned());
        }
        let invalid = || {
            format!(
                "invalid format: {}",
                crate::temporal::bounded_error_fragment(specifier)
            )
        };
        let chars: Vec<char> = specifier.chars().collect();
        let mut i = 0;
        let is_align = |c: char| matches!(c, '<' | '>' | '=' | '^');
        let mut fill = ' ';
        let mut align = None;
        if chars.len() >= 2 && is_align(chars[1]) {
            fill = chars[0];
            align = Some(chars[1]);
            i = 2;
        } else if chars.first().is_some_and(|&c| is_align(c)) {
            align = Some(chars[0]);
            i = 1;
        }
        let mut sign = '-';
        if let Some(&c) = chars.get(i)
            && matches!(c, '+' | '-' | '(' | ' ')
        {
            sign = c;
            i += 1;
        }
        let mut symbol = None;
        if let Some(&c) = chars.get(i)
            && matches!(c, '$' | '#')
        {
            symbol = Some(c);
            i += 1;
        }
        let mut zero = false;
        if chars.get(i) == Some(&'0') {
            zero = true;
            i += 1;
        }
        let digits = |i: &mut usize| -> Option<usize> {
            let start = *i;
            while chars.get(*i).is_some_and(char::is_ascii_digit) {
                *i += 1;
            }
            (start < *i).then(|| {
                chars[start..*i].iter().fold(0usize, |n, c| {
                    n.saturating_mul(10)
                        .saturating_add(c.to_digit(10).unwrap_or(0) as usize)
                })
            })
        };
        let width = digits(&mut i);
        let mut comma = false;
        if chars.get(i) == Some(&',') {
            comma = true;
            i += 1;
        }
        let mut precision = None;
        if chars.get(i) == Some(&'.') {
            i += 1;
            precision = Some(digits(&mut i).ok_or_else(invalid)?);
        }
        let mut trim = false;
        if chars.get(i) == Some(&'~') {
            trim = true;
            i += 1;
        }
        let mut kind = None;
        if let Some(&c) = chars.get(i)
            && (c.is_ascii_alphabetic() || c == '%')
        {
            kind = Some(c);
            i += 1;
        }
        if i != chars.len() {
            return Err(invalid());
        }

        let mut align = match align {
            Some('<') => Align::Left,
            Some('^') => Align::Center,
            Some('=') => Align::SignAware,
            _ => Align::Right,
        };
        // The zero flag is shorthand for fill "0" with "=" alignment.
        if zero || (fill == '0' && align == Align::SignAware) {
            zero = true;
            fill = '0';
            align = Align::SignAware;
        }
        // Vega's `formatSpan` leaves "n" and unknown types alone.
        let default_precision =
            precision.is_none() && kind.is_none_or(|kind| "f%egprs".contains(kind));
        let mut kind = kind.unwrap_or('\0');
        if kind == 'n' {
            comma = true;
            kind = 'g';
        } else if !"efgrs%pbodxXc".contains(kind) {
            // No (or an unknown) type: twelve significant digits, trimmed.
            precision.get_or_insert(12);
            trim = true;
            kind = 'g';
        }
        let precision = match precision {
            None => DEFAULT_PRECISION,
            Some(p) if "gprs".contains(kind) => p.clamp(1, 21),
            Some(p) => p.min(20),
        };
        Ok(Self {
            fill,
            align,
            sign,
            symbol,
            zero,
            width: width.map(|width| width.min(MAX_WIDTH)),
            comma,
            precision,
            trim,
            kind,
            default_precision,
            si_exponent: None,
        })
    }

    /// Vega's default axis format, `",f"`.
    pub(crate) fn axis_default() -> Self {
        Self {
            fill: ' ',
            align: Align::Right,
            sign: '-',
            symbol: None,
            zero: false,
            width: None,
            comma: true,
            precision: DEFAULT_PRECISION,
            trim: false,
            kind: 'f',
            default_precision: true,
            si_exponent: None,
        }
    }

    /// Vega's `formatSpan`: a format without a precision takes the one that tells apart
    /// values `step` apart whose largest magnitude is `max`.
    pub(crate) fn for_span(&self, step: f64, max: f64) -> Self {
        let mut format = self.clone();
        if !self.default_precision {
            return format;
        }
        let Some(step_exponent) = decimal_exponent(step) else {
            return format;
        };
        let precision = match self.kind {
            'f' => -step_exponent,
            '%' => -step_exponent - 2,
            'e' | 'g' | 'p' | 'r' => {
                let Some(exponent) = decimal_exponent(max - step) else {
                    return format;
                };
                let digits = (exponent - step_exponent).max(0) + 1;
                // The first digit of an exponential number is not counted.
                if self.kind == 'e' { digits - 1 } else { digits }
            }
            's' => {
                let Some(exponent) = decimal_exponent(max) else {
                    return format;
                };
                let si = exponent.div_euclid(3).clamp(-8, 8) * 3;
                format.kind = 'f';
                format.si_exponent = Some(si);
                si - step_exponent
            }
            _ => return format,
        };
        let precision = usize::try_from(precision).unwrap_or(0);
        format.precision = if "gpr".contains(format.kind) {
            precision.clamp(1, 21)
        } else {
            precision.min(20)
        };
        format
    }

    /// The format of a span that is the one `value`: its step says nothing about the precision.
    pub(crate) fn for_single(&self, value: f64) -> Self {
        let mut format = self.clone();
        if self.kind == 's'
            && self.default_precision
            && let Some(exponent) = decimal_exponent(value)
        {
            format.kind = 'f';
            format.si_exponent = Some(exponent.div_euclid(3).clamp(-8, 8) * 3);
        }
        format
    }

    /// vega-format's `formatFloat` for the default specifier `,`.
    pub(crate) fn float_default() -> Self {
        Self::parse(",").expect("a valid specifier").for_float()
    }

    /// vega-format's `formatFloat`: twelve significant digits without trailing zeros, where
    /// the specifier has no precision.
    pub(crate) fn for_float(&self) -> Self {
        let mut format = self.clone();
        if self.default_precision {
            format.precision = match self.kind {
                '%' => 10,
                'e' => 11,
                _ => 12,
            };
            format.trim = true;
        }
        format
    }

    /// Format `value` as d3-format would.
    pub fn format(&self, value: f64) -> String {
        let kind = self.kind;
        let value = match self.si_exponent {
            Some(exponent) => value * 10f64.powi(-exponent),
            None => value,
        };
        let mut prefix = String::new();
        let mut suffix = String::new();
        match self.symbol {
            Some('$') => prefix.push('$'),
            Some('#') if "boxX".contains(kind) => {
                prefix.push('0');
                prefix.push(kind.to_ascii_lowercase());
            }
            _ => {}
        }
        // The currency symbol takes the place of the percent sign.
        if self.symbol != Some('$') && (kind == '%' || kind == 'p') {
            suffix.push('%');
        }
        let maybe_suffix = "defgprs%".contains(kind);

        let mut body;
        if kind == 'c' {
            suffix = format!("{}{suffix}", js_to_string(value));
            body = String::new();
        } else {
            let mut negative = value < 0.0 || (value == 0.0 && value.is_sign_negative());
            let mut si_exponent = self.si_exponent;
            body = if value.is_nan() {
                "NaN".to_owned()
            } else {
                self.format_type(value.abs(), &mut si_exponent)
            };
            if self.trim {
                body = trim_insignificant_zeros(&body);
            }
            // A negative number that rounds to zero is formatted as zero.
            if negative && self.sign != '+' && body.parse::<f64>().is_ok_and(|v| v == 0.0) {
                negative = false;
            }
            let sign = if negative {
                if self.sign == '(' {
                    "(".to_owned()
                } else {
                    MINUS.to_owned()
                }
            } else if self.sign == '-' || self.sign == '(' {
                String::new()
            } else {
                self.sign.to_string()
            };
            prefix = format!("{sign}{prefix}");
            let si = match si_exponent {
                Some(exponent)
                    if (kind == 's' || self.si_exponent.is_some()) && !value.is_nan() =>
                {
                    PREFIXES[(8 + exponent / 3) as usize]
                }
                _ => "",
            };
            let close = if negative && self.sign == '(' {
                ")"
            } else {
                ""
            };
            suffix = format!("{si}{suffix}{close}");
            if maybe_suffix && let Some(i) = body.find(|c: char| !c.is_ascii_digit()) {
                let rest = if body.as_bytes()[i] == b'.' {
                    format!(".{}", &body[i + 1..])
                } else {
                    body[i..].to_owned()
                };
                suffix = format!("{rest}{suffix}");
                body.truncate(i);
            }
        }

        if self.comma && !self.zero {
            body = group(&body, usize::MAX);
        }
        let len = prefix.chars().count() + body.chars().count() + suffix.chars().count();
        let width = self.width.unwrap_or(0);
        let mut padding: String = if len < width {
            std::iter::repeat_n(self.fill, width - len).collect()
        } else {
            String::new()
        };
        if self.comma && self.zero {
            let limit = if padding.is_empty() {
                usize::MAX
            } else {
                width.saturating_sub(suffix.chars().count())
            };
            body = group(&format!("{padding}{body}"), limit);
            padding.clear();
        }
        match self.align {
            Align::Left => format!("{prefix}{body}{suffix}{padding}"),
            Align::SignAware => format!("{prefix}{padding}{body}{suffix}"),
            Align::Center => {
                let half = padding.chars().count() / 2;
                let left: String = padding.chars().take(half).collect();
                let right: String = padding.chars().skip(half).collect();
                format!("{left}{prefix}{body}{suffix}{right}")
            }
            Align::Right => format!("{padding}{prefix}{body}{suffix}"),
        }
    }

    fn format_type(&self, x: f64, si_exponent: &mut Option<i32>) -> String {
        let p = self.precision;
        match self.kind {
            '%' => to_fixed(x * 100.0, p),
            'b' => radix(x, 2, false),
            'o' => radix(x, 8, false),
            'x' => radix(x, 16, false),
            'X' => radix(x, 16, true),
            'd' => format_decimal(x),
            'e' => to_exponential(x, Some(p)),
            'f' => to_fixed(x, p),
            'g' => to_precision(x, p),
            'p' => format_rounded(x * 100.0, p),
            'r' => format_rounded(x, p),
            's' => format_prefix_auto(x, p, si_exponent),
            _ => js_to_string(x),
        }
    }
}

/// d3 `exponent`: the power of ten of a number's first digit. `None` for zero.
fn decimal_exponent(x: f64) -> Option<i32> {
    (x.is_finite() && x != 0.0).then(|| shortest_digits(x.abs()).1 - 1)
}

/// d3 `formatGroup` with the en-US grouping of three digits.
fn group(value: &str, width: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut i = chars.len();
    let mut parts = Vec::new();
    let mut length = 0usize;
    let mut g = 3usize;
    while i > 0 && g > 0 {
        if length.saturating_add(g + 1) > width {
            g = 1.max(width.saturating_sub(length));
        }
        let start = i.saturating_sub(g);
        parts.push(chars[start..i].iter().collect::<String>());
        i = start;
        length = length.saturating_add(g + 1);
        if length > width {
            break;
        }
        g = 3;
    }
    parts.reverse();
    parts.join(",")
}

/// d3 `formatTrim`: drop insignificant trailing zeros (and a bare decimal point).
fn trim_insignificant_zeros(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut i0: isize = -1;
    let mut i1: isize = -1;
    for (i, &c) in bytes.iter().enumerate().skip(1) {
        match c {
            b'.' => {
                i0 = i as isize;
                i1 = i as isize;
            }
            b'0' => {
                if i0 == 0 {
                    i0 = i as isize;
                }
                i1 = i as isize;
            }
            b'1'..=b'9' => {
                if i0 > 0 {
                    i0 = 0;
                }
            }
            _ => break,
        }
    }
    if i0 > 0 {
        format!("{}{}", &s[..i0 as usize], &s[(i1 + 1) as usize..])
    } else {
        s.to_owned()
    }
}

/// The number of binary fraction digits of a finite `x`, which is also the number of its
/// decimal ones: `m / 2^n` with an odd `m` ends `n` places after the point.
fn fraction_bits(x: f64) -> usize {
    let bits = x.to_bits();
    let mantissa = bits & ((1 << 52) - 1);
    let biased = (bits >> 52) & 0x7ff;
    // Subnormals share the smallest normal exponent and have no implicit leading bit.
    let (mantissa, biased) = match biased {
        0 => (mantissa, 1),
        _ => (mantissa | (1 << 52), biased),
    };
    if mantissa == 0 {
        return 0;
    }
    let exponent = biased as i64 - 1075 + i64::from(mantissa.trailing_zeros());
    (-exponent).max(0) as usize
}

/// Exact decimal digits of a finite non-negative double, as `(digits, exponent)` where
/// the value is `0.d1d2d3... × 10^exponent` and `digits` has no leading zeros (empty for
/// zero).
fn exact_digits(x: f64) -> (Vec<u8>, i32) {
    let text = format!("{x:.*}", fraction_bits(x));
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes()).map(|b| b - b'0').collect();
    let mut exponent = int.len() as i32;
    let lead = digits.iter().take_while(|&&d| d == 0).count();
    digits.drain(..lead);
    exponent -= lead as i32;
    while digits.last() == Some(&0) {
        digits.pop();
    }
    if digits.is_empty() {
        exponent = 0;
    }
    (digits, exponent)
}

/// Round `digits` (a `0.ddd × 10^exponent` mantissa) to `keep` digits, half away from
/// zero as JavaScript does. Returns the kept digits (padded with zeros) and the
/// possibly incremented exponent.
fn round_digits(digits: &[u8], exponent: i32, keep: usize) -> (Vec<u8>, i32) {
    let mut out: Vec<u8> = digits.iter().take(keep).copied().collect();
    out.resize(keep, 0);
    let mut exponent = exponent;
    if digits.get(keep).is_some_and(|&d| d >= 5) {
        let mut i = keep;
        loop {
            if i == 0 {
                out.insert(0, 1);
                out.truncate(keep.max(1));
                exponent += 1;
                break;
            }
            i -= 1;
            if out[i] == 9 {
                out[i] = 0;
            } else {
                out[i] += 1;
                break;
            }
        }
    }
    (out, exponent)
}

fn digits_to_string(digits: &[u8]) -> String {
    digits.iter().map(|d| char::from(b'0' + d)).collect()
}

/// JavaScript `Number.prototype.toFixed(p)` for a non-negative value.
fn to_fixed(x: f64, p: usize) -> String {
    if !x.is_finite() || x >= 1e21 {
        return js_to_string(x);
    }
    let (digits, exponent) = exact_digits(x);
    // Digits kept: the integer part plus `p` fraction digits.
    let keep = exponent + p as i32;
    // `scaled` is the rounded value times 10^p, as decimal digits.
    let mut scaled = if keep < 0 || digits.is_empty() {
        String::new()
    } else {
        let (rounded, e) = round_digits(&digits, exponent, keep as usize);
        let mut scaled = digits_to_string(&rounded);
        let len = e + p as i32;
        for _ in scaled.len() as i32..len {
            scaled.push('0');
        }
        scaled.truncate(len.max(0) as usize);
        scaled
    };
    while scaled.len() < p + 1 {
        scaled.insert(0, '0');
    }
    let split = scaled.len() - p;
    let int = scaled[..split].trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    if p == 0 {
        int.to_owned()
    } else {
        format!("{int}.{}", &scaled[split..])
    }
}

/// JavaScript `toExponential(p)` (or `toExponential()` with `None`) for a non-negative
/// value.
fn to_exponential(x: f64, p: Option<usize>) -> String {
    if !x.is_finite() {
        return js_to_string(x);
    }
    let (digits, e) = match p {
        Some(p) => {
            if x == 0.0 {
                (vec![0; p + 1], 1)
            } else {
                let (digits, exponent) = exact_digits(x);
                round_digits(&digits, exponent, p + 1)
            }
        }
        None => shortest_digits(x),
    };
    let exponent = e - 1;
    let mantissa = digits_to_string(&digits);
    let (head, tail) = mantissa.split_at(1);
    let sign = if exponent < 0 { '-' } else { '+' };
    if tail.is_empty() {
        format!("{head}e{sign}{}", exponent.abs())
    } else {
        format!("{head}.{tail}e{sign}{}", exponent.abs())
    }
}

/// JavaScript `toPrecision(p)` for a non-negative value.
fn to_precision(x: f64, p: usize) -> String {
    if !x.is_finite() {
        return js_to_string(x);
    }
    let (digits, e) = if x == 0.0 {
        (vec![0; p], 1)
    } else {
        let (digits, exponent) = exact_digits(x);
        round_digits(&digits, exponent, p)
    };
    let exponent = e - 1;
    let mantissa = digits_to_string(&digits);
    if exponent < -6 || exponent >= p as i32 {
        let (head, tail) = mantissa.split_at(1);
        let sign = if exponent < 0 { '-' } else { '+' };
        return if tail.is_empty() {
            format!("{head}e{sign}{}", exponent.abs())
        } else {
            format!("{head}.{tail}e{sign}{}", exponent.abs())
        };
    }
    if exponent < 0 {
        let zeros = "0".repeat((-exponent - 1) as usize);
        format!("0.{zeros}{mantissa}")
    } else {
        let split = exponent as usize + 1;
        if split >= mantissa.len() {
            mantissa
        } else {
            format!("{}.{}", &mantissa[..split], &mantissa[split..])
        }
    }
}

/// Shortest round-trip digits of a finite positive double, as `0.ddd × 10^exponent`.
fn shortest_digits(x: f64) -> (Vec<u8>, i32) {
    if x == 0.0 {
        return (vec![0], 1);
    }
    let text = format!("{x:e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: Vec<u8> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    // When the double lies exactly halfway between two shortest candidates, ECMAScript
    // picks the even one; Rust rounds the halfway digit up.
    let (exact, exact_exponent) = exact_digits(x);
    let k = digits.len();
    if exact_exponent == exponent + 1 && exact.len() == k + 1 && exact[k] == 5 {
        let (even, e) = if exact[k - 1] % 2 == 0 {
            (exact[..k].to_vec(), exact_exponent)
        } else {
            round_digits(&exact, exact_exponent, k)
        };
        return (even, e);
    }
    (digits, exponent + 1)
}

/// JavaScript `String(x)` for a double.
pub(crate) fn js_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let (digits, n) = shortest_digits(x.abs());
    let k = digits.len() as i32;
    let s = digits_to_string(&digits);
    let body = if k <= n && n <= 21 {
        format!("{s}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &s[..n as usize], &s[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{s}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let e_sign = if e < 0 { '-' } else { '+' };
        let (head, tail) = s.split_at(1);
        if tail.is_empty() {
            format!("{head}e{e_sign}{}", e.abs())
        } else {
            format!("{head}.{tail}e{e_sign}{}", e.abs())
        }
    };
    format!("{sign}{body}")
}

/// d3 `formatDecimal` (the `d` type): round to an integer. Past 1e21 d3 spells the
/// integer out in full (`toLocaleString`), and infinity as `∞`.
fn format_decimal(x: f64) -> String {
    let rounded = js_round(x);
    if rounded.is_infinite() {
        "\u{221e}".to_owned()
    } else if rounded.abs() >= 1e21 {
        // toLocaleString pads the shortest round-trip digits with zeros.
        let (digits, exponent) = shortest_digits(rounded.abs());
        let mut text = digits_to_string(&digits);
        text.extend(std::iter::repeat_n(
            '0',
            (exponent as usize).saturating_sub(digits.len()),
        ));
        text
    } else {
        js_to_string(rounded)
    }
}

/// JavaScript `Math.round` (ties toward +∞).
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// JavaScript `Math.round(x).toString(base)` for a non-negative `x` and a base of 2, 8
/// or 16, which spells out every digit of the integer.
fn radix(x: f64, base: u32, upper: bool) -> String {
    let rounded = js_round(x);
    if !rounded.is_finite() {
        let text = js_to_string(rounded);
        return if upper {
            text.to_ascii_uppercase()
        } else {
            text
        };
    }
    if rounded == 0.0 {
        return "0".to_owned();
    }
    // rounded = mantissa × 2^shift exactly.
    let bits = rounded.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let mut mantissa = bits & ((1u64 << 52) - 1);
    if exponent != 0 {
        mantissa |= 1u64 << 52;
    }
    let mut shift = exponent - 1075;
    while shift < 0 && mantissa & 1 == 0 {
        mantissa >>= 1;
        shift += 1;
    }
    let mut binary: Vec<u8> = format!("{mantissa:b}").into_bytes();
    binary.extend(std::iter::repeat_n(b'0', shift.max(0) as usize));
    let width = base.trailing_zeros() as usize;
    let pad = (width - binary.len() % width) % width;
    let mut padded = vec![b'0'; pad];
    padded.extend(binary);
    let digits: String = padded
        .chunks(width)
        .map(|chunk| {
            let value = chunk.iter().fold(0u32, |n, &b| n * 2 + u32::from(b - b'0'));
            char::from_digit(value, base).unwrap_or('0')
        })
        .collect();
    if upper {
        digits.to_ascii_uppercase()
    } else {
        digits
    }
}

/// d3 `formatDecimalParts`: `(coefficient digits, exponent)` of `x.toExponential(p - 1)`
/// (or of `toExponential()` when `p` is 0).
fn decimal_parts(x: f64, p: usize) -> Option<(String, i32)> {
    if !x.is_finite() || x == 0.0 {
        return None;
    }
    let text = to_exponential(x, (p > 0).then(|| p - 1));
    let (coefficient, exponent) = text.split_once('e')?;
    let coefficient: String = coefficient.chars().filter(|&c| c != '.').collect();
    Some((coefficient, exponent.parse().ok()?))
}

fn format_rounded(x: f64, p: usize) -> String {
    let Some((coefficient, exponent)) = decimal_parts(x, p) else {
        return js_to_string(x);
    };
    if exponent < 0 {
        format!("0.{}{coefficient}", "0".repeat((-exponent - 1) as usize))
    } else if coefficient.len() as i32 > exponent + 1 {
        let split = exponent as usize + 1;
        format!("{}.{}", &coefficient[..split], &coefficient[split..])
    } else {
        format!(
            "{coefficient}{}",
            "0".repeat((exponent + 1) as usize - coefficient.len())
        )
    }
}

fn format_prefix_auto(x: f64, p: usize, si_exponent: &mut Option<i32>) -> String {
    let Some((coefficient, exponent)) = decimal_parts(x, p) else {
        *si_exponent = None;
        return to_precision(x, p);
    };
    let si = exponent.div_euclid(3).clamp(-8, 8) * 3;
    *si_exponent = Some(si);
    let i = exponent - si + 1;
    let n = coefficient.len() as i32;
    if i == n {
        coefficient
    } else if i > n {
        format!("{coefficient}{}", "0".repeat((i - n) as usize))
    } else if i > 0 {
        format!(
            "{}.{}",
            &coefficient[..i as usize],
            &coefficient[i as usize..]
        )
    } else {
        let p = (p as i32 + i - 1).max(0) as usize;
        let tail = decimal_parts(x, p).map(|(c, _)| c).unwrap_or_default();
        format!("0.{}{tail}", "0".repeat((-i) as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(spec: &str, value: f64) -> String {
        NumberFormat::parse(spec).unwrap().format(value)
    }

    #[test]
    fn exact_digits_writes_every_digit_of_a_double() {
        let long = |x: f64| {
            let text = format!("{x:.1100}");
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        };
        for x in [
            0.0,
            1.0,
            0.1,
            0.5,
            1.005,
            1e-7,
            123_456.789,
            2f64.powi(60),
            1e21,
            f64::MAX,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            f64::from_bits((1 << 52) - 1),
        ] {
            assert_eq!(format!("{x:.*}", fraction_bits(x)), long(x), "{x:e}");
        }
    }

    /// Labels as Vega writes them on an axis with this step and largest magnitude.
    #[test]
    fn missing_precisions_come_from_the_step() {
        let label = |spec: &str, step: f64, max: f64, value: f64| {
            NumberFormat::parse(spec)
                .unwrap()
                .for_span(step, max)
                .format(value)
        };
        for (spec, step, max, value, expected) in [
            ("f", 0.5, 2.5, 1.5, "1.5"),
            (",f", 500.0, 2500.0, 1500.0, "1,500"),
            ("%", 0.1, 1.0, 0.5, "50%"),
            ("%", 0.005, 0.03, 0.025, "2.5%"),
            ("e", 500.0, 2500.0, 1500.0, "1.5e+3"),
            ("g", 500.0, 2500.0, 500.0, "5.0e+2"),
            ("r", 500.0, 2500.0, 1500.0, "1500"),
            ("p", 0.1, 1.0, 0.5, "50%"),
            ("s", 500.0, 2500.0, -1500.0, "\u{2212}1.5k"),
            ("", 500.0, 2500.0, 1500.0, "1.5e+3"),
            // Types Vega does not know keep d3's default, and a given precision stays.
            ("n", 500.0, 2500.0, 500.0, "500.000"),
            ("k", 500.0, 2500.0, 500.0, "500"),
            (".3f", 500.0, 2500.0, 500.0, "500.000"),
        ] {
            assert_eq!(label(spec, step, max, value), expected, "{spec}");
        }
    }

    #[test]
    fn javascript_number_conversions() {
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(0.4, 0), "0");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(1.25, 1), "1.3");
        assert_eq!(to_fixed(0.000001, 3), "0.000");
        assert_eq!(to_fixed(999.996, 2), "1000.00");
        assert_eq!(to_fixed(0.0, 2), "0.00");
        assert_eq!(to_exponential(123456.0, Some(2)), "1.23e+5");
        assert_eq!(to_exponential(0.00015, None), "1.5e-4");
        assert_eq!(to_exponential(9.99, Some(1)), "1.0e+1");
        assert_eq!(to_precision(0.000123, 2), "0.00012");
        assert_eq!(to_precision(123456.0, 2), "1.2e+5");
        assert_eq!(to_precision(1e-7, 1), "1e-7");
        assert_eq!(js_to_string(1e21), "1e+21");
        assert_eq!(js_to_string(123.456), "123.456");
        assert_eq!(js_to_string(1e-7), "1e-7");
        assert_eq!(js_to_string(0.000001), "0.000001");
    }

    #[test]
    fn formats_like_d3() {
        assert_eq!(f(",.2f", 1234567.891), "1,234,567.89");
        assert_eq!(f(".0%", 0.123), "12%");
        assert_eq!(f("~s", 1500.0), "1.5k");
        assert_eq!(f(".2s", 42e6), "42M");
        assert_eq!(f("s", 0.0), "0.00000");
        assert_eq!(f("$,.2f", -3.5), "\u{2212}$3.50");
        assert_eq!(f("+d", 3.0), "+3");
        assert_eq!(f("(.1f", -2.0), "(2.0)");
        assert_eq!(f("08.2f", -4.256), "\u{2212}0004.26");
        assert_eq!(f("010,d", 1234567.0), "01,234,567");
        assert_eq!(f("^9d", 42.0), "   42    ");
        assert_eq!(f("*<6d", 7.0), "7*****");
        assert_eq!(f("#x", 255.0), "0xff");
        assert_eq!(f("X", 255.0), "FF");
        assert_eq!(f("b", 5.0), "101");
        assert_eq!(f("e", 12345.0), "1.234500e+4");
        assert_eq!(f(".3r", 0.0012345), "0.00123");
        assert_eq!(f(".2p", 0.01234), "1.2%");
        assert_eq!(f("", 0.1 + 0.2), "0.3");
        assert_eq!(f("d", -0.4), "0");
        assert_eq!(f(".1f", -0.04), "0.0");
        assert_eq!(f("~g", 1e-7), "1e-7");
        assert_eq!(f("c", 42.0), "42");
        assert_eq!(f(",", 1234.5), "1,234.5");
        assert_eq!(f("n", 1234.5), "1,234.50");
    }

    #[test]
    fn rejects_invalid_specifiers() {
        for spec in ["..2f", "2f.", ".f", "abc", ",.2ff", "%%"] {
            assert!(NumberFormat::parse(spec).is_err(), "{spec}");
        }
        assert!(NumberFormat::parse(&"9".repeat(100)).is_err());
    }
}
