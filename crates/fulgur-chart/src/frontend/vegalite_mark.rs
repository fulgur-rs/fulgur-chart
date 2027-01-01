//! Vega-Lite mark style properties on `bar`, `area`, `line`, `trail`, `point`, `circle` and
//! `square` marks.
//!
//! - `color` colors the mark (fill for filled marks, stroke for lines), and `fill` /
//!   `stroke` set one side. A `color` field in `encoding` wins over `color`, and the `fill`
//!   or `stroke` that it paints wins over the field, as in Vega-Lite. Legends keep the
//!   colors of the field.
//! - `opacity`, `fillOpacity` and `strokeOpacity` (0 to 1) scale the alpha.
//! - `strokeWidth` sets the line or symbol outline width.
//! - `filled: false` draws `point`, `circle` and `square` symbols as outlines, which is the
//!   default of `point`. Symbols are drawn at opacity 0.7 unless `opacity` or
//!   `mark.fillOpacity` is given or the encoding aggregates, and only an explicit `stroke` outlines a filled one.
//! - `tooltip` is interactive and ignored.
//! - Constant `{"value": ...}` channels in `encoding` (`color`, `fill`, `stroke`, `opacity`,
//!   `fillOpacity`, `strokeOpacity`, `strokeWidth`) win over the mark property, as in
//!   Vega-Lite.
//!
//! The properties are taken out of the mark before it is parsed and applied to the parsed
//! chart. Ranged (`x2` / `y2`) specs keep their own mark handling.

use super::bar_look::{BarLook, take_bar_look};
use super::channels::{Number, Paint, RecordColor, RecordStyle, RecordStyles};
use crate::color::parse_color;
use crate::ir::{
    ChartKind, ChartSpec, Color, DatasetLineStyle, DatasetPointStyle, PointMarkerOptions,
    VegaArcLook, VegaGradient,
};
use serde_json::{Map, Value};
use std::sync::Arc;

/// Vega-Lite's default opacity of `point`, `circle`, `square` and `tick` marks.
pub(in crate::frontend) const DEFAULT_SYMBOL_OPACITY: f64 = 0.7;

/// Vega's default `strokeWidth` of symbol marks.
pub(in crate::frontend) const DEFAULT_SYMBOL_STROKE_WIDTH: f64 = 2.0;

/// Vega-Lite's default `size` of symbol marks, in square pixels.
const DEFAULT_SYMBOL_SIZE: f64 = 30.0;
/// The most pixels a line is moved.
const MAX_OFFSET: f64 = 10_000.0;

/// Vega's own default `size` of symbols, where Vega-Lite's does not apply.
const VEGA_SYMBOL_SIZE: f64 = 64.0;

/// Whether a mark is filled when `mark.filled` is not given.
fn filled_by_default(mark: &str) -> bool {
    !matches!(mark, "line" | "point")
}

/// Vega-Lite fades symbols only when the encoding does not aggregate. Composed views
/// resolve aggregates before [`take_mark_style`] runs, so this first writes the opacity of
/// an aggregated symbol mark into the mark itself.
pub(in crate::frontend) fn write_aggregate_opacity(top: &mut Map<String, Value>) {
    let is_symbol = matches!(
        super::read_mark_name(top),
        Some("point" | "circle" | "square" | "tick")
    );
    let aggregates = top
        .get("encoding")
        .and_then(Value::as_object)
        .is_some_and(|encoding| {
            encoding.values().any(|channel| {
                channel
                    .get("aggregate")
                    .is_some_and(|aggregate| !aggregate.is_null())
            })
        });
    if !is_symbol || !aggregates {
        return;
    }
    let Some(mark) = top.get_mut("mark") else {
        return;
    };
    if let Value::String(name) = mark {
        let name = std::mem::take(name);
        *mark = Value::Object(Map::from_iter([("type".to_string(), Value::String(name))]));
    }
    if let Value::Object(mark) = mark
        && mark.get("opacity").is_none_or(Value::is_null)
    {
        mark.insert("opacity".into(), Value::from(1));
    }
}

/// Limits of gradients: how many stops, and how far the ends lie from the shape.
const MAX_GRADIENT_STOPS: usize = 256;
const MAX_GRADIENT_END: f64 = 1000.0;

/// Style keys each mark takes.
fn supported_keys(mark: &str) -> Option<&'static [&'static str]> {
    Some(match mark {
        "bar" | "area" | "trail" => &["color", "fill", "opacity", "fillOpacity"],
        "line" => &[
            "color",
            "stroke",
            "opacity",
            "strokeOpacity",
            "strokeWidth",
            "fill",
            "fillOpacity",
            "xOffset",
            "yOffset",
        ],
        "point" | "circle" | "square" => &[
            "color",
            "fill",
            "stroke",
            "opacity",
            "fillOpacity",
            "strokeOpacity",
            "strokeWidth",
            "filled",
            "size",
            "angle",
        ],
        "arc" => &[
            "color",
            "fill",
            "stroke",
            "opacity",
            "fillOpacity",
            "strokeOpacity",
            "strokeWidth",
            "filled",
        ],
        _ => return None,
    })
}

