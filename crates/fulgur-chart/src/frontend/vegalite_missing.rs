//! Missing values (`null`, or a field that a record lacks) in Vega-Lite data.
//!
//! Follows Vega-Lite's default `config.mark.invalid`, `"break-paths-show-path-domains"`:
//!
//! - A record without a value on a continuous scale is not drawn, and the scales do not
//!   read it either.
//! - `line`, `area` and `trail` keep such a record: the path breaks there, while its
//!   other channels still count for their domains. The frontend writes the value as NaN.
//!   A record without a date on x is dropped, though, so its other values do not widen the
//!   domains as they do in Vega-Lite.
//! - A discrete scale shows a missing value as one more category, `null` or `undefined`,
//!   which sorts before every other one.
//!
//! With `invalid: null` or `"show"` Vega puts a missing position at the start of its axis.
//! [`place_invalid_points`] does that for the points of a single view on axes from zero.
//!
//! `invalid: "filter"` on the mark (or in `config`) drops the records of paths too. The
//! other modes are rejected when the data has missing values, instead of drawing them the
//! default way.
//!
//! A field that no record has is left alone, so that the mark parsers report the likely
//! typo.

use std::borrow::Cow;
use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::temporal::bounded_error_fragment;

/// The category of a `null`, as Vega writes it.
pub(super) const NULL_LABEL: &str = "null";
/// The category of a record that lacks the field.
pub(super) const UNDEFINED_LABEL: &str = "undefined";

/// The encoding channels with a scale, which are the ones Vega-Lite filters by.
const SCALE_CHANNELS: [&str; 17] = [
    "x",
    "y",
    "xOffset",
    "yOffset",
    "color",
    "fill",
    "stroke",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "strokeWidth",
    "strokeDash",
    "size",
    "shape",
    "angle",
    "theta",
    "radius",
];

/// Whether `label` is the category of a missing value. Data that spells the same string
/// is not told apart, so it sorts first too.
pub(in crate::frontend) fn is_missing_label(label: &str) -> bool {
    matches!(label, NULL_LABEL | UNDEFINED_LABEL)
}

fn is_missing(value: Option<&Value>) -> bool {
    value.is_none_or(Value::is_null)
}

const DEFAULT_MODE: &str = "break-paths-show-path-domains";

/// What the mark does with the records that miss a value on a continuous scale.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Vega-Lite's default: break paths, and drop the records of other marks.
    BreakPaths,
    Filter,
    Unsupported,
}

/// The `invalid` mode of a unit. `config` is part of its mark by now.
fn mode(top: &Map<String, Value>, is_path: bool) -> Mode {
    let Some(invalid) = top
        .get("mark")
        .and_then(|mark| mark.as_object()?.get("invalid"))
    else {
        return Mode::BreakPaths;
    };
    match invalid.as_str() {
        Some(DEFAULT_MODE) => Mode::BreakPaths,
        Some("break-paths-show-domains") if is_path => Mode::BreakPaths,
        Some("filter") => Mode::Filter,
        Some("break-paths-filter-domains") if !is_path => Mode::Filter,
        _ => Mode::Unsupported,
    }
}

/// Drop the records of a unit that Vega-Lite does not draw for a missing value, and name
/// the missing categories of its discrete channels. Channels that still aggregate are left
/// alone, except on marks whose own parser resolves them: run this after the others are
/// resolved. Running it twice changes nothing.
///
/// Later limits only see the remaining records, so more than `max_records` are rejected here.
pub(super) fn normalize_missing_values(
    top: &mut Map<String, Value>,
    max_records: usize,
) -> Result<(), String> {
    drop_missing_values(top, max_records)?;
    // The mode is applied, and no parser knows it.
    if let Some(mark) = top.get_mut("mark").and_then(Value::as_object_mut) {
        mark.remove("invalid");
    }
    Ok(())
}

