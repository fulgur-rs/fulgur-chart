//! Vega-Lite `line` and `trail` marks whose y is not a measure: ranks, names or dates.
//!
//! The line layout draws a value per category of x. These paths connect places on two
//! scales of any kind instead, so they are parsed and drawn as points (`layout/scatter.rs`),
//! with a path through those of each color. So are the trails with a color or a size that
//! only points have ([`is_free_trail`]).

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::ir::{ChartKind, ChartSpec, Series, VegaPathOrder};

/// How the points of a line connect, to finish on the parsed chart.
pub(super) struct FreePath {
    /// Of each point, by the name of its series.
    places: HashMap<String, Vec<Place>>,
    order: VegaPathOrder,
    /// The line runs from left to right, so zero does not belong to the domain of x.
    vertical: bool,
    /// Points are drawn over the line.
    points: bool,
    is_trail: bool,
}

struct Place {
    /// The path of the point, and where it comes in it.
    path: (usize, usize),
    /// Its color is missing, so it belongs to no path.
    is_undrawn: bool,
    /// Its x is missing.
    is_gap: bool,
    /// The width of a trail without a size: NaN where it breaks.
    unsized_width: Option<f64>,
}

/// What Vega draws for a width of zero or none.
const NO_WIDTH: f64 = 1.0;

/// The widths of trails, from the sizes at both ends of their scale.
pub(super) const TRAIL_WIDTHS: [(&str, f64); 2] = [
    ("rangeMin", super::TRAIL_WIDTH_MIN_PX),
    ("rangeMax", super::TRAIL_WIDTH_MAX_PX),
];

/// Whether a trail is drawn through points: on a y that is not a measure, or with a color or
/// a size that the line layout does not have.
fn is_free_trail(encoding: &Map<String, Value>) -> bool {
    let sets = |channel: &str, key: &str| {
        encoding
            .get(channel)
            .is_some_and(|channel| channel.get(key).is_some())
    };
    has_free_y(encoding)
        || super::channel_type(encoding, "color") == Some("quantitative")
        || sets("size", "scale")
        || sets("size", "value")
        || sets("size", "title")
}

/// Whether `encoding` puts a line on a y that is not a measure.
pub(super) fn is_free(encoding: &Map<String, Value>) -> bool {
    has_free_y(encoding)
        && (super::channel_field(encoding, "x").is_some()
            // The only aggregate without a field.
            || encoding
                .get("x")
                .and_then(|x| x.get("aggregate"))
                .is_some_and(|aggregate| aggregate == "count"))
}

fn has_free_y(encoding: &Map<String, Value>) -> bool {
    matches!(
        super::channel_type(encoding, "y"),
        Some("nominal" | "ordinal" | "temporal")
    ) && super::channel_field(encoding, "y").is_some()
}

/// Whether `mark.orient` is "horizontal", if it is there.
pub(super) fn mark_orient(top: &Map<String, Value>) -> Result<Option<bool>, String> {
    match top.get("mark").and_then(|mark| mark.get("orient")) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(orient)) if orient == "horizontal" => Ok(Some(true)),
        Some(Value::String(orient)) if orient == "vertical" => Ok(Some(false)),
        Some(_) => Err("mark.orient must be \"horizontal\" or \"vertical\"".into()),
    }
}

/// Take the size out of a trail that is drawn through points, for the strict checks: only
/// these trails have more than its field.
pub(in crate::frontend) fn strip_trail_size(value: &mut Value) -> Result<(), String> {
    let is_trail = |top: &&mut Map<String, Value>| super::read_mark_name(top) == Some("trail");
    let Some(encoding) = value
        .as_object_mut()
        .filter(is_trail)
        .and_then(|top| top.get_mut("encoding"))
        .and_then(Value::as_object_mut)
        .filter(|encoding| is_free_trail(encoding))
    else {
        return Ok(());
    };
    if let Some(Value::Object(size)) = encoding.remove("size") {
        let allowed: &[&str] = if size.contains_key("value") {
            &["value"]
        } else {
            &["field", "type", "scale", "legend", "title"]
        };
        super::check_object(&size, allowed, "encoding.size")?;
    }
    Ok(())
}

