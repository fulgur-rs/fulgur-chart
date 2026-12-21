//! Discrete and temporal positions on Vega-Lite `point`, `circle` and `square` marks.
//!
//! The scatter layout draws numeric positions. A nominal or ordinal `x` / `y` becomes a
//! point scale: each record's value is replaced by its category index, and the axis
//! labels those indexes (padding 0.5, as Vega-Lite's point scale). A temporal `x` / `y`
//! becomes a time axis over the records' Unix milliseconds.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::sort;
use crate::ir::{ChartSpec, ScaleKind, TimeOptions};

/// What [`take_point_axes`] rewrote, to finish on the parsed chart.
#[derive(Debug, Default)]
pub(super) struct PointAxes {
    x: Option<PointAxis>,
    y: Option<PointAxis>,
}

#[derive(Debug)]
enum PointAxis {
    Discrete(Vec<String>),
    Temporal,
}

/// Rewrite the discrete and temporal `x` / `y` channels of a point-like unit into the
/// numeric positions the scatter layout draws.
pub(super) fn take_point_axes(
    top: &mut Map<String, Value>,
    limits: &crate::guard::InputLimits,
) -> Result<PointAxes, String> {
    if !matches!(
        super::read_mark_name(top),
        Some("point" | "circle" | "square" | "text")
    ) {
        return Ok(PointAxes::default());
    }
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(PointAxes::default());
    };
    let orders = sort::CategoryOrders::from_encoding(encoding, None)?;
    let mut plans = Vec::new();
    for channel in ["x", "y"] {
        let Some(definition) = encoding.get(channel).and_then(Value::as_object) else {
            continue;
        };
        let Some(field) = definition.get("field").and_then(Value::as_str) else {
            continue;
        };
        if definition.contains_key("aggregate") || definition.contains_key("bin") {
            continue;
        }
        match definition.get("type").and_then(Value::as_str) {
            Some("nominal" | "ordinal") => plans.push((channel, field.to_owned(), true)),
            Some("temporal") => plans.push((channel, field.to_owned(), false)),
            _ => {}
        }
    }
    if plans.is_empty() {
        return Ok(PointAxes::default());
    }

    let records: Vec<Map<String, Value>> = match top.get("data").and_then(|data| data.get("values"))
    {
        Some(Value::Array(rows)) => rows
            .iter()
            .filter_map(|row| row.as_object().cloned())
            .collect(),
        _ => Vec::new(),
    };
    let mut axes = PointAxes::default();
    let mut rewrites: Vec<(&str, String, String, Rewrite)> = Vec::new();
    for (channel, field, discrete) in plans {
        // Write positions to a field of their own: `color`, `text` or the other position
        // channel may read the same field and must still see the original values.
        let target = synthetic_field(&records, channel);
        let axis = if discrete {
            let mut labels = orders.channel_categories(channel, &records, Some(&field));
            if channel == "y" {
                // Vega-Lite's y point scale runs top-down, so the first category is drawn at
                // the top; the scatter layout's y grows upwards.
                labels.reverse();
            }
            crate::guard::validate_point_labels(channel, &labels, limits)?;
            let indexes = labels
                .iter()
                .enumerate()
                .map(|(index, label)| (label.clone(), index))
                .collect();
            rewrites.push((channel, field, target, Rewrite::Index(indexes)));
            PointAxis::Discrete(labels)
        } else {
            rewrites.push((channel, field, target, Rewrite::Millis));
            PointAxis::Temporal
        };
        match channel {
            "x" => axes.x = Some(axis),
            _ => axes.y = Some(axis),
        }
    }

    if let Some(Value::Array(rows)) = top.get_mut("data").and_then(|data| data.get_mut("values")) {
        for (row_index, row) in rows.iter_mut().enumerate() {
            let Some(row) = row.as_object_mut() else {
                continue;
            };
            for (_, field, target, rewrite) in &rewrites {
                let Some(value) = row
                    .get(field.as_str())
                    .filter(|value| !value.is_null())
                    .cloned()
                else {
                    continue;
                };
                let number = match rewrite {
                    Rewrite::Index(indexes) => {
                        let label = super::field_category(row, Some(field.as_str()));
                        indexes.get(label.as_str()).map(|index| *index as f64)
                    }
                    Rewrite::Millis => Some(temporal_millis(&value, field, row_index)?),
                };
                if let Some(number) = number.and_then(serde_json::Number::from_f64) {
                    row.insert(target.clone(), Value::Number(number));
                }
            }
        }
    }
    if let Some(Value::Object(encoding)) = top.get_mut("encoding") {
        for (channel, _, target, _) in &rewrites {
            if let Some(Value::Object(definition)) = encoding.get_mut(*channel) {
                definition.insert("field".into(), Value::from(target.as_str()));
                definition.insert("type".into(), Value::from("quantitative"));
                // The index stands in for the category: its own sort is already applied.
                definition.remove("sort");
            }
        }
    }
    Ok(axes)
}

/// A field name no record uses, holding a channel's numeric positions.
fn synthetic_field(records: &[Map<String, Value>], channel: &str) -> String {
    let mut name = format!("__fulgur_{channel}_position");
    while records.iter().any(|record| record.contains_key(&name)) {
        name.push('_');
    }
    name
}

enum Rewrite {
    /// Category label to its index on the point scale.
    Index(HashMap<String, usize>),
    Millis,
}

fn temporal_millis(value: &Value, field: &str, row: usize) -> Result<f64, String> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .filter(|millis| millis.is_finite())
            .ok_or_else(|| format!("data.values[{row}].{field} must be a finite timestamp")),
        Value::String(raw) => crate::temporal::parse_rfc3339_millis(field, raw)
            .map(|millis| millis as f64)
            .map_err(|error| format!("data.values[{row}].{field}: {error}")),
        _ => Err(format!(
            "data.values[{row}].{field} must be an RFC 3339 timestamp"
        )),
    }
}

impl PointAxes {
    /// Label the rewritten axes of the parsed chart.
    pub(super) fn apply(self, spec: &mut ChartSpec) {
        for (axis, plan) in [(&mut spec.x_axis, self.x), (&mut spec.y_axis, self.y)] {
            match plan {
                Some(PointAxis::Discrete(labels)) => {
                    axis.ticks.point_labels = labels;
                    axis.begin_at_zero = false;
                    axis.min = None;
                    axis.max = None;
                    // Vega-Lite draws no grid on a discrete axis.
                    axis.grid.display = false;
                }
                Some(PointAxis::Temporal) => {
                    axis.scale_kind = ScaleKind::Time;
                    axis.time.get_or_insert_with(TimeOptions::default);
                    axis.begin_at_zero = false;
                }
                None => {}
            }
        }
    }
}
