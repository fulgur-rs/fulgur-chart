//! Vega-Lite `arc` mark geometry.
//!
//! - Mark properties `innerRadius`, `outerRadius` (with the `radius2` / `radius` aliases),
//!   `padAngle` and `cornerRadius`. Like Vega-Lite, `radius` only stands in for an unset
//!   `outerRadius`, and `radius2` for an unset `innerRadius`.
//! - The `radius` encoding (a quantitative field on a `linear` or `sqrt` scale, `zero` by
//!   default) sets each slice's outer radius, and `radius2` its inner radius. Without
//!   `radius2` or a mark `innerRadius`, slices start at the scale's baseline. `radius`
//!   without `theta` stacks the values as concentric rings.
//! - `theta.stack`: `true` (the default without `radius`) stacks the slices clockwise;
//!   `false` / `null` (the default with `radius`) starts every slice at 12 o'clock and sweeps
//!   it in proportion to the largest value.
//!
//! These are taken out of the spec before it is parsed and resolved into
//! [`VegaArcGeometry`] on the parsed [`ChartKind::Pie`], which the pie layout draws with
//! d3-shape's arc algorithm as Vega does.

use crate::ir::{ChartKind, ChartSpec, VegaArcGeometry, VegaArcSlice, VegaRadiusRange};
use serde_json::{Map, Value};
use std::f64::consts::TAU;

/// Largest radius or corner radius accepted, in pixels.
const MAX_RADIUS: f64 = 100_000.0;

/// Arc geometry taken from the mark and encoding. Unset fields keep Vega-Lite's defaults.
#[derive(Debug, Default)]
pub(super) struct ArcGeometry {
    inner_radius: Option<f64>,
    outer_radius: Option<f64>,
    pad_angle: Option<f64>,
    corner_radius: Option<f64>,
    encoding: Option<ArcEncoding>,
}

/// The `radius` / `radius2` encodings and an explicit `theta.stack`.
#[derive(Debug)]
struct ArcEncoding {
    radius: Option<RadiusChannel>,
    radius2: Option<String>,
    theta_stacked: Option<bool>,
    /// `radius` without `theta`: the values stack along the radius.
    radius_only: bool,
    category_field: Option<String>,
    records: Vec<Map<String, Value>>,
}

#[derive(Debug)]
struct RadiusChannel {
    field: String,
    scale: RadiusScale,
}

#[derive(Debug, Default)]
struct RadiusScale {
    sqrt: bool,
    zero: Option<bool>,
    domain: Option<[f64; 2]>,
    range_min: Option<f64>,
    range_max: Option<f64>,
}

/// Take the geometry properties out of an `arc` unit spec.
pub(super) fn take_arc_geometry(
    value: &mut Value,
    strict: bool,
) -> Result<Option<ArcGeometry>, String> {
    let Some(top) = value.as_object_mut() else {
        return Ok(None);
    };
    if super::read_mark_name(top) != Some("arc") {
        return Ok(None);
    }
    let mut geometry = ArcGeometry::default();
    if let Some(Value::Object(mark)) = top.get_mut("mark") {
        let mut take = |key: &str, max: f64| take_number(mark, key, max, "mark");
        let inner_radius = take("innerRadius", MAX_RADIUS)?;
        let outer_radius = take("outerRadius", MAX_RADIUS)?;
        let radius = take("radius", MAX_RADIUS)?;
        let radius2 = take("radius2", MAX_RADIUS)?;
        geometry.pad_angle = take("padAngle", TAU)?;
        geometry.corner_radius = take("cornerRadius", MAX_RADIUS)?;
        geometry.inner_radius = inner_radius.or(radius2);
        geometry.outer_radius = outer_radius.or(radius);
    }
    geometry.encoding = take_arc_encoding(top, strict)?;
    Ok(Some(geometry))
}

fn take_number(
    object: &mut Map<String, Value>,
    key: &str,
    max: f64,
    scope: &str,
) -> Result<Option<f64>, String> {
    match object.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite() && (0.0..=max).contains(number))
            .map(Some)
            .ok_or_else(|| format!("{scope}.{key} must be a number from 0 to {max}")),
    }
}