/// Mark style properties removed from a unit spec.
#[derive(Debug, Default)]
pub(in crate::frontend) struct MarkStyle {
    mark: &'static str,
    has_color_field: bool,
    color: Option<Color>,
    fill: Option<Color>,
    stroke: Option<Color>,
    opacity: Option<f64>,
    fill_opacity: Option<f64>,
    stroke_opacity: Option<f64>,
    stroke_width: Option<f64>,
    filled: Option<bool>,
    /// The area of a symbol, and its turn in degrees.
    size: Option<f64>,
    angle: Option<f64>,
    /// Pixels a line is moved.
    offset: (f64, f64),
    /// `fill` / `stroke` came from an encoding value, which wins over a color field
    /// (Vega-Lite drops the color encoding then), unlike the mark property.
    fill_encoded: bool,
    stroke_encoded: bool,
    /// An explicit `fill: null` / `stroke: null` on the mark: as in Vega-Lite, the one that
    /// `color` would paint is then not drawn.
    fill_null: bool,
    stroke_null: bool,
    /// An area with a `point` or `line` overlay: Vega-Lite then draws the area itself at
    /// opacity 0.7 unless `mark.opacity` or `mark.fillOpacity` is given.
    area_overlay: bool,
    /// `mark.fillOpacity` was given (an `encoding.fillOpacity` value does not count).
    mark_fill_opacity: bool,
    /// A line or area with `mark.point: true`.
    point_overlay: bool,
    /// `encoding.opacity.value`. Vega-Lite's overlay layers share the encoding but take no
    /// opacity from the mark, so this alone fades the overlay line and points.
    encoding_opacity: Option<f64>,
    /// `encoding.fillOpacity.value`: the overlay points are filled, so it reaches them too.
    encoding_fill_opacity: Option<f64>,
    /// The gradients of `mark.color` and `mark.fill`, whose first colors stand in for them.
    color_gradient: Option<Arc<VegaGradient>>,
    fill_gradient: Option<Arc<VegaGradient>>,
    /// `encoding.color.value`. Unlike `mark.color`, the overlay layers share it.
    encoding_color: Option<Color>,
    /// `mark.clip`, on the marks that do not read it themselves.
    clip: bool,
    bar: Option<BarLook>,
}

impl MarkStyle {
    fn is_filled(&self) -> bool {
        self.mark != "line" && self.filled.unwrap_or(filled_by_default(self.mark))
    }
}

/// Vega-Lite's normalization: drop `encoding.color` when the channel it drives (the fill of
/// filled marks, the stroke of lines and hollow symbols) has an explicit `{"value": ...}`.
/// Runs before legends, aggregation and grouping see the color field.
pub(in crate::frontend) fn drop_overridden_color(value: &mut Value) {
    if color_is_overridden(value)
        && let Some(Value::Object(encoding)) = value.get_mut("encoding")
    {
        encoding.remove("color");
    }
}

/// Turns a constant `encoding.size` of a line into its `strokeWidth`, over which it wins.
pub(in crate::frontend) fn write_line_size(value: &mut Value) -> Result<(), String> {
    let mark = value.get("mark");
    let name = mark.and_then(|mark| mark.get("type").unwrap_or(mark).as_str());
    if name != Some("line") {
        return Ok(());
    }
    let has_points = mark
        .and_then(|mark| mark.get("point"))
        .is_some_and(|point| !matches!(point, Value::Null | Value::Bool(false)));
    let encoding = value.get_mut("encoding").and_then(Value::as_object_mut);
    let Some((encoding, size)) = encoding.and_then(|encoding| {
        let size = encoding.get("size")?.clone();
        Some((encoding, size))
    }) else {
        return Ok(());
    };
    if size.is_null() {
        encoding.shift_remove("size");
        return Ok(());
    }
    let Some(width) = size
        .as_object()
        .filter(|size| size.len() == 1)
        .and_then(|size| size.get("value"))
        .filter(|width| width.is_number())
    else {
        return Ok(());
    };
    if has_points {
        return Err("encoding.size is not supported on a line with points yet".into());
    }
    if !width
        .as_f64()
        .is_some_and(|width| (0.0..=100.0).contains(&width))
    {
        return Err("encoding.size.value must be a number from 0 to 100".into());
    }
    let has_scale = |definition: &Value| {
        ["field", "condition", "aggregate", "datum"]
            .iter()
            .any(|key| definition.get(key).is_some())
    };
    if encoding.get("strokeWidth").is_some_and(has_scale) {
        return Err(
            "encoding.size beside data in encoding.strokeWidth is not supported yet".into(),
        );
    }
    encoding.shift_remove("size");
    encoding.insert("strokeWidth".into(), size);
    Ok(())
}