/// Turn such a line into points. Its records are aggregated, and the channels of a line
/// read. Those of a trail are read afterwards, as those of the points.
pub(super) fn take_free_path(
    value: &mut Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<Option<FreePath>, String> {
    let Some(top) = value.as_object() else {
        return Ok(None);
    };
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(None);
    };
    let is_trail = match super::read_mark_name(top) {
        Some("line") if has_free_y(encoding) => false,
        Some("trail") if is_free_trail(encoding) => true,
        _ => return Ok(None),
    };
    let has_measured_y = !has_free_y(encoding);
    if !has_measured_y && !is_free(encoding) {
        return Err("encoding.x: a line needs a field on x when its y is not quantitative".into());
    }
    let is_binned = encoding
        .get("x")
        .and_then(|x| x.get("bin"))
        .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)));
    if strict {
        if is_binned || is_trail {
            // The bins are read together with the axes, and sizes with those of points.
            let mut plain = value.clone();
            super::point_scale::strip_places(&mut plain)?;
            strip_trail_size(&mut plain)?;
            super::check_unknown_value(&plain)?;
        } else {
            super::check_unknown_value(value)?;
        }
    }
    let line_types = super::LineTypes {
        free_y: !has_measured_y,
    };
    super::validate_line_channel_types(encoding, line_types)?;
    if is_trail {
        super::validate_trail_mark(top)?;
        for (channel, key) in [("size", "sort"), ("y", "stack")] {
            let value = encoding.get(channel).and_then(|channel| channel.get(key));
            if value.is_some_and(|value| !value.is_null()) {
                return Err(format!(
                    "encoding.{channel}.{key} is not supported for trail charts"
                ));
            }
        }
    }
    let along_y = mark_orient(top)?.unwrap_or_else(|| {
        // Vega-Lite runs every trail from left to right.
        if is_trail {
            return false;
        }
        let kind = |channel| super::channel_type(encoding, channel);
        // Without a type it is an aggregate or has a scale (vegalite_default_types.rs).
        let is_measure = matches!(kind("x"), None | Some("quantitative"));
        // Bins are places, not a measure.
        is_measure && !is_binned || kind("y") == Some("temporal") && kind("x") != Some("temporal")
    });
    let points = !is_trail && super::line_point_enabled(top)?;
    let records = super::parse_data_values(top.get("data"))?;
    let plan = super::path::PathPlan::of(encoding, &records, strict, limits)?;
    let order = match (plan.is_ordered(), along_y) {
        (true, _) => VegaPathOrder::Listed,
        (false, false) => VegaPathOrder::AlongX,
        (false, true) => VegaPathOrder::AlongY,
    };
    // Records without a number or a date, where the line breaks.
    let gaps = ["x", "y"].map(|channel| {
        let field = super::channel_field(encoding, channel)?;
        let is_gap = |record: &Map<String, Value>| record.get(&field).is_none_or(Value::is_null);
        let gaps: Vec<bool> = records.iter().map(is_gap).collect();
        gaps.contains(&true).then_some((field, gaps))
    });
    if let Some((field, gaps)) = &gaps[1]
        && !gaps.contains(&false)
    {
        return Err(format!(
            "encoding.y.field: no record has a value of {}",
            super::bounded_error_fragment(field)
        ));
    }
    let is_unplaced = gaps[1].is_some() && !has_measured_y;
    if is_unplaced || gaps[0].is_some() && (order == VegaPathOrder::AlongX || is_binned) {
        let channel = if is_unplaced { "y" } else { "x" };
        return Err(format!(
            "encoding.{channel}: missing values along a line are not supported yet"
        ));
    }
    let [gaps, _] = gaps;
    // A trail also breaks at a missing measure. The parser of points gets one of the others.
    let measure = (is_trail && has_measured_y)
        .then(|| super::channel_field(encoding, "y"))
        .flatten();
    let filled = match &gaps {
        Some((field, gaps)) => Some(fill_gaps(encoding, &records, field, gaps)?),
        None => None,
    };
    let color = super::channel_field(encoding, "color");
    let sizes = is_trail
        .then(|| super::channel_field(encoding, "size"))
        .flatten();
    // Without a scale, nothing tells that a size is invalid.
    let is_unscaled = sizes.is_some() && encoding["size"].get("scale") == Some(&Value::Null);
    // Records without a number for their color are not drawn, but have their place on the
    // axes. The parser of points wants a color, so they take one of the others.
    let colored = color
        .as_deref()
        .filter(|_| super::channel_type(encoding, "color") == Some("quantitative"))
        .and_then(|field| {
            let value = filling(records.iter().map(|record| record.get(field)))?;
            Some(Map::from_iter([(field.to_owned(), value)]))
        });
    let is_uncolored = |record: &Map<String, Value>| {
        colored.is_some()
            && color
                .as_deref()
                .is_some_and(|field| !has_value(record, field))
    };
    let unsized_width = |record: &Map<String, Value>| {
        let is_measured = measure
            .as_deref()
            .is_none_or(|field| has_value(record, field));
        if is_uncolored(record) || !is_measured {
            return Some(f64::NAN);
        }
        let size = record.get(sizes.as_deref()?);
        let is_missing = size.is_none_or(Value::is_null);
        is_missing.then_some(if is_unscaled { NO_WIDTH } else { f64::NAN })
    };
    let fillings = [
        sizes.as_deref(),
        measure.as_deref(),
        colored.as_ref().and(color.as_deref()),
    ];
    let fillings: Vec<String> = fillings
        .into_iter()
        .flatten()
        .filter(|field| records.iter().any(|record| !has_value(record, field)))
        .map(str::to_owned)
        .collect();
    // Categories may be sorted by what is about to be filled in.
    let sorts = if fillings.is_empty() {
        Vec::new()
    } else {
        resolved_sorts(encoding, &records, &["x", "y", "color"])?
    };
    let mut places = HashMap::<String, Vec<_>>::new();
    for (index, record) in records.iter().enumerate() {
        let colored = colored.as_ref().filter(|_| is_uncolored(record));
        let name = super::field_category(colored.unwrap_or(record), color.as_deref());
        places.entry(name).or_default().push(Place {
            path: plan.place(index),
            is_undrawn: is_uncolored(record),
            is_gap: gaps.as_ref().is_some_and(|(_, gaps)| gaps[index]),
            unsized_width: unsized_width(record),
        });
    }
    let top = value.as_object_mut().expect("read as an object above");
    top.insert("mark".into(), "point".into());
    if let Some(filled) = filled {
        filled.write(top);
    }
    if let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) {
        encoding.remove("order");
        encoding.remove("detail");
        if is_trail {
            // Vega-Lite does not apply these to trails.
            for channel in ["shape", "angle", "strokeWidth", "strokeDash"] {
                encoding.remove(channel);
            }
            set_trail_sizes(top);
        }
    }
    if let Some(Value::Object(encoding)) = top.get_mut("encoding") {
        for (channel, sort) in sorts {
            if let Some(Value::Object(channel)) = encoding.get_mut(channel) {
                channel.insert("sort".into(), sort);
            }
        }
    }
    if is_trail {
        keep_quantiles(value);
    }
    for field in fillings {
        fill_missing(value, &field);
    }
    Ok(Some(FreePath {
        places,
        order,
        vertical: !along_y,
        points,
        is_trail,
    }))
}