/// Give the points that `invalid: null` keeps the position where Vega draws them: the start of
/// the axis, which is zero for data without negative numbers. Anything else is left to the
/// error of [`normalize_missing_values`]. `encoding` conditions are evaluated before this, and
/// `config.scale` must keep the zero.
pub(super) fn place_invalid_points(top: &mut Map<String, Value>) {
    let is_symbol = matches!(
        super::read_mark_name(top),
        Some("point" | "circle" | "square")
    );
    let shows = top
        .get("mark")
        .and_then(|mark| mark.as_object()?.get("invalid"))
        .is_some_and(|invalid| invalid.is_null() || invalid == "show");
    if !is_symbol || !shows {
        return;
    }
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return;
    };
    let field_of = |definition: &Value| {
        let field = definition.get("field").and_then(Value::as_str);
        field.map(str::to_owned)
    };
    let rows = top.get("data").and_then(|data| data.get("values"));
    let Some(rows) = rows.and_then(Value::as_array) else {
        return;
    };
    let is_plain = |channel: &str, definition: &Value| {
        definition.get("type").and_then(Value::as_str) == Some("quantitative")
            && ["aggregate", "bin", "timeUnit", "scale", "stack"]
                .iter()
                .all(|key| definition.get(key).is_none_or(Value::is_null))
            && !encoding.contains_key(&format!("{channel}2"))
    };
    let mut fields: Vec<String> = Vec::new();
    for channel in ["x", "y"] {
        let Some(definition) = encoding.get(channel) else {
            continue;
        };
        let Some(field) = field_of(definition).filter(|_| is_plain(channel, definition)) else {
            continue;
        };
        // The other channels still read what is missing.
        let is_shared = encoding.iter().any(|(name, other)| {
            let takes_zero = matches!(name.as_str(), "x" | "y") && is_plain(name, other);
            !takes_zero
                && !super::ignored::UNDRAWN_CHANNELS.contains(&name.as_str())
                && names_field(other, &field)
        });
        let starts_at_zero = rows
            .iter()
            .filter_map(|row| row.get(&field))
            .all(|value| value.is_null() || value.as_f64().is_some_and(|value| value >= 0.0));
        if !is_shared && starts_at_zero && field_has_gaps(rows, &field) {
            fields.push(field);
        }
    }
    let rows = top.get_mut("data").and_then(|data| data.get_mut("values"));
    for row in rows.and_then(Value::as_array_mut).into_iter().flatten() {
        let Some(row) = row.as_object_mut() else {
            continue;
        };
        for field in &fields {
            if is_missing(row.get(field)) {
                row.insert(field.clone(), Value::from(0));
            }
        }
    }
}

/// Whether some definition below `value` reads `field`.
fn names_field(value: &Value, field: &str) -> bool {
    match value {
        Value::Object(members) => members.iter().any(|(key, member)| {
            key == "field" && member.as_str() == Some(field) || names_field(member, field)
        }),
        Value::Array(items) => items.iter().any(|item| names_field(item, field)),
        _ => false,
    }
}