/// Whether [`drop_overridden_color`] drops the color encoding of this unit spec.
pub(in crate::frontend) fn color_is_overridden(value: &Value) -> bool {
    let Some(top) = value.as_object() else {
        return false;
    };
    let (name, filled) = match top.get("mark") {
        Some(Value::String(name)) => (name.as_str(), None),
        Some(Value::Object(mark)) => match mark.get("type").and_then(Value::as_str) {
            // A `point` / `line` overlay is its own layer that shares the original encoding,
            // so a constant color it is drawn in survives the override on the line or area
            // itself. A color field still goes: it would also split and aggregate the base
            // mark, which Vega-Lite resolves per layer.
            Some("line" | "area")
                if ["point", "line"]
                    .iter()
                    .any(|key| mark.get(*key) == Some(&Value::Bool(true)))
                    && top
                        .get("encoding")
                        .and_then(|encoding| encoding.get("color"))
                        .and_then(Value::as_object)
                        .is_some_and(|color| color.len() == 1 && color.contains_key("value")) =>
            {
                return false;
            }
            Some(name) => (name, mark.get("filled").and_then(Value::as_bool)),
            None => return false,
        },
        _ => return false,
    };
    let filled = filled.unwrap_or(filled_by_default(name)) && !matches!(name, "line" | "rule");
    let channel = if filled { "fill" } else { "stroke" };
    let is_drawn = match name {
        "bar" | "rect" => true,
        "rule" => channel == "stroke",
        _ => supported_keys(name).is_some_and(|keys| keys.contains(&channel)),
    };
    is_drawn
        && top
            .get("encoding")
            .and_then(|encoding| encoding.get(channel))
            .and_then(Value::as_object)
            .is_some_and(|def| {
                let is_constant =
                    def.len() == 1 && def.get("value").is_some_and(|value| !value.is_null());
                // A condition may stand alone or next to the constant.
                let is_conditional = def
                    .get("condition")
                    .is_some_and(|condition| !condition.is_null())
                    && def.keys().all(|key| key == "condition" || key == "value");
                is_constant || is_conditional
            })
}

