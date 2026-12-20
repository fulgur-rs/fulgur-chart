//! Vega-Lite `interpolate` and `tension` on `line` and `area` marks.
//!
//! The properties are taken out of the mark before the unit is parsed and applied to every
//! series afterwards, so each line and area is drawn with the d3-shape curve Vega uses
//! (`layout/d3_curve.rs`). Vega resolves the curve like `vega-scenegraph`'s `curves()`:
//! `tension` is the beta of `bundle` (default 0.85), the tension of the `cardinal` curves
//! (default 0) and the alpha of `catmull-rom` (default 0.5); the other curves ignore it.
//! `monotone` is d3's `monotoneX`, since Vega-Lite leaves line and area marks vertical.

use crate::ir::{ChartSpec, LineInterpolation, VegaCurve};
use serde_json::{Map, Value};

/// The curve of a line or area unit, if its mark sets `interpolate` or `tension`.
pub(super) fn take_interpolation(value: &mut Value) -> Result<Option<VegaCurve>, String> {
    let Some(top) = value.as_object_mut() else {
        return Ok(None);
    };
    match super::read_mark_name(top) {
        Some("line") => {}
        // A ranged area becomes an errorband, which forwards `interpolate` itself.
        Some("area") if !has_y2(top) => {}
        _ => return Ok(None),
    }
    let Some(Value::Object(mark)) = top.get_mut("mark") else {
        return Ok(None);
    };
    let interpolate = take_interpolate(mark)?;
    let tension = take_tension(mark)?;
    if interpolate.is_none() && tension.is_none() {
        return Ok(None);
    }
    Ok(Some(resolve_curve(
        interpolate.as_deref().unwrap_or("linear"),
        tension,
    )))
}

fn has_y2(top: &Map<String, Value>) -> bool {
    top.get("encoding")
        .and_then(Value::as_object)
        .and_then(|encoding| encoding.get("y2"))
        .is_some_and(|y2| !y2.is_null())
}

fn take_interpolate(mark: &mut Map<String, Value>) -> Result<Option<String>, String> {
    match mark.remove("interpolate") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) if CURVES.contains(&name.as_str()) => Ok(Some(name)),
        Some(Value::String(name)) => Err(format!(
            "mark.interpolate must be one of {}, got {name:?}",
            CURVES.join(", ")
        )),
        Some(other) => Err(format!(
            "mark.interpolate must be a string, got {}",
            super::json_value_type(&other)
        )),
    }
}

fn take_tension(mark: &mut Map<String, Value>) -> Result<Option<f64>, String> {
    match mark.remove("tension") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => match number.as_f64() {
            Some(tension) if tension.is_finite() => Ok(Some(tension)),
            _ => Err("mark.tension must be a finite number".to_string()),
        },
        Some(other) => Err(format!(
            "mark.tension must be a number, got {}",
            super::json_value_type(&other)
        )),
    }
}

/// Vega-Lite 6's `Interpolate` values.
const CURVES: &[&str] = &[
    "basis",
    "basis-open",
    "basis-closed",
    "bundle",
    "cardinal",
    "cardinal-open",
    "cardinal-closed",
    "catmull-rom",
    "linear",
    "linear-closed",
    "monotone",
    "natural",
    "step",
    "step-before",
    "step-after",
];

fn resolve_curve(name: &str, tension: Option<f64>) -> VegaCurve {
    match name {
        "basis" => VegaCurve::Basis,
        "basis-open" => VegaCurve::BasisOpen,
        "basis-closed" => VegaCurve::BasisClosed,
        "bundle" => VegaCurve::Bundle(tension.unwrap_or(0.85)),
        "cardinal" => VegaCurve::Cardinal(tension.unwrap_or(0.0)),
        "cardinal-open" => VegaCurve::CardinalOpen(tension.unwrap_or(0.0)),
        "cardinal-closed" => VegaCurve::CardinalClosed(tension.unwrap_or(0.0)),
        "catmull-rom" => VegaCurve::CatmullRom(tension.unwrap_or(0.5)),
        "linear-closed" => VegaCurve::LinearClosed,
        "monotone" => VegaCurve::MonotoneX,
        "natural" => VegaCurve::Natural,
        "step" => VegaCurve::Step(0.5),
        "step-before" => VegaCurve::Step(0.0),
        "step-after" => VegaCurve::Step(1.0),
        _ => VegaCurve::Linear,
    }
}

/// Draw every series of the unit with `curve`.
pub(super) fn apply_interpolation(spec: &mut ChartSpec, curve: Option<VegaCurve>) {
    // Plain `linear` keeps the polyline the legacy builders draw; the shape is the same.
    let Some(curve) = curve.filter(|curve| *curve != VegaCurve::Linear) else {
        return;
    };
    for series in &mut spec.series {
        series.interpolation = LineInterpolation::Vega(curve);
    }
}
