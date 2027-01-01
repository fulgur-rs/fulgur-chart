//! Mark properties that shape the rectangles of `bar` marks and of ranged `rect` marks, and
//! the ones that move or widen a `rule`.
//!
//! - `size`, `width` and `height` set the thickness of a bar across its values, in pixels or
//!   (the last two) as a share of the band: `{"band": 0.7}`. `binSpacing` sets the gap
//!   between bins.
//! - `cornerRadius`, its four versions for single corners, and `cornerRadiusEnd` for the end
//!   that shows the value. A stack is rounded as a whole.
//! - `stroke`, `strokeWidth` and `strokeOpacity` outline the bars. With `filled: false` the
//!   colors go to the outline and leave the inside empty.
//! - `xOffset`, `yOffset`, `x2Offset` and `y2Offset` move the ends the mark runs between.
//! - `size` on a rule is its width.
//!
//! `{"value": ...}` channels of the encoding win over the mark property of the same name.
//! Marks whose own parser reads colors (ranged ones and rules) get `fill`, `stroke` and the
//! opacities here as `color` and `opacity`.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::channels::{Number, Paint, RecordColor, RecordStyle, RecordStyles};
use crate::color::parse_color;
use crate::ir::{
    ChartKind, ChartSpec, Color, VegaBarLook, VegaBarSize, VegaRulePosition, VegaRuleShape,
};

const NO_COLOR: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0.0,
};

/// The largest size, radius or offset in pixels.
const MAX_PIXELS: f64 = 32768.0;

const CORNERS: [&str; 4] = [
    "cornerRadiusTopLeft",
    "cornerRadiusTopRight",
    "cornerRadiusBottomRight",
    "cornerRadiusBottomLeft",
];

const OFFSETS: [&str; 4] = ["xOffset", "yOffset", "x2Offset", "y2Offset"];

/// What ends a mark on an axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum End {
    /// Nothing: the other end follows from the mark.
    #[default]
    Open,
    /// `x2` or `y2`.
    Encoded,
    /// The end of a bin.
    Bin,
}

/// Where the color of hollow bars comes from, which decides the outline of a whole stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ColorSource {
    /// The mark or a constant.
    #[default]
    Constant,
    Field,
    Condition,
}

#[derive(Debug, Default)]
pub(super) struct BarLook {
    is_bar: bool,
    is_rule: bool,
    size: Option<f64>,
    has_encoded_size: bool,
    /// `filled: false`: `color` paints the outline, and only `fill` the inside.
    is_hollow: bool,
    /// What the color channel reads.
    color_source: ColorSource,
    /// The alpha of the color that paints the bars, before any opacity. `None` with a
    /// constant that goes through the scale.
    color_alpha: Option<f32>,
    width: Option<VegaBarSize>,
    height: Option<VegaBarSize>,
    bin_spacing: Option<f64>,
    radius: Option<f64>,
    corners: [Option<f64>; 4],
    end_radius: Option<f64>,
    offsets: [Option<f64>; 4],
    /// The `fill` of a ranged mark or the `stroke` of a rule, where a color channel would
    /// paint it: it wins over the channel.
    fill: Option<Color>,
    stroke: Option<Color>,
    stroke_width: Option<f64>,
    stroke_opacity: f64,
    opacity: f64,
    /// `fillOpacity` of a ranged mark, `strokeOpacity` of a rule.
    part: f64,
    ends: [End; 2],
}

/// Vega-Lite's `continuousBandSize`.
const CONTINUOUS_BAND: f64 = 5.0;