/// Take the style properties out of the mark object of a unit spec.
pub(in crate::frontend) fn take_mark_style(value: &mut Value) -> Result<MarkStyle, String> {
    let mut style = MarkStyle::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(style);
    };
    write_aggregate_opacity(top);
    let is_hollow = super::bar_look::is_hollow(top);
    style.bar = take_bar_look(top)?;
    if is_hollow
        && let Some(name) = super::read_mark_name(top)
        && (matches!(name, "area" | "trail" | "tick") || name == "rect" && style.bar.is_none())
    {
        return Err(format!(
            "mark.filled false is not supported on {name} marks yet"
        ));
    }
    let name = match top.get("mark") {
        Some(Value::String(name)) => name.as_str(),
        Some(Value::Object(mark)) => match mark.get("type").and_then(Value::as_str) {
            Some(name) => name,
            None => return Ok(style),
        },
        _ => return Ok(style),
    };
    let keys = supported_keys(name);
    if keys.is_none() && !matches!(name, "text" | "tick" | "image") {
        return Ok(style);
    }
    let given = |channel: &str| {
        let encoding = top.get("encoding").and_then(Value::as_object);
        encoding
            .and_then(|encoding| encoding.get(channel))
            .is_some_and(|value| !value.is_null())
    };
    // The range of a binned channel is an `x2` too, which these marks have no use for.
    let ranged = !matches!(name, "point" | "circle" | "square" | "line" | "trail")
        && (given("x2")
            || given("y2")
            || super::time_bars::date_channel(top).is_some()
            || super::bar_rows::channel_of(top).is_some());
    // The ranged forms of the other marks read `clip` themselves.
    let reads_clip = match name {
        "area" => given("y2"),
        _ => !matches!(name, "tick" | "text" | "image" | "arc"),
    };
    let is_arc = name == "arc";
    if ranged && reads_clip {
        return Ok(style);
    }
    let clip = top
        .get_mut("mark")
        .and_then(Value::as_object_mut)
        .filter(|_| !is_arc)
        .and_then(|mark| mark.remove("clip"));
    style.clip = match clip {
        None | Some(Value::Null) => false,
        Some(Value::Bool(clip)) => clip,
        Some(_) => return Err("mark.clip must be a boolean".into()),
    };
    let name = super::read_mark_name(top).unwrap_or_default();
    let Some(keys) = keys.filter(|_| !ranged) else {
        return Ok(style);
    };
    style.mark = match name {
        "bar" => "bar",
        "area" => "area",
        "trail" => "trail",
        "line" => "line",
        "point" => "point",
        "circle" => "circle",
        "arc" => "arc",
        _ => "square",
    };
    style.area_overlay = name == "area"
        && top
            .get("mark")
            .and_then(Value::as_object)
            .is_some_and(|mark| {
                ["point", "line"]
                    .iter()
                    .any(|key| mark.get(*key) == Some(&Value::Bool(true)))
            });
    style.point_overlay = matches!(name, "area" | "line")
        && top
            .get("mark")
            .and_then(Value::as_object)
            .is_some_and(|mark| mark.get("point") == Some(&Value::Bool(true)));
    style.has_color_field = top
        .get("encoding")
        .and_then(|encoding| encoding.get("color"))
        .and_then(|color| color.get("field"))
        .is_some_and(|field| !field.is_null());
    let taken: Map<String, Value> = match top.get_mut("mark") {
        Some(Value::Object(mark)) => {
            // Interactive; out of scope.
            mark.remove("tooltip");
            keys.iter()
                .filter_map(|key| mark.remove(*key).map(|value| ((*key).to_string(), value)))
                .collect()
        }
        _ => Map::new(),
    };
    style.fill_null = taken.get("fill").is_some_and(Value::is_null);
    style.stroke_null = taken.get("stroke").is_some_and(Value::is_null);
    (style.color, style.color_gradient) = paint(&taken, "color")?;
    (style.fill, style.fill_gradient) = paint(&taken, "fill")?;
    if style.color_gradient.is_some() && is_hollow {
        return Err("a gradient as mark.color is not supported with filled false yet".into());
    }
    if (style.color_gradient.is_some() || style.fill_gradient.is_some())
        && !matches!(style.mark, "bar" | "area" | "trail")
    {
        return Err(format!(
            "a gradient is not supported on {} marks yet",
            style.mark
        ));
    }
    style.stroke = color(&taken, "mark", "stroke")?;
    style.opacity = unit_interval(&taken, "mark", "opacity")?;
    style.fill_opacity = unit_interval(&taken, "mark", "fillOpacity")?;
    style.mark_fill_opacity = style.fill_opacity.is_some();
    style.stroke_opacity = unit_interval(&taken, "mark", "strokeOpacity")?;
    style.stroke_width = stroke_width(&taken, "mark")?;
    style.filled = match taken.get("filled") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(filled)) => Some(*filled),
        Some(_) => return Err("mark.filled must be a boolean".to_string()),
    };
    let number = |key: &str| match taken.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(Some)
            .ok_or_else(|| format!("mark.{key} must be a number")),
    };
    style.size = number("size")?;
    if style.size.is_some_and(|size| !(0.0..=1e8).contains(&size)) {
        return Err("mark.size must be a number from 0 to 100000000".to_string());
    }
    style.offset = (
        number("xOffset")?.unwrap_or(0.0),
        number("yOffset")?.unwrap_or(0.0),
    );
    if [style.offset.0, style.offset.1]
        .iter()
        .any(|offset| offset.abs() > MAX_OFFSET)
    {
        return Err(format!(
            "mark.xOffset and mark.yOffset must be from -{MAX_OFFSET} to {MAX_OFFSET}"
        ));
    }
    style.angle = number("angle")?.map(|angle| angle.rem_euclid(360.0));
    take_encoding_values(top, keys, &mut style)?;
    Ok(style)
}

