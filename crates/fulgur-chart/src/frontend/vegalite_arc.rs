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

/// The largest end of a `theta` range, in radians.
const MAX_ANGLE: f64 = 1000.0;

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
    /// `theta.stack: "normalize"`: every stack goes from 0 to 1.
    theta_normalized: bool,
    theta_scale: PolarScale,
    /// `radius` without `theta`: the values stack along the radius.
    radius_only: bool,
    /// `theta2`: each slice spans `theta` to `theta2`, unstacked.
    theta2: Option<String>,
    theta_field: Option<String>,
    /// What the slices show: `theta`, or `y` without it.
    value_field: Option<String>,
    /// `theta.aggregate`: the values are per-category aggregates, not per-record.
    theta_aggregated: bool,
    /// `encoding.order`: the stack order field.
    order: Option<OrderChannel>,
    /// The field that orders the slices of one color where they stand for labels.
    label_field: Option<String>,
    color_field: Option<String>,
    color_temporal: bool,
    /// The values that the color scale lists, which order the stack.
    listed: Option<std::rc::Rc<Vec<String>>>,
    /// The dates behind a time-unit color's labels.
    color_dates: Option<super::timeunit::ColorTimeKey>,
    category_field: Option<String>,
    records: Vec<Map<String, Value>>,
}

impl ArcEncoding {
    /// Whether the slices are stacked around the centre.
    fn is_stacked(&self) -> bool {
        !self.radius_only
            && self.theta2.is_none()
            && self.theta_stacked.unwrap_or(self.radius.is_none())
    }
}

#[derive(Debug)]
struct OrderChannel {
    field: String,
    descending: bool,
    temporal: bool,
}

#[derive(Debug)]
struct RadiusChannel {
    field: String,
    scale: PolarScale,
}

/// The scale of `theta` or `radius`.
#[derive(Debug, Default)]
struct PolarScale {
    /// `scale: null` on `theta`: the values are the angles.
    is_null: bool,
    sqrt: bool,
    zero: Option<bool>,
    domain: Option<[f64; 2]>,
    range_min: Option<f64>,
    range_max: Option<f64>,
}

/// A channel whose scale an arc reads, and the ends of the range that it takes.
struct PolarChannel {
    name: &'static str,
    range: [f64; 2],
}

const THETA: PolarChannel = PolarChannel {
    name: "theta",
    range: [-MAX_ANGLE, MAX_ANGLE],
};
const RADIUS: PolarChannel = PolarChannel {
    name: "radius",
    range: [0.0, MAX_RADIUS],
};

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
    name_slices(top);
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

/// Give the radii of a facet's arc views the domain of them all: the views share the scale of
/// `radius`, but not that of `theta`. Rings (`radius` without `theta`) stack, so theirs ends at
/// the largest stack.
pub(super) fn share_radius(views: &mut [Value]) {
    let mut domain: Option<(f64, f64)> = None;
    for view in views.iter() {
        let is_arc = view.as_object().and_then(super::read_mark_name) == Some("arc");
        let encoding = view.get("encoding").and_then(Value::as_object);
        let Some(encoding) = encoding.filter(|_| is_arc) else {
            return;
        };
        let Some(radius) = super::channel_field(encoding, "radius") else {
            return;
        };
        let has_theta = encoding.get("theta").is_some_and(|theta| !theta.is_null());
        // A record that misses one of its values is not drawn.
        let needed = ["theta", "theta2", "radius2"]
            .iter()
            .filter_map(|channel| super::channel_field(encoding, channel))
            .collect::<Vec<_>>();
        let rows = view
            .get("data")
            .and_then(|data| data.get("values")?.as_array());
        let radii = rows
            .into_iter()
            .flatten()
            .filter(|row| {
                let is_set = |field: &String| row.get(field).is_some_and(|value| !value.is_null());
                needed.iter().all(is_set)
            })
            .filter_map(|row| row.get(&radius)?.as_f64());
        let own = if has_theta {
            super::extent_of(radii)
        } else {
            Some(radii.fold((0.0, 0.0), |(low, high), value| {
                if value < 0.0 {
                    (low + value, high)
                } else {
                    (low, high + value)
                }
            }))
        };
        domain = match (domain, own) {
            (Some(all), Some(own)) => Some((all.0.min(own.0), all.1.max(own.1))),
            (all, own) => all.or(own),
        };
    }
    let Some((low, high)) = domain.filter(|(low, high)| low.is_finite() && high.is_finite()) else {
        return;
    };
    for view in views {
        write_radius_domain(view, [low, high]);
    }
}