/// Write what the orientation of a bar with `x2` or `y2` decides, before the aggregates and
/// scales are taken out of the unit: an aggregate on one axis points the bar along it, and
/// the numbers or times across the bar leave it room at the ends of their scale.
///
/// `config.scale.continuousPadding` takes the place of that room (`keeps_room` is false).
pub(in crate::frontend) fn write_range_orientation(view: &mut Value, keeps_room: bool) {
    let Some(view) = view.as_object_mut() else {
        return;
    };
    if super::read_mark_name(view) != Some("bar") {
        return;
    }
    let across_time = super::time_bars::across(view);
    // Vega-Lite has no places side by side at a date without a unit.
    if let Some(across) = across_time
        && let Some(encoding) = view.get_mut("encoding").and_then(Value::as_object_mut)
        && !super::time_bars::covers_units(encoding, across)
    {
        let offset = format!("{across}Offset");
        // One in pixels would move the bars, which is not supported.
        if encoding
            .get(&offset)
            .is_some_and(|definition| definition.get("value").is_none())
        {
            encoding.remove(&offset);
        }
    }
    let Some(Value::Object(encoding)) = view.get("encoding") else {
        return;
    };
    let set = |channel: &str, key: &str| {
        let value = encoding.get(channel).and_then(|all| all.get(key));
        value.is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
    };
    let reads_field = |channel: &str| set(channel, "field");
    let (has_x2, has_y2) = (reads_field("x2"), reads_field("y2"));
    if !has_x2 && !has_y2 && across_time.is_none() {
        return;
    }
    let measures = |own: &str, other: &str| set(own, "aggregate") && !set(other, "aggregate");
    let specified = view
        .get("mark")
        .and_then(|mark| mark.get("orient"))
        .and_then(Value::as_str);
    let is_number = |channel: &str| {
        encoding
            .get(channel)
            .and_then(|definition| definition.get("type"))
            .and_then(Value::as_str)
            == Some("quantitative")
    };
    // A constant across the bar leaves the orientation to the mark.
    let reads_records = |channel: &str| {
        let field = encoding.get(channel).and_then(|all| all.get("field"));
        let field = field.and_then(Value::as_str);
        field.is_some_and(|field| !super::fields::is_constant(field))
    };
    let by_aggregate = if reads_records("x") && measures("y", "x") {
        Some("vertical")
    } else if reads_records("y") && measures("x", "y") {
        Some("horizontal")
    } else {
        None
    };
    let orient = if let Some(across) = across_time {
        if across == "x" {
            "vertical"
        } else {
            "horizontal"
        }
    } else if reads_field("x") && set("x", "bin") {
        "vertical"
    } else if by_aggregate.is_none() && reads_field("y") && set("y", "bin") {
        "horizontal"
    } else if let Some(orient) = by_aggregate.or(specified) {
        orient
    } else if has_x2 && has_y2 {
        return;
    } else if has_y2 {
        "vertical"
    } else {
        "horizontal"
    };
    let across = if orient == "vertical" { "x" } else { "y" };
    let is_time = encoding
        .get(across)
        .and_then(|definition| definition.get("type"))
        .and_then(Value::as_str)
        == Some("temporal");
    let is_padded = (is_number(across) || is_time)
        && !set(across, "bin")
        && !set(across, "timeUnit")
        && !super::time_bars::covers_units(encoding, across);
    let given = across_time
        .filter(|_| specified.is_none())
        .and(Some(orient));
    let by_aggregate = by_aggregate.or(given).map(Value::from);
    if is_padded
        && let Some(Value::Object(definition)) = view
            .get_mut("encoding")
            .and_then(|encoding| encoding.get_mut(across))
        && let Value::Object(scale) = definition
            .entry("scale")
            .or_insert_with(|| Value::Object(Map::new()))
    {
        if keeps_room {
            scale.entry("padding").or_insert(CONTINUOUS_BAND.into());
        }
        if !is_time && !scale.contains_key("domain") {
            scale.entry("zero").or_insert(false.into());
        }
    }
    if let Some(orient) = by_aggregate
        && let Some(mark) = view.get_mut("mark")
    {
        if let Value::String(name) = mark {
            *mark = serde_json::json!({"type": std::mem::take(name)});
        }
        if let Value::Object(mark) = mark {
            mark.insert("orient".into(), orient);
        }
    }
}