/// Take constant `{"value": ...}` style channels out of `encoding`. As in Vega-Lite, an
/// encoding value wins over the mark property of the same channel, and a `color` value
/// wins over the mark's `fill` (filled marks) or `stroke` (lines and hollow symbols).
fn take_encoding_values(
    top: &mut Map<String, Value>,
    keys: &[&str],
    style: &mut MarkStyle,
) -> Result<(), String> {
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(());
    };
    let mut values = Map::new();
    for key in keys
        .iter()
        // vegalite_channels.rs reads the last two.
        .filter(|key| !matches!(**key, "filled" | "size" | "angle" | "xOffset" | "yOffset"))
    {
        let is_value_def = encoding
            .get(*key)
            .and_then(Value::as_object)
            .is_some_and(|channel| channel.len() == 1 && channel.contains_key("value"));
        if is_value_def && let Some(Value::Object(mut channel)) = encoding.remove(*key) {
            let value = channel.remove("value").expect("checked above");
            // The typed schema takes no `null` here; the mark property is the way to unset.
            if value.is_null() {
                return Err(format!("encoding.{key}.value must not be null"));
            }
            values.insert((*key).to_string(), value);
        }
    }
    if let Some(color) = color(&values, "encoding", "color")? {
        style.color = Some(color);
        style.encoding_color = Some(color);
        style.color_gradient = None;
    }
    if let Some(fill) = color(&values, "encoding", "fill")? {
        style.fill = Some(fill);
        style.fill_encoded = true;
        style.fill_gradient = None;
    }
    if let Some(stroke) = color(&values, "encoding", "stroke")? {
        style.stroke = Some(stroke);
        style.stroke_encoded = true;
    }
    // Neither falls back to a color.
    let none = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0.0,
    };
    let (own, is_null) = if style.is_filled() {
        (&mut style.fill, style.fill_null)
    } else {
        (&mut style.stroke, style.stroke_null)
    };
    // Arcs can do without either.
    if is_null && style.mark != "arc" {
        own.get_or_insert(none);
    }
    for (key, slot) in [
        ("opacity", &mut style.opacity),
        ("fillOpacity", &mut style.fill_opacity),
        ("strokeOpacity", &mut style.stroke_opacity),
    ] {
        if let Some(value) = unit_interval(&values, "encoding", key)? {
            *slot = Some(value);
        }
    }
    style.encoding_opacity = unit_interval(&values, "encoding", "opacity")?;
    style.encoding_fill_opacity = unit_interval(&values, "encoding", "fillOpacity")?;
    if let Some(width) = stroke_width(&values, "encoding")? {
        style.stroke_width = Some(width);
    }
    Ok(())
}

fn stroke_width(taken: &Map<String, Value>, scope: &str) -> Result<Option<f64>, String> {
    match taken.get("strokeWidth") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|width| width.is_finite() && (0.0..=100.0).contains(width))
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "{} must be a number from 0 to 100",
                    path(scope, "strokeWidth")
                )
            }),
    }
}

/// Apply the style taken by [`take_mark_style`] to the parsed chart.
/// `records` holds the looks of single points and bars.
pub(in crate::frontend) fn apply_mark_style(
    spec: &mut ChartSpec,
    style: MarkStyle,
    records: &RecordStyles,
) -> Result<(), String> {
    spec.clip_marks |= style.clip;
    // The series are tagged with their place at parsing.
    let tagged = !records.is_empty() && matches!(spec.kind, ChartKind::Bar { .. });
    let parsed_as: Vec<usize> = spec
        .series
        .iter_mut()
        .enumerate()
        .map(|(index, series)| {
            if tagged {
                std::mem::take(&mut series.color_index_offset)
            } else {
                index
            }
        })
        .collect();
    let places = parsed_as.clone();
    let scale_alpha = spec
        .series
        .first()
        .map_or(1.0, |series| series.fill_at(0).a);
    apply_paint(spec, &style, records, parsed_as)?;
    match &style.bar {
        Some(bar) => bar.apply(spec, records, &places, scale_alpha),
        None => Ok(()),
    }
}

