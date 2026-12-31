//! Colors of dates (`"type": "temporal"`, with or without a `timeUnit`).
//!
//! Vega-Lite gives them a time scale: a ramp of colors like that of numbers, whose legend is
//! labeled with dates. The dates become a column of milliseconds, and the channel one of
//! numbers, before anything else reads its scale and its legend. The name of the column says
//! that its numbers are dates, and of which time unit.
//!
//! Bars, rects and ticks take the color in the middle of their time unit, on a scale that
//! goes to the end of the last one.

use super::expr::{JSON_FIELD_BYTES, Meter};
use super::timeunit::TimeUnit;
use crate::d3time::TimeFormat;
use crate::ir::VegaRampDates;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::rc::Rc;
use time::PrimitiveDateTime;

/// Starts the name of a column of dates. The time unit follows, up to a colon.
const PREFIX: &str = "\u{1}date:";
/// The same for the middles of the units.
const MIDDLE_PREFIX: &str = "\u{1}middate:";

/// The format of the legend in place of `format`, which is one of numbers.
pub(super) const FORMAT_KEY: &str = "\u{1}timeFormat";

/// `config.timeFormat`.
const DEFAULT_FORMAT: &str = "%b %d, %Y";

/// Compositions nested deeper are errors of their own.
const MAX_DEPTH: usize = 64;

/// The work of reading a date and finding its time unit.
const RECORD_WORK: usize = 20;

/// Longer than the name of every time unit.
const MAX_UNIT_NAME: usize = 64;

/// What an aggregate makes of dates is no date, but for these.
const DATE_AGGREGATES: [&str; 7] = ["min", "max", "mean", "average", "median", "q1", "q3"];

/// The scale of the dates of a field.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ColorDates {
    unit: Option<Rc<TimeUnit>>,
    /// Whether the numbers are the middles of the units.
    is_middle: bool,
    /// Whether the legend has symbols in place of a gradient.
    has_symbols: bool,
}

/// The parts of the name of a column: the unit, the field and whether it holds middles.
fn parts(name: &str) -> Option<(&str, &str, bool)> {
    let (rest, is_middle) = match name.strip_prefix(PREFIX) {
        Some(rest) => (rest, false),
        None => (name.strip_prefix(MIDDLE_PREFIX)?, true),
    };
    let (unit, field) = rest.split_once(':')?;
    Some((unit, field, is_middle))
}

/// Whether `field` is a column of dates.
pub(in crate::frontend) fn is_dates(field: &str) -> bool {
    parts(field).is_some()
}

/// The field of the data behind a column of dates, and the title of its time unit.
pub(super) fn source(name: &str) -> Option<(&str, Option<String>)> {
    let (unit, field, _) = parts(name)?;
    Some((field, super::timeunit::unit_title(unit)))
}

/// Write the fields of the data in an error, in place of the columns of dates.
pub(super) fn name_fields(error: String) -> String {
    let mut pieces = error.split('\u{1}');
    let mut named = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        let rest = [PREFIX, MIDDLE_PREFIX]
            .iter()
            .find_map(|prefix| piece.strip_prefix(&prefix[1..]));
        let field = rest.and_then(|rest| {
            let colon = rest
                .bytes()
                .take(MAX_UNIT_NAME)
                .position(|byte| byte == b':')?;
            let (unit, field) = (&rest[..colon], &rest[colon + 1..]);
            (unit.is_empty() || TimeUnit::parse(unit, "").is_ok()).then_some(field)
        });
        match field {
            Some(field) => named.push_str(field),
            None => {
                named.push('\u{1}');
                named.push_str(piece);
            }
        }
    }
    named
}

fn millis(date: PrimitiveDateTime) -> f64 {
    (date.assume_utc().unix_timestamp_nanos() / 1_000_000) as f64
}

impl ColorDates {
    /// The dates that a color channel of this field has, if it is a column of them.
    pub(super) fn of(channel: &Value) -> Option<Self> {
        let (unit, _, is_middle) = parts(channel.get("field")?.as_str()?)?;
        let unit = TimeUnit::parse(unit, "").ok().map(Rc::new);
        Some(Self {
            has_symbols: unit.as_deref().is_some_and(TimeUnit::has_symbol_legend),
            unit,
            is_middle,
        })
    }

