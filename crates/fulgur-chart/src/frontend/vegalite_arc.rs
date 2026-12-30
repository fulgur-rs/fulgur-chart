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
    /// `theta2`: each slice spans `theta` to `theta2`, unstacked.
    theta2: Option<String>,
    theta_field: Option<String>,
    /// `theta.aggregate`: the values are per-category aggregates, not per-record.
    theta_aggregated: bool,
    /// `encoding.order`: the stack order field.
    order: Option<OrderChannel>,
    color_field: Option<String>,
    color_temporal: bool,
    /// The values that the color scale lists, which order the stack.
    listed: Option<std::rc::Rc<Vec<String>>>,
    /// The dates behind a time-unit color's labels.
    color_dates: Option<super::timeunit::ColorTimeKey>,
    category_field: Option<String>,
    records: Vec<Map<String, Value>>,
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

/// Rewrite category sorts by `encoding.radius` into field sorts before the radius
/// channel is taken out of the encoding, so the category-sort parser still finds its
/// field. Radius is not stacked across categories (one record each), so `min` is the
/// value Vega-Lite sorts by.
fn resolve_radius_sorts(encoding: &mut Map<String, Value>) {
    let Some(field) = super::channel_field(encoding, "radius") else {
        return;
    };
    for (name, channel) in encoding.iter_mut() {
        if name == "radius" {
            continue;
        }
        let Some(sort) = channel
            .as_object_mut()
            .and_then(|channel| channel.get_mut("sort"))
        else {
            continue;
        };
        let order = match &*sort {
            Value::String(by) if by == "radius" => Value::from("ascending"),
            Value::String(by) if by == "-radius" => Value::from("descending"),
            Value::Object(object)
                if object.get("encoding").and_then(Value::as_str) == Some("radius")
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
        by_field.insert("op".into(), Value::from("min"));
        by_field.insert("order".into(), order);
        *sort = Value::Object(by_field);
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
    resolve_radius_sorts(encoding);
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
    Ok(Some(ArcEncoding {
        radius,
        radius2,
        theta_stacked,
        theta_aggregated,
        radius_only,
        theta2,
        theta_field,
        order,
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
    let (slices, radius_range) = match &geometry.encoding {
        Some(encoding) => resolve_slices(spec, encoding, geometry.inner_radius.is_some())?,
        None => (Vec::new(), VegaRadiusRange::default()),
    };
    // Vega paints the arcs in data order, whatever order the categories take.
    let paint_order = geometry
        .encoding
        .as_ref()
        .map(|encoding| {
            let groups = records_by_category(spec, encoding);
            let mut order: Vec<usize> = (0..groups.len()).collect();
            order.sort_by_key(|&index| {
                groups[index]
                    .first()
                    .map_or(usize::MAX, |(position, _)| *position)
            });
            order
        })
        .unwrap_or_default();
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
        };
    }
    Ok(())
}

type Resolved = (Vec<Option<VegaArcSlice>>, VegaRadiusRange);

/// The records of each slice category, in data order.
fn records_by_category<'a>(
    spec: &ChartSpec,
    encoding: &'a ArcEncoding,
) -> Vec<Vec<(usize, &'a Map<String, Value>)>> {
    let field = encoding.category_field.as_deref();
    let index: std::collections::HashMap<&str, usize> = spec
        .categories
        .iter()
        .enumerate()
        .map(|(index, category)| (category.as_str(), index))
        .collect();
    let mut groups = vec![Vec::new(); spec.categories.len()];
    for (position, record) in encoding.records.iter().enumerate() {
        if let Some(&slot) = index.get(super::field_category(record, field).as_str()) {
            groups[slot].push((position, record));
        }
    }
    groups
}

type Groups<'a> = [Vec<(usize, &'a Map<String, Value>)>];

/// The single record of a slice, for channels Vega reads per record.
fn single_record<'a>(
    groups: &Groups<'a>,
    categories: &[String],
    index: usize,
    channel: &str,
) -> Result<&'a Map<String, Value>, String> {
    match groups[index].as_slice() {
        [(_, record)] => Ok(record),
        [] => Err(format!("arc slice {:?} has no record", categories[index])),
        _ => Err(format!(
            "encoding.{channel} needs one record per arc slice; {:?} has several",
            categories[index]
        )),
    }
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
        _ => SortKey::Text(String::new()),
    }
}

