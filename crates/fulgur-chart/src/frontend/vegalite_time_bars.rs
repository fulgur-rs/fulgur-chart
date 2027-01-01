//! Bars on a time axis.
//!
//! A bar over a time unit covers it: from the start of the unit to the start of the next one,
//! with the gap of a bin between neighbors. A bar at a date without a unit is a few pixels
//! wide. Both share a time scale with the lines, points and texts around them.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::timeunit::ColorTimeKeys;

const MAX_DEPTH: usize = 64;

/// Marks the end channel that [`write_ends`] derives. Holds the length of the unit.
pub(super) const UNIT_KEY: &str = "\u{0}unit";

fn definition<'a>(encoding: &'a Map<String, Value>, channel: &str) -> Option<&'a Value> {
    encoding.get(channel).filter(|value| !value.is_null())
}

fn is_time(encoding: &Map<String, Value>, channel: &str) -> bool {
    let Some(definition) = definition(encoding, channel) else {
        return false;
    };
    let given = |key: &str| definition.get(key).filter(|value| !value.is_null());
    given("field").is_some()
        && match given("type") {
            Some(kind) => kind == "temporal",
            None => given("timeUnit").is_some(),
        }
}

/// Starts the names of the columns that hold the ends of units.
const END_PREFIX: &str = "\u{2}unit:";

/// Whether `field` holds an end of the units that a bar covers.
pub(super) fn is_end(field: &str) -> bool {
    field.starts_with(END_PREFIX)
}

/// Whether the channel of a bar covers the units of a time.
pub(super) fn covers_units(encoding: &Map<String, Value>, channel: &str) -> bool {
    encoding
        .get(&format!("{channel}2"))
        .is_some_and(|end| end.get(UNIT_KEY).is_some())
}

/// How long the unit of a channel that covers one lasts, in milliseconds.
pub(super) fn unit_length(encoding: &Map<String, Value>, channel: &str) -> Option<f64> {
    encoding
        .get(&format!("{channel}2"))?
        .get(UNIT_KEY)?
        .as_f64()
}

/// The channel of a bar that places it at a date, without an end on either axis.
pub(super) fn date_channel(top: &Map<String, Value>) -> Option<&'static str> {
    if super::read_mark_name(top) != Some("bar") {
        return None;
    }
    lone_date(top.get("encoding")?.as_object()?)
}

/// Whether one of the axes of a bar holds dates that have no end.
pub(super) fn has_date(encoding: &Map<String, Value>) -> bool {
    lone_date(encoding).is_some()
}

fn lone_date(encoding: &Map<String, Value>) -> Option<&'static str> {
    if ["x2", "y2"]
        .iter()
        .any(|end| definition(encoding, end).is_some())
    {
        return None;
    }
    match (is_time(encoding, "x"), is_time(encoding, "y")) {
        (true, false) => Some("x"),
        (false, true) => Some("y"),
        _ => None,
    }
}

/// The channel across which a bar stands because it holds times.
pub(super) fn across(top: &Map<String, Value>) -> Option<&'static str> {
    if super::read_mark_name(top) != Some("bar") {
        return None;
    }
    date_channel(top).or_else(|| {
        let encoding = top.get("encoding")?.as_object()?;
        match ["x", "y"].map(|channel| covers_units(encoding, channel)) {
            [true, _] if definition(encoding, "y2").is_none() => Some("x"),
            [_, true] if definition(encoding, "x2").is_none() => Some("y"),
            _ => None,
        }
    })
}

/// How far before its unit a bar starts, as a share of the unit. Its `bandPosition` says where
/// between the start (0) and the end (1) of the unit the middle of the bar stands.
fn shift(channel: &Value) -> Result<Option<f64>, String> {
    let position = match channel.get("bandPosition").filter(|value| !value.is_null()) {
        None => return Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|position| (0.0..=1.0).contains(position))
            .ok_or("bandPosition must be a number from 0 to 1")?,
    };
    Ok((position != 0.5).then_some(0.5 - position))
}