/// Take the properties out of the mark of a unit.
pub(super) fn take_bar_look(top: &mut Map<String, Value>) -> Result<Option<BarLook>, String> {
    let is_ranged = super::is_ranged_bar_or_rect(top);
    let name = super::read_mark_name(top).unwrap_or_default();
    let (is_bar, is_rule) = (name == "bar", name == "rule");
    if !is_bar && !is_rule && !is_ranged {
        return Ok(None);
    }
    let mut look = BarLook {
        is_bar,
        is_rule,
        ..Default::default()
    };
    for (end, channel) in look.ends.iter_mut().zip(["x", "y"]) {
        *end = end_of(top, channel);
    }
    let own_colors = is_ranged || is_rule;
    let channels: &[&str] = if is_rule {
        // A line has no fill.
        &["size", "stroke", "strokeWidth", "strokeOpacity", "opacity"]
    } else if is_ranged {
        &[
            "size",
            "stroke",
            "strokeWidth",
            "strokeOpacity",
            "fill",
            "opacity",
            "fillOpacity",
        ]
    } else if is_hollow(top) {
        // The parser of bars would paint them as the color.
        &[
            "size",
            "stroke",
            "strokeWidth",
            "strokeOpacity",
            "fill",
            "fillOpacity",
        ]
    } else {
        &["size", "stroke", "strokeWidth", "strokeOpacity"]
    };
    let mut encoded = take_values(top, channels)?;
    if !own_colors {
        // The parser of the mark fades the fill by this channel, and the outline fades with it.
        let opacity = top
            .get("encoding")
            .and_then(|encoding| encoding.get("opacity")?.get("value"))
            .filter(|opacity| !opacity.is_null());
        if let Some(opacity) = opacity {
            encoded.insert("opacity".into(), opacity.clone());
        }
    }
    let has_color = top
        .get("encoding")
        .and_then(|encoding| encoding.get("color"))
        .is_some_and(|color| !color.is_null());
    let color = top
        .get("encoding")
        .and_then(|encoding| encoding.get("color"));
    let of_color = |key: &str| {
        let value = color.and_then(|color| color.get(key));
        value.filter(|value| !value.is_null())
    };
    look.color_source = if of_color("condition").is_some() {
        ColorSource::Condition
    } else if of_color("aggregate").is_some()
        || of_color("field")
            .and_then(Value::as_str)
            .is_some_and(|field| !super::fields::is_constant(field))
    {
        ColorSource::Field
    } else {
        ColorSource::Constant
    };
    if of_color("field").is_none() {
        let own = of_color("value").or_else(|| top.get("mark")?.get("color"));
        let own = own.and_then(Value::as_str).and_then(parse_color);
        look.color_alpha = Some(own.map_or(1.0, |color| color.a));
    }
    let mut mark = match top.get_mut("mark") {
        Some(Value::Object(mark)) => std::mem::take(mark),
        Some(Value::String(name)) if own_colors || !encoded.is_empty() => {
            Map::from_iter([("type".to_string(), Value::String(std::mem::take(name)))])
        }
        _ => return Ok(None),
    };
    // An offset channel takes the place of the offset of the mark.
    let has_offset = ["xOffset", "yOffset"].map(|channel| {
        let definition = top.get("encoding").and_then(|all| all.get(channel));
        definition.is_some_and(|definition| !definition.is_null())
    });
    let result = look.read(&mut mark, &mut encoded, own_colors, has_color);
    let units = ["x", "y"].map(|channel| {
        let encoding = top.get("encoding").and_then(Value::as_object);
        encoding.is_some_and(|encoding| super::time_bars::covers_units(encoding, channel))
    });
    // A share of a bin does not count where the data lists both of its ends, and neither
    // does one of the whole view.
    let is_rect = !is_bar && is_ranged;
    for (channel, extent, name) in [
        ("x", &mut look.width, "width"),
        ("y", &mut look.height, "height"),
    ] {
        let definition = top.get("encoding").and_then(|all| all.get(channel));
        let definition = definition.filter(|definition| !definition.is_null());
        // Bins made here are named after the field.
        let field = definition.and_then(|definition| definition.get("field")?.as_str());
        let is_binned = look.ends[usize::from(channel == "y")] == End::Bin
            && field.is_none_or(|field| super::bin::binned_source(field).is_none())
            && !units[usize::from(channel == "y")];
        let is_whole = is_rect && definition.is_none();
        match extent {
            Some(VegaBarSize::Band(_)) if is_binned || is_whole => *extent = None,
            Some(VegaBarSize::Pixels(_)) if is_whole => {
                return Err(format!(
                    "mark.{name} on a rect without encoding.{channel} is not supported yet"
                ));
            }
            _ => {}
        }
    }
    for (offset, _) in look
        .offsets
        .iter_mut()
        .zip(has_offset)
        .filter(|(_, has)| *has)
    {
        *offset = None;
    }
    let color = encoded.remove("color");
    top.insert("mark".into(), Value::Object(mark));
    if let Some(color) = color
        && let Some(Value::Object(encoding)) = top.get_mut("encoding")
    {
        encoding.insert("color".into(), serde_json::json!({"value": color}));
    }
    result?;
    if is_bar && !is_ranged && look.stroke.is_some() && look.stroke_width != Some(0.0) {
        reject_added_records(top)?;
    }
    Ok(Some(look))
}