    /// The scale that views share. Each of them has given it the ends of its own units, and
    /// the first one says how the dates are written.
    pub(super) fn joined<'a>(views: impl Iterator<Item = &'a Self>) -> Option<Self> {
        let mut joined: Option<Self> = None;
        for view in views {
            let joined = joined.get_or_insert_with(|| view.clone());
            joined.is_middle = false;
            joined.has_symbols |= view.has_symbols;
        }
        joined
    }

    /// The ends of the scale over the numbers of the column. The middle of a unit is never the
    /// start of one, so what is one already stays.
    pub(super) fn domain(&self, (min, max): (f64, f64)) -> (f64, f64) {
        let unit = self.unit.as_deref().filter(|_| self.is_middle);
        let start = |value: f64| {
            let nanos = i128::from(value.floor() as i64) * 1_000_000;
            let date = time::OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
            unit?.truncate(date)
        };
        let end = |value| {
            let start = start(value)?;
            match millis(start) == value {
                true => Some(start),
                false => unit?.end(start),
            }
        };
        (start(min).map_or(min, millis), end(max).map_or(max, millis))
    }

    pub(super) fn labels(&self) -> VegaRampDates {
        let unit = self.unit.as_deref();
        VegaRampDates {
            format: unit.map(TimeUnit::specifier),
            has_symbols: self.has_symbols,
        }
    }
}

/// How a legend writes dates. `own` is its format, and `config` the default one of the spec.
pub(super) fn format(dates: &VegaRampDates, own: Option<&str>, config: Option<&str>) -> TimeFormat {
    let format = own.or(dates.format.as_deref()).or(config);
    TimeFormat::parse(format.unwrap_or(DEFAULT_FORMAT)).unwrap_or_default()
}

/// Turn the dates that color marks into columns of numbers.
pub(super) fn write_color_dates(spec: &mut Value) -> Result<(), String> {
    let meter = Meter::new();
    share_colors(spec, 0, &meter)?;
    let mut leaves = Vec::new();
    collect(spec, &mut Vec::new(), &mut leaves);
    let mut written = HashSet::new();
    for path in leaves {
        write_view(spec, &path, &mut written, &meter)?;
    }
    Ok(())
}

fn is_given(value: Option<&Value>) -> bool {
    value.is_some_and(|value| !value.is_null())
}

/// Whether the color channel is one of dates. A time unit makes one by itself.
fn has_dates(color: &Value) -> bool {
    let kind = color.get("type").and_then(Value::as_str);
    let is_binned = !matches!(
        color.get("bin"),
        None | Some(Value::Null | Value::Bool(false))
    );
    is_given(color.get("field"))
        && !is_binned
        && (kind == Some("temporal")
            || !is_given(color.get("type")) && is_given(color.get("timeUnit")))
}

/// Give the layers the dates of the encoding around them: what the column holds depends on
/// the mark.
fn share_colors(view: &mut Value, depth: usize, meter: &Meter) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let Some(view) = view.as_object_mut() else {
        return Ok(());
    };
    let color = view.get("encoding").and_then(|all| all.get("color"));
    if color.is_some_and(has_dates)
        && view.get("layer").is_some_and(Value::is_array)
        && let Some(Value::Object(encoding)) = view.get_mut("encoding")
        && let Some(color) = encoding.remove("color")
        && let Some(Value::Array(layers)) = view.get_mut("layer")
    {
        let bytes = color.to_string().len() + JSON_FIELD_BYTES;
        for layer in layers.iter_mut().filter_map(Value::as_object_mut) {
            let encoding = layer
                .entry("encoding")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(encoding) = encoding
                && !encoding.contains_key("color")
            {
                meter
                    .allocate(4 * bytes)
                    .map_err(|_| "encoding.color is too large for so many layers")?;
                encoding.insert("color".to_owned(), color.clone());
            }
        }
    }
    for key in ["layer", "hconcat", "vconcat", "concat", "spec"] {
        match view.get_mut(key) {
            Some(Value::Array(children)) => {
                for child in children {
                    share_colors(child, depth + 1, meter)?;
                }
            }
            Some(child) => share_colors(child, depth + 1, meter)?,
            None => {}
        }
    }
    Ok(())
}