/// Set `encoding.radius.scale.domain`, unless the spec does.
fn write_radius_domain(view: &mut Value, domain: [f64; 2]) {
    let scale = view["encoding"]["radius"]
        .as_object_mut()
        .map(|radius| radius.entry("scale").or_insert(Value::Null));
    let Some(scale) = scale else {
        return;
    };
    if scale.is_null() {
        *scale = Map::new().into();
    }
    let Some(scale) = scale.as_object_mut() else {
        return;
    };
    let is_set = |value: Option<&Value>| value.is_some_and(|value| !value.is_null());
    if is_set(scale.get("domain")) {
        return;
    }
    if !is_set(scale.get("zero")) {
        scale.insert("zero".into(), true.into());
    }
    scale.insert("domain".into(), serde_json::json!(domain));
}

/// Without a field that tells the slices apart, every record is one: number them. An
/// aggregate takes all of them for one slice.
fn name_slices(top: &mut Map<String, Value>) {
    const NUMBER: &str = "\u{1}slice";
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return;
    };
    let has_value = ["theta", "radius", "y"].iter().any(|channel| {
        let channel = encoding.get(*channel);
        ["field", "aggregate"]
            .iter()
            .any(|key| channel.is_some_and(|channel| channel.get(key).is_some()))
    });
    let is_named = ["color", "x"].iter().any(|channel| {
        encoding
            .get(*channel)
            .is_some_and(|channel| !channel.is_null())
    });
    if !has_value || is_named {
        return;
    }
    let is_whole = encoding
        .get("theta")
        .and_then(|theta| theta.get("aggregate"))
        .is_some_and(|aggregate| !aggregate.is_null());
    let number = serde_json::json!({"field": NUMBER, "type": "nominal", "sort": null});
    encoding.insert("x".into(), number);
    let rows = top
        .get_mut("data")
        .and_then(|data| data.get_mut("values")?.as_array_mut());
    let rows = rows.into_iter().flatten().filter_map(Value::as_object_mut);
    for (index, row) in rows.enumerate() {
        let number = if is_whole { 0 } else { index };
        row.insert(NUMBER.into(), number.into());
    }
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

/// Rewrite category sorts by `theta` or `radius` into field sorts before the options of these
/// channels are taken out of the encoding, so that the category-sort parser still finds the
/// field. An aggregate has its own `op` and stays.
fn resolve_sorts_by(measure: &str, encoding: &mut Map<String, Value>) {
    let is_aggregated = encoding.get(measure).is_some_and(|channel| {
        let aggregate = channel.get("aggregate");
        aggregate.is_some_and(|aggregate| !aggregate.is_null())
    });
    let Some(field) = super::channel_field(encoding, measure).filter(|_| !is_aggregated) else {
        return;
    };
    let descending = format!("-{measure}");
    for (name, channel) in encoding.iter_mut() {
        if name == measure {
            continue;
        }
        let Some(sort) = channel
            .as_object_mut()
            .and_then(|channel| channel.get_mut("sort"))
        else {
            continue;
        };
        let order = match &*sort {
            Value::String(by) if by == measure => Value::from("ascending"),
            Value::String(by) if *by == descending => Value::from("descending"),
            Value::Object(object)
                if object.get("encoding").and_then(Value::as_str) == Some(measure)
                    && object.keys().all(|key| key == "encoding" || key == "order") =>
            {
                object
                    .get("order")
                    .cloned()
                    .unwrap_or_else(|| Value::from("ascending"))
            }
            _ => continue,
        };
        let mut by_field = Map::new();
        by_field.insert("field".into(), Value::String(field.clone()));
        by_field.insert("order".into(), order);
        *sort = Value::Object(by_field);
    }
}

/// The channel whose values stack into slices or rings.
pub(super) fn stacked_channel(encoding: &Map<String, Value>) -> Option<&'static str> {
    let is_given = |channel: &str| encoding.get(channel).is_some_and(|value| !value.is_null());
    if !is_given("theta") {
        return is_given("radius").then_some("radius");
    }
    let is_stacked = match encoding["theta"].get("stack") {
        None => !is_given("radius"),
        Some(stack) => !matches!(stack, Value::Null | Value::Bool(false)),
    };
    (is_stacked && !is_given("theta2")).then_some("theta")
}

/// Write the default `op` of the sorts by a field, which follows from channels and options
/// that this module takes out.
fn write_sort_ops(encoding: &mut Map<String, Value>) {
    let stacked = stacked_channel(encoding);
    let sorts: Vec<_> = encoding
        .iter()
        .filter_map(|(name, channel)| {
            let sort = channel.get("sort")?.as_object()?;
            let field = sort.get("field")?.as_str()?;
            let op = super::sort::default_op_name(field, encoding, name, stacked);
            (!sort.contains_key("op")).then(|| (name.clone(), op))
        })
        .collect();
    for (name, op) in sorts {
        if let Some(sort) = encoding[&name]["sort"].as_object_mut() {
            sort.insert("op".into(), op.into());
        }
    }
}