/// Vega outlines the bar of every record. The parser draws one bar for all records that
/// share a category and a series, which would lose the lines between them.
fn reject_added_records(top: &Map<String, Value>) -> Result<(), String> {
    if super::aggregate::has_aggregate(top) {
        return Ok(());
    }
    let (Some(encoding), Some(records)) = (
        top.get("encoding").and_then(Value::as_object),
        top.get("data")
            .and_then(|data| data.get("values"))
            .and_then(Value::as_array),
    ) else {
        return Ok(());
    };
    let objects = || records.iter().filter_map(Value::as_object);
    // The parser reports an invalid orientation.
    let Ok(horizontal) = super::bar_is_horizontal(top.get("mark"), encoding, objects()) else {
        return Ok(());
    };
    let category = if horizontal { "y" } else { "x" };
    let fields = [category, "color", "xOffset", "yOffset"]
        .map(|channel| encoding.get(channel)?.get("field")?.as_str());
    let mut seen = HashSet::with_capacity(records.len());
    for record in objects() {
        let key = fields.map(|field| Some(record.get(field?)?.to_string()));
        if !seen.insert(key) {
            return Err("stroke on bars that add up several records is not supported yet".into());
        }
    }
    Ok(())
}

/// Whether the mark has `filled: false`.
pub(super) fn is_hollow(top: &Map<String, Value>) -> bool {
    top.get("mark").and_then(|mark| mark.get("filled")) == Some(&Value::Bool(false))
}

fn end_of(top: &Map<String, Value>, channel: &str) -> End {
    let definition = |name: &str| {
        let definition = top.get("encoding")?.get(name)?;
        definition.as_object()
    };
    let is_bin = definition(channel)
        .and_then(|definition| definition.get("bin"))
        .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)));
    let covers_units = top
        .get("encoding")
        .and_then(Value::as_object)
        .is_some_and(|encoding| super::time_bars::covers_units(encoding, channel));
    if is_bin || covers_units {
        End::Bin
    } else if definition(&format!("{channel}2")).is_some() {
        End::Encoded
    } else {
        End::Open
    }
}

/// Take the `{"value": ...}` channels that the parsers of the marks do not read.
fn take_values(top: &mut Map<String, Value>, names: &[&str]) -> Result<Map<String, Value>, String> {
    let mut values = Map::new();
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(values);
    };
    for name in names {
        let is_value = encoding
            .get(*name)
            .and_then(Value::as_object)
            .is_some_and(|channel| channel.len() == 1 && channel.contains_key("value"));
        if is_value && let Some(Value::Object(mut channel)) = encoding.remove(*name) {
            let value = channel.remove("value").unwrap_or_default();
            if value.is_null() {
                return Err(format!("encoding.{name}.value must not be null"));
            }
            values.insert((*name).to_string(), value);
        }
    }
    Ok(values)
}