fn drop_missing_values(top: &mut Map<String, Value>, max_records: usize) -> Result<(), String> {
    let Some(mark) = super::read_mark_name(top) else {
        return Ok(());
    };
    // Shapes without a value keep their own rules (`vegalite.rs`).
    if mark == "geoshape" {
        return Ok(());
    }
    let is_path = matches!(mark, "line" | "area" | "trail");
    // A range drawn between two fields as a path would have to break too, which it cannot
    // do yet: its parser rejects the missing value.
    let ranged_path = matches!(mark, "area" | "errorband");
    let is_free_path = matches!(mark, "line" | "trail")
        && top
            .get("encoding")
            .and_then(Value::as_object)
            .is_some_and(super::free_path::is_free);
    let is_rect = mark == "rect";
    let is_trail = mark == "trail";
    let is_text = mark == "text";
    let mark = mark.to_owned();
    let mark = mark.as_str();
    let mut mode = mode(top, is_path);
    let scale_outputs = top
        .get("config")
        .and_then(|config| config.get("scale"))
        .and_then(|scale| scale.get("invalid"));
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(());
    };
    let Some(rows) = top
        .get("data")
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array)
    else {
        return Ok(());
    };

    // A stacked area still draws the zeros imputed at a dropped record.
    if mode == Mode::Filter
        && mark == "area"
        && !super::y_stack_disabled(encoding)
        && !super::is_ranged_area(top)
        && ["color", "detail"]
            .iter()
            .any(|channel| encoding.get(*channel).is_some_and(|value| !value.is_null()))
    {
        mode = Mode::Unsupported;
    }

    // Without a `type`, the parsers of these marks read numbers on this axis as categories,
    // as Vega-Lite does. Ranged marks (binned bars too) read them as numbers.
    let category_axes: &[&str] = match mark {
        _ if super::is_ranged_bar_or_rect(top) || super::is_ranged_area(top) => &[],
        "rect" => &["x", "y"],
        "line" | "area" | "trail" => &["x"],
        "bar" => {
            let records = rows.iter().filter_map(Value::as_object);
            // The bar parser reports an invalid `orient`.
            if super::bar_is_horizontal(top.get("mark"), encoding, records).unwrap_or(false) {
                &["y"]
            } else {
                &["x"]
            }
        }
        _ => &[],
    };
    let has_range = |channel: &str| {
        encoding
            .get(&format!("{channel}2"))
            .is_some_and(|value| !value.is_null())
    };
    let mut required: Vec<String> = Vec::new();
    // Discrete fields, with the label of a record that lacks them.
    let mut categories: Vec<(String, &str)> = Vec::new();
    // Fields whose missing values break a path, so they must stay missing.
    let mut breaking: HashSet<String> = HashSet::new();
    for (channel, definition) in encoding {
        let scaled = SCALE_CHANNELS.contains(&channel.as_str());
        if !scaled && channel != "detail" && !(is_text && channel == "text") {
            continue;
        }
        let definitions = match definition {
            Value::Array(items) => items.as_slice(),
            single => std::slice::from_ref(single),
        };
        for definition in definitions.iter().filter_map(Value::as_object) {
            let Some(field) = definition.get("field").and_then(Value::as_str) else {
                continue;
            };
            if matches!(channel.as_str(), "color" | "fill" | "stroke")
                && definition.get("type").and_then(Value::as_str) == Some("quantitative")
                && definition.get("aggregate").is_none_or(Value::is_null)
            {
                check_color_numbers(mark, rows, channel, field)?;
                // Vega stacks zeros where an area has no record, and colors by them.
                let is_length = encoding.get("y").is_some_and(|y| {
                    y.get("field") == definition.get("field")
                        && y.get("aggregate").is_none_or(Value::is_null)
                });
                if mark == "area"
                    && is_length
                    && !super::y_stack_disabled(encoding)
                    && !super::is_ranged_area(top)
                {
                    return Err(format!(
                        "encoding.{channel}.field: the numbers that an area stacks cannot color \
                         it yet"
                    ));
                }
            }
            // These aggregates have a value whatever they count.
            let counts = definition
                .get("aggregate")
                .and_then(Value::as_str)
                .is_some_and(|op| matches!(op, "count" | "valid" | "missing" | "distinct"));
            if counts
                || (scaled && definition.get("scale").is_some_and(Value::is_null))
                || !field_has_gaps(rows, field)
            {
                continue;
            }
            let names_categories = category_axes.contains(&channel.as_str())
                && ["type", "aggregate", "bin", "timeUnit"]
                    .iter()
                    .all(|key| definition.get(*key).is_none_or(Value::is_null));
            if !scaled
                || names_categories
                || !is_continuous(channel, definition, is_rect, rows, field)
            {
                // Vega formats a missing number as one.
                let number = !scaled
                    && definition.get("type").and_then(Value::as_str) == Some("quantitative");
                let undefined = if is_text && number {
                    "NaN"
                } else {
                    UNDEFINED_LABEL
                };
                categories.push((field.to_owned(), undefined));
                continue;
            }
            if mode == Mode::Unsupported {
                return Err(format!(
                    "the invalid mode of the {mark} mark is not supported yet for missing values in field {}",
                    bounded_error_fragment(field)
                ));
            }
            if scale_outputs.is_some_and(|outputs| outputs.get(channel).is_some()) {
                return Err(format!(
                    "config.scale.invalid.{channel} is not supported yet"
                ));
            }
            if (matches!(channel.as_str(), "opacity" | "fillOpacity")
                || definition.contains_key(super::bar_rows::MEASURE_KEY))
                && super::bar_rows::keeps_hidden_places(top, channel)?
            {
                return Err(format!(
                    "encoding.{channel} with missing values in field {} is not supported yet on \
                     these bars, whose stacks or categories keep their places",
                    bounded_error_fragment(field)
                ));
            }
            if mode == Mode::Filter {
                required.push(field.to_owned());
            } else if (is_path && channel == "y")
                || (is_free_path && channel == "x")
                || (is_trail && channel == "size")
                || ((is_trail || is_free_path) && channel == "color")
                || (ranged_path
                    && matches!(channel.as_str(), "x" | "y")
                    && has_range(channel)
                    // The end of its bins, which an area does not reach to.
                    && !(channel == "x" && mark == "area"))
            {
                breaking.insert(field.to_owned());
            } else if is_path && matches!(channel.as_str(), "color" | "fill" | "stroke") {
                // Such a path is not painted, but keeps its place in stacks and domains.
                categories.push((field.to_owned(), UNDEFINED_LABEL));
            } else {
                required.push(field.to_owned());
            }
        }
    }
    categories.retain(|(field, _)| !breaking.contains(field));
    if required.is_empty() && categories.is_empty() {
        return Ok(());
    }

    let Some(rows) = top
        .get_mut("data")
        .and_then(|data| data.get_mut("values"))
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };
    if !required.is_empty() && rows.len() > max_records {
        return Err(format!(
            "{mark} record count {} exceeds max_total_data_points limit {max_records} (before dropping missing values)",
            rows.len()
        ));
    }
    rows.retain(|row| {
        row.as_object()
            .is_none_or(|row| required.iter().all(|field| !is_missing(row.get(field))))
    });
    for row in rows.iter_mut().filter_map(Value::as_object_mut) {
        for (field, undefined) in &categories {
            let label = match row.get(field) {
                None => *undefined,
                Some(Value::Null) => NULL_LABEL,
                Some(_) => continue,
            };
            row.insert(field.clone(), Value::from(label));
        }
    }
    Ok(())
}

