//! Vega-Lite `encoding.<x|y>.scale` on quantitative position channels.
//!
//! Supported for unit bar, line, area, trail, point, circle and square marks:
//!
//! - `domain: [min, max]` fixes both ends of the scale (and, as in Vega-Lite, turns
//!   the default `zero` off);
//! - `domainMin` / `domainMax` fix one end;
//! - `zero` includes (or stops including) zero in the domain;
//! - `type: "linear"` (the default).
//!
//! The scale is taken out of the channel before the mark is parsed and applied to the
//! axis of the parsed chart. Other scale properties, scales on discrete or temporal
//! axes, and scales in composed views are rejected rather than silently ignored.

use crate::ir::{AxisSpec, ChartKind, ChartSpec};
use serde_json::{Map, Value};

/// Marks whose x / y scales this module handles. Other marks parse (or reject) their
/// own scales.
const SCALED_MARKS: &[&str] = &["bar", "line", "area", "trail", "point", "circle", "square"];

/// Scale properties accepted on a position channel.
const SUPPORTED_KEYS: &[&str] = &["domain", "domainMin", "domainMax", "zero", "type"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PositionScale {
    min: Option<f64>,
    max: Option<f64>,
    zero: Option<bool>,
}

/// The x / y scales of a unit spec, removed from its channels.
#[derive(Debug, Default)]
pub(super) struct PositionScales {
    x: Option<PositionScale>,
    y: Option<PositionScale>,
}

impl PositionScales {
    /// Whether a scale takes a bound from the data without extending it to zero.
    pub(super) fn fit_nonzero_data(&self) -> bool {
        [self.x, self.y]
            .into_iter()
            .flatten()
            .any(|scale| scale.zero == Some(false) && (scale.min.is_none() || scale.max.is_none()))
    }
}

/// Take `encoding.x.scale` / `encoding.y.scale` out of a unit spec whose mark this
/// module handles. Specs with other marks, or ranged (x2 / y2) specs, are left alone.
pub(super) fn take_position_scales(value: &mut Value) -> Result<PositionScales, String> {
    let mut scales = PositionScales::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(scales);
    };
    if !super::read_mark_name(top).is_some_and(|mark| SCALED_MARKS.contains(&mark)) {
        return Ok(scales);
    }
    // A null secondary channel means the same as an omitted one. The one of a path only ends
    // the bins that it goes through the middle of.
    let secondary: &[&str] = match super::read_mark_name(top) {
        Some("line" | "area" | "trail") => &["y2"],
        _ => &["x2", "y2"],
    };
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(scales);
    };
    if secondary
        .iter()
        .any(|channel| encoding.get(*channel).is_some_and(|value| !value.is_null()))
    {
        return Ok(scales);
    }
    for (name, slot) in [("x", &mut scales.x), ("y", &mut scales.y)] {
        let Some(channel) = encoding.get_mut(name).and_then(Value::as_object_mut) else {
            continue;
        };
        if let Some(raw) = channel.remove("scale") {
            *slot = parse_position_scale(&raw, name)?;
            // The chart kind cannot tell a point's nominal or temporal channel from a
            // quantitative one, so check the declared type here.
            if slot.is_some()
                && let Some(kind) = channel.get("type").filter(|kind| !kind.is_null())
                && kind.as_str() != Some("quantitative")
            {
                return Err(format!(
                    "encoding.{name}.scale is only supported on quantitative position channels yet"
                ));
            }
        }
    }
    Ok(scales)
}

fn parse_position_scale(raw: &Value, channel: &str) -> Result<Option<PositionScale>, String> {
    let path = format!("encoding.{channel}.scale");
    let scale = match raw {
        Value::Null => return Ok(None),
        Value::Object(scale) => scale,
        _ => return Err(format!("{path} must be an object")),
    };
    for key in scale.keys() {
        if !SUPPORTED_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "{path}.{} is not supported yet",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
    }
    let mut parsed = PositionScale::default();
    match scale.get("domain") {
        None | Some(Value::Null) => {}
        Some(Value::Array(bounds)) => {
            let [Some(min), Some(max)] = [bounds.first(), bounds.get(1)].map(|bound| {
                bound
                    .and_then(Value::as_f64)
                    .filter(|value| value.is_finite())
            }) else {
                return Err(format!("{path}.domain must be two finite numbers"));
            };
            if bounds.len() != 2 {
                return Err(format!("{path}.domain must be two finite numbers"));
            }
            if min >= max {
                return Err(format!(
                    "{path}.domain must be increasing; reversed scales are not supported yet"
                ));
            }
            parsed.min = Some(min);
            parsed.max = Some(max);
            // Vega-Lite: an explicit domain turns the default `zero` off.
            parsed.zero = Some(false);
        }
        Some(Value::String(_)) => {
            return Err(format!(
                "{path}.domain \"unaggregated\" is not supported yet"
            ));
        }
        Some(_) => return Err(format!("{path}.domain must be an array of two numbers")),
    }
    match scale.get("zero") {
        None | Some(Value::Null) => {}
        Some(Value::Bool(zero)) => parsed.zero = Some(*zero),
        Some(_) => return Err(format!("{path}.zero must be a boolean")),
    }
    // As in Vega, an explicit `zero: true` still widens a `domain` to include zero;
    // `domainMin` / `domainMax` below override either end afterwards.
    if parsed.zero == Some(true) {
        if let Some(min) = parsed.min.as_mut() {
            *min = min.min(0.0);
        }
        if let Some(max) = parsed.max.as_mut() {
            *max = max.max(0.0);
        }
    }
    for (key, slot) in [
        ("domainMin", &mut parsed.min),
        ("domainMax", &mut parsed.max),
    ] {
        match scale.get(key) {
            None | Some(Value::Null) => {}
            Some(value) => {
                let bound = value
                    .as_f64()
                    .filter(|bound| bound.is_finite())
                    .ok_or_else(|| format!("{path}.{key} must be a finite number"))?;
                *slot = Some(bound);
            }
        }
    }
    if let (Some(min), Some(max)) = (parsed.min, parsed.max)
        && min >= max
    {
        return Err(format!("{path} domain minimum must be below its maximum"));
    }
    match scale.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if kind == "linear" => {}
        Some(Value::String(kind)) => {
            return Err(format!(
                "{path}.type {} is not supported yet",
                crate::temporal::bounded_error_fragment(kind)
            ));
        }
        Some(_) => return Err(format!("{path}.type must be a string")),
    }
    Ok(Some(parsed))
}

