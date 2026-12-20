//! Vega-Lite `arc` mark geometry: `innerRadius`, `outerRadius` (with the `radius2` /
//! `radius` aliases), `padAngle` and `cornerRadius` on the mark.
//!
//! The properties are taken out of the mark before it is parsed and stored on
//! [`ChartKind::Pie`]'s `vega` geometry, which the pie layout draws with d3-shape's arc
//! algorithm as Vega does. Like Vega-Lite, `radius` only stands in for an unset
//! `outerRadius`, and `radius2` for an unset `innerRadius`.

use crate::ir::{ChartKind, ChartSpec, VegaArcGeometry};
use serde_json::Value;
use std::f64::consts::TAU;

/// Largest radius or corner radius accepted, in pixels.
const MAX_RADIUS: f64 = 100_000.0;

/// Arc geometry taken from the mark. Unset fields keep Vega-Lite's defaults.
#[derive(Debug, Default)]
pub(super) struct ArcGeometry {
    inner_radius: Option<f64>,
    outer_radius: Option<f64>,
    pad_angle: Option<f64>,
    corner_radius: Option<f64>,
}

/// Take the geometry properties out of an `arc` mark object.
pub(super) fn take_arc_geometry(value: &mut Value) -> Result<Option<ArcGeometry>, String> {
    let Some(Value::Object(mark)) = value.get_mut("mark") else {
        return Ok(None);
    };
    if mark.get("type").and_then(Value::as_str) != Some("arc") {
        return Ok(None);
    }
    let mut take = |key: &str, max: f64| -> Result<Option<f64>, String> {
        match mark.remove(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_f64()
                .filter(|number| number.is_finite() && (0.0..=max).contains(number))
                .map(Some)
                .ok_or_else(|| format!("mark.{key} must be a number from 0 to {max}")),
        }
    };
    let inner_radius = take("innerRadius", MAX_RADIUS)?;
    let outer_radius = take("outerRadius", MAX_RADIUS)?;
    let radius = take("radius", MAX_RADIUS)?;
    let radius2 = take("radius2", MAX_RADIUS)?;
    let pad_angle = take("padAngle", TAU)?;
    let corner_radius = take("cornerRadius", MAX_RADIUS)?;
    Ok(Some(ArcGeometry {
        inner_radius: inner_radius.or(radius2),
        outer_radius: outer_radius.or(radius),
        pad_angle,
        corner_radius,
    }))
}

/// Store the taken geometry on the parsed arc chart.
pub(super) fn apply_arc_geometry(spec: &mut ChartSpec, geometry: Option<ArcGeometry>) {
    let Some(geometry) = geometry else {
        return;
    };
    if let ChartKind::Pie {
        vega: Some(vega), ..
    } = &mut spec.kind
    {
        *vega = VegaArcGeometry {
            inner_radius: geometry.inner_radius.unwrap_or(0.0),
            outer_radius: geometry.outer_radius,
            pad_angle: geometry.pad_angle.unwrap_or(0.0),
            corner_radius: geometry.corner_radius.unwrap_or(0.0),
        };
    }
}
