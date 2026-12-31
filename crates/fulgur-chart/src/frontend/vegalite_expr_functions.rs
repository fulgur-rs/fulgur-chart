//! The functions of Vega expressions (vegalite_expr.rs).

use super::expr::{
    BLOCK_BYTES, DATE_WORK, Meter, V, VALUE_BYTES, add, compare, is_js_space, join, strict_equal,
    string_to_number, to_uint32,
};
use super::expr_date as date;
use super::expr_statistics::{Distribution, distribution};
use crate::d3format::NumberFormat;
use crate::d3time::TimeFormat;
use crate::temporal::bounded_error_fragment;
use std::cmp::Ordering;
use std::rc::Rc;

/// Work of a call beside that of its arguments.
const CALL_WORK: usize = 6;
/// Work to read a format and to put a number or a date into it.
const FORMAT_WORK: usize = 40;

type Function = fn(&Arguments<'_>) -> Result<V, String>;

#[derive(Clone, Copy, Debug)]
enum Implementation {
    Function(Function),
    Distribution(Distribution),
}

/// A function and its name, for errors.
#[derive(Clone, Copy, Debug)]
pub(super) struct Builtin {
    name: &'static str,
    implementation: Implementation,
}

impl Builtin {
    pub(super) fn call(&self, values: &[V], meter: &Meter) -> Result<V, String> {
        meter.charge(CALL_WORK)?;
        let arguments = Arguments { values, meter };
        let result = match self.implementation {
            Implementation::Function(function) => function(&arguments),
            Implementation::Distribution(distribution) => {
                let given = |index| match arguments.get(index) {
                    V::Undefined | V::Null => Ok(None),
                    value => value.to_number(meter).map(Some),
                };
                (|| {
                    let value = arguments.number(0)?;
                    let (mut first, second) = (given(1)?, given(2)?);
                    // `undefined` before a given end is no number, unlike `null`. A mean that
                    // is no number is zero anyway.
                    if second.is_some() && matches!(arguments.get(1), V::Undefined) {
                        first = Some(f64::NAN);
                    }
                    Ok(V::Num(distribution(value, first, second)))
                })()
            }
        };
        result
            .and_then(|value| {
                meter.allocate(value.shallow_bytes())?;
                Ok(value)
            })
            .map_err(|error| format!("{}(): {error}", self.name))
    }
}

struct Arguments<'a> {
    values: &'a [V],
    meter: &'a Meter,
}

impl Arguments<'_> {
    fn get(&self, index: usize) -> &V {
        self.values.get(index).unwrap_or(&V::Undefined)
    }

    fn given(&self, index: usize) -> Option<&V> {
        self.values
            .get(index)
            .filter(|value| !matches!(value, V::Undefined))
    }

    fn number(&self, index: usize) -> Result<f64, String> {
        self.get(index).to_number(self.meter)
    }

    fn text(&self, index: usize) -> Result<Rc<str>, String> {
        self.get(index).to_text(self.meter)
    }

    /// `ToIntegerOrInfinity`, `default` when the argument is missing.
    fn integer(&self, index: usize, default: f64) -> Result<f64, String> {
        match self.given(index) {
            None => Ok(default),
            Some(value) => Ok(to_integer(value.to_number(self.meter)?)),
        }
    }

    fn array(&self, index: usize) -> Result<&Rc<Vec<V>>, String> {
        match self.get(index) {
            V::Array(items) => {
                self.meter.charge(items.len())?;
                Ok(items)
            }
            _ => Err("expected an array".into()),
        }
    }

    /// The argument as `new Date(argument)`.
    fn date(&self, index: usize) -> Result<f64, String> {
        to_date(self.get(index), self.meter)
    }
}

fn to_integer(number: f64) -> f64 {
    if number.is_nan() { 0.0 } else { number.trunc() }
}

/// The milliseconds of `new Date(value)`.
pub(super) fn to_date(value: &V, meter: &Meter) -> Result<f64, String> {
    match value {
        V::Date(millis) => Ok(*millis),
        V::Str(_) | V::Array(_) | V::Object(_) => {
            meter.charge(DATE_WORK)?;
            date::parse(&value.to_text(meter)?)
        }
        _ => Ok(date::clip(value.to_number(meter)?)),
    }
}