/// Move the points of the `hidden` paths, which have no color, to an invisible series that
/// keeps their places on the axes.
fn take_undrawn(series: &mut Series, hidden: &HashSet<usize>, is_trail: bool) -> Option<Series> {
    let hide = |series: &mut Series| {
        series.name = super::missing::NULL_LABEL.into();
        series.fill = vec![super::color_range::INVISIBLE];
        series.stroke = series.fill.clone();
        series.point_fill = None;
    };
    let groups = std::mem::take(&mut crate::layout::common::line_style(series).path_groups);
    if !hidden.is_empty() && groups.iter().all(|group| hidden.contains(group)) {
        crate::layout::common::line_style(series).path_groups = groups;
        hide(series);
        return None;
    }
    // Trails have no width there.
    if hidden.is_empty() || is_trail {
        crate::layout::common::line_style(series).path_groups = groups;
        return None;
    }
    let points = std::mem::take(&mut series.points);
    let mut undrawn = series.clone();
    let (gone, kept): (Vec<_>, Vec<_>) = groups
        .into_iter()
        .zip(points)
        .partition(|(group, _)| hidden.contains(group));
    for (series, part) in [(&mut *series, kept), (&mut undrawn, gone)] {
        let (groups, points) = part.into_iter().unzip();
        series.points = points;
        crate::layout::common::line_style(series).path_groups = groups;
    }
    hide(&mut undrawn);
    Some(undrawn)
}