/// Give the bars and ticks over time units the end of the unit.
pub(super) fn write_ends(
    spec: &mut Value,
    keys: &mut ColorTimeKeys,
    limits: &crate::guard::InputLimits,
) -> Result<(), String> {
    let mut found = Vec::new();
    // Layers that inherit their data and encoding ask for the same columns.
    let mut written = HashSet::new();
    let mut rows = 0_usize;
    collect(spec, &Map::new(), &mut Vec::new(), 0, keys, &mut found);
    for (leaf, channel, own) in found {
        let field = own["field"].as_str().unwrap_or_default().to_owned();
        let Some(unit) = keys.unit(&field) else {
            continue;
        };
        let shift = shift(&own).map_err(|error| format!("encoding.{channel}.{error}"))?;
        let shifted = shift.map(|share| (format!("{END_PREFIX}{field} from {share}"), share));
        let end = match shift {
            Some(share) => format!("{END_PREFIX}{field} to {share}"),
            None => format!("{END_PREFIX}{field}"),
        };
        let is_owner = |length: &usize| {
            super::bin::value_at_path(spec, &leaf[..*length])
                .and_then(|view| view.get("data"))
                .is_some_and(|data| !data.is_null())
        };
        if let Some(length) = (0..=leaf.len()).rev().find(is_owner)
            && written.insert((leaf[..length].to_vec(), end.clone(), field.clone()))
            && let Some(records) = super::bin::table_at(spec, &leaf[..length])
        {
            let shifted = shifted
                .as_ref()
                .map(|(name, share)| (name.as_str(), *share));
            rows = rows.saturating_add(records.len());
            if rows > limits.max_total_data_points {
                return Err(format!(
                    "the ends of the time units exceed max_total_data_points limit {}",
                    limits.max_total_data_points
                ));
            }
            unit.write_ends(records, &field, &end, shifted)?;
        }
        // Vega-Lite gives days of the week no length, and fails to draw offsets over them.
        let length = unit.length().unwrap_or(86_400_000.0);
        let Some(view) = super::bin::object_at_path_mut(spec, &leaf) else {
            continue;
        };
        let encoding = view
            .entry("encoding")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(encoding) = encoding.as_object_mut() {
            let end = Map::from_iter([
                ("field".to_owned(), Value::from(end)),
                (UNIT_KEY.to_owned(), Value::from(length)),
            ]);
            encoding.insert(format!("{channel}2"), Value::Object(end));
            if let Some((name, _)) = &shifted {
                let mut start = own;
                start["field"] = Value::from(name.as_str());
                encoding.insert(channel.to_owned(), start);
            }
        }
        if let Some((name, _)) = &shifted {
            keys.add_shifted(&field, name);
        }
    }
    Ok(())
}

type Found = (Vec<String>, &'static str, Value);

fn collect(
    view: &Value,
    outer: &Map<String, Value>,
    path: &mut Vec<String>,
    depth: usize,
    keys: &ColorTimeKeys,
    found: &mut Vec<Found>,
) {
    let Some(object) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    let mut encoding = Map::new();
    for channel in ["x", "y", "x2", "y2", "xOffset", "yOffset"] {
        let own = object.get("encoding").and_then(|own| own.get(channel));
        let inherited = outer.get(channel);
        let merged = match (inherited, own) {
            (Some(Value::Object(inherited)), Some(Value::Object(own))) => {
                let mut merged = inherited.clone();
                merged.extend(own.clone());
                Value::Object(merged)
            }
            (_, Some(own)) => own.clone(),
            (Some(inherited), None) => inherited.clone(),
            (None, None) => continue,
        };
        encoding.insert(channel.to_owned(), merged);
    }
    let mark = super::read_mark_name(object);
    if matches!(mark, Some("bar" | "tick")) {
        for (channel, end) in [("x", "x2"), ("y", "y2")] {
            let is_unit = is_time(&encoding, channel)
                && encoding[channel]["field"]
                    .as_str()
                    .is_some_and(|field| keys.unit(field).is_some());
            if is_unit && definition(&encoding, end).is_none() {
                found.push((path.clone(), channel, encoding[channel].clone()));
            }
        }
        return;
    }
    for key in ["layer", "hconcat", "vconcat", "concat"] {
        let children = object.get(key).and_then(Value::as_array);
        for (index, child) in children.into_iter().flatten().enumerate() {
            path.extend([key.to_owned(), index.to_string()]);
            collect(child, &encoding, path, depth + 1, keys, found);
            path.truncate(path.len() - 2);
        }
    }
    if let Some(child) = object.get("spec") {
        path.push("spec".to_owned());
        collect(child, &encoding, path, depth + 1, keys, found);
        path.pop();
    }
}
