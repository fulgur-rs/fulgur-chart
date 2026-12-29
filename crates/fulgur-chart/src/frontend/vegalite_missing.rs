//! Missing values (`null`, or a field that a record lacks) in Vega-Lite data.
//!
//! Follows Vega-Lite's default `config.mark.invalid`, `"break-paths-show-path-domains"`:
//!
//! - A record without a value on a continuous scale is not drawn, and the scales do not
//!   read it either.
//! - `line`, `area` and `trail` keep such a record: the path breaks there, while its
//!   other channels still count for their domains. The frontend writes the value as NaN.
//! - A discrete scale shows a missing value as one more category, `null` or `undefined`,
//!   which sorts before every other one.
//!
//! A field that no record has is left alone, so that the mark parsers report the likely
//! typo.

use std::collections::HashSet;

use serde_json::{Map, Value};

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
pub(super) fn is_missing_label(label: &str) -> bool {
    matches!(label, NULL_LABEL | UNDEFINED_LABEL)
}

fn is_missing(value: Option<&Value>) -> bool {
    value.is_none_or(Value::is_null)
}

/// Drop the records of a unit that Vega-Lite does not draw for a missing value, and name
/// the missing categories of its discrete channels. Channels that still aggregate are left
/// alone: run this after the aggregates are resolved. Running it twice changes nothing.
pub(super) fn normalize_missing_values(top: &mut Map<String, Value>) {
    let Some(mark) = super::read_mark_name(top) else {
        return;
    };
    // Shapes without a value keep their own rules (`vegalite.rs`).
    if mark == "geoshape" {
        return;
    }
    let is_path = matches!(mark, "line" | "area" | "trail");
    // A range drawn between two fields as a path would have to break too, which it cannot
    // do yet: its parser rejects the missing value.
    let ranged_path = matches!(mark, "area" | "errorband");
    let is_rect = mark == "rect";
    let is_trail = mark == "trail";
    let is_text = mark == "text";
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return;
    };
    let Some(rows) = top
        .get("data")
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array)
    else {
        return;
    };

    let has_range = |channel: &str| {
        encoding
            .get(&format!("{channel}2"))
            .is_some_and(|value| !value.is_null())
    };
    let mut required: Vec<String> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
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
            if definition.contains_key("aggregate")
                || (scaled && definition.get("scale").is_some_and(Value::is_null))
                || !field_has_gaps(rows, field)
            {
                continue;
            }
            if !scaled || !is_continuous(channel, definition, is_rect, rows, field) {
                categories.push(field.to_owned());
            } else if (is_path && channel == "y")
                || (is_trail && channel == "size")
                || (ranged_path && matches!(channel.as_str(), "x" | "y") && has_range(channel))
            {
                breaking.insert(field.to_owned());
            } else {
                required.push(field.to_owned());
            }
        }
    }
    categories.retain(|field| !breaking.contains(field));
    if required.is_empty() && categories.is_empty() {
        return;
    }

    let Some(rows) = top
        .get_mut("data")
        .and_then(|data| data.get_mut("values"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    rows.retain(|row| {
        row.as_object()
            .is_none_or(|row| required.iter().all(|field| !is_missing(row.get(field))))
    });
    for row in rows.iter_mut().filter_map(Value::as_object_mut) {
        for field in &categories {
            let label = match row.get(field) {
                None => UNDEFINED_LABEL,
                Some(Value::Null) => NULL_LABEL,
                Some(_) => continue,
            };
            row.insert(field.clone(), Value::from(label));
        }
    }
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

/// Mark the categories a line, area or trail series has no record for, which its path
/// passes over instead of breaking.
pub(super) fn set_absent_categories(series: &mut crate::ir::Series, absent: Vec<bool>) {
    if !absent.contains(&true) {
        return;
    }
    line_style(series).absent_categories = absent;
}

/// The series' line style, created with the look of a series without one.
pub(super) fn line_style(series: &mut crate::ir::Series) -> &mut crate::ir::DatasetLineStyle {
    series.line_style.get_or_insert_with(|| {
        Box::new(crate::ir::DatasetLineStyle {
            show_line: true,
            point_style: None,
            border_dash: Vec::new(),
            border_dash_offset: 0.0,
            chartjs: false,
            line_width: None,
            absent_categories: Vec::new(),
            row_categories: Vec::new(),
            points: Default::default(),
            cap: Default::default(),
            join: Default::default(),
            clip: None,
        })
    })
}