/// Category indices in Vega-Lite's stack order: by `encoding.order`, else ascending by
/// the color values (whatever `color.sort` says), else in data order.
fn stack_order(
    spec: &ChartSpec,
    encoding: &ArcEncoding,
    groups: &Groups<'_>,
) -> Result<Vec<usize>, String> {
    let listed = encoding.listed.as_ref();
    let listed = listed
        .filter(|_| encoding.order.is_none())
        .map(|listed| super::stack_order::listed_places(listed));
    let mut keyed = Vec::with_capacity(spec.categories.len());
    for index in 0..spec.categories.len() {
        let first = groups[index].first();
        let key = if let Some(order) = &encoding.order {
            let record = single_record(groups, &spec.categories, index, "order")?;
            Some(sort_key(record.get(&order.field), order.temporal))
        } else if let Some(places) = &listed {
            let place = places.get(&spec.categories[index]);
            Some(SortKey::Number(place.map_or(-1.0, |place| place.0 as f64)))
        } else if let Some(field) = &encoding.color_field {
            first.map(|(_, record)| {
                let value = record.get(field);
                let date = encoding
                    .color_dates
                    .as_ref()
                    .zip(value.and_then(Value::as_str))
                    .and_then(|(keys, label)| keys.date(label));
                match date {
                    Some(date) => SortKey::Number(
                        (date.assume_utc().unix_timestamp_nanos() / 1_000_000) as f64,
                    ),
                    None => sort_key(value, encoding.color_temporal),
                }
            })
        } else {
            None
        };
        keyed.push((
            index,
            key,
            first.map_or(usize::MAX, |(position, _)| *position),
        ));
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
        by_key.then(a_seen.cmp(b_seen))
    });
    Ok(keyed.into_iter().map(|(index, _, _)| index).collect())
}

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
    // Stack in units of the largest value when the plain sum would overflow; angles are
    // ratios and the radius scale positions are unchanged when domain and values share it.
    let largest = values
        .iter()
        .copied()
        .filter(|value| usable(*value))
        .fold(0.0, f64::max);
    let plain_total: f64 = values.iter().copied().filter(|value| usable(*value)).sum();
    let unit = if plain_total.is_finite() {
        1.0
    } else {
        largest
    };
    let total: f64 = values
        .iter()
        .copied()
        .filter(|value| usable(*value))
        .map(|value| value / unit)
        .sum();
    let groups = records_by_category(spec, encoding);

    // Angles, before the radii.
    let stacked = !encoding.radius_only
        && encoding.theta2.is_none()
        && encoding.theta_stacked.unwrap_or(encoding.radius.is_none());
    let mut angles: Vec<Option<(f64, f64)>> = vec![None; values.len()];
    // Stacked extent of each value, for stacked theta and radius rings.
    let mut extents: Vec<Option<(f64, f64)>> = vec![None; values.len()];
    if stacked || encoding.radius_only {
        let mut cumulative = 0.0;
        for index in stack_order(spec, encoding, &groups)? {
            let Some(&value) = values.get(index) else {
                continue;
            };
            // A zero value keeps a zero-width extent at its stack boundary, as in Vega,
            // so that its text label still has a position.
            if value.is_finite() && value >= 0.0 && total > 0.0 {
                let value = value / unit;
                extents[index] = Some((cumulative, cumulative + value));
                cumulative += value;
            }
        }
    }
    if encoding.radius_only {
        for (angle, extent) in angles.iter_mut().zip(&extents) {
            *angle = extent.map(|_| (TAU, 0.0));
        }
    } else if stacked {
        for (angle, extent) in angles.iter_mut().zip(&extents) {
            // Vega-Lite maps the stack end to startAngle and the start to endAngle.
            *angle = extent.map(|(start, end)| (end / total * TAU, start / total * TAU));
        }
    } else {
        // Unstacked theta: a zero-based linear scale of the theta values onto one turn.
        let theta_values: Vec<f64> = if encoding.theta2.is_some() {
            let field = encoding.theta_field.as_deref().unwrap_or_default();
            (0..values.len())
                .map(|index| {
                    let record = single_record(&groups, &spec.categories, index, "theta2")?;
                    finite_number(record, field, "theta")
                })
                .collect::<Result<_, String>>()?
        } else {
            // Vega draws one arc per record; the per-category sums only match that when
            // each slice has a single record, unless theta aggregates them explicitly.
            if !encoding.theta_aggregated {
                for index in 0..values.len() {
                    single_record(&groups, &spec.categories, index, "theta")?;
                }
            }
            values.to_vec()
        };
        let finite = theta_values
            .iter()
            .copied()
            .filter(|value| value.is_finite());
        let low = finite.clone().fold(0.0_f64, f64::min);
        let high = finite.fold(0.0_f64, f64::max);
        let angle = |value: f64| linear_fraction(low, high, value) * TAU;
        for (index, slot) in angles.iter_mut().enumerate() {
            let value = theta_values[index];
            if !value.is_finite() {
                continue;
            }
            let end = match &encoding.theta2 {
                Some(field) => {
                    let record = single_record(&groups, &spec.categories, index, "theta2")?;
                    angle(finite_number(record, field, "theta2")?)
                }
                None => angle(0.0),
            };
            *slot = Some((angle(value), end));
        }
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
        // Vega stacks one ring per record, so the per-category sums need one record each.
        for index in 0..spec.categories.len() {
            single_record(&groups, &spec.categories, index, "radius")?;
        }
        // Concentric rings: each value spans its stacked extent along the radius.
        // The stacked extents are in units of `unit`; so must an explicit domain be.
        let domain = if scale.domain.is_some() {
            scale.domain([0.0, total]).map(|end| end / unit)
        } else {
            scale.domain([0.0, total])
        };
        let slices = extents
            .iter()
            .zip(angles)
            .map(|(extent, angles)| {
                let (start_angle, end_angle) = angles?;
                let (inner, outer) = (*extent)?;
                Some(VegaArcSlice {
                    start_angle,
                    end_angle,
                    inner: Some(scale.position(domain, inner)),
                    outer: Some(scale.position(domain, outer)),
                })
            })
            .collect();
        return Ok((slices, range));
    }

    let mut radii = Vec::with_capacity(spec.categories.len());
    for index in 0..spec.categories.len() {
        let record = single_record(&groups, &spec.categories, index, "radius")?;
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

#[cfg(test)]
mod tests {
    use super::RadiusScale;

    #[test]
    fn positions_stay_exact_for_tiny_and_huge_domains() {
        let linear = RadiusScale::default();
        let tiny = f64::from_bits(1);
        assert_eq!(linear.position([0.0, tiny], tiny), 1.0);
        assert_eq!(linear.position([0.0, tiny], 2.0 * tiny), 2.0);
        assert_eq!(linear.position([-1e308, 1e308], 1e308), 1.0);
        assert_eq!(linear.position([3.0, 3.0], 7.0), 0.5);
        assert_eq!(super::linear_fraction(-1e308, 1e308, 1e308), 1.0);
        assert_eq!(super::linear_fraction(-1e308, 1e308, 0.0), 0.5);
    }
}