/// Vega's `toNumber`, also what parses a field as a number.
pub(super) fn vega_number(value: &V, meter: &Meter) -> Result<V, String> {
    if is_blank(value) {
        return Ok(V::Null);
    }
    Ok(V::Num(value.to_number(meter)?))
}

pub(super) fn vega_text(value: &V, meter: &Meter) -> Result<V, String> {
    if is_blank(value) {
        return Ok(V::Null);
    }
    Ok(V::Str(value.to_text(meter)?))
}

pub(super) fn vega_boolean(value: &V) -> V {
    if is_blank(value) {
        return V::Null;
    }
    V::Bool(value.truthy() && !matches!(value, V::Str(text) if matches!(&**text, "false" | "0")))
}

/// Dates and numbers stay as they are; strings become milliseconds, not a date.
pub(super) fn vega_date(value: &V, meter: &Meter) -> Result<V, String> {
    if is_blank(value) {
        return Ok(V::Null);
    }
    match value {
        V::Date(_) | V::Num(_) => Ok(value.clone()),
        _ => {
            meter.charge(DATE_WORK)?;
            Ok(V::Num(date::parse(&value.to_text(meter)?)?))
        }
    }
}

fn is_blank(value: &V) -> bool {
    value.is_nullish() || matches!(value, V::Str(text) if text.is_empty())
}

fn is_valid(value: &V) -> bool {
    !value.is_nullish() && !matches!(value, V::Num(number) if number.is_nan())
}

pub(super) fn constant(name: &str) -> Option<f64> {
    use std::f64::consts;
    Some(match name {
        "NaN" => f64::NAN,
        "E" => consts::E,
        "LN2" => consts::LN_2,
        "LN10" => consts::LN_10,
        "LOG2E" => consts::LOG2_E,
        "LOG10E" => consts::LOG10_E,
        "PI" => consts::PI,
        "SQRT1_2" => consts::FRAC_1_SQRT_2,
        "SQRT2" => consts::SQRT_2,
        // The smallest subnormal, unlike Rust's MIN_POSITIVE.
        "MIN_VALUE" => f64::from_bits(1),
        "MAX_VALUE" => f64::MAX,
        _ => return None,
    })
}

macro_rules! math {
    ($function:expr) => {
        |a| {
            let function: fn(f64) -> f64 = $function;
            Ok(V::Num(function(a.number(0)?)))
        }
    };
}

macro_rules! date_field {
    ($field:expr) => {
        |a| {
            let field: fn(&date::Fields) -> f64 = $field;
            Ok(V::Num(
                date::fields(a.date(0)?)?.as_ref().map_or(f64::NAN, field),
            ))
        }
    };
}