/// The paths of the views with a mark that is colored by dates.
fn collect(view: &Value, path: &mut Vec<String>, leaves: &mut Vec<Vec<String>>) {
    let depth = path.len();
    if depth > 2 * MAX_DEPTH {
        return;
    }
    let color = view.get("encoding").and_then(|all| all.get("color"));
    if view.get("mark").is_some() && color.is_some_and(has_dates) {
        leaves.push(path.clone());
    }
    for key in ["layer", "hconcat", "vconcat", "concat", "spec"] {
        match view.get(key) {
            Some(Value::Array(children)) => {
                for (index, child) in children.iter().enumerate() {
                    path.extend([key.to_owned(), index.to_string()]);
                    collect(child, path, leaves);
                    path.truncate(depth);
                }
            }
            Some(child) => {
                path.push(key.to_owned());
                collect(child, path, leaves);
                path.truncate(depth);
            }
            None => {}
        }
    }
}

/// `written` holds the columns that the tables have already.
fn write_view(
    spec: &mut Value,
    path: &[String],
    written: &mut HashSet<(Vec<String>, String)>,
    meter: &Meter,
) -> Result<(), String> {
    const PATH: &str = "encoding.color";
    let Some(view) = super::bin::value_at_path(spec, path) else {
        return Ok(());
    };
    let mark = view.as_object().and_then(super::read_mark_name);
    // Maps read the colors of their shapes in other ways.
    if mark == Some("geoshape") {
        return Ok(());
    }
    let has_band = matches!(mark, Some("bar" | "rect" | "tick"));
    let color = view.get("encoding").and_then(|all| all.get("color"));
    let Some(Value::Object(color)) = color else {
        return Ok(());
    };
    let mut color = color.clone();
    let Some(Value::String(field)) = color.get("field").cloned() else {
        return Ok(());
    };
    let unit = color.remove("timeUnit").filter(|unit| !unit.is_null());
    let unit = unit
        .map(|unit| super::timeunit::parse_time_unit_param(&unit, PATH))
        .transpose()?;
    if let Some(aggregate) = color.get("aggregate").filter(|value| !value.is_null()) {
        if unit.is_some() {
            return Err(format!(
                "{PATH}.timeUnit with an aggregate is not supported yet"
            ));
        }
        // `argmin` and `argmax` are objects.
        let name = aggregate.as_str();
        if name.is_some_and(|name| !DATE_AGGREGATES.contains(&name)) {
            return Err(format!(
                "{PATH}.type must be \"quantitative\" for this aggregate"
            ));
        }
    }
    if unit.is_some() && is_given(color.get("bandPosition")) {
        return Err(format!("{PATH}.bandPosition is not supported yet"));
    }
    let title = unit.as_ref().map(TimeUnit::title).unwrap_or_default();
    write_scale(&mut color, &title, PATH)?;
    write_legend(&mut color, &title, PATH)?;
    let unit_name = title.replace('-', "");
    let is_middle = has_band && unit.is_some();
    let prefix = if is_middle { MIDDLE_PREFIX } else { PREFIX };
    let name = format!("{prefix}{unit_name}:{field}");
    color.insert("field".to_owned(), name.clone().into());
    color.insert("type".to_owned(), "quantitative".into());

    for owner in super::bin::view_tables(spec, path, "color") {
        let column = (owner, name.clone());
        if written.contains(&column) {
            continue;
        }
        let records = super::bin::object_at_path_mut(spec, &column.0)
            .and_then(|view| view.get_mut("data")?.get_mut("values")?.as_array_mut());
        let Some(records) = records else {
            continue;
        };
        meter.charge(records.len().saturating_mul(RECORD_WORK + name.len() / 16))?;
        meter.allocate(records.len().saturating_mul(JSON_FIELD_BYTES + name.len()))?;
        for record in records.iter_mut().filter_map(Value::as_object_mut) {
            // The parser of the mark reports a field that no record has.
            if !record.contains_key(&field) || record.contains_key(&name) {
                continue;
            }
            let date = super::timeunit::read_timestamp(record, &field)?;
            let date = date.map(|date| PrimitiveDateTime::new(date.date(), date.time()));
            let value = date.and_then(|date| {
                let Some(unit) = &unit else {
                    return Some(millis(date));
                };
                let start = unit.truncate(date.assume_utc())?;
                if !is_middle {
                    return Some(millis(start));
                }
                Some((millis(start) + millis(unit.end(start)?)) / 2.0)
            });
            let value = value.map_or(Value::Null, |value| match value.fract() == 0.0 {
                true => Value::from(value as i64),
                false => Value::from(value),
            });
            record.insert(name.clone(), value);
        }
        written.insert(column);
    }
    let encoding = super::bin::object_at_path_mut(spec, path)
        .and_then(|view| view.get_mut("encoding")?.as_object_mut());
    if let Some(encoding) = encoding {
        encoding.insert("color".to_owned(), Value::Object(color));
    }
    Ok(())
}