fn apply_paint(
    spec: &mut ChartSpec,
    style: &MarkStyle,
    records: &RecordStyles,
    parsed_as: Vec<usize>,
) -> Result<(), String> {
    if style.mark.is_empty() {
        return Ok(());
    }
    if style.mark == "arc" {
        paint_arcs(spec, style);
        return Ok(());
    }
    let line = style.mark == "line";
    let symbol = matches!(style.mark, "point" | "circle" | "square");
    // As in Vega-Lite, `filled` picks the channel `color` drives: the fill of filled marks,
    // the stroke of lines and hollow symbols. A color field takes the place of `color`, not
    // of `fill` and `stroke`.
    let filled = style.is_filled();
    let color = (!style.has_color_field).then_some(style.color).flatten();
    let fill = if filled {
        style.fill.or(color)
    } else if line {
        // The shape that the line encloses, not its points.
        None
    } else {
        style.fill
    };
    let gradient = if style.fill.is_some() {
        style.fill_gradient.as_ref()
    } else {
        color.and(style.color_gradient.as_ref())
    };
    let stroke = if filled {
        // Not drawn unless `stroke` is given (see the stroke width below).
        style.stroke.or(if symbol && !style.stroke_null {
            color
        } else {
            None
        })
    } else {
        style.stroke.or(color)
    };
    // Vega-Lite's pathoverlay normalizer reduces the area only when neither mark opacity is set.
    let default_opacity = if style.area_overlay && !style.mark_fill_opacity {
        0.7
    } else if symbol && !style.mark_fill_opacity {
        DEFAULT_SYMBOL_OPACITY
    } else {
        1.0
    };
    let stroke_default_opacity = if symbol { default_opacity } else { 1.0 };
    let fill_alpha = style.opacity.unwrap_or(default_opacity) * style.fill_opacity.unwrap_or(1.0);
    let stroke_alpha =
        style.opacity.unwrap_or(stroke_default_opacity) * style.stroke_opacity.unwrap_or(1.0);
    // Overlay lines and points ignore the mark's own opacity (Vega-Lite's pathoverlay).
    let overlay_alpha = style.encoding_opacity.unwrap_or(1.0);
    let area = style.mark == "area";
    let point_alpha = overlay_alpha * style.encoding_fill_opacity.unwrap_or(1.0);
    let default_width = if records.bare_stroke_width {
        1.0
    } else {
        DEFAULT_SYMBOL_STROKE_WIDTH
    };
    if symbol
        && (style.size.is_some() || records.bare_size || matches!(spec.kind, ChartKind::Bubble))
    {
        // The points without a size of their own.
        let default = if records.bare_size {
            VEGA_SYMBOL_SIZE
        } else {
            DEFAULT_SYMBOL_SIZE
        };
        let radius = style.size.unwrap_or(default).sqrt() / 2.0;
        for point in spec.series.iter_mut().flat_map(|series| &mut series.points) {
            point.r.get_or_insert(radius);
        }
        if matches!(spec.kind, ChartKind::Scatter) {
            spec.kind = ChartKind::Bubble;
        }
    }
    // The mark's own `fill` or `stroke` wins over its `color` on the side that color paints.
    let painted_color = if filled { style.fill } else { style.stroke };
    let default_color = painted_color
        .or(color)
        .or(style.color)
        .or_else(|| spec.theme.palette.first().copied());
    for (series, parsed_as) in spec.series.iter_mut().zip(parsed_as) {
        // The overlays' own color: the encoding's (a color field, `encoding.color.value`),
        // never the mark's `color` / `fill` / `stroke`.
        let overlay_color = style
            .encoding_color
            .filter(|_| !style.has_color_field)
            .unwrap_or_else(|| series.stroke_at(0));
        if let Some(fill) = fill {
            series.fill = vec![fill];
            if !line && !symbol {
                // Filled marks draw their edge in the fill color.
                series.stroke = vec![fill];
            }
        }
        if let Some(gradient) = gradient {
            crate::layout::common::line_style(series).gradient = Some(gradient.clone());
        }
        if line && (style.fill.is_some() || style.offset != (0.0, 0.0)) {
            let look = crate::layout::common::line_style(series);
            look.fill = style.fill.map(|fill| fill.faded(fill_alpha));
            look.offset = style.offset;
        }
        if line && let Some(stroke) = stroke {
            // Line point markers follow the line color.
            series.fill = vec![stroke];
        }
        if let Some(stroke) = stroke {
            series.stroke = vec![stroke];
        }
        if symbol && !filled && fill.is_none() {
            // Hollow symbols: no fill unless one is given explicitly.
            for color in &mut series.fill {
                color.a = 0.0;
            }
        }
        if symbol {
            // A filled symbol has no outline unless its stroke is set.
            series.stroke_width = if filled && style.stroke.is_none() {
                0.0
            } else {
                style.stroke_width.unwrap_or(default_width)
            };
        } else if let Some(width) = style.stroke_width {
            series.stroke_width = width;
        }
        if area && style.area_overlay {
            // An area's line overlay draws in `stroke`; only an encoded stroke reaches it.
            series.stroke = vec![
                style
                    .stroke
                    .filter(|_| style.stroke_encoded)
                    .unwrap_or(overlay_color),
            ];
        }
        if style.point_overlay {
            // The point overlay is filled, so an encoded fill reaches it.
            let mut point = style
                .fill
                .filter(|_| style.fill_encoded)
                .unwrap_or(overlay_color);
            point.a *= point_alpha as f32;
            series.point_fill = Some(point);
        }
        let looks = Looks {
            symbol,
            filled,
            outlined: symbol && (!filled || style.stroke.is_some()),
            painted_color,
            default_color,
            opacity: (
                style.opacity.unwrap_or(default_opacity),
                style.opacity.unwrap_or(stroke_default_opacity),
            ),
            fill_opacity: style.fill_opacity.unwrap_or(1.0),
            stroke_opacity: style.stroke_opacity.unwrap_or(1.0),
            stroke_width: style.stroke_width.unwrap_or(default_width),
            angle: style.angle.unwrap_or(0.0),
        };
        if looks.apply(series, records.of_series(parsed_as)) {
            if gradient.is_some() {
                return Err("a gradient beside looks from the data is not supported yet".into());
            }
            continue;
        }
        scale_alpha(
            &mut series.fill,
            if line { stroke_alpha } else { fill_alpha },
        );
        scale_alpha(
            &mut series.stroke,
            if area && style.area_overlay {
                overlay_alpha
            } else {
                stroke_alpha
            },
        );
    }
    Ok(())
}