fn take_arc_encoding(
    top: &mut Map<String, Value>,
    strict: bool,
) -> Result<Option<ArcEncoding>, String> {
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(None);
    };
    let theta_stacked = match encoding.get_mut("theta") {
        Some(Value::Object(theta)) => match theta.remove("stack") {
            None => None,
            Some(Value::Null | Value::Bool(false)) => Some(false),
            Some(Value::Bool(true)) => Some(true),
            Some(Value::String(mode)) if matches!(mode.as_str(), "zero" | "normalize") => {
                Some(true)
            }
            Some(_) => {
                return Err(
                    "encoding.theta.stack must be true, false, null, \"zero\" or \"normalize\""
                        .into(),
                );
            }
        },
        _ => None,
    };
    let radius = match encoding.remove("radius") {
        None | Some(Value::Null) => None,
        Some(channel) => Some(radius_channel(channel, strict)?),
    };
    let radius2 = match encoding.remove("radius2") {
        None | Some(Value::Null) => None,
        Some(channel) => Some(radius2_channel(channel, strict)?),
    };
    if radius.is_none() && radius2.is_none() && theta_stacked.is_none() {
        return Ok(None);
    }
    let has_theta = encoding.get("theta").is_some_and(|theta| !theta.is_null());
    if radius2.is_some() && radius.is_none() {
        return Err("encoding.radius2 needs encoding.radius".into());
    }
    let radius_only = radius.is_some() && !has_theta;
    if radius_only {
        if radius2.is_some() {
            return Err("encoding.radius2 needs encoding.theta".into());
        }
        // The rings stack the radius values the way slices stack theta values.
        let field = radius.as_ref().expect("checked above").field.clone();
        let mut theta = Map::new();
        theta.insert("field".into(), Value::String(field));
        theta.insert("type".into(), Value::from("quantitative"));
        encoding.insert("theta".into(), Value::Object(theta));
    }
    if (radius.is_some() || radius2.is_some())
        && encoding.values().any(|channel| {
            channel
                .as_object()
                .is_some_and(|channel| channel.contains_key("aggregate"))
        })
    {
        return Err("aggregate is not supported with encoding.radius yet".into());
    }
    let category_field =
        super::channel_field(encoding, "color").or_else(|| super::channel_field(encoding, "x"));
    let records = if radius.is_some() {
        super::parse_data_values(top.get("data"))?
    } else {
        Vec::new()
    };
    Ok(Some(ArcEncoding {
        radius,
        radius2,
        theta_stacked,
        radius_only,
        category_field,
        records,
    }))
}

fn quantitative_field(
    channel: Value,
    name: &str,
    allowed: &[&str],
    strict: bool,
) -> Result<Map<String, Value>, String> {
    let Value::Object(channel) = channel else {
        return Err(format!("encoding.{name} must be an object"));
    };
    if strict && let Some(key) = channel.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("unknown key: encoding.{name}.{key}"));
    }
    if !channel.get("field").is_some_and(Value::is_string) {
        return Err(format!("encoding.{name}.field must be a string"));
    }
    match channel.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if kind == "quantitative" => {}
        Some(_) => {
            return Err(format!(
                "encoding.{name}.type must be \"quantitative\" (other radius types are not supported yet)"
            ));
        }
    }
    Ok(channel)
}

fn radius_channel(channel: Value, strict: bool) -> Result<RadiusChannel, String> {
    let channel = quantitative_field(channel, "radius", &["field", "type", "scale"], strict)?;
    let field = channel["field"].as_str().expect("checked").to_string();
    let scale = match channel.get("scale") {
        None | Some(Value::Null) => RadiusScale::default(),
        Some(Value::Object(scale)) => radius_scale(scale)?,
        Some(_) => return Err("encoding.radius.scale must be an object".into()),
    };
    Ok(RadiusChannel { field, scale })
}

fn radius2_channel(channel: Value, strict: bool) -> Result<String, String> {
    let channel = quantitative_field(channel, "radius2", &["field", "type"], strict)?;
    Ok(channel["field"].as_str().expect("checked").to_string())
}