/// The colors of these marks are numbers, text that spells one, or missing. JavaScript reads more
/// than that as a number, such as `true`.
fn check_color_numbers(
    mark: &str,
    rows: &[Value],
    channel: &str,
    field: &str,
) -> Result<(), String> {
    // Vega reads blank text as zero, also for trails, which take other texts as they are.
    let is_blank = |row: &Value| {
        let text = row.get(field).and_then(Value::as_str);
        text.is_some_and(|text| text.trim().is_empty())
    };
    if mark == "trail" && rows.iter().any(is_blank) {
        return Err(format!(
            "encoding.{channel}.field: a value of {} is blank text, not a number",
            bounded_error_fragment(field)
        ));
    }
    if !matches!(mark, "line" | "area" | "rule" | "tick") {
        return Ok(());
    }
    let is_number = |value: &Value| match value {
        Value::Null | Value::Number(_) => true,
        Value::String(text) => is_missing_label(text) || super::numbers::number(text).is_some(),
        _ => false,
    };
    let values = || rows.iter().filter_map(|row| row.get(field));
    // Texts that could be read as numbers are numbers by now (vegalite_numbers.rs).
    let is_text = |value: &Value| value.as_str().is_some_and(|text| !is_missing_label(text));
    if values().any(is_text) && values().any(Value::is_number) {
        return Err(format!(
            "encoding.{channel}.field: the values of {} mix numbers and text",
            bounded_error_fragment(field)
        ));
    }
    if values().all(is_number) {
        return Ok(());
    }
    Err(format!(
        "encoding.{channel}.field: a value of {} is not a number",
        bounded_error_fragment(field)
    ))
}

/// Write the category of a missing value into the records that lack `field`.
pub(in crate::frontend) fn label_missing_categories(
    records: &mut [Cow<'_, Map<String, Value>>],
    field: &str,
) {
    for record in records {
        let label = match record.get(field) {
            None => UNDEFINED_LABEL,
            Some(Value::Null) => NULL_LABEL,
            Some(_) => continue,
        };
        let record = record.to_mut();
        record.insert(field.to_owned(), Value::from(label));
    }
}

/// Whether some record of `data` misses the field of an encoding channel.
pub(in crate::frontend) fn has_missing_values(
    top: &Map<String, Value>,
    data: Option<&Value>,
) -> bool {
    let rows = data
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array);
    let encoding = top.get("encoding").and_then(Value::as_object);
    let (Some(rows), Some(encoding)) = (rows, encoding) else {
        return false;
    };
    encoding
        .values()
        .filter_map(|definition| definition.get("field")?.as_str())
        .any(|field| field_has_gaps(rows, field))
}

/// Whether some record misses `field` and some record has it, if only as a `null`.
fn field_has_gaps(rows: &[Value], field: &str) -> bool {
    let mut known = false;
    let mut gap = false;
    for row in rows.iter().filter_map(Value::as_object) {
        let value = row.get(field);
        known |= value.is_some();
        gap |= is_missing(value);
        if known && gap {
            return true;
        }
    }
    false
}

/// Whether the channel has a continuous scale. Without a `type`, position and size-like
/// channels are continuous when they hold numbers.
fn is_continuous(
    channel: &str,
    definition: &Map<String, Value>,
    is_rect: bool,
    rows: &[Value],
    field: &str,
) -> bool {
    match definition.get("type").and_then(Value::as_str) {
        Some(kind) => matches!(kind, "quantitative" | "temporal"),
        None => {
            let numeric_channel = match channel {
                "color" => is_rect,
                "fill" | "stroke" | "shape" | "strokeDash" | "xOffset" | "yOffset" => false,
                _ => true,
            };
            numeric_channel
                && rows
                    .iter()
                    .filter_map(|row| row.get(field))
                    .all(|value| value.is_null() || value.is_number())
        }
    }
}

/// Whether `field` is missing from every record: a typo rather than missing values.
pub(super) fn is_unknown_field(records: &[Map<String, Value>], field: &str) -> bool {
    !records.is_empty() && records.iter().all(|record| !record.contains_key(field))
}
