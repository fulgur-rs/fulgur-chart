//! Axis properties whose value depends on the tick, such as
//! `"gridColor": {"condition": {"test": "datum.value === 0", "value": "black"}, "value": "#ddd"}`.
//!
//! The ticks are only known once the axis is laid out, so the tests run there, like the
//! `labelExpr` of [`super::label_text`]. Here they are read and tried on the data.

use super::axis::Reader;
use super::expr::Meter;
use super::transform::Tests;
use crate::ir::{Color, VegaTickChange, VegaTickRule};
use serde_json::{Map, Value};
use std::rc::Rc;

/// The properties that can depend on the tick. An opacity comes after its color, on which it
/// works.
const KEYS: [&str; 19] = [
    "gridColor",
    "gridOpacity",
    "gridDash",
    "gridWidth",
    "tickColor",
    "tickOpacity",
    "tickDash",
    "tickSize",
    "tickWidth",
    "labelColor",
    "labelOpacity",
    "labelAlign",
    "labelBaseline",
    "labelFont",
    "labelFontSize",
    "labelFontStyle",
    "labelFontWeight",
    "labelOffset",
    "labelPadding",
];

/// The most conditions of one property.
const MAX_CONDITIONS: usize = 100;

/// Vega-Lite's `isConditionalAxisValue` for the properties that take one.
pub(super) fn conditions<'a>(key: &str, value: &'a Value) -> Option<&'a Value> {
    let condition = value.as_object()?.get("condition")?;
    (KEYS.contains(&key) && !condition.is_null()).then_some(condition)
}

/// Whether one of the properties depends on the tick.
pub(super) fn any(properties: &Map<String, Value>) -> bool {
    properties
        .iter()
        .any(|(key, value)| conditions(key, value).is_some())
}

/// The properties without those that depend on the tick.
pub(super) fn unconditional(properties: &Map<String, Value>) -> Map<String, Value> {
    let mut plain = properties.clone();
    plain.retain(|key, value| conditions(key, value).is_none());
    plain
}

fn branches(condition: &Value) -> &[Value] {
    match condition {
        Value::Array(branches) => branches,
        branch => std::slice::from_ref(branch),
    }
}

/// The path of one of the conditions of a property.
fn branch_path(property: &str, index: usize, count: usize) -> String {
    if count == 1 {
        format!("{property}.condition")
    } else {
        format!("{property}.condition[{index}]")
    }
}

/// The tests of all properties but those that `set` has, with their paths.
pub(super) fn tests<'a>(
    properties: &'a Map<String, Value>,
    path: &'a str,
    set: Option<&'a Map<String, Value>>,
) -> impl Iterator<Item = (String, &'a Value)> {
    properties
        .iter()
        .filter(move |(key, _)| set.is_none_or(|set| !set.contains_key(*key)))
        .filter_map(|(key, value)| Some((key, conditions(key, value)?)))
        .flat_map(move |(key, condition)| {
            let branches = branches(condition);
            branches.iter().enumerate().map(move |(index, branch)| {
                let test = branch.get("test").unwrap_or(&Value::Null);
                let branch = branch_path(&format!("{path}.{key}"), index, branches.len());
                (format!("{branch}.test"), test)
            })
        })
}

/// Read what depends on the tick. `plain` has the other properties.
pub(super) fn rules(
    properties: &Map<String, Value>,
    plain: &Reader<'_>,
) -> Result<Vec<VegaTickRule>, String> {
    let mut rules = Vec::new();
    for key in KEYS {
        let Some(value) = properties.get(key) else {
            continue;
        };
        let Some(condition) = conditions(key, value) else {
            continue;
        };
        let path = format!("{}.{key}", plain.path);
        let branches = branches(condition);
        if branches.len() > MAX_CONDITIONS {
            return Err(format!(
                "{path}.condition must have at most {MAX_CONDITIONS} conditions"
            ));
        }
        let mut rule = VegaTickRule {
            tests: Vec::with_capacity(branches.len()),
            changes: Vec::with_capacity(branches.len() + 1),
        };
        for (index, branch) in branches.iter().enumerate() {
            let path = branch_path(&path, index, branches.len());
            let test = branch
                .get("test")
                .ok_or_else(|| format!("{path} needs a test"))?;
            rule.tests.push(test.clone());
            rule.changes
                .push(change(key, branch, "test", plain, &path)?);
        }
        rule.changes
            .push(change(key, value, "condition", plain, &path)?);
        rules.push(rule);
    }
    Ok(rules)
}