fn radius_scale(scale: &Map<String, Value>) -> Result<RadiusScale, String> {
    const KEYS: [&str; 6] = ["type", "zero", "domain", "range", "rangeMin", "rangeMax"];
    if let Some(key) = scale.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(format!(
            "encoding.radius.scale.{key} is not supported (use {})",
            KEYS.join(", ")
        ));
    }
    let mut parsed = RadiusScale {
        sqrt: match scale.get("type") {
            None | Some(Value::Null) => false,
            Some(Value::String(kind)) if kind == "linear" => false,
            Some(Value::String(kind)) if kind == "sqrt" => true,
            Some(_) => {
                return Err("encoding.radius.scale.type must be \"linear\" or \"sqrt\"".into());
            }
        },
        zero: match scale.get("zero") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(zero)) => Some(*zero),
            Some(_) => return Err("encoding.radius.scale.zero must be a boolean".into()),
        },
        ..RadiusScale::default()
    };
    let pair = |key: &str, max: f64| -> Result<Option<[f64; 2]>, String> {
        match scale.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(values)) if values.len() == 2 => {
                let mut pair = [0.0; 2];
                for (slot, value) in pair.iter_mut().zip(values) {
                    *slot = value
                        .as_f64()
                        .filter(|number| number.is_finite() && number.abs() <= max)
                        .ok_or_else(|| {
                            format!("encoding.radius.scale.{key} must hold two numbers")
                        })?;
                }
                Ok(Some(pair))
            }
            Some(_) => Err(format!(
                "encoding.radius.scale.{key} must be an array of two numbers"
            )),
        }
    };
    parsed.domain = pair("domain", f64::MAX)?;
    let range = pair("range", MAX_RADIUS)?;
    if range.is_some_and(|[start, end]| start < 0.0 || end < 0.0) {
        return Err(format!(
            "encoding.radius.scale.range must hold two numbers from 0 to {MAX_RADIUS}"
        ));
    }
    let mut scale = scale.clone();
    parsed.range_min = take_number(&mut scale, "rangeMin", MAX_RADIUS, "encoding.radius.scale")?
        .or(range.map(|[start, _]| start));
    parsed.range_max = take_number(&mut scale, "rangeMax", MAX_RADIUS, "encoding.radius.scale")?
        .or(range.map(|[_, end]| end));
    Ok(parsed)
}

impl RadiusScale {
    /// The scale domain for the given data extent, with `zero` applied.
    fn domain(&self, extent: [f64; 2]) -> [f64; 2] {
        if let Some(domain) = self.domain {
            // An explicit domain turns `zero` off unless it is asked for.
            return if self.zero == Some(true) {
                [domain[0].min(0.0), domain[1].max(0.0)]
            } else {
                domain
            };
        }
        if self.zero != Some(false) {
            [extent[0].min(0.0), extent[1].max(0.0)]
        } else {
            extent
        }
    }

    fn transform(&self, value: f64) -> f64 {
        if self.sqrt {
            value.signum() * value.abs().sqrt()
        } else {
            value
        }
    }

    /// Position of `value` in the range, 0 to 1 within the domain (unclamped, as in Vega).
    fn position(&self, domain: [f64; 2], value: f64) -> f64 {
        let start = self.transform(domain[0]);
        let span = self.transform(domain[1]) - start;
        if span == 0.0 {
            // d3-scale maps a collapsed domain to the middle of the range.
            0.5
        } else {
            (self.transform(value) - start) / span
        }
    }
}

/// Resolve the taken geometry onto the parsed arc chart.
pub(super) fn apply_arc_geometry(
    spec: &mut ChartSpec,
    geometry: Option<ArcGeometry>,
) -> Result<(), String> {
    let Some(geometry) = geometry else {
        return Ok(());
    };
    let (slices, radius_range) = match &geometry.encoding {
        Some(encoding) => resolve_slices(spec, encoding, geometry.inner_radius.is_some())?,
        None => (Vec::new(), VegaRadiusRange::default()),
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
            slices,
            radius_range,
        };
    }
    Ok(())
}

type Resolved = (Vec<Option<VegaArcSlice>>, VegaRadiusRange);