/// Turn the dates of the scale into numbers.
fn write_scale(color: &mut Map<String, Value>, unit: &str, path: &str) -> Result<(), String> {
    let Some(Value::Object(scale)) = color.get_mut("scale") else {
        return match color.get("scale") {
            Some(Value::Null) => Err(format!("{path}.scale null needs a field of colors")),
            _ => Ok(()),
        };
    };
    match scale.get("type") {
        None | Some(Value::Null) => {}
        Some(kind) if kind == "time" || kind == "utc" => {
            scale.remove("type");
        }
        Some(_) => {
            return Err(format!(
                "{path}.scale.type must be \"time\" for dates for now"
            ));
        }
    }
    // Vega ignores it on dates.
    if scale.get("zero").is_some_and(Value::is_boolean) {
        scale.remove("zero");
    }
    for key in ["domain", "domainMin", "domainMax"] {
        let dates = match scale.get_mut(key) {
            Some(Value::Array(dates)) => &mut dates[..],
            Some(date) if key != "domain" => std::slice::from_mut(date),
            _ => continue,
        };
        write_dates(dates, unit).map_err(|error| format!("{path}.scale.{key}: {error}"))?;
    }
    Ok(())
}

fn write_legend(color: &mut Map<String, Value>, unit: &str, path: &str) -> Result<(), String> {
    let Some(Value::Object(legend)) = color.get_mut("legend") else {
        return Ok(());
    };
    if let Some(Value::Array(dates)) = legend.get_mut("values") {
        write_dates(dates, unit).map_err(|error| format!("{path}.legend.values: {error}"))?;
    }
    if let Some(Value::String(format)) = legend.get("format") {
        TimeFormat::parse(format).map_err(|error| format!("{path}.legend.format: {error}"))?;
        if let Some(format) = legend.remove("format") {
            legend.insert(FORMAT_KEY.to_owned(), format);
        }
    }
    Ok(())
}

fn write_dates(dates: &mut [Value], unit: &str) -> Result<(), String> {
    for date in dates.iter_mut().filter(|date| !date.is_null()) {
        *date = super::transform::temporal_value(date, unit)?.into();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::name_fields;

    #[test]
    fn errors_name_the_fields_of_the_data() {
        for (error, named) in [
            ("no \u{1}date::day", "no day"),
            (
                "no \u{1}middate:yearmonth:a:b or \u{1}date:year:c",
                "no a:b or c",
            ),
            // Not written by this module.
            ("no \u{1}date:ever:x", "no \u{1}date:ever:x"),
            ("no \u{1}date", "no \u{1}date"),
        ] {
            assert_eq!(name_fields(error.to_owned()), named);
        }
        let many = "\u{1}date:".repeat(1_000_000);
        assert_eq!(name_fields(many.clone()), many);
    }
}