/// The implementation of `name` for a call with `count` arguments.
pub(super) fn find(name: &str, count: usize) -> Result<Builtin, String> {
    let (name, implementation): (&'static str, Function) = match name {
        "isNaN" => ("isNaN", |a| {
            Ok(V::Bool(matches!(a.get(0), V::Num(n) if n.is_nan())))
        }),
        "isFinite" => ("isFinite", |a| {
            Ok(V::Bool(matches!(a.get(0), V::Num(n) if n.is_finite())))
        }),
        "abs" => ("abs", math!(f64::abs)),
        "acos" => ("acos", math!(f64::acos)),
        "asin" => ("asin", math!(f64::asin)),
        "atan" => ("atan", math!(f64::atan)),
        "ceil" => ("ceil", math!(f64::ceil)),
        "cos" => ("cos", math!(f64::cos)),
        "exp" => ("exp", math!(f64::exp)),
        "floor" => ("floor", math!(f64::floor)),
        "log" => ("log", math!(f64::ln)),
        "sin" => ("sin", math!(f64::sin)),
        "sqrt" => ("sqrt", math!(f64::sqrt)),
        "tan" => ("tan", math!(f64::tan)),
        "round" => ("round", math!(round)),
        "atan2" => ("atan2", |a| Ok(V::Num(a.number(0)?.atan2(a.number(1)?)))),
        "pow" => ("pow", |a| Ok(V::Num(pow(a.number(0)?, a.number(1)?)))),
        "hypot" => ("hypot", |a| {
            let numbers = numbers(a)?;
            if numbers.iter().any(|n| n.is_infinite()) {
                return Ok(V::Num(f64::INFINITY));
            }
            Ok(V::Num(
                numbers.iter().fold(0.0, |sum, n| f64::hypot(sum, *n)),
            ))
        }),
        "max" => ("max", |a| {
            Ok(V::Num(numbers(a)?.into_iter().fold(f64::NEG_INFINITY, max)))
        }),
        "min" => ("min", |a| {
            Ok(V::Num(numbers(a)?.into_iter().fold(f64::INFINITY, min)))
        }),
        "clamp" => {
            if count != 3 {
                return Err("clamp() takes three arguments".into());
            }
            ("clamp", |a| {
                Ok(V::Num(max(a.number(1)?, min(a.number(2)?, a.number(0)?))))
            })
        }
        "lerp" => ("lerp", |a| {
            let range = a.array(0)?;
            let (Some(low), Some(high)) = (range.first(), range.last()) else {
                return Ok(V::Undefined);
            };
            let fraction = a.number(1)?;
            if fraction == 0.0 || fraction.is_nan() {
                return Ok(low.clone());
            }
            if fraction == 1.0 {
                return Ok(high.clone());
            }
            let distance = high.to_number(a.meter)? - low.to_number(a.meter)?;
            add(low, &V::Num(fraction * distance), a.meter)
        }),

        "year" | "utcyear" => ("year", date_field!(|d| d.year)),
        "month" | "utcmonth" => ("month", date_field!(|d| d.month)),
        "date" | "utcdate" => ("date", date_field!(|d| d.date)),
        "day" | "utcday" => ("day", date_field!(|d| d.day)),
        "hours" | "utchours" => ("hours", date_field!(|d| d.hours)),
        "minutes" | "utcminutes" => ("minutes", date_field!(|d| d.minutes)),
        "seconds" | "utcseconds" => ("seconds", date_field!(|d| d.seconds)),
        "milliseconds" | "utcmilliseconds" => ("milliseconds", date_field!(|d| d.milliseconds)),
        "dayofyear" | "utcdayofyear" => ("dayofyear", date_field!(|d| d.day_of_year)),
        "quarter" | "utcquarter" => ("quarter", |a| {
            // Vega truncates NaN to 0 here.
            Ok(V::Num(
                date::fields(a.date(0)?)?.map_or(1.0, |d| (d.month / 3.0).floor() + 1.0),
            ))
        }),
        "time" => ("time", |a| Ok(V::Num(a.date(0)?))),
        "timezoneoffset" => ("timezoneoffset", |a| {
            let millis = a.date(0)?;
            Ok(V::Num(if millis.is_nan() { millis } else { 0.0 }))
        }),
        "datetime" => {
            if count == 0 {
                return Err(not_deterministic("datetime() without arguments"));
            }
            ("datetime", |a| {
                Ok(V::Date(if a.values.len() == 1 {
                    a.date(0)?
                } else {
                    date::from_parts(&numbers(a)?)
                }))
            })
        }
        "utc" => ("utc", |a| Ok(V::Num(date::from_parts(&numbers(a)?)))),
        "monthFormat" => ("monthFormat", |a| named(a, date::month_name, false)),
        "monthAbbrevFormat" => ("monthAbbrevFormat", |a| named(a, date::month_name, true)),
        "dayFormat" => ("dayFormat", |a| day_named(a, false)),
        "dayAbbrevFormat" => ("dayAbbrevFormat", |a| day_named(a, true)),
        "timeFormat" | "utcFormat" => ("timeFormat", time_format),
        "format" => ("format", |a| {
            if matches!(a.get(0), V::Null) {
                return Ok(V::string("null"));
            }
            let Some(V::Str(specifier)) = a.given(1) else {
                return Err("the format must be a string".into());
            };
            let number = a.number(0)?;
            // It is written up to three times, to round it and to see whether zero is left.
            for _ in 0..3 {
                a.meter.charge_digits(number)?;
            }
            a.meter.charge(FORMAT_WORK)?;
            let text = NumberFormat::parse(specifier)?.format(number);
            a.meter.charge(text.len())?;
            Ok(V::string(text))
        }),

        "length" => ("length", |a| match a.get(0) {
            V::Str(text) => {
                a.meter.charge(text.len() / 8)?;
                Ok(V::Num(text.encode_utf16().count() as f64))
            }
            V::Array(items) => Ok(V::Num(items.len() as f64)),
            V::Undefined | V::Null => Err("there is no value to measure".into()),
            object @ V::Object(_) => object.member(&V::string("length"), a.meter),
            _ => Ok(V::Undefined),
        }),
        "indexof" => ("indexof", |a| index_of(a, false)),
        "lastindexof" => ("lastindexof", |a| index_of(a, true)),
        "slice" => ("slice", slice),
        "join" => ("join", |a| {
            let separator = match a.given(1) {
                Some(separator) => separator.to_text(a.meter)?,
                None => ",".into(),
            };
            Ok(V::string(join(a.array(0)?, &separator, a.meter)?))
        }),
        "reverse" => ("reverse", |a| {
            Ok(V::Array(Rc::new(
                a.array(0)?.iter().rev().cloned().collect(),
            )))
        }),
        "sort" => ("sort", sort),
        "peek" => ("peek", |a| match a.get(0) {
            V::Str(_) => {
                let units = units(a, 0)?;
                units
                    .last()
                    .map_or(Ok(V::Undefined), |unit| from_units(&[*unit]))
            }
            _ => Ok(a.array(0)?.last().cloned().unwrap_or(V::Undefined)),
        }),
        "span" => ("span", |a| {
            let items = match a.get(0) {
                V::Undefined | V::Null => return Ok(V::Num(0.0)),
                _ => a.array(0)?,
            };
            let (Some(first), Some(last)) = (items.first(), items.last()) else {
                return Ok(V::Num(0.0));
            };
            let span = last.to_number(a.meter)? - first.to_number(a.meter)?;
            Ok(V::Num(if span.is_nan() { 0.0 } else { span }))
        }),
        "extent" => ("extent", extent),
        "inrange" => ("inrange", |a| {
            let range = a.array(1)?;
            let first = range.first().unwrap_or(&V::Undefined);
            let last = range.last().unwrap_or(&V::Undefined);
            let includes = |index: usize| a.given(index).is_none_or(V::truthy);
            Ok(V::Bool(in_range(
                a.get(0),
                (first, last),
                (includes(2), includes(3)),
                a.meter,
            )?))
        }),

        "upper" => ("upper", |a| mapped(a, |text| text.to_uppercase())),
        "lower" => ("lower", |a| mapped(a, |text| text.to_lowercase())),
        "trim" => ("trim", |a| {
            mapped(a, |text| text.trim_matches(is_js_space).to_string())
        }),
        "substring" => ("substring", |a| {
            let units = units(a, 0)?;
            let length = units.len() as f64;
            let start = a.integer(1, 0.0)?.clamp(0.0, length) as usize;
            let end = a.integer(2, length)?.clamp(0.0, length) as usize;
            from_units(&units[start.min(end)..start.max(end)])
        }),
        "split" => ("split", split),
        "replace" => ("replace", replace),
        "pad" => ("pad", pad),
        "truncate" => ("truncate", truncate),
        "parseFloat" => ("parseFloat", |a| {
            let text = a.text(0)?;
            a.meter.charge(text.len())?;
            Ok(V::Num(parse_float(&text)))
        }),
        "parseInt" => ("parseInt", |a| {
            let text = a.text(0)?;
            a.meter.charge(text.len())?;
            Ok(V::Num(parse_int(&text, a.number(1)?)))
        }),

        "isArray" => ("isArray", |a| Ok(V::Bool(matches!(a.get(0), V::Array(_))))),
        "isBoolean" => ("isBoolean", |a| Ok(V::Bool(matches!(a.get(0), V::Bool(_))))),
        "isDate" => ("isDate", |a| Ok(V::Bool(matches!(a.get(0), V::Date(_))))),
        "isDefined" => ("isDefined", |a| {
            Ok(V::Bool(!matches!(a.get(0), V::Undefined)))
        }),
        "isNumber" => ("isNumber", |a| Ok(V::Bool(matches!(a.get(0), V::Num(_))))),
        "isObject" => ("isObject", |a| {
            Ok(V::Bool(matches!(
                a.get(0),
                V::Date(_) | V::Array(_) | V::Object(_)
            )))
        }),
        "isString" => ("isString", |a| Ok(V::Bool(matches!(a.get(0), V::Str(_))))),
        "isValid" => ("isValid", |a| Ok(V::Bool(is_valid(a.get(0))))),
        "toBoolean" => ("toBoolean", |a| Ok(vega_boolean(a.get(0)))),
        "toDate" => ("toDate", |a| vega_date(a.get(0), a.meter)),
        "toNumber" => ("toNumber", |a| vega_number(a.get(0), a.meter)),
        "toString" => ("toString", |a| vega_text(a.get(0), a.meter)),

        "now" | "random" | "sampleNormal" | "sampleLogNormal" | "sampleUniform" => {
            return Err(not_deterministic(&format!("{name}()")));
        }
        _ => {
            if let Some((name, distribution)) = distribution(name) {
                return Ok(Builtin {
                    name,
                    implementation: Implementation::Distribution(distribution),
                });
            }
            return Err(format!(
                "the function {}() is not supported",
                bounded_error_fragment(name)
            ));
        }
    };
    Ok(Builtin {
        name,
        implementation: Implementation::Function(implementation),
    })
}