/// Paint slices, whose own colors also go to legends and labels and so stay as they are.
fn paint_arcs(spec: &mut ChartSpec, style: &MarkStyle) {
    let ChartKind::Pie {
        vega: Some(geometry),
        ..
    } = &mut spec.kind
    else {
        return;
    };
    let is_filled = style.is_filled();
    let color = (!style.has_color_field).then_some(style.color).flatten();
    let opacity = style.opacity.unwrap_or(1.0);
    let has_outline = style.stroke.is_some() || !is_filled && !style.stroke_null;
    geometry.look = Some(VegaArcLook {
        is_filled: style.fill.is_some() || is_filled && !style.fill_null,
        fill: style.fill.or(color),
        fill_opacity: opacity * style.fill_opacity.unwrap_or(1.0),
        stroke_width: if has_outline {
            style.stroke_width.unwrap_or(1.0)
        } else {
            0.0
        },
        stroke: style.stroke.or(color),
        stroke_opacity: opacity * style.stroke_opacity.unwrap_or(1.0),
    });
}

/// The look of a mark that its records change.
struct Looks {
    symbol: bool,
    filled: bool,
    /// Every symbol has an outline, whose width may still be zero.
    outlined: bool,
    /// The mark's own `fill` or `stroke` where `color` paints, which conditional colors do
    /// not replace.
    painted_color: Option<Color>,
    /// The color without a color channel.
    default_color: Option<Color>,
    /// The opacity of the fill and of the stroke.
    opacity: (f64, f64),
    fill_opacity: f64,
    stroke_opacity: f64,
    /// The width of an outline.
    stroke_width: f64,
    angle: f64,
}

impl Looks {
    /// Give the points or bars of `series` their own looks. `false` when they have none
    /// but the one of the series, whose colors are not faded yet.
    fn apply(&self, series: &mut crate::ir::Series, records: &[Option<RecordStyle>]) -> bool {
        // Sizes are applied already.
        let sets_look =
            |record: &RecordStyle| record.without(Number::Size) != RecordStyle::default();
        let turned = self.symbol && self.angle != 0.0;
        if !records.iter().flatten().any(sets_look) {
            if turned {
                markers(series).rotation = vec![self.angle];
            }
            return false;
        }
        let count = records.len().max(series.values.len());
        let mut points = PointMarkerOptions::default();
        let plain = RecordStyle::default();
        let shape = series.line_style.as_ref();
        let shape = shape.and_then(|style| style.point_style.clone());
        let shape = shape.unwrap_or(DatasetPointStyle::Circle);
        for index in 0..count {
            let record = records
                .get(index)
                .and_then(Option::as_ref)
                .unwrap_or(&plain);
            let mut fill = series.fill_at(index);
            let mut stroke = series.stroke_at(index);
            let mut width = series.stroke_width;
            let mut outlined = self.outlined;
            let default = self.default_color.unwrap_or(fill);
            let paint = |target: &mut Color, color: RecordColor, default: Option<Color>| {
                *target = match color {
                    RecordColor::Set(color) => color,
                    RecordColor::Default => default.unwrap_or(Color { a: 0.0, ..*target }),
                    RecordColor::Nothing => Color { a: 0.0, ..*target },
                };
            };
            if let Some(color) = record.paint(Paint::Color) {
                let side = if self.filled { &mut fill } else { &mut stroke };
                let color = self.painted_color.map_or(color, RecordColor::Set);
                paint(side, color, Some(default));
            }
            if let Some(color) = record.paint(Paint::Fill) {
                paint(&mut fill, color, self.filled.then_some(default));
            }
            if let Some(color) = record.paint(Paint::Stroke) {
                paint(&mut stroke, color, (!self.filled).then_some(default));
                if self.filled && matches!(color, RecordColor::Set(_)) {
                    outlined = true;
                    width = self.stroke_width;
                }
            }
            if !self.symbol {
                // Filled marks draw their edge in the fill color.
                stroke = fill;
            }
            if outlined || width > 0.0 {
                width = record.number(Number::StrokeWidth).unwrap_or(width);
            }
            let faded = |color: Color, opacity: f64, own: Option<f64>, part: f64| Color {
                a: color.a
                    * (record.number(Number::Opacity).unwrap_or(opacity) * own.unwrap_or(part))
                        as f32,
                ..color
            };
            let fill_opacity = record.number(Number::FillOpacity);
            fill = faded(fill, self.opacity.0, fill_opacity, self.fill_opacity);
            stroke = if self.symbol {
                let stroke_opacity = record.number(Number::StrokeOpacity);
                faded(stroke, self.opacity.1, stroke_opacity, self.stroke_opacity)
            } else {
                fill
            };
            points.fill.push(fill);
            points.stroke.push(stroke);
            points.border_width.push(width);
            points
                .rotation
                .push(record.number(Number::Angle).unwrap_or(self.angle));
            points
                .style
                .push(record.shape.clone().unwrap_or_else(|| shape.clone()));
        }
        if self.symbol {
            if points.rotation.iter().all(|angle| *angle == 0.0) {
                points.rotation.clear();
            }
            if points.style.iter().all(|style| *style == shape) {
                points.style.clear();
            }
            *markers(series) = points;
        } else {
            series.fill = points.fill;
            series.stroke = points.stroke;
        }
        true
    }
}