/// Apply the scales taken by [`take_position_scales`] to the parsed chart's axes.
pub(super) fn apply_position_scales(
    spec: &mut ChartSpec,
    scales: PositionScales,
) -> Result<(), String> {
    if scales.x.is_none() && scales.y.is_none() {
        return Ok(());
    }
    // Which axes are quantitative for each chart kind.
    let (x_numeric, y_numeric) = match &spec.kind {
        ChartKind::Bar { horizontal, .. } => (*horizontal, !*horizontal),
        ChartKind::Line { .. } | ChartKind::Trail => (
            matches!(spec.x_positions, crate::ir::XPositions::Linear { .. }),
            true,
        ),
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => (true, true),
        _ => (false, false),
    };
    for (channel, scale, numeric, axis) in [
        ("x", scales.x, x_numeric, &mut spec.x_axis),
        ("y", scales.y, y_numeric, &mut spec.y_axis),
    ] {
        let Some(scale) = scale else {
            continue;
        };
        if !numeric || axis.time.is_some() {
            return Err(format!(
                "encoding.{channel}.scale is only supported on quantitative position channels yet"
            ));
        }
        apply_to_axis(axis, scale);
    }
    Ok(())
}

fn apply_to_axis(axis: &mut AxisSpec, scale: PositionScale) {
    if scale.min.is_some() || scale.max.is_some() {
        // Vega-Lite keeps its ticks on the nice step inside an explicit domain.
        axis.ticks.omit_bound_ticks = true;
        if let Some(vega) = axis.ticks.vega.as_mut() {
            vega.nice = false;
        }
    }
    if scale.min.is_some() {
        axis.min = scale.min;
    }
    if scale.max.is_some() {
        axis.max = scale.max;
    }
    if let Some(zero) = scale.zero {
        axis.begin_at_zero = zero;
    }
}

/// Composed views do not apply position scales yet: reject them instead of drawing
/// the default domain. Only marks this module handles (and layer-level encodings,
/// which those marks inherit) are checked; other marks keep their own handling.
pub(super) fn reject_composed_position_scales(value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let handled = match super::read_mark_name(object) {
        Some(mark) => SCALED_MARKS.contains(&mark),
        None => true,
    };
    if handled && let Some(Value::Object(encoding)) = object.get("encoding") {
        reject_scales_in(encoding)?;
    }
    for key in ["layer", "hconcat", "vconcat", "concat"] {
        if let Some(Value::Array(children)) = object.get(key) {
            for child in children {
                reject_composed_position_scales(child)?;
            }
        }
    }
    if let Some(child) = object.get("spec") {
        reject_composed_position_scales(child)?;
    }
    Ok(())
}

fn reject_scales_in(encoding: &Map<String, Value>) -> Result<(), String> {
    for channel in ["x", "y"] {
        if encoding
            .get(channel)
            .and_then(|channel| channel.get("scale"))
            .is_some_and(|scale| !scale.is_null())
        {
            return Err(format!(
                "encoding.{channel}.scale is not supported in layered or concatenated views yet"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(scale: Value) -> Result<Option<PositionScale>, String> {
        parse_position_scale(&scale, "y")
    }

    #[test]
    fn parses_domains_zero_and_type() {
        assert_eq!(
            parse(json!({"domain": [0, 100]})).unwrap(),
            Some(PositionScale {
                min: Some(0.0),
                max: Some(100.0),
                zero: Some(false),
            })
        );
        assert_eq!(
            parse(json!({"domainMax": 10, "zero": true})).unwrap(),
            Some(PositionScale {
                max: Some(10.0),
                zero: Some(true),
                ..PositionScale::default()
            })
        );
        assert_eq!(
            parse(json!({"type": "linear"})).unwrap(),
            Some(PositionScale::default())
        );
        assert_eq!(parse(Value::Null).unwrap(), None);
    }

    #[test]
    fn rejects_unsupported_or_invalid_scales() {
        for scale in [
            json!({"reverse": true}),
            json!({"nice": false}),
            json!({"type": "sqrt"}),
            json!({"domain": [10, 0]}),
            json!({"domain": [0]}),
            json!({"domain": [0, 1, 2]}),
            json!({"domain": ["a", "b"]}),
            json!({"domain": "unaggregated"}),
            json!({"domainMin": "0"}),
            json!({"zero": "yes"}),
            json!({"type": "log"}),
            json!(3),
        ] {
            assert!(parse(scale.clone()).is_err(), "{scale}");
        }
    }
}