fn not_deterministic(what: &str) -> String {
    format!("{what} is not supported: the same chart must always look the same")
}

fn numbers(a: &Arguments<'_>) -> Result<Vec<f64>, String> {
    (0..a.values.len()).map(|index| a.number(index)).collect()
}

/// `Math.round`: halves go up, and what is above -1 becomes -0.
fn round(number: f64) -> f64 {
    let floor = number.floor();
    if number - floor >= 0.5 {
        if floor == -1.0 { -0.0 } else { floor + 1.0 }
    } else {
        floor
    }
}

fn pow(base: f64, exponent: f64) -> f64 {
    // JavaScript differs from IEEE 754 here.
    if exponent.is_nan() || (base.abs() == 1.0 && exponent.is_infinite()) {
        return f64::NAN;
    }
    base.powf(exponent)
}

fn max(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.max(right)
    }
}

fn min(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.min(right)
    }
}

fn named(a: &Arguments<'_>, name: fn(f64, bool) -> String, abbreviated: bool) -> Result<V, String> {
    Ok(V::string(match a.get(0) {
        V::Num(number) => name(*number, abbreviated),
        _ => String::new(),
    }))
}

/// Vega adds to the day before it looks at the type, so `null` and booleans count.
fn day_named(a: &Arguments<'_>, abbreviated: bool) -> Result<V, String> {
    if matches!(a.get(0), V::Null | V::Bool(_)) {
        let day = a.number(0)?;
        return Ok(V::string(date::day_name(day, abbreviated)));
    }
    named(a, date::day_name, abbreviated)
}