impl BarLook {
    fn read(
        &mut self,
        mark: &mut Map<String, Value>,
        encoded: &mut Map<String, Value>,
        own_colors: bool,
        has_color: bool,
    ) -> Result<(), String> {
        for (slot, name) in self.offsets.iter_mut().zip(OFFSETS) {
            *slot = number(mark, name, -MAX_PIXELS)?;
        }
        if own_colors {
            // The parser of the mark reads `opacity` as the one of everything it paints.
            mark.remove("tooltip");
        }
        self.opacity = share(encoded, "opacity", "encoding.opacity.value")?
            .or(share_of(mark, "opacity")?)
            .unwrap_or(1.0);
        self.stroke_opacity = share(encoded, "strokeOpacity", "encoding.strokeOpacity.value")?
            .or(share(mark, "strokeOpacity", "mark.strokeOpacity")?)
            .unwrap_or(1.0);
        if self.is_rule {
            return self.read_rule(mark, encoded, has_color);
        }
        let size = number(mark, "size", 0.0)?;
        let encoded_size = encoded_number(encoded, "size")?;
        self.has_encoded_size = encoded_size.is_some();
        self.size = encoded_size.or(size);
        if self.size == Some(0.0) {
            return Err("size 0 is not supported on bar marks yet".into());
        }
        self.width = extent(mark, "width")?;
        self.height = extent(mark, "height")?;
        self.radius = number(mark, "cornerRadius", 0.0)?;
        for (slot, name) in self.corners.iter_mut().zip(CORNERS) {
            *slot = number(mark, name, 0.0)?;
        }
        if self.is_bar {
            self.bin_spacing = number(mark, "binSpacing", 0.0)?;
            self.end_radius = number(mark, "cornerRadiusEnd", 0.0)?;
        }
        self.is_hollow = match mark.remove("filled") {
            None => false,
            // With a null here, Vega-Lite leaves bars without their default color.
            Some(Value::Bool(filled)) => !filled,
            Some(_) => return Err("mark.filled must be a boolean".into()),
        };
        let without_stroke = self.is_hollow && mark.get("stroke").is_some_and(Value::is_null);
        let stroke = color(mark, "stroke", "mark.stroke")?.or(without_stroke.then_some(NO_COLOR));
        self.stroke = color(encoded, "stroke", "encoding.stroke.value")?.or(stroke);
        let width = number(mark, "strokeWidth", 0.0)?;
        self.stroke_width = encoded_number(encoded, "strokeWidth")?.or(width);
        if self.is_hollow {
            let fill = color(mark, "fill", "mark.fill")?;
            self.fill = color(encoded, "fill", "encoding.fill.value")?.or(fill);
            let part = share(mark, "fillOpacity", "mark.fillOpacity")?;
            let part = share(encoded, "fillOpacity", "encoding.fillOpacity.value")?.or(part);
            self.part = part.unwrap_or(1.0);
            if own_colors {
                mark.insert("opacity".into(), Value::from(self.opacity));
            }
        } else if own_colors {
            let fill = mark.remove("fill").map(none_if_null);
            if let Some(fill) = encoded.remove("fill") {
                encoded.insert("color".into(), fill);
            } else if has_color {
                self.fill = fill
                    .map(|fill| checked_color(&fill, "mark.fill"))
                    .transpose()?;
            } else if let Some(fill) = fill {
                mark.insert("color".into(), fill);
            }
            let part = share(mark, "fillOpacity", "mark.fillOpacity")?;
            let part = share(encoded, "fillOpacity", "encoding.fillOpacity.value")?.or(part);
            self.part = part.unwrap_or(1.0);
            mark.insert("opacity".into(), Value::from(self.opacity));
        }
        Ok(())
    }

    /// A rule is painted by its stroke alone.
    fn read_rule(
        &mut self,
        mark: &mut Map<String, Value>,
        encoded: &mut Map<String, Value>,
        has_color: bool,
    ) -> Result<(), String> {
        let stroke = mark.remove("stroke").map(none_if_null);
        if let Some(stroke) = encoded.remove("stroke") {
            encoded.insert("color".into(), stroke);
        } else if has_color {
            self.fill = stroke
                .map(|stroke| checked_color(&stroke, "mark.stroke"))
                .transpose()?;
        } else if let Some(stroke) = stroke {
            mark.insert("color".into(), stroke);
        }
        self.part = self.stroke_opacity;
        mark.insert("opacity".into(), Value::from(self.opacity));
        // The size channel is the width of a rule, and wins over `strokeWidth`.
        let size = number(mark, "size", 0.0)?;
        let width = encoded_number(encoded, "strokeWidth")?;
        let width = encoded_number(encoded, "size")?.or(width);
        let own_width = mark
            .get("strokeWidth")
            .is_some_and(|width| !width.is_null());
        if let Some(width) = width.or(size.filter(|_| !own_width)) {
            mark.insert("strokeWidth".into(), Value::from(width));
        }
        Ok(())
    }