fn take_arc_encoding(
    top: &mut Map<String, Value>,
    strict: bool,
) -> Result<Option<ArcEncoding>, String> {
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(None);
    };
    for measure in ["radius", "theta"] {
        resolve_sorts_by(measure, encoding);
    }
    write_sort_ops(encoding);
    let theta_normalized = encoding
        .get("theta")
        .and_then(|theta| theta.get("stack"))
        .and_then(Value::as_str)
        == Some("normalize");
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
    let theta_scale = match encoding.get_mut("theta") {
        Some(Value::Object(theta)) => match theta.remove("scale") {
            Some(Value::Null) => PolarScale {
                is_null: true,
                ..PolarScale::default()
            },
            scale => polar_scale(scale.as_ref(), &THETA)?,
        },
        _ => PolarScale::default(),
    };
    let radius = match encoding.remove("radius") {
        None | Some(Value::Null) => None,
        Some(channel) => Some(radius_channel(channel, strict)?),
    };
    let radius2 = match encoding.remove("radius2") {
        None | Some(Value::Null) => None,
        Some(channel) => Some(radius2_channel(channel, strict)?),
    };
    let theta2 = match encoding.remove("theta2") {
        None | Some(Value::Null) => None,
        Some(channel) => Some(field_only(channel, "theta2", strict)?),
    };
    let order = match encoding.remove("order") {
        None | Some(Value::Null) => None,
        Some(channel) => Some(order_channel(channel, strict)?),
    };
    let has_theta = encoding.get("theta").is_some_and(|theta| !theta.is_null());
    if radius2.is_some() && radius.is_none() {
        return Err("encoding.radius2 needs encoding.radius".into());
    }
    if theta2.is_some() && !has_theta {
        return Err("encoding.theta2 needs encoding.theta".into());
    }
    if theta2.is_some() && theta_stacked == Some(true) {
        return Err("encoding.theta.stack cannot stack slices that have theta2".into());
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
    let per_record = radius.is_some() || theta2.is_some() || order.is_some();
    if per_record
        && encoding.values().any(|channel| {
            channel
                .as_object()
                .is_some_and(|channel| channel.contains_key("aggregate"))
        })
    {
        return Err(
            "aggregate is not supported with encoding.radius, theta2 or order on arcs yet".into(),
        );
    }
    let theta_field = super::channel_field(encoding, "theta");
    let value_field = theta_field
        .clone()
        .or_else(|| super::channel_field(encoding, "y"));
    let theta_aggregated = encoding
        .get("theta")
        .and_then(Value::as_object)
        .is_some_and(|theta| theta.contains_key("aggregate"));
    let color_field = super::channel_field(encoding, "color");
    let color_temporal = super::channel_type(encoding, "color") == Some("temporal");
    let category_field = color_field
        .clone()
        .or_else(|| super::channel_field(encoding, "x"));
    // Records are read to order the stack and to look up per-slice fields; a spec
    // without inline data fails later with the parser's own error.
    let records = super::parse_data_values(top.get("data")).unwrap_or_default();
    if theta_scale.is_null
        && !theta_aggregated
        && let Some(field) = &theta_field
        && records
            .iter()
            .any(|record| record.get(field).is_none_or(Value::is_null))
    {
        // Vega-Lite draws the records without a value too when there is no scale.
        return Err("encoding.theta.scale: null needs a value in every record".into());
    }
    Ok(Some(ArcEncoding {
        radius,
        radius2,
        theta_stacked,
        theta_normalized,
        theta_scale,
        theta_aggregated,
        radius_only,
        theta2,
        value_field,
        theta_field,
        order,
        label_field: None,
        color_field,
        color_temporal,
        listed: None,
        color_dates: None,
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
    let is_known = |key: &str| allowed.contains(&key) || super::is_internal_key(key);
    if strict && let Some(key) = channel.keys().find(|key| !is_known(key)) {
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
    let scale = polar_scale(channel.get("scale"), &RADIUS)?;
    Ok(RadiusChannel { field, scale })
}

fn radius2_channel(channel: Value, strict: bool) -> Result<String, String> {
    field_only(channel, "radius2", strict)
}

/// A secondary channel (`radius2`, `theta2`): a field on the primary channel's scale.
fn field_only(channel: Value, name: &str, strict: bool) -> Result<String, String> {
    let channel = quantitative_field(channel, name, &["field", "type"], strict)?;
    Ok(channel["field"].as_str().expect("checked").to_string())
}

/// `encoding.order` on an arc: the field that orders the stack, and its direction.
fn order_channel(channel: Value, strict: bool) -> Result<OrderChannel, String> {
    let Value::Object(channel) = channel else {
        return Err("encoding.order must be an object".into());
    };
    if strict {
        super::check_object(&channel, &["field", "type", "sort"], "encoding.order")?;
    }
    let Some(Value::String(field)) = channel.get("field") else {
        return Err("encoding.order.field must be a string".into());
    };
    match channel.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind))
            if matches!(
                kind.as_str(),
                "quantitative" | "ordinal" | "nominal" | "temporal"
            ) => {}
        Some(_) => {
            return Err(
                "encoding.order.type must be \"quantitative\", \"ordinal\", \"nominal\" or \"temporal\""
                    .into(),
            );
        }
    }
    let descending = match channel.get("sort") {
        None | Some(Value::Null) => false,
        Some(Value::String(sort)) if sort == "ascending" => false,
        Some(Value::String(sort)) if sort == "descending" => true,
        Some(_) => {
            return Err("encoding.order.sort must be \"ascending\" or \"descending\"".into());
        }
    };
    Ok(OrderChannel {
        field: field.clone(),
        descending,
        temporal: channel.get("type").and_then(Value::as_str) == Some("temporal"),
    })
}

fn polar_scale(scale: Option<&Value>, channel: &PolarChannel) -> Result<PolarScale, String> {
    const KEYS: [&str; 6] = ["type", "zero", "domain", "range", "rangeMin", "rangeMax"];
    let path = format!("encoding.{}.scale", channel.name);
    let scale = match scale {
        None | Some(Value::Null) => return Ok(PolarScale::default()),
        Some(Value::Object(scale)) => scale,
        Some(_) => return Err(format!("{path} must be an object")),
    };
    if let Some(key) = scale.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(format!(
            "{path}.{key} is not supported (use {})",
            KEYS.join(", ")
        ));
    }
    let sqrt = match scale.get("type") {
        None | Some(Value::Null) => false,
        Some(Value::String(kind)) if kind == "linear" => false,
        Some(Value::String(kind)) if kind == "sqrt" => true,
        Some(_) => return Err(format!("{path}.type must be \"linear\" or \"sqrt\"")),
    };
    let zero = match scale.get("zero") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(zero)) => Some(*zero),
        Some(_) => return Err(format!("{path}.zero must be a boolean")),
    };
    let pair = |key: &str, [min, max]: [f64; 2]| -> Result<Option<[f64; 2]>, String> {
        let Some(values) = scale.get(key).filter(|value| !value.is_null()) else {
            return Ok(None);
        };
        let number = |value: &Value| value.as_f64().filter(|v| (min..=max).contains(v));
        match values.as_array().map(Vec::as_slice) {
            Some([start, end]) => number(start)
                .zip(number(end))
                .map(|(start, end)| Some([start, end])),
            _ => None,
        }
        .ok_or_else(|| {
            let limits = if max < f64::MAX {
                format!(" from {min} to {max}")
            } else {
                String::new()
            };
            format!("{path}.{key} must be an array of two numbers{limits}")
        })
    };
    let end = |key: &str| -> Result<Option<f64>, String> {
        let [min, max] = channel.range;
        match scale.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_f64()
                .filter(|v| (min..=max).contains(v))
                .map(Some)
                .ok_or_else(|| format!("{path}.{key} must be a number from {min} to {max}")),
        }
    };
    let range = pair("range", channel.range)?;
    // Vega-Lite ignores `rangeMin` and `rangeMax` beside a `range`.
    Ok(PolarScale {
        is_null: false,
        sqrt,
        zero,
        domain: pair("domain", [f64::MIN, f64::MAX])?,
        range_min: range.map(|[start, _]| start).or(end("rangeMin")?),
        range_max: range.map(|[_, end]| end).or(end("rangeMax")?),
    })
}