fn time_format(a: &Arguments<'_>) -> Result<V, String> {
    let millis = match a.get(0) {
        V::Null => return Ok(V::string("null")),
        // Unlike the other functions, d3 converts to a number first.
        V::Date(millis) => *millis,
        value => date::clip(value.to_number(a.meter)?),
    };
    let Some(V::Str(specifier)) = a.given(1) else {
        return Err("the format must be a string".into());
    };
    a.meter.charge(FORMAT_WORK + specifier.len())?;
    let format = TimeFormat::parse(specifier)?;
    let text = date::to_offset(millis)
        .and_then(|_| format.format(millis as i64))
        .ok_or("the value is not a date; convert it with toDate()")?;
    a.meter.charge(text.len())?;
    Ok(V::string(text))
}

fn units(a: &Arguments<'_>, index: usize) -> Result<Vec<u16>, String> {
    let text = a.text(index)?;
    a.meter.charge(text.len())?;
    Ok(text.encode_utf16().collect())
}

/// Rust's strings cannot hold the halves of a surrogate pair.
pub(super) fn from_units(units: &[u16]) -> Result<V, String> {
    String::from_utf16(units)
        .map(V::string)
        .map_err(|_| "half of a surrogate pair is not supported".into())
}

fn mapped(a: &Arguments<'_>, map: fn(&str) -> String) -> Result<V, String> {
    let text = map(&a.text(0)?);
    a.meter.charge(text.len())?;
    Ok(V::string(text))
}