/// Give the size of a trail its own default widths.
fn set_trail_sizes(top: &mut Map<String, Value>) {
    let size = top
        .get_mut("encoding")
        .and_then(|encoding| encoding.get_mut("size"))
        .and_then(Value::as_object_mut)
        .filter(|size| size.contains_key("field"));
    let Some(Value::Object(scale)) =
        size.map(|size| size.entry("scale").or_insert_with(|| Map::new().into()))
    else {
        return;
    };
    if scale.get("range").is_some_and(|range| !range.is_null()) {
        return;
    }
    for (end, width) in TRAIL_WIDTHS {
        let given = scale.entry(end).or_insert(Value::Null);
        if given.is_null() {
            *given = width.into();
        }
    }
}

/// The classes of a scale of quantiles come from the sizes that the records have, not from
/// what stands in for the missing ones. Views that share a scale have set them already.
fn keep_quantiles(unit: &mut Value) {
    use super::classes::{has_open_quantiles, has_quantiles, numbers_in, write_quantiles};
    let is_open = unit
        .get("encoding")
        .and_then(Value::as_object)
        .is_some_and(|encoding| {
            has_open_quantiles(encoding, "size") && !has_quantiles(encoding, "size")
        });
    if !is_open {
        return;
    }
    let mut numbers = numbers_in(unit, "size");
    numbers.sort_by(f64::total_cmp);
    if let Some(Value::Object(encoding)) = unit.get_mut("encoding") {
        write_quantiles(&mut [encoding], "size", &numbers);
    }
}

fn has_value(record: &Map<String, Value>, field: &str) -> bool {
    record.get(field).is_some_and(|value| !value.is_null())
}

/// What records without a value take: the first one of the others, which leaves the domain
/// as it is. There may be only `null`s, but a field that no record has is an error.
fn filling<'a>(values: impl Iterator<Item = Option<&'a Value>>) -> Option<Value> {
    let mut is_known = false;
    for value in values.flatten() {
        if !value.is_null() {
            return Some(value.clone());
        }
        is_known = true;
    }
    is_known.then(|| 0.into())
}