impl PolarScale {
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

    /// Where slices start: at zero if the domain holds it, else at the start of the domain.
    /// Vega-Lite does not see the zero of an explicit domain that runs downwards.
    fn baseline(&self, domain: [f64; 2]) -> f64 {
        let zero = self.is_null || self.zero == Some(true) || domain[0] <= 0.0 && domain[1] >= 0.0;
        if zero { 0.0 } else { domain[0] }
    }

    fn transform(&self, value: f64) -> f64 {
        if self.sqrt {
            value.signum() * value.abs().sqrt()
        } else {
            value
        }
    }

    /// The angle of `value` on the scale of `theta`, whose range is one turn by default.
    fn angle(&self, domain: [f64; 2], value: f64) -> Result<f64, String> {
        let start = self.range_min.unwrap_or(0.0);
        let end = self.range_max.unwrap_or(TAU);
        let angle = if self.is_null {
            value
        } else if start == 0.0 {
            self.position(domain, value) * end
        } else {
            start + self.position(domain, value) * (end - start)
        };
        // Beyond this, an angle does not tell a direction any more.
        if angle.abs() <= 1e9 {
            Ok(angle)
        } else {
            Err("encoding.theta.scale turns the data into angles that are too large".into())
        }
    }

    /// Position of `value` in the range, 0 to 1 within the domain (unclamped, as in Vega).
    fn position(&self, domain: [f64; 2], value: f64) -> f64 {
        let (start, end, value) = (
            self.transform(domain[0]),
            self.transform(domain[1]),
            self.transform(value),
        );
        linear_fraction(start, end, value)
    }
}