/// The first or last position of `needle`, within `[from, ...]` or `[..., from]`.
fn find_units(haystack: &[u16], needle: &[u16], from: f64, last: bool) -> Option<usize> {
    let end = haystack.len().checked_sub(needle.len())?;
    let matches = |index: &usize| haystack[*index..].starts_with(needle);
    if last {
        (0..=from.clamp(0.0, end as f64) as usize)
            .rev()
            .find(matches)
    } else {
        // An empty needle is found at the end at the latest.
        let from = from.clamp(0.0, haystack.len() as f64) as usize;
        (from..=end).find(matches)
    }
}

fn index_of(a: &Arguments<'_>, last: bool) -> Result<V, String> {
    let default = if last { f64::INFINITY } else { 0.0 };
    let found = if let V::Str(_) = a.get(0) {
        let (haystack, needle) = (units(a, 0)?, units(a, 1)?);
        let from = match a.given(2) {
            // lastIndexOf takes NaN as no limit.
            Some(from) if last && from.to_number(a.meter)?.is_nan() => default,
            _ => a.integer(2, default)?,
        };
        a.meter
            .charge(haystack.len().saturating_mul(needle.len().max(1)) / 8)?;
        find_units(&haystack, &needle, from, last)
    } else {
        let items = a.array(0)?;
        let length = items.len() as f64;
        let from = a.integer(2, if last { length - 1.0 } else { 0.0 })?;
        let from = if from < 0.0 { length + from } else { from };
        let mut found = None;
        let mut check = |index: usize| -> Result<bool, String> {
            if strict_equal(&items[index], a.get(1), a.meter)? {
                found = Some(index);
            }
            Ok(found.is_some())
        };
        if last {
            if from >= 0.0 {
                for index in (0..items.len().min((from as usize).saturating_add(1))).rev() {
                    if check(index)? {
                        break;
                    }
                }
            }
        } else {
            for index in from.max(0.0) as usize..items.len() {
                if check(index)? {
                    break;
                }
            }
        }
        found
    };
    Ok(V::Num(found.map_or(-1.0, |index| index as f64)))
}

fn slice(a: &Arguments<'_>) -> Result<V, String> {
    let bounds = |length: usize| -> Result<std::ops::Range<usize>, String> {
        let length = length as f64;
        let place = |position: f64| {
            if position < 0.0 {
                (length + position).max(0.0)
            } else {
                position.min(length)
            }
        };
        let start = place(a.integer(1, 0.0)?);
        let end = place(a.integer(2, length)?).max(start);
        Ok(start as usize..end as usize)
    };
    if let V::Str(_) = a.get(0) {
        let units = units(a, 0)?;
        return from_units(&units[bounds(units.len())?]);
    }
    let items = a.array(0)?;
    Ok(V::Array(Rc::new(items[bounds(items.len())?].to_vec())))
}

fn sort(a: &Arguments<'_>) -> Result<V, String> {
    let mut items = a.array(0)?.to_vec();
    let numeric = |value: &V| matches!(value, V::Num(_) | V::Date(_) | V::Bool(_));
    let textual = |value: &V| matches!(value, V::Str(_));
    let blank = V::is_nullish;
    if !items.iter().all(|v| blank(v) || numeric(v))
        && !items.iter().all(|v| blank(v) || textual(v))
    {
        return Err("only arrays of numbers or of strings can be sorted".into());
    }
    a.meter.charge(items.len().saturating_mul(16))?;
    // Each of the log2(n) passes may read every string to its end.
    let passes = 1 + items.len().max(1).ilog2() as usize;
    for item in &items {
        // One by one: the sum for a shared string could overflow in WebAssembly.
        let words = item.shallow_bytes() / 8;
        a.meter.charge(words.saturating_mul(passes))?;
    }
    // null, then NaN, then the values, and undefined at the end.
    let class = |value: &V| match value {
        V::Null => 0,
        V::Num(number) | V::Date(number) if number.is_nan() => 1,
        V::Undefined => 3,
        _ => 2,
    };
    items.sort_by(|left, right| {
        class(left)
            .cmp(&class(right))
            .then_with(|| match (left, right) {
                (V::Str(left), V::Str(right)) => left.encode_utf16().cmp(right.encode_utf16()),
                _ => scalar(left)
                    .partial_cmp(&scalar(right))
                    .unwrap_or(Ordering::Equal),
            })
    });
    Ok(V::Array(Rc::new(items)))
}