/// Read the `value` of `definition`, which only has the member `other` besides.
fn change(
    key: &str,
    definition: &Value,
    other: &str,
    plain: &Reader<'_>,
    path: &str,
) -> Result<VegaTickChange, String> {
    let value = definition.as_object().and_then(|definition| {
        let known = |key: &String| key == "value" || key == other;
        definition
            .get("value")
            .filter(|_| definition.keys().all(known))
    });
    let Some(value) = value else {
        return Err(format!(
            "{path} must have a {other} and a value, and nothing else yet"
        ));
    };
    let one = Map::from_iter([(key.to_owned(), value.clone())]);
    let read = Reader {
        properties: &one,
        path: plain.path.clone(),
    };
    if value.is_null() && !key.ends_with("Color") && !key.ends_with("Dash") {
        return Err(format!("{path}.value must not be null"));
    }
    read_change(key, value.is_null(), &read, plain).map_err(|error| {
        let property = format!("{}.{key}", plain.path);
        error.replacen(&property, &format!("{path}.value"), 1)
    })
}

/// Read a value that is null only if that is `none`: no color or no dashes.
fn read_change(
    key: &str,
    none: bool,
    read: &Reader<'_>,
    plain: &Reader<'_>,
) -> Result<VegaTickChange, String> {
    let color = || -> Result<Option<Color>, String> {
        let part = key.trim_end_matches("Color");
        // An opacity for all ticks belongs to the color of each.
        let opacity = plain.opacity(part)?.unwrap_or(1.0);
        let color = if none { None } else { read.color(key)? };
        Ok(color.map(|color| color.faded(opacity)))
    };
    let opacity = || {
        Ok::<_, String>(
            read.opacity(key.trim_end_matches("Opacity"))?
                .unwrap_or(1.0),
        )
    };
    let dash = || {
        Ok::<_, String>(if none {
            Vec::new()
        } else {
            read.dash(key)?.unwrap_or_default()
        })
    };
    let missing = || format!("{}.{key} must have a value", plain.path);
    Ok(match key {
        "gridColor" => VegaTickChange::GridColor(color()?),
        "tickColor" => VegaTickChange::TickColor(color()?),
        "labelColor" => VegaTickChange::LabelColor(color()?.unwrap_or(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 0.0,
        })),
        "gridDash" => VegaTickChange::GridDash(dash()?),
        "tickDash" => VegaTickChange::TickDash(dash()?),
        "gridOpacity" => VegaTickChange::GridOpacity(opacity()?),
        "tickOpacity" => VegaTickChange::TickOpacity(opacity()?),
        "labelOpacity" => VegaTickChange::LabelOpacity(opacity()?),
        "gridWidth" => VegaTickChange::GridWidth(read.length(key)?.ok_or_else(missing)?),
        "tickWidth" => VegaTickChange::TickWidth(read.length(key)?.ok_or_else(missing)?),
        "tickSize" => VegaTickChange::TickSize(read.length(key)?.ok_or_else(missing)?),
        "labelAlign" => VegaTickChange::LabelAlign(read.align(key)?.ok_or_else(missing)?),
        "labelBaseline" => VegaTickChange::LabelBaseline(read.baseline(key)?.ok_or_else(missing)?),
        "labelFont" => VegaTickChange::LabelFont(read.text(key)?.ok_or_else(missing)?),
        "labelFontSize" => VegaTickChange::LabelFontSize(read.font_size(key)?.ok_or_else(missing)?),
        "labelFontStyle" => VegaTickChange::LabelFontStyle(read.text(key)?.ok_or_else(missing)?),
        "labelFontWeight" => {
            VegaTickChange::LabelFontWeight(read.weight(key)?.ok_or_else(missing)?)
        }
        "labelOffset" => VegaTickChange::LabelOffset(read.number(key)?.ok_or_else(missing)?),
        _ => VegaTickChange::LabelPadding(read.number(key)?.ok_or_else(missing)?),
    })
}

/// Report tests that cannot be read.
pub(super) fn check_tests(
    properties: &Map<String, Value>,
    path: &str,
    strict: bool,
) -> Result<(), String> {
    let mut compiled = Tests::new(strict, &Rc::new(Meter::new()));
    for (path, test) in tests(properties, path, None) {
        compiled.add(test, &path)?;
    }
    Ok(())
}