/// Where `value` falls between `start` and `end`, as a fraction of the span. The
/// operands are halved only when the plain difference overflows, so that tiny
/// (subnormal) domains keep their full precision and huge ones stay finite.
fn linear_fraction(start: f64, end: f64, value: f64) -> f64 {
    let halve = !(end - start).is_finite() || !(value - start).is_finite();
    let (start, end, value) = if halve {
        (start / 2.0, end / 2.0, value / 2.0)
    } else {
        (start, end, value)
    };
    let span = end - start;
    if span == 0.0 {
        // d3-scale maps a collapsed domain to the middle of the range.
        0.5
    } else {
        (value - start) / span
    }
}

impl ArcGeometry {
    /// Stack by the values that the color scale lists.
    pub(super) fn use_stack_values(&mut self, listed: Option<&std::rc::Rc<Vec<String>>>) {
        if let Some(encoding) = &mut self.encoding {
            encoding.listed = listed.cloned();
        }
    }

    /// Stack a time-unit color by its derived dates, as Vega-Lite does, not by its labels.
    pub(super) fn use_color_time_keys(
        &mut self,
        keys: &super::timeunit::ColorTimeKeys,
        leaf: &str,
    ) {
        let Some(encoding) = &mut self.encoding else {
            return;
        };
        encoding.label_field.clone_from(&keys.arc_labels);
        let Some(field) = &encoding.color_field else {
            return;
        };
        // The dates of this view's own data: composed views may share the field name.
        encoding.color_dates = super::timeunit::color_time_key(keys, field, leaf)
            .filter(|key| key.has_dates())
            .cloned();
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
    if geometry
        .encoding
        .as_ref()
        .is_some_and(|encoding| encoding.color_field.is_none())
    {
        // Without a color field Vega-Lite draws every slice in the default mark color,
        // with no legend.
        for series in &mut spec.series {
            if let Some(first) = series.fill.first().copied() {
                series.fill = vec![first];
                series.stroke = vec![first];
            }
        }
        spec.legend = crate::ir::LegendPos::None;
    }
    let (slices, radius_range, slice_categories, paint_order) = match &geometry.encoding {
        Some(encoding) => {
            let parts = parts_of(spec, encoding);
            let (slices, range) =
                resolve_slices(spec, encoding, &parts, geometry.inner_radius.is_some())?;
            // Vega paints the arcs in data order, whatever order the categories take, except
            // that `order` sorts arcs that are not stacked.
            let order =
                if encoding.order.is_some() && !encoding.is_stacked() && !encoding.radius_only {
                    stack_order(spec, encoding, &parts)?
                } else {
                    let mut order: Vec<usize> = (0..parts.len()).collect();
                    order.sort_by_key(|&index| parts[index].position);
                    order
                };
            let categories = parts.iter().map(|part| part.category).collect();
            (slices, range, categories, order)
        }
        None => Default::default(),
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
            labels: Vec::new(),
            paint_order,
            slice_categories,
            look: None,
        };
    }
    Ok(())
}

type Resolved = (Vec<Option<VegaArcSlice>>, VegaRadiusRange);

/// What one slice is drawn from: a record, or all of a category that `theta` aggregates.
struct Part<'a> {
    /// The index of its category, which decides its color.
    category: usize,
    /// Its place in the data.
    position: usize,
    record: &'a Map<String, Value>,
    value: f64,
}