fn scalar(value: &V) -> f64 {
    match value {
        V::Num(number) | V::Date(number) => *number,
        V::Bool(value) => f64::from(u8::from(*value)),
        _ => 0.0,
    }
}

fn extent(a: &Arguments<'_>) -> Result<V, String> {
    if a.get(0).is_nullish() {
        return Ok(V::Array(Rc::new(vec![V::Undefined, V::Undefined])));
    }
    let mut bounds: Option<(&V, &V)> = None;
    for value in a.array(0)?.iter().filter(|value| is_valid(value)) {
        bounds = Some(match bounds {
            None => (value, value),
            Some((low, high)) => (
                if compare(value, low, a.meter)? == Some(Ordering::Less) {
                    value
                } else {
                    low
                },
                if compare(value, high, a.meter)? == Some(Ordering::Greater) {
                    value
                } else {
                    high
                },
            ),
        });
    }
    let (low, high) = bounds.unwrap_or((&V::Undefined, &V::Undefined));
    Ok(V::Array(Rc::new(vec![low.clone(), high.clone()])))
}

/// Vega's `inrange`: the ends may come in either order.
pub(super) fn in_range(
    value: &V,
    (mut low, mut high): (&V, &V),
    (with_low, with_high): (bool, bool),
    meter: &Meter,
) -> Result<bool, String> {
    if compare(low, high, meter)? == Some(Ordering::Greater) {
        std::mem::swap(&mut low, &mut high);
    }
    let above = match compare(low, value, meter)? {
        Some(Ordering::Less) => true,
        Some(Ordering::Equal) => with_low,
        _ => false,
    };
    Ok(above
        && match compare(value, high, meter)? {
            Some(Ordering::Less) => true,
            Some(Ordering::Equal) => with_high,
            _ => false,
        })
}

fn split(a: &Arguments<'_>) -> Result<V, String> {
    let text = a.text(0)?;
    let limit = match a.given(2) {
        Some(limit) => to_uint32(limit.to_number(a.meter)?) as usize,
        None => usize::MAX,
    };
    a.meter.charge(text.len().saturating_mul(8))?;
    let (count, bytes) = match a.get(1) {
        // A unit takes at most three bytes.
        V::Str(separator) if separator.is_empty() => {
            let count = text.encode_utf16().take(limit).count();
            (count, 3 * count)
        }
        V::Str(separator) => (
            text.matches(&**separator)
                .count()
                .saturating_add(1)
                .min(limit),
            text.len(),
        ),
        _ => (1, text.len()),
    };
    a.meter.allocate(count * BLOCK_BYTES + bytes)?;
    // `Builtin::call` counts the array itself, but only once it exists.
    a.meter.check(count * VALUE_BYTES)?;
    let parts: Vec<V> = match a.get(1) {
        V::Undefined => vec![V::Str(text)].into_iter().take(limit).collect(),
        V::Str(separator) if separator.is_empty() => text
            .encode_utf16()
            .take(limit)
            .map(|unit| from_units(&[unit]))
            .collect::<Result<_, _>>()?,
        V::Str(separator) => text
            .split(&**separator)
            .take(limit)
            .map(V::string)
            .collect(),
        _ => return Err("the separator must be a string".into()),
    };
    Ok(V::Array(Rc::new(parts)))
}

/// Replaces the first occurrence, as JavaScript does for a string pattern.
fn replace(a: &Arguments<'_>) -> Result<V, String> {
    let text = a.text(0)?;
    let V::Str(pattern) = a.get(1) else {
        return Err("the pattern must be a string".into());
    };
    let replacement = a.text(2)?;
    a.meter.charge(text.len() + replacement.len())?;
    let Some(start) = text.find(&**pattern) else {
        return Ok(V::Str(text));
    };
    let (before, after) = (&text[..start], &text[start + pattern.len()..]);
    let mut result = String::from(before);
    let mut rest = &*replacement;
    while let Some(position) = rest.find('$') {
        result.push_str(&rest[..position]);
        rest = &rest[position + 1..];
        let inserted = match rest.bytes().next() {
            Some(b'$') => "$",
            Some(b'&') => pattern,
            Some(b'`') => before,
            Some(b'\'') => after,
            _ => {
                result.push('$');
                continue;
            }
        };
        a.meter.charge(inserted.len())?;
        result.push_str(inserted);
        rest = &rest[1..];
    }
    result.push_str(rest);
    result.push_str(after);
    Ok(V::string(result))
}