    /// Give the parsed bars their look. `parsed_as` has the place of each series in `records`,
    /// and `scale_alpha` is that of the first series before any opacity.
    pub(super) fn apply(
        &self,
        spec: &mut ChartSpec,
        records: &RecordStyles,
        parsed_as: &[usize],
        scale_alpha: f32,
    ) -> Result<(), String> {
        // Set where Vega-Lite stacks the bars of a position.
        let stacks = [&spec.x_axis, &spec.y_axis]
            .map(|axis| axis.ticks.vega.as_ref().is_some_and(|vega| vega.from_zero));
        let has_outline = match self.stroke {
            Some(stroke) => !self.is_hollow || stroke != NO_COLOR,
            None => self.is_hollow,
        } && self.stroke_width != Some(0.0);
        let mut look = VegaBarLook {
            end_radius: self.end_radius,
            stroke_width: has_outline.then(|| self.stroke_width.unwrap_or(1.0)),
            ..Default::default()
        };
        for (slot, corner) in look.radii.iter_mut().zip(self.corners) {
            *slot = corner.or(self.radius).unwrap_or(0.0);
        }
        let stroke = |opacity: f64| {
            let mut stroke = self.stroke.unwrap_or(NO_COLOR);
            stroke.a *= (opacity * self.stroke_opacity) as f32;
            stroke
        };
        look.outline = look.stroke_width.map(|_| stroke(1.0));
        if self.is_hollow && self.stroke.is_none() {
            look.outline = look
                .stroke_width
                .and_then(|_| self.common_color(spec, records, parsed_as, scale_alpha));
        }
        match &mut spec.kind {
            ChartKind::Bar { horizontal, .. } => {
                let value = usize::from(!*horizontal);
                look.thickness = self.thickness(*horizontal)?;
                look.stacked = stacks[value];
                self.check_outline(&look)?;
                look.offset[value] = self.offsets[value].unwrap_or(0.0);
                look.across = self.offsets[1 - value].unwrap_or(0.0);
                if !self.is_hollow
                    && look
                        == (VegaBarLook {
                            stacked: look.stacked,
                            ..Default::default()
                        })
                {
                    return Ok(());
                }
                for (series, parsed_as) in spec.series.iter_mut().zip(parsed_as) {
                    series.bar_geometry.get_or_insert_default().vega = Some(look);
                    if self.is_hollow {
                        let records = records.of_series(*parsed_as);
                        let painted = std::mem::take(&mut series.fill);
                        (series.fill, series.stroke) = painted
                            .into_iter()
                            .enumerate()
                            .map(|(index, color)| {
                                self.hollow(color, records.get(index).and_then(Option::as_ref))
                            })
                            .collect::<Result<Vec<_>, _>>()?
                            .into_iter()
                            .unzip();
                        continue;
                    }
                    if look.stroke_width.is_none() {
                        continue;
                    }
                    let own = |record: &Option<RecordStyle>| {
                        let opacity = record.as_ref()?.number(Number::Opacity);
                        Some(stroke(opacity?))
                    };
                    let records = records.of_series(*parsed_as);
                    series.stroke = if records.iter().any(|record| own(record).is_some()) {
                        let count = series.values.len();
                        (0..count)
                            .map(|index| {
                                let own = records.get(index).and_then(own);
                                own.unwrap_or_else(|| stroke(self.opacity))
                            })
                            .collect()
                    } else {
                        vec![stroke(self.opacity)]
                    };
                }
            }
            ChartKind::VegaRule(data) => {
                let Some(first) = data.segments.first() else {
                    return Ok(());
                };
                for (side, (start, end)) in [(first.x1, first.x2), (first.y1, first.y2)]
                    .into_iter()
                    .enumerate()
                {
                    let own = self.offsets[side].unwrap_or(0.0);
                    look.offset[side] = own;
                    if is_whole_axis(start) {
                        // One line in the middle, or a mark that ends at the plot area.
                        if start == end {
                            look.offset[side + 2] = own;
                        }
                        continue;
                    }
                    look.offset[side + 2] = match self.ends[side] {
                        End::Encoded => self.offsets[side + 2].unwrap_or(0.0),
                        End::Bin => self.offsets[side + 2].unwrap_or(own),
                        End::Open if stacks[side] => own,
                        // From where the scale puts zero.
                        End::Open if starts_at_base(end) => 0.0,
                        End::Open => own,
                    };
                }
                if let VegaRuleShape::Rect {
                    x_ranged,
                    y_ranged,
                    x_spacing,
                    y_spacing,
                    ..
                } = &mut data.shape
                {
                    if let Some(own) = self.bin_spacing {
                        for spacing in [x_spacing, y_spacing] {
                            *spacing = spacing.map(|_| own);
                        }
                    }
                    look.upright = if self.is_bar && *y_ranged && self.ends[1] == End::Open {
                        Some(true)
                    } else if self.is_bar && *x_ranged && self.ends[0] == End::Open {
                        Some(false)
                    } else {
                        None
                    };
                    look.stacked = look.upright.is_some_and(|y| stacks[usize::from(y)]);
                    self.check_outline(&look)?;
                    look.thickness = match (look.upright, self.ends) {
                        (Some(upright), _) => self.thickness(!upright)?,
                        (None, [End::Encoded, End::Encoded]) => None,
                        (None, [End::Encoded, _]) => {
                            self.across(self.height, self.ends[1] == End::Bin)
                        }
                        (None, [_, End::Encoded]) => {
                            self.across(self.width, self.ends[0] == End::Bin)
                        }
                        (None, _) if self.width.is_some() || self.height.is_some() => {
                            return Err("mark.width and mark.height are not supported on a rect \
                                 with bins on both axes yet"
                                .into());
                        }
                        (None, _) => None,
                    };
                    if look.upright.is_none()
                        && let Some(radius) = look.end_radius.take()
                    {
                        // Both ends of the bar show a value.
                        look.radii = self.corners.map(|corner| corner.unwrap_or(radius));
                    }
                    for (index, segment) in data.segments.iter_mut().enumerate() {
                        let opacity = records
                            .row(index)
                            .and_then(|record| record.number(Number::Opacity))
                            .unwrap_or(self.opacity);
                        segment.stroke = stroke(opacity);
                    }
                } else {
                    look.radii = [0.0; 4];
                }
                if self.is_hollow {
                    for (index, segment) in data.segments.iter_mut().enumerate() {
                        (segment.color, segment.stroke) =
                            self.hollow(segment.color, records.row(index))?;
                    }
                } else {
                    let (paint, part) = if self.is_rule {
                        (Paint::Stroke, Number::StrokeOpacity)
                    } else {
                        (Paint::Fill, Number::FillOpacity)
                    };
                    for (index, segment) in data.segments.iter_mut().enumerate() {
                        let record = records.row(index);
                        let number = |number| record.and_then(|record| record.number(number));
                        let encoded = record.and_then(|record| record.paint(paint));
                        let unpainted = matches!(encoded, None | Some(RecordColor::Default));
                        if let Some(fill) = self.fill.filter(|_| unpainted) {
                            segment.color = fill;
                            segment.color.a *=
                                number(Number::Opacity).unwrap_or(self.opacity) as f32;
                        }
                        segment.color.a *= number(part).unwrap_or(self.part) as f32;
                    }
                }
                data.look = look;
            }
            _ => {}
        }
        Ok(())
    }