/// The parts of every category in turn, each in data order.
fn parts_of<'a>(spec: &ChartSpec, encoding: &'a ArcEncoding) -> Vec<Part<'a>> {
    let field = encoding.category_field.as_deref();
    let index: std::collections::HashMap<&str, usize> = spec
        .categories
        .iter()
        .enumerate()
        .map(|(index, category)| (category.as_str(), index))
        .collect();
    let mut parts: Vec<Part> = encoding
        .records
        .iter()
        .enumerate()
        .filter_map(|(position, record)| {
            Some(Part {
                category: *index.get(super::field_category(record, field).as_str())?,
                position,
                record,
                value: super::field_f64(record, encoding.value_field.as_deref()),
            })
        })
        .collect();
    parts.sort_by_key(|part| part.category);
    if encoding.theta_aggregated {
        parts.dedup_by_key(|part| part.category);
        let values = spec.series.first().map(|series| &series.values);
        for part in &mut parts {
            part.value = values
                .and_then(|values| values.get(part.category).copied())
                .unwrap_or(0.0);
        }
    }
    parts
}

fn finite_number(record: &Map<String, Value>, field: &str, channel: &str) -> Result<f64, String> {
    record
        .get(field)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("encoding.{channel}.field {field:?} must hold finite numbers"))
}

/// A value as Vega's stack sort compares it: numbers (and parsed dates) numerically,
/// everything else as strings.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
enum SortKey {
    /// A missing value, before every other one.
    Missing,
    Number(f64),
    Text(String),
}

fn sort_key(value: Option<&Value>, temporal: bool) -> SortKey {
    match value {
        Some(Value::Number(number)) => SortKey::Number(number.as_f64().unwrap_or(0.0)),
        Some(Value::String(text)) if temporal => crate::temporal::vega_date_millis("color", text)
            .map_or_else(
                |_| SortKey::Text(text.clone()),
                |millis| SortKey::Number(millis as f64),
            ),
        Some(Value::String(text)) => SortKey::Text(text.clone()),
        Some(Value::Bool(flag)) => SortKey::Number(f64::from(u8::from(*flag))),
        _ => SortKey::Missing,
    }
}

