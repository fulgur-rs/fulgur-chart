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
//! `invalid: "filter"` on the mark (or in `config`) drops the records of paths too. The
//! other modes are rejected when the data has missing values, instead of drawing them the
//! default way.
//!
//! A field that no record has is left alone, so that the mark parsers report the likely
//! typo.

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

/// The `invalid` mode of a unit: the mark's own, else that of its type or of all marks in
/// `config`.
fn mode(top: &Map<String, Value>, mark: &str, is_path: bool) -> Mode {
    let config = top.get("config");
    let settings = [
        top.get("mark"),
        config.and_then(|config| config.get(mark)),
        config.and_then(|config| config.get("mark")),
    ];
    let Some(invalid) = settings
        .into_iter()
        .find_map(|setting| setting?.as_object()?.get("invalid"))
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

/// Views of a composition do not read the top-level `config` for this, so reject a mode
/// that would change them.
pub(super) fn reject_composed_invalid_config(value: &Value) -> Result<(), String> {
    let Some(config) = value.get("config").and_then(Value::as_object) else {
        return Ok(());
    };
    for (key, setting) in config {
        if setting
            .as_object()
            .and_then(|setting| setting.get("invalid"))
            .is_some_and(|invalid| invalid.as_str() != Some(DEFAULT_MODE))
        {
            return Err(format!(
                "config.{key}.invalid is not supported in layered or concatenated views yet"
            ));
        }
    }
    Ok(())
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
    // The mode is applied. Take every setting of it away, for the next pass not to fall
    // back to one that the mark overrides.
    let name = super::read_mark_name(top).map(str::to_owned);
    if let Some(mark) = top.get_mut("mark").and_then(Value::as_object_mut) {
        mark.remove("invalid");
    }
    if let Some(config) = top.get_mut("config").and_then(Value::as_object_mut) {
        let mut emptied = false;
        for key in name.as_deref().into_iter().chain(["mark"]) {
            if let Some(setting) = config.get_mut(key).and_then(Value::as_object_mut)
                && setting.remove("invalid").is_some()
                && setting.is_empty()
            {
                config.remove(key);
                emptied = config.is_empty();
            }
        }
        // Strict mode rejects a `config` that nothing else reads, even an empty one.
        if emptied {
            top.remove("config");
        }
    }
    Ok(())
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
    let is_rect = mark == "rect";
    let is_trail = mark == "trail";
    let is_text = mark == "text";
    let mark = mark.to_owned();
    let mark = mark.as_str();
    let mut mode = mode(top, mark, is_path);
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
            if mode == Mode::Filter {
                required.push(field.to_owned());
            } else if (is_path && channel == "y")
                || (is_trail && channel == "size")
                || (ranged_path
                    && matches!(channel.as_str(), "x" | "y")
                    && has_range(channel)
                    // The end of its bins, which an area does not reach to.
                    && !(channel == "x" && mark == "area"))
            {
                breaking.insert(field.to_owned());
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

/// Write the category of a missing value into the records that lack `field`.
pub(in crate::frontend) fn label_missing_categories(
    records: &mut [Map<String, Value>],
    field: &str,
) {
    for record in records {
        let label = match record.get(field) {
            None => UNDEFINED_LABEL,
            Some(Value::Null) => NULL_LABEL,
            Some(_) => continue,
        };
        record.insert(field.to_owned(), Value::from(label));
    }
}

/// Whether some record misses the field of an encoding channel.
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