fn resolve_slices(
    spec: &ChartSpec,
    encoding: &ArcEncoding,
    mark_inner_radius: bool,
) -> Result<Resolved, String> {
    let values: &[f64] = spec
        .series
        .first()
        .map_or(&[], |series| series.values.as_slice());
    let usable = |value: f64| value.is_finite() && value > 0.0;
    let total: f64 = values.iter().copied().filter(|value| usable(*value)).sum();

    // Angles, before the radii.
    let stacked =
        !encoding.radius_only && encoding.theta_stacked.unwrap_or(encoding.radius.is_none());
    let mut angles: Vec<Option<(f64, f64)>> = Vec::with_capacity(values.len());
    if encoding.radius_only {
        angles.extend(
            values
                .iter()
                .map(|value| usable(*value).then_some((TAU, 0.0))),
        );
    } else if stacked {
        let mut cumulative = 0.0;
        for &value in values {
            if usable(value) && total > 0.0 {
                let start = cumulative / total * TAU;
                cumulative += value;
                // Vega-Lite maps the stack end to startAngle and the start to endAngle.
                angles.push(Some((cumulative / total * TAU, start)));
            } else {
                angles.push(None);
            }
        }
    } else {
        // Unstacked theta: a zero-based linear scale onto one turn.
        let finite = values.iter().copied().filter(|value| value.is_finite());
        let low = finite.clone().fold(0.0_f64, f64::min);
        let high = finite.fold(0.0_f64, f64::max);
        let angle = |value: f64| {
            if high == low {
                TAU / 2.0
            } else {
                (value - low) / (high - low) * TAU
            }
        };
        angles.extend(
            values
                .iter()
                .map(|value| value.is_finite().then(|| (angle(*value), angle(0.0)))),
        );
    }

    let Some(radius) = &encoding.radius else {
        let slices = angles
            .into_iter()
            .map(|angles| {
                angles.map(|(start_angle, end_angle)| VegaArcSlice {
                    start_angle,
                    end_angle,
                    inner: None,
                    outer: None,
                })
            })
            .collect();
        return Ok((slices, VegaRadiusRange::default()));
    };
    let scale = &radius.scale;
    let range = VegaRadiusRange {
        min: scale.range_min.unwrap_or(0.0),
        max: scale.range_max,
    };

    if encoding.radius_only {
        // Concentric rings: each value spans its stacked extent along the radius.
        let domain = scale.domain([0.0, total]);
        let mut cumulative = 0.0;
        let slices = values
            .iter()
            .zip(angles)
            .map(|(&value, angles)| {
                let (start_angle, end_angle) = angles?;
                let inner = scale.position(domain, cumulative);
                cumulative += value;
                Some(VegaArcSlice {
                    start_angle,
                    end_angle,
                    inner: Some(inner),
                    outer: Some(scale.position(domain, cumulative)),
                })
            })
            .collect();
        return Ok((slices, range));
    }

    let category_field = encoding.category_field.as_deref();
    let record_for = |category: &str| -> Result<&Map<String, Value>, String> {
        let mut matches = encoding
            .records
            .iter()
            .filter(|record| super::field_category(record, category_field) == category);
        let record = matches
            .next()
            .ok_or_else(|| format!("arc slice {category:?} has no record"))?;
        if matches.next().is_some() {
            return Err(format!(
                "encoding.radius needs one record per arc slice; {category:?} has several"
            ));
        }
        Ok(record)
    };
    let number = |record: &Map<String, Value>, field: &str, channel: &str| {
        record
            .get(field)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
            .ok_or_else(|| format!("encoding.{channel}.field {field:?} must hold finite numbers"))
    };
    let mut radii = Vec::with_capacity(spec.categories.len());
    for category in &spec.categories {
        let record = record_for(category)?;
        let outer = number(record, &radius.field, "radius")?;
        let inner = encoding
            .radius2
            .as_deref()
            .map(|field| number(record, field, "radius2"))
            .transpose()?;
        radii.push((outer, inner));
    }
    let low = radii
        .iter()
        .map(|(outer, _)| *outer)
        .fold(f64::INFINITY, f64::min);
    let high = radii
        .iter()
        .map(|(outer, _)| *outer)
        .fold(f64::NEG_INFINITY, f64::max);
    let domain = if radii.is_empty() {
        scale.domain([0.0, 0.0])
    } else {
        scale.domain([low, high])
    };
    // Without radius2 or a mark innerRadius, slices start at the scale's baseline: zero
    // when the domain holds it, else the domain start.
    let baseline = if domain[0].min(domain[1]) <= 0.0 && domain[0].max(domain[1]) >= 0.0 {
        0.0
    } else {
        domain[0]
    };
    let slices = angles
        .into_iter()
        .zip(radii)
        .map(|(angles, (outer, inner))| {
            let (start_angle, end_angle) = angles?;
            let inner = match inner {
                Some(inner) => Some(scale.position(domain, inner)),
                None if mark_inner_radius => None,
                None => Some(scale.position(domain, baseline)),
            };
            Some(VegaArcSlice {
                start_angle,
                end_angle,
                inner,
                outer: Some(scale.position(domain, outer)),
            })
        })
        .collect();
    Ok((slices, range))
}