/// The indices of `parts` in Vega-Lite's stack order: by `encoding.order`, else ascending by
/// the color values (whatever `color.sort` says), else in data order.
fn stack_order(
    spec: &ChartSpec,
    encoding: &ArcEncoding,
    parts: &[Part<'_>],
) -> Result<Vec<usize>, String> {
    let listed = encoding.listed.as_ref();
    let listed = listed
        .filter(|_| encoding.order.is_none())
        .map(|listed| super::stack_order::listed_places(listed));
    // An explicit order, of the slices or the colors, leaves ties in data order.
    let key_is_free = encoding.order.is_none() && listed.is_none();
    let mut keyed = Vec::with_capacity(parts.len());
    for (index, part) in parts.iter().enumerate() {
        let key = if let Some(order) = &encoding.order {
            Some(sort_key(part.record.get(&order.field), order.temporal))
        } else if let Some(places) = &listed {
            let place = places.get(&spec.categories[part.category]);
            Some(SortKey::Number(place.map_or(-1.0, |place| place.0 as f64)))
        } else {
            encoding.color_field.as_ref().map(|field| {
                let value = part.record.get(field);
                let date = encoding
                    .color_dates
                    .as_ref()
                    .zip(value.and_then(Value::as_str))
                    .and_then(|(keys, label)| keys.date(label));
                match date {
                    Some(date) => SortKey::Number(
                        (date.assume_utc().unix_timestamp_nanos() / 1_000_000) as f64,
                    ),
                    // Missing categories have a label by now.
                    None if value
                        .and_then(Value::as_str)
                        .is_some_and(super::missing::is_missing_label) =>
                    {
                        SortKey::Missing
                    }
                    None => sort_key(value, encoding.color_temporal),
                }
            })
        };
        let label = encoding.label_field.as_ref().filter(|_| key_is_free);
        let label = label.map(|field| sort_key(part.record.get(field), false));
        keyed.push((index, key, (label, part.position)));
    }
    // The first of the listed values ends the stack.
    let descending = encoding
        .order
        .as_ref()
        .map_or(listed.is_some(), |order| order.descending);
    keyed.sort_by(|(_, a, a_seen), (_, b, b_seen)| {
        let by_key = match (a, b) {
            (Some(a), Some(b)) => a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal),
            _ => std::cmp::Ordering::Equal,
        };
        let by_key = if descending { by_key.reverse() } else { by_key };
        by_key.then(
            a_seen
                .partial_cmp(b_seen)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    Ok(keyed.into_iter().map(|(index, _, _)| index).collect())
}

/// The angles of a slice, as in [`VegaArcSlice`].
#[derive(Clone, Copy)]
struct Angles {
    start: f64,
    end: f64,
    middle: f64,
    value: f64,
}

impl Angles {
    /// A slice that is not stacked: texts stand at its value.
    fn of_value(value: f64, end: f64) -> Self {
        Self {
            start: value,
            end,
            middle: value,
            value,
        }
    }

    fn slice(self, inner: Option<f64>, outer: Option<f64>) -> VegaArcSlice {
        VegaArcSlice {
            start_angle: self.start,
            end_angle: self.end,
            middle_angle: self.middle,
            value_angle: self.value,
            inner,
            outer,
        }
    }
}

fn resolve_slices(
    spec: &ChartSpec,
    encoding: &ArcEncoding,
    parts: &[Part<'_>],
    mark_inner_radius: bool,
) -> Result<Resolved, String> {
    let values: Vec<f64> = parts.iter().map(|part| part.value).collect();
    // Stack in units of the largest value when the plain sum would overflow; angles are
    // ratios and the radius scale positions are unchanged when domain and values share it.
    let sizes = || {
        values
            .iter()
            .filter(|value| value.is_finite())
            .map(|value| value.abs())
    };
    let largest = sizes().fold(0.0, f64::max);
    let unit = if sizes().sum::<f64>().is_finite() {
        1.0
    } else {
        largest
    };
    let theta = &encoding.theta_scale;

    // Angles, before the radii.
    let stacked = encoding.is_stacked();
    let mut angles: Vec<Option<Angles>> = vec![None; values.len()];
    // Stacked extent of each value, for stacked theta and radius rings.
    let mut extents: Vec<Option<(f64, f64)>> = vec![None; values.len()];
    // Slices only stack on those of the same radius, unless it is the stacked value itself.
    let layered = encoding
        .radius
        .as_ref()
        .filter(|radius| stacked && encoding.theta_field.as_ref() != Some(&radius.field));
    // The ends of each stack below and above zero.
    let mut stacks: std::collections::HashMap<u64, (f64, f64)> = std::collections::HashMap::new();
    let mut layers = vec![0; values.len()];
    // Shares do not depend on the values at other radii, so each stack has its own unit.
    let mut units: std::collections::HashMap<u64, f64> = std::collections::HashMap::new();
    if let Some(radius) = layered.filter(|_| encoding.theta_normalized && unit != 1.0) {
        for (index, value) in values.iter().enumerate().filter(|(_, v)| v.is_finite()) {
            let record = parts[index].record;
            let layer = (finite_number(record, &radius.field, "radius")? + 0.0).to_bits();
            let largest = units.entry(layer).or_default();
            *largest = largest.max(value.abs());
        }
        units.retain(|_, largest| *largest > 0.0);
    }
    if stacked || encoding.radius_only {
        for index in stack_order(spec, encoding, parts)? {
            let Some(&value) = values.get(index) else {
                continue;
            };
            let layer = match layered {
                Some(radius) => {
                    let record = parts[index].record;
                    // `+ 0.0` turns -0 into 0.
                    (finite_number(record, &radius.field, "radius")? + 0.0).to_bits()
                }
                None => 0,
            };
            // A zero value keeps a zero-width extent at its stack boundary, as in Vega,
            // so that its text label still has a position.
            if value.is_finite() {
                let value = value / units.get(&layer).unwrap_or(&unit);
                let (below, above) = stacks.entry(layer).or_default();
                let end = if encoding.theta_normalized {
                    above
                } else if value < 0.0 {
                    below
                } else {
                    above
                };
                let start = *end;
                *end += if encoding.theta_normalized {
                    value.abs()
                } else {
                    value
                };
                extents[index] = Some((start, *end));
                layers[index] = layer;
            }
        }
    }
    let normalized = stacked && encoding.theta_normalized;
    if normalized {
        for (extent, layer) in extents.iter_mut().zip(&layers) {
            let total = stacks.get(layer).map_or(0.0, |stack| stack.1);
            *extent = extent
                .filter(|_| total > 0.0)
                .map(|(start, end)| (start / total, end / total));
        }
        stacks = std::iter::once((0, (0.0, 1.0))).collect();
    }
    let total = stacks.values().fold([0.0_f64; 2], |[low, high], stack| {
        [low.min(stack.0), high.max(stack.1)]
    });
    // What the ends of the stacks are in units of.
    let unit = if normalized { 1.0 } else { unit };
    if encoding.radius_only {
        for (angle, extent) in angles.iter_mut().zip(&extents) {
            *angle = extent.map(|_| Angles::of_value(TAU, 0.0));
        }
    } else if stacked {
        // The stacked extents are in units of `unit`; so must an explicit domain be.
        let domain = theta.domain(total);
        let domain = if theta.domain.is_some() {
            domain.map(|end| end / unit)
        } else {
            domain
        };
        // `scale: null` takes the values as they are.
        let factor = if theta.is_null { unit } else { 1.0 };
        let angle = |value: f64| theta.angle(domain, value * factor);
        for (slot, extent) in angles.iter_mut().zip(&extents) {
            // Vega-Lite maps the stack end to startAngle and the start to endAngle.
            *slot = match *extent {
                Some((start, end)) => Some(Angles {
                    start: angle(end)?,
                    end: angle(start)?,
                    // Vega-Lite gives such texts no angle.
                    middle: if theta.is_null {
                        0.0
                    } else {
                        angle(0.5 * start + 0.5 * end)?
                    },
                    value: angle(end - start)?,
                }),
                None => None,
            };
        }
    } else {
        // Unstacked theta: a zero-based linear scale of the theta values onto one turn.
        let theta_values: Vec<f64> = if encoding.theta2.is_some() {
            let field = encoding.theta_field.as_deref().unwrap_or_default();
            (0..values.len())
                .map(|index| {
                    let record = parts[index].record;
                    finite_number(record, field, "theta")
                })
                .collect::<Result<_, String>>()?
        } else {
            values.clone()
        };
        let finite = theta_values
            .iter()
            .copied()
            .filter(|value| value.is_finite());
        let low = finite.clone().fold(f64::INFINITY, f64::min);
        let high = finite.fold(f64::NEG_INFINITY, f64::max);
        let extent = if low <= high { [low, high] } else { [0.0; 2] };
        let domain = theta.domain(extent);
        let angle = |value: f64| theta.angle(domain, value);
        let baseline = theta.baseline(domain);
        for (index, slot) in angles.iter_mut().enumerate() {
            let value = theta_values[index];
            if !value.is_finite() {
                continue;
            }
            let end = match &encoding.theta2 {
                Some(field) => {
                    let record = parts[index].record;
                    angle(finite_number(record, field, "theta2")?)?
                }
                None => angle(baseline)?,
            };
            *slot = Some(Angles::of_value(angle(value)?, end));
        }
    }

    let Some(radius) = &encoding.radius else {
        let slices = angles
            .into_iter()
            .map(|angles| angles.map(|angles| angles.slice(None, None)))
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
        // The stacked extents are in units of `unit`; so must an explicit domain be.
        let domain = if scale.domain.is_some() {
            scale.domain(total).map(|end| end / unit)
        } else {
            scale.domain(total)
        };
        let slices = extents
            .iter()
            .zip(angles)
            .map(|(extent, angles)| {
                let (inner, outer) = (*extent)?;
                let position = |value| Some(scale.position(domain, value));
                Some(angles?.slice(position(inner), position(outer)))
            })
            .collect();
        return Ok((slices, range));
    }

    let mut radii = Vec::with_capacity(parts.len());
    for part in parts {
        let record = part.record;
        let outer = finite_number(record, &radius.field, "radius")?;
        let inner = encoding
            .radius2
            .as_deref()
            .map(|field| finite_number(record, field, "radius2"))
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
    // Without radius2 or a mark innerRadius, slices start at the scale's baseline.
    let baseline = scale.baseline(domain);
    let slices = angles
        .into_iter()
        .zip(radii)
        .map(|(angles, (outer, inner))| {
            let inner = match inner {
                Some(inner) => Some(scale.position(domain, inner)),
                None if mark_inner_radius => None,
                None => Some(scale.position(domain, baseline)),
            };
            Some(angles?.slice(inner, Some(scale.position(domain, outer))))
        })
        .collect();
    Ok((slices, range))
}

#[cfg(test)]
mod tests {
    use super::PolarScale;

    #[test]
    fn positions_stay_exact_for_tiny_and_huge_domains() {
        let linear = PolarScale::default();
        let tiny = f64::from_bits(1);
        assert_eq!(linear.position([0.0, tiny], tiny), 1.0);
        assert_eq!(linear.position([0.0, tiny], 2.0 * tiny), 2.0);
        assert_eq!(linear.position([-1e308, 1e308], 1e308), 1.0);
        assert_eq!(linear.position([3.0, 3.0], 7.0), 0.5);
        assert_eq!(super::linear_fraction(-1e308, 1e308, 1e308), 1.0);
        assert_eq!(super::linear_fraction(-1e308, 1e308, 0.0), 0.5);
    }
}