/// Give the records without a value of `field` its [`filling`]: the parser of points wants one. [`FreePath::apply`] does not draw
/// them.
fn fill_missing(unit: &mut Value, field: &str) {
    let Some(rows) = unit
        .get_mut("data")
        .and_then(|data| data.get_mut("values"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let Some(known) = filling(rows.iter().map(|row| row.get(field))) else {
        return;
    };
    for row in rows.iter_mut().filter_map(Value::as_object_mut) {
        if !has_value(row, field) {
            row.insert(field.to_owned(), known.clone());
        }
    }
}

/// The orders of the categories on `channels` that a sort gives them, as lists.
fn resolved_sorts<'a>(
    encoding: &Map<String, Value>,
    records: &[Map<String, Value>],
    channels: &[&'a str],
) -> Result<Vec<(&'a str, Value)>, String> {
    let is_sorted = |channel: &&&str| {
        let sort = encoding
            .get(**channel)
            .and_then(|channel| channel.get("sort"));
        matches!(
            super::channel_type(encoding, channel),
            Some("nominal" | "ordinal")
        ) && sort.is_some_and(|sort| sort.is_object() || sort.is_string())
    };
    let channels: Vec<&str> = channels.iter().filter(is_sorted).copied().collect();
    if channels.is_empty() {
        return Ok(Vec::new());
    }
    let orders = super::sort::CategoryOrders::from_encoding(encoding, None)?;
    let resolve = |channel| {
        let field = super::channel_field(encoding, channel);
        let labels = orders.channel_categories(channel, records, field.as_deref());
        (channel, super::sort::resolved_sort(labels))
    };
    Ok(channels.into_iter().map(resolve).collect())
}

/// x without its gaps, in a column of its own: the parser of points wants a value, which
/// [`FreePath::apply`] takes back.
struct Filled {
    column: String,
    values: Vec<Value>,
    /// The order of the categories of y, which may read the gaps.
    y_sort: Option<Value>,
}

fn fill_gaps(
    encoding: &Map<String, Value>,
    records: &[Map<String, Value>],
    field: &str,
    gaps: &[bool],
) -> Result<Filled, String> {
    // Any value of the data leaves the domain as it is. A view may have none at all.
    let known = gaps.iter().position(|is_gap| !is_gap);
    let values = gaps
        .iter()
        .enumerate()
        .map(|(index, is_gap)| if *is_gap { known } else { Some(index) })
        .map(|index| index.and_then(|index| records[index].get(field).cloned()))
        .map(|value| value.unwrap_or_else(|| 0.into()))
        .collect();
    let sorts = resolved_sorts(encoding, records, &["y"])?;
    let y_sort = sorts.into_iter().next().map(|(_, sort)| sort);
    Ok(Filled {
        column: super::point_scale::synthetic_field(records, "x"),
        values,
        y_sort,
    })
}

impl Filled {
    fn write(self, top: &mut Map<String, Value>) {
        if let Some(rows) = top
            .get_mut("data")
            .and_then(|data| data.get_mut("values"))
            .and_then(Value::as_array_mut)
        {
            let rows = rows.iter_mut().filter_map(Value::as_object_mut);
            for (row, value) in rows.zip(self.values) {
                row.insert(self.column.clone(), value);
            }
        }
        let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
            return;
        };
        if let Some(x) = encoding.get_mut("x").and_then(Value::as_object_mut) {
            // The default title names the field.
            if let Some(field) = x.insert("field".into(), self.column.into())
                && !x.contains_key("title")
            {
                x.insert("title".into(), field);
            }
        }
        if let Some(sort) = self.y_sort
            && let Some(y) = encoding.get_mut("y").and_then(Value::as_object_mut)
        {
            y.insert("sort".into(), sort);
        }
    }
}

impl FreePath {
    /// Connect the points of the parsed chart.
    pub(super) fn apply(
        &mut self,
        spec: &mut ChartSpec,
        styles: &super::channels::RecordStyles,
    ) -> Result<(), String> {
        let mut undrawn = Vec::new();
        for (index, series) in spec.series.iter_mut().enumerate() {
            let places = self.places.remove(&series.name).unwrap_or_default();
            if places.len() != series.points.len() {
                return Err("the records of a line do not match its points".into());
            }
            // Paths are drawn in the order of their first records.
            let mut known = HashMap::new();
            let widths = styles.of_series(index);
            let mut points: Vec<_> = places
                .into_iter()
                .zip(std::mem::take(&mut series.points))
                .enumerate()
                .map(|(index, (place, mut point))| {
                    // The size is that of a point so far.
                    point.r = None;
                    let width = widths
                        .get(index)
                        .and_then(|style| style.as_ref()?.number(super::channels::Number::Size))
                        .unwrap_or(super::TRAIL_WIDTH_PX);
                    let width = place.unsized_width.unwrap_or(match width {
                        0.0 => NO_WIDTH,
                        width => width,
                    });
                    if !width.is_nan() && !(0.0..=crate::guard::MAX_TRAIL_WIDTH_PX).contains(&width) {
                        return Err(format!(
                            "encoding.size: the width of a trail must be from 0 to {} pixels, got {width}",
                            crate::guard::MAX_TRAIL_WIDTH_PX
                        ));
                    }
                    if place.is_gap {
                        point.x = f64::NAN;
                    }
                    let (group, rank) = place.path;
                    let next = known.len();
                    let group = *known.entry((place.is_undrawn, group)).or_insert(next);
                    Ok(((group, rank), (point, width)))
                })
                .collect::<Result<_, String>>()?;
            let hidden: HashSet<usize> = known
                .into_iter()
                .filter_map(|((is_undrawn, _), group)| is_undrawn.then_some(group))
                .collect();
            // Stable: records of one rank keep the data order.
            points.sort_by_key(|(place, _)| *place);
            let groups = points.iter().map(|((group, _), _)| *group).collect();
            let (points, widths) = points.into_iter().map(|(_, point)| point).unzip();
            series.points = points;
            series.trail_widths = self.is_trail.then(|| Box::new(widths));
            series.stroke_width = 2.0;
            series.point_radius = Some(if self.points {
                super::VEGA_POINT_RADIUS
            } else {
                0.0
            });
            let style = crate::layout::common::line_style(series);
            style.show_line = true;
            style.vega_path = Some(self.order);
            style.path_groups = groups;
            // The points have no outline.
            style.points.border_width = vec![0.0];
            undrawn.extend(take_undrawn(series, &hidden, self.is_trail));
        }
        // Behind the others, as the legend and the styles count the series.
        spec.series.extend(undrawn);
        // Not one of bubbles: the sizes were widths.
        spec.kind = ChartKind::Scatter;
        Ok(())
    }

    /// Correct the default scale of x.
    pub(super) fn finish(&self, spec: &mut ChartSpec) {
        if self.vertical {
            spec.x_axis.begin_at_zero = false;
        }
    }
}