/// The options of single points of a series.
fn markers(series: &mut crate::ir::Series) -> &mut PointMarkerOptions {
    let style = series
        .line_style
        .get_or_insert_with(|| Box::new(DatasetLineStyle::markers_only()));
    &mut style.points
}

fn scale_alpha(colors: &mut [Color], alpha: f64) {
    if alpha < 1.0 {
        for color in colors {
            color.a *= alpha as f32;
        }
    }
}

/// Where a style value came from, for error messages: `mark.color` or
/// `encoding.color.value`.
fn path(scope: &str, key: &str) -> String {
    if scope == "encoding" {
        format!("encoding.{key}.value")
    } else {
        format!("{scope}.{key}")
    }
}

/// A color of the mark, or a gradient and its first color.
fn paint(
    taken: &Map<String, Value>,
    key: &str,
) -> Result<(Option<Color>, Option<Arc<VegaGradient>>), String> {
    match taken.get(key) {
        Some(Value::Object(object)) => {
            let gradient = gradient(object).map_err(|error| format!("mark.{key}{error}"))?;
            let (_, first) = gradient.stops[0];
            Ok((Some(Color { a: 1.0, ..first }), Some(Arc::new(gradient))))
        }
        _ => Ok((color(taken, "mark", key)?, None)),
    }
}

fn gradient(object: &Map<String, Value>) -> Result<VegaGradient, String> {
    match object.get("gradient").and_then(Value::as_str) {
        Some("linear") => {}
        Some("radial") => return Err(".gradient \"radial\" is not supported yet".into()),
        _ => return Err(" must be a valid color or a gradient".into()),
    }
    let known = ["gradient", "id", "x1", "y1", "x2", "y2", "stops"];
    if let Some(key) = object.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(format!(
            ".{} is not supported",
            crate::temporal::bounded_error_fragment(key)
        ));
    }
    let end = |key: &str, default: f64| match object.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_f64()
            .filter(|value| (-MAX_GRADIENT_END..=MAX_GRADIENT_END).contains(value))
            .ok_or_else(|| {
                format!(".{key} must be a number from -{MAX_GRADIENT_END} to {MAX_GRADIENT_END}")
            }),
    };
    let stops = object.get("stops").and_then(Value::as_array);
    let stops = stops
        .filter(|stops| (1..=MAX_GRADIENT_STOPS).contains(&stops.len()))
        .ok_or_else(|| format!(".stops must be a list of 1 to {MAX_GRADIENT_STOPS} stops"))?;
    let stops = stops
        .iter()
        .enumerate()
        .map(|(index, stop)| {
            let offset = stop.get("offset").and_then(Value::as_f64);
            let offset = offset.filter(|offset| (0.0..=1.0).contains(offset));
            let color = stop.get("color").and_then(Value::as_str);
            offset.zip(color.and_then(parse_color)).ok_or_else(|| {
                format!(".stops[{index}] must have an offset from 0 to 1 and a color")
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(VegaGradient {
        from: (end("x1", 0.0)?, end("y1", 0.0)?),
        to: (end("x2", 1.0)?, end("y2", 0.0)?),
        stops,
    })
}

fn color(taken: &Map<String, Value>, scope: &str, key: &str) -> Result<Option<Color>, String> {
    match taken.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .and_then(parse_color)
            .map(Some)
            .ok_or_else(|| format!("{} must be a valid color", path(scope, key))),
    }
}

fn unit_interval(
    taken: &Map<String, Value>,
    scope: &str,
    key: &str,
) -> Result<Option<f64>, String> {
    match taken.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| (0.0..=1.0).contains(value))
            .map(Some)
            .ok_or_else(|| format!("{} must be a number from 0 to 1", path(scope, key))),
    }
}