fn pad(a: &Arguments<'_>) -> Result<V, String> {
    let text = a.text(0)?;
    let missing = a.number(1)? - units(a, 0)?.len() as f64;
    let missing = missing.max(0.0);
    let character = match a.get(2) {
        character if character.truthy() => character.to_text(a.meter)?,
        _ => " ".into(),
    };
    let repeat = |count: f64| -> Result<String, String> {
        let count = count.floor() as usize;
        a.meter
            .charge(count.saturating_mul(character.len().max(1)))?;
        Ok(character.repeat(count))
    };
    let align = match a.get(3) {
        V::Str(align) => align.clone(),
        _ => "right".into(),
    };
    Ok(V::string(match &*align {
        "left" => format!("{}{text}", repeat(missing)?),
        "center" => format!(
            "{}{text}{}",
            repeat((missing / 2.0).trunc())?,
            repeat((missing / 2.0).ceil())?
        ),
        _ => format!("{text}{}", repeat(missing)?),
    }))
}

fn truncate(a: &Arguments<'_>) -> Result<V, String> {
    let text = units(a, 0)?;
    let ellipsis: Vec<u16> = if a.get(3).is_nullish() {
        vec![0x2026]
    } else {
        units(a, 3)?
    };
    let length = a.number(1)?;
    if text.len() as f64 <= length {
        return from_units(&text);
    }
    if length.is_nan() {
        return Err("the length must be a number".into());
    }
    let kept = (length - ellipsis.len() as f64).max(0.0) as usize;
    let mut result = Vec::with_capacity(kept + ellipsis.len());
    let align = match a.get(2) {
        V::Str(align) => align.clone(),
        _ => "right".into(),
    };
    match &*align {
        "left" => {
            result.extend(&ellipsis);
            result.extend(&text[text.len() - kept..]);
        }
        "center" => {
            result.extend(&text[..kept.div_ceil(2)]);
            result.extend(&ellipsis);
            result.extend(&text[text.len() - kept / 2..]);
        }
        _ => {
            result.extend(&text[..kept]);
            result.extend(&ellipsis);
        }
    }
    a.meter.charge(result.len())?;
    from_units(&result)
}

/// JavaScript `parseFloat`: the longest prefix that is a decimal number.
fn parse_float(text: &str) -> f64 {
    let text = text.trim_start_matches(is_js_space);
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned.starts_with("Infinity") {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let start = text.len() - unsigned.len();
    let whole = digits(start);
    let mut end = start + whole;
    if bytes.get(end) == Some(&b'.') {
        let fraction = digits(end + 1);
        if whole + fraction > 0 {
            end += 1 + fraction;
        }
    }
    if end == start {
        return f64::NAN;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits((end + 1 + sign).min(bytes.len()));
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }
    string_to_number(&text[..end])
}

/// JavaScript `parseInt`.
fn parse_int(text: &str, radix: f64) -> f64 {
    let text = text.trim_start_matches(is_js_space);
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(text)),
    };
    let radix = to_uint32(radix) as i32;
    if radix != 0 && !(2..=36).contains(&radix) {
        return f64::NAN;
    }
    let hexadecimal = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    let (radix, text) = match hexadecimal {
        Some(digits) if matches!(radix, 0 | 16) => (16, digits),
        _ if radix == 0 => (10, text),
        _ => (radix as u32, text),
    };
    let end = text
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(text.len());
    let digits = &text[..end];
    if digits.is_empty() {
        return f64::NAN;
    }
    if radix == 10 {
        return sign * string_to_number(digits);
    }
    sign * digits
        .chars()
        .filter_map(|digit| digit.to_digit(radix))
        .fold(0.0, |number, digit| {
            number * f64::from(radix) + f64::from(digit)
        })
}