    /// Vega tests a condition once more for the whole of a rounded stack, without a record.
    fn check_outline(&self, look: &VegaBarLook) -> Result<(), String> {
        if self.is_hollow
            && self.stroke.is_none()
            && self.color_source == ColorSource::Condition
            && look.stroke_width.is_some()
            && look.rounds_stacks()
        {
            return Err(
                "encoding.color.condition is not supported on rounded stacks with filled false yet"
                    .into(),
            );
        }
        Ok(())
    }

    /// The color that a hollow bar takes from its mark, for the outline around a whole stack.
    /// The opacity of the bars leaves that alone, and a field gives it no color.
    fn common_color(
        &self,
        spec: &ChartSpec,
        records: &RecordStyles,
        parsed_as: &[usize],
        scale_alpha: f32,
    ) -> Option<Color> {
        if self.color_source == ColorSource::Field {
            return None;
        }
        let whole = |alpha: f32| alpha * self.stroke_opacity as f32;
        if let ChartKind::VegaRule(data) = &spec.kind {
            let color = data.segments.first()?.stroke;
            return Some(Color {
                a: whole(color.a),
                ..color
            });
        }
        let color = spec.series.first()?.fill_at(0);
        let record = parsed_as.first().map(|series| records.of_series(*series));
        let record = record.and_then(|records| records.first()?.as_ref());
        let opacity = record.and_then(|record| record.number(Number::Opacity));
        let opacity = opacity.unwrap_or(self.opacity) as f32;
        let alpha = if opacity > 0.0 {
            color.a / opacity
        } else {
            self.color_alpha.unwrap_or(scale_alpha)
        };
        Some(Color {
            a: whole(alpha),
            ..color
        })
    }

    /// The inside and the outline of a hollow bar that would be painted in `color`, which has
    /// its opacity already.
    fn hollow(&self, color: Color, record: Option<&RecordStyle>) -> Result<(Color, Color), String> {
        if record.is_some_and(|record| record.paint(Paint::Fill).is_some()) {
            return Err("encoding.fill from data is not supported with filled false yet".into());
        }
        if record.is_some_and(|record| record.number(Number::FillOpacity).is_some()) {
            return Err(
                "encoding.fillOpacity from data is not supported with filled false yet".into(),
            );
        }
        let opacity = record.and_then(|record| record.number(Number::Opacity));
        let opacity = opacity.unwrap_or(self.opacity);
        let faded = |color: Color, opacity: f64| Color {
            a: color.a * opacity as f32,
            ..color
        };
        let fill = self.fill.map_or(Color { a: 0.0, ..color }, |fill| {
            faded(fill, opacity * self.part)
        });
        let stroke = self
            .stroke
            .map_or(faded(color, self.stroke_opacity), |stroke| {
                faded(stroke, opacity * self.stroke_opacity)
            });
        Ok((fill, stroke))
    }

    fn across(&self, own: Option<VegaBarSize>, is_bin: bool) -> Option<VegaBarSize> {
        if is_bin && !self.has_encoded_size && matches!(own, Some(VegaBarSize::Band(_))) {
            return own;
        }
        let size = self.size.filter(|_| self.is_bar);
        size.map(VegaBarSize::Pixels).or(own)
    }

    /// The thickness of bars that show values from zero.
    fn thickness(&self, horizontal: bool) -> Result<Option<VegaBarSize>, String> {
        let (own, along, name) = if horizontal {
            (self.height, self.width, "width")
        } else {
            (self.width, self.height, "height")
        };
        let is_bin = self.ends[usize::from(horizontal)] == End::Bin;
        if along.is_some() {
            return Err(format!(
                "mark.{name} is not supported along the values of a bar yet"
            ));
        }
        Ok(self.across(own, is_bin))
    }
}

fn is_whole_axis(position: VegaRulePosition) -> bool {
    matches!(
        position,
        VegaRulePosition::FullAxisStart
            | VegaRulePosition::FullAxisCenter
            | VegaRulePosition::FullAxisEnd
    )
}

fn starts_at_base(position: VegaRulePosition) -> bool {
    matches!(
        position,
        VegaRulePosition::Baseline | VegaRulePosition::DomainStart
    )
}

/// A `null` paint draws nothing.
fn none_if_null(paint: Value) -> Value {
    if paint.is_null() {
        "transparent".into()
    } else {
        paint
    }
}

fn checked_number(value: &Value, least: f64, path: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|value| (least..=MAX_PIXELS).contains(value))
        .ok_or_else(|| format!("{path} must be a number from {least} to {MAX_PIXELS}"))
}

fn take(object: &mut Map<String, Value>, key: &str) -> Option<Value> {
    object.remove(key).filter(|value| !value.is_null())
}

fn number(mark: &mut Map<String, Value>, key: &str, least: f64) -> Result<Option<f64>, String> {
    take(mark, key)
        .map(|value| checked_number(&value, least, &format!("mark.{key}")))
        .transpose()
}

fn encoded_number(encoded: &mut Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    take(encoded, key)
        .map(|value| checked_number(&value, 0.0, &format!("encoding.{key}.value")))
        .transpose()
}

/// `width` or `height`: pixels, or a share of the band.
fn extent(mark: &mut Map<String, Value>, key: &str) -> Result<Option<VegaBarSize>, String> {
    let path = format!("mark.{key}");
    match take(mark, key) {
        None => Ok(None),
        Some(Value::Object(size)) => {
            super::check_object(&size, &["band"], &path)?;
            let band = size.get("band").and_then(Value::as_f64);
            band.filter(|band| (0.0..=100.0).contains(band))
                .map(|band| Some(VegaBarSize::Band(band)))
                .ok_or_else(|| format!("{path}.band must be a number from 0 to 100"))
        }
        Some(value) => match checked_number(&value, 0.0, &path)? {
            0.0 => Err(format!("{path} 0 is not supported yet")),
            pixels => Ok(Some(VegaBarSize::Pixels(pixels))),
        },
    }
}

fn share(object: &mut Map<String, Value>, key: &str, path: &str) -> Result<Option<f64>, String> {
    take(object, key)
        .map(|value| checked_share(&value, path))
        .transpose()
}

/// The same for a property that stays for the parser of the mark.
fn share_of(mark: &Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    mark.get(key)
        .filter(|value| !value.is_null())
        .map(|value| checked_share(value, &format!("mark.{key}")))
        .transpose()
}

fn checked_share(value: &Value, path: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|value| (0.0..=1.0).contains(value))
        .ok_or_else(|| format!("{path} must be a number from 0 to 1"))
}

fn color(object: &mut Map<String, Value>, key: &str, path: &str) -> Result<Option<Color>, String> {
    take(object, key)
        .map(|value| checked_color(&value, path))
        .transpose()
}

fn checked_color(value: &Value, path: &str) -> Result<Color, String> {
    value
        .as_str()
        .and_then(parse_color)
        .ok_or_else(|| format!("{path} must be a valid color"))
}
