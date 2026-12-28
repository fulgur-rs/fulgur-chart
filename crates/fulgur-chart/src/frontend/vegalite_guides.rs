//! The legends of a Vega-Lite unit chart, as `crate::layout::vega_legend` draws them.
//!
//! A color field (or a `shape`, `strokeDash` or `strokeWidth` field) gets a legend of its
//! values, and a quantitative `size` field one of round sizes. Each entry shows the symbol
//! Vega-Lite picks for the mark: squares for bars, lines for lines, outlined circles for
//! points, and so on (`compile/legend/encode.ts` and the composite marks' normalizers).
//!
//! What the legends need of the spec is read before parsing, since the parser rewrites
//! time units, aggregates, and mark properties ([`LegendContext::capture`]).

use super::composed_legends::{Channel, ComposedLegend, Entries, ranked};
use super::legend::ExplicitLegend;
use crate::color::parse_color;
use crate::d3format::NumberFormat;
use crate::ir::{
    ChartKind, ChartSpec, Color, DatasetPointStyle, LegendPos, VegaLegend, VegaLegendEntry,
    VegaLegendShape, VegaLegendSymbol,
};
use serde_json::{Map, Value};

/// `config.legend.symbolSize` as half a symbol side.
const SYMBOL_RADIUS: f64 = 5.0;
/// `config.legend.symbolStrokeWidth`.
const SYMBOL_STROKE_WIDTH: f64 = 1.5;
/// `config.legend.symbolLimit`.
const SYMBOL_LIMIT: usize = 30;
/// Vega's default legend tick count for a size scale.
const SIZE_TICKS: f64 = 5.0;
/// `config.legend.symbolBaseStrokeColor`: outlines that show a size, not a color.
const BASE_STROKE: Color = Color {
    r: 0x88,
    g: 0x88,
    b: 0x88,
    a: 1.0,
};
/// `config.legend.symbolBaseFillColor`, black by default.
const BASE_FILL: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

/// How a mark draws its legend symbols.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SymbolPaint {
    /// Filled, with the mark's constant stroke if it has one.
    Fill,
    /// Outlined in the color.
    Outline,
    /// Filled and outlined in the color.
    Both,
    /// A line in the color.
    Line,
}

/// How the symbols of a color legend are painted.
#[derive(Clone, Debug)]
pub(super) struct SymbolStyle {
    shape: VegaLegendShape,
    /// The color scale fills the symbols.
    fills: bool,
    /// The color scale outlines the symbols.
    strokes: bool,
    /// What the marks set themselves (Vega-Lite's `encode.symbols`).
    encoding: Option<SymbolEncoding>,
}

#[derive(Clone, Debug)]
struct SymbolEncoding {
    opacity: f64,
    /// A fill instead of the scale's; `Some(None)` leaves the symbols hollow.
    fill: Option<Option<Color>>,
    /// An outline instead of the scale's.
    stroke: Option<Color>,
}

impl SymbolStyle {
    /// The symbol of one entry. `color_scale` is whether its legend shows a color scale.
    pub(super) fn symbol(&self, color: Color, color_scale: bool) -> VegaLegendSymbol {
        let encoding = self.encoding.as_ref();
        let opacity = encoding.map_or(1.0, |encoding| encoding.opacity);
        let faded = |color: Color| Color {
            a: color.a * opacity as f32,
            ..color
        };
        // A layer that fills its marks fills the symbols it shares with hollow points too.
        let fill = encoding
            .and_then(|encoding| encoding.fill)
            .filter(|fill| fill.is_some() || !self.fills)
            .unwrap_or_else(|| self.fills.then_some(color));
        let stroke = encoding
            .and_then(|encoding| encoding.stroke)
            .or_else(|| self.strokes.then_some(color));
        VegaLegendSymbol {
            shape: self.shape,
            radius: SYMBOL_RADIUS,
            fill: fill.map(faded),
            stroke: stroke.map(faded),
            stroke_width: SYMBOL_STROKE_WIDTH,
            dash: Vec::new(),
            outline_room: stroke.is_some() || !color_scale,
        }
    }

    /// Take in the style of a later layer that shares the legend.
    pub(super) fn merge(&mut self, other: Self) {
        self.fills |= other.fills;
        self.strokes |= other.strokes;
        if other.shape == VegaLegendShape::Point(DatasetPointStyle::Circle) {
            self.shape = other.shape;
        }
        if self.encoding.is_none() {
            self.encoding = other.encoding;
        }
    }
}

/// What a unit spec says about its legends.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frontend) struct LegendContext {
    mark: String,
    paint: SymbolPaint,
    shape: DatasetPointStyle,
    opacity: f64,
    /// Whether `encoding.color` names a field.
    color_field: bool,
    /// `encoding.color.legend` is `null` or `false`, or its `orient` is `"none"`.
    color_hidden: bool,
    /// The default title of the color, shape or stroke legend.
    title: Option<String>,
    /// Whether the color channel sets that title itself.
    title_is_explicit: bool,
    /// The constant color of the marks; `None` is the theme's first color.
    mark_color: Option<Color>,
    /// The fill an outlined symbol keeps.
    base_fill: Option<Color>,
    /// The outline a filled symbol gets.
    base_stroke: Option<Color>,
    /// The title of the size legend, when there is one.
    size: Option<Option<String>>,
    /// Whether the size channel sets that title itself.
    size_title_is_explicit: bool,
    /// Whether `encoding.size.legend` hides the legend (`null`, `false`) or shows it (an
    /// object); `None` leaves it to the other views.
    size_hidden: Option<bool>,
}

fn field_of(channel: &Value) -> Option<&str> {
    channel.get("field").and_then(Value::as_str)
}

/// Vega-Lite's title of a field definition: its own `title`, else one derived from the
/// field and its transform.
fn channel_title(channel: &Value) -> Option<String> {
    match channel.get("title") {
        Some(Value::String(title)) => return (!title.is_empty()).then(|| title.clone()),
        Some(Value::Null) => return None,
        _ => {}
    }
    let field = field_of(channel);
    if let Some(aggregate) = channel.get("aggregate").and_then(Value::as_str) {
        if aggregate == "count" {
            return Some("Count of Records".to_string());
        }
        let mut letters = aggregate.chars();
        let first = letters.next()?.to_uppercase();
        return Some(format!("{first}{} of {}", letters.as_str(), field?));
    }
    let field = field?;
    if channel
        .get("bin")
        .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)))
    {
        return Some(format!("{field} (binned)"));
    }
    let unit = channel
        .get("timeUnit")
        .and_then(|unit| unit.as_str().or_else(|| unit.get("unit")?.as_str()));
    match unit.and_then(super::timeunit::unit_title) {
        Some(unit) => Some(format!("{field} ({unit})")),
        None => Some(field.to_string()),
    }
}

impl LegendContext {
    /// Read the legend settings of a unit spec as written.
    pub(in crate::frontend) fn capture(value: &Value) -> Self {
        let empty = Map::new();
        let mark = value.get("mark").unwrap_or(&Value::Null);
        let name = mark
            .as_str()
            .or_else(|| mark.get("type")?.as_str())
            .unwrap_or_default();
        let encoding = value
            .get("encoding")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let on = |key: &str| {
            mark.get(key)
                .is_some_and(|part| !matches!(part, Value::Null | Value::Bool(false)))
        };
        let encoded = |channel: &str| encoding.get(channel).and_then(|def| def.get("value"));
        let constant = |channel: &str| encoded(channel).or_else(|| mark.get(channel));
        let as_color = |value: Option<&Value>| value?.as_str().and_then(parse_color);

        let filled = mark
            .get("filled")
            .and_then(Value::as_bool)
            .filter(|_| matches!(name, "point" | "circle" | "square"))
            .unwrap_or(name != "point");
        let point = mark.get("point");
        let hollow_overlay = point
            .and_then(|point| point.get("filled"))
            .and_then(Value::as_bool)
            == Some(false);
        let paint = match name {
            "line" if on("point") && hollow_overlay => SymbolPaint::Outline,
            "line" if on("point") => SymbolPaint::Both,
            "line" | "rule" | "trail" => SymbolPaint::Line,
            "area" if on("line") => SymbolPaint::Both,
            "errorbar" if on("ticks") => SymbolPaint::Both,
            "errorbar" => SymbolPaint::Line,
            "errorband" if on("borders") => SymbolPaint::Both,
            // The outliers of a Tukey box plot are outlined points.
            "boxplot" if mark.get("extent").and_then(Value::as_str) != Some("min-max") => {
                SymbolPaint::Both
            }
            _ if filled => SymbolPaint::Fill,
            _ => SymbolPaint::Outline,
        };
        let shape = match name {
            "bar" | "rect" | "image" | "square" => DatasetPointStyle::Rect,
            _ => DatasetPointStyle::Circle,
        };

        let aggregated = encoding
            .values()
            .any(|channel| channel.get("aggregate").is_some_and(|op| !op.is_null()));
        let overlaid = on("point") || on("line");
        let own_opacity = mark.get("opacity").and_then(Value::as_f64);
        let default_opacity = match name {
            "point" | "circle" | "square" | "tick" if !aggregated => 0.7,
            "area" if overlaid && mark.get("fillOpacity").is_none() => 0.7,
            "boxplot" => 0.7,
            "errorbar" if on("ticks") => 0.7,
            "errorband" => 0.3,
            _ => 1.0,
        };
        let band_opacity = mark
            .get("band")
            .filter(|_| name == "errorband")
            .and_then(|band| band.get("opacity"))
            .and_then(Value::as_f64);
        let opacity = encoded("opacity")
            .and_then(Value::as_f64)
            .or(band_opacity)
            // An overlay point takes no opacity from its line.
            .or(own_opacity.filter(|_| !(name == "line" && on("point"))))
            .unwrap_or(default_opacity)
            .clamp(0.0, 1.0);

        let has_field =
            |channel: &str| encoding.get(channel).is_some_and(|c| field_of(c).is_some());
        let color_field = has_field("color") && !super::mark::color_is_overridden(value);
        let color_hidden = encoding
            .get("color")
            .and_then(|color| color.get("legend"))
            .is_some_and(|legend| {
                matches!(legend, Value::Null | Value::Bool(false))
                    || legend.get("orient").and_then(Value::as_str) == Some("none")
            });
        let title = if color_field {
            Some("color")
        } else {
            ["shape", "strokeDash", "strokeWidth"]
                .into_iter()
                .find(|channel| has_field(channel))
        }
        .and_then(|channel| channel_title(&encoding[channel]));

        let titled = |channel: &str| {
            encoding
                .get(channel)
                .is_some_and(|channel| channel.get("title").is_some())
        };
        let outlined = matches!(paint, SymbolPaint::Outline | SymbolPaint::Line);
        let side = if outlined { "stroke" } else { "fill" };
        let mark_color = as_color(encoded(side))
            .or_else(|| as_color(encoded("color")))
            .or_else(|| as_color(mark.get(side)))
            .or_else(|| as_color(mark.get("color")));
        let base_fill = if name == "line" {
            as_color(point.and_then(|point| point.get("fill")))
        } else {
            as_color(constant("fill"))
        };
        // Lines and composite marks keep their stroke to themselves.
        let base_stroke = as_color(constant("stroke")).filter(|_| paint == SymbolPaint::Fill);

        let size = encoding.get("size").filter(|size| field_of(size).is_some());
        let size_legend = size.and_then(|size| size.get("legend"));
        let size_hidden = match size_legend {
            Some(Value::Null | Value::Bool(false)) => Some(true),
            Some(Value::Object(_)) => Some(false),
            _ => None,
        };
        let size_title_is_explicit =
            titled("size") || size_legend.is_some_and(|legend| legend.get("title").is_some());
        let size = size.filter(|_| size_hidden != Some(true));
        let size = size.map(
            |size| match size.get("legend").and_then(|l| l.get("title")) {
                Some(Value::String(title)) => (!title.is_empty()).then(|| title.clone()),
                Some(Value::Null) => None,
                _ => channel_title(size),
            },
        );
        Self {
            mark: name.to_string(),
            paint,
            shape,
            opacity,
            color_field,
            color_hidden,
            title,
            title_is_explicit: titled("color"),
            mark_color,
            base_fill,
            base_stroke,
            size,
            size_title_is_explicit,
            size_hidden,
        }
    }

    /// The default title of the legend of the color, shape or stroke field.
    pub(super) fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub(super) fn hides_color(&self) -> bool {
        self.color_hidden
    }

    fn style(&self, shape: DatasetPointStyle) -> SymbolStyle {
        let outline = self.paint == SymbolPaint::Outline;
        SymbolStyle {
            shape: if self.paint == SymbolPaint::Line {
                VegaLegendShape::Stroke
            } else {
                VegaLegendShape::Point(shape)
            },
            fills: matches!(self.paint, SymbolPaint::Fill | SymbolPaint::Both),
            strokes: self.paint != SymbolPaint::Fill,
            encoding: (outline || self.opacity != 1.0 || self.base_stroke.is_some()).then_some(
                SymbolEncoding {
                    opacity: self.opacity,
                    fill: outline.then_some(self.base_fill),
                    stroke: self.base_stroke,
                },
            ),
        }
    }

    /// The symbol of one entry of a size legend, whose Vega `size` is `size` (the line
    /// width for trails).
    fn size_symbol(
        &self,
        shape: DatasetPointStyle,
        size: f64,
        mark_color: Color,
    ) -> VegaLegendSymbol {
        let color = match self.paint {
            _ if !self.color_field => mark_color,
            SymbolPaint::Fill | SymbolPaint::Both => Color {
                // Vega-Lite sets the opacity on the base fill and on the symbol.
                a: self.opacity as f32,
                ..BASE_FILL
            },
            SymbolPaint::Outline | SymbolPaint::Line => BASE_STROKE,
        };
        let mut symbol = self.style(shape).symbol(color, self.color_field);
        if self.paint == SymbolPaint::Line {
            symbol.stroke_width = size;
        } else {
            symbol.radius = size.max(0.0).sqrt() / 2.0;
        }
        symbol.outline_room = true;
        symbol
    }
}

/// The values of the color scale with their colors, in the order of its domain. Read right
/// after parsing: the mark style fades the series and the stack order moves them.
pub(in crate::frontend) fn color_entries(spec: &ChartSpec) -> Vec<(String, Color)> {
    if !spec.legend_options.vega_color_domain.is_empty() {
        return spec.legend_options.vega_color_domain.clone();
    }
    match &spec.kind {
        ChartKind::VegaBoxPlot(data) => crate::layout::vega_boxplot::color_legend_groups(data),
        ChartKind::Pie { .. } => spec
            .series
            .first()
            .map(|series| {
                spec.categories
                    .iter()
                    .enumerate()
                    .map(|(index, category)| (category.clone(), series.fill_at(index)))
                    .collect()
            })
            .unwrap_or_default(),
        _ => spec
            .series
            .iter()
            .map(|series| (series.name.clone(), series.stroke_at(0)))
            .collect(),
    }
}

/// The color of marks without a color field.
fn mark_color(spec: &ChartSpec, context: &LegendContext) -> Color {
    context
        .mark_color
        // `config.text.color` is black.
        .or_else(|| (context.mark == "text").then_some(BASE_FILL))
        .or_else(|| spec.theme.palette.first().copied())
        .unwrap_or(BASE_FILL)
}

/// Describe the legends of the parsed chart. `entries` are its [`color_entries`].
pub(super) fn apply_legends(
    spec: &mut ChartSpec,
    context: &LegendContext,
    entries: Vec<(String, Color)>,
) {
    let mut legends = Vec::new();
    // Charts without a color, shape or dash field have one series without a name.
    let named = |(label, _): &(String, Color)| context.color_field || !label.is_empty();
    if spec.legend != LegendPos::None && entries.iter().any(named) {
        let options = &spec.legend_options;
        let mark_color = mark_color(spec, context);
        let entries = color_legend(entries, |index, color| {
            // Without a color field, the shape or dash alone tells the entries apart.
            let color = if context.color_field {
                color
            } else {
                mark_color
            };
            let shape = plotted_shape(spec, index)
                .filter(|_| context.mark == "point")
                .unwrap_or(context.shape);
            let mut symbol = context.style(shape).symbol(color, context.color_field);
            if let Some(stroke) = options
                .legend_strokes
                .as_ref()
                .and_then(|strokes| strokes.get(index))
            {
                symbol.shape = VegaLegendShape::Stroke;
                symbol.fill = None;
                symbol.stroke_width = stroke.width;
                symbol.dash.clone_from(&stroke.dash);
            }
            symbol
        });
        legends.push(VegaLegend {
            orient: spec.legend,
            title: spec.legend_title.clone(),
            title_color: options.title_color,
            title_font_size: options.title_font_size,
            label_color: options.labels_color,
            label_font_size: options.labels_font_size,
            entries,
        });
    }
    if let Some((title, entries)) = size_legend(spec, context) {
        legends.push(VegaLegend {
            orient: LegendPos::Right,
            title,
            title_color: None,
            title_font_size: None,
            label_color: None,
            label_font_size: None,
            entries,
        });
    }
    if !context.color_field {
        // Vega-Lite puts a shape legend after the size legend.
        legends.reverse();
    }
    spec.legend_options.vega_legends = legends;
}

/// Take the legends out of the parsed chart of a layered or concatenated view, to be
/// merged with those of the other views. `domain` is the color scale's shared domain.
pub(in crate::frontend) fn take_composed_legends(
    spec: &mut ChartSpec,
    context: &LegendContext,
    explicit: ExplicitLegend,
    entries: Vec<(String, Color)>,
    domain: Option<&[String]>,
) -> Vec<ComposedLegend> {
    let mut legends = Vec::new();
    let title = spec.legend_title.take();
    if context.color_field {
        let shape = plotted_shape(spec, 0)
            .filter(|_| context.mark == "point")
            .unwrap_or(context.shape);
        let options = &spec.legend_options;
        let values = if spec.legend == LegendPos::None && !explicit.hidden() {
            Default::default()
        } else {
            ranked(entries, domain)
        };
        legends.push(ComposedLegend {
            channel: Channel::Color,
            hidden: explicit.hidden,
            orient: explicit.orient,
            title,
            title_is_explicit: explicit.title || context.title_is_explicit,
            title_color: options.title_color,
            title_font_size: options.title_font_size,
            label_color: options.labels_color,
            label_font_size: options.labels_font_size,
            entries: Entries::Color {
                style: context.style(shape),
                values,
            },
        });
    }
    let size = size_legend(spec, context);
    if size.is_some() || context.size_hidden == Some(true) {
        let (title, entries) = size.unwrap_or_default();
        legends.push(ComposedLegend {
            channel: Channel::Size,
            hidden: context.size_hidden,
            orient: None,
            title,
            title_is_explicit: context.size_title_is_explicit,
            title_color: None,
            title_font_size: None,
            label_color: None,
            label_font_size: None,
            entries: Entries::Size(entries),
        });
    }
    spec.legend = LegendPos::None;
    legends
}

/// The title and entries of the size legend.
fn size_legend(
    spec: &ChartSpec,
    context: &LegendContext,
) -> Option<(Option<String>, Vec<VegaLegendEntry>)> {
    let title = context.size.as_ref()?;
    let (min, max) = spec.legend_options.vega_size_domain?;
    let shape = plotted_shape(spec, 0).unwrap_or(context.shape);
    let color = mark_color(spec, context);
    // Vega-Lite size scales include zero.
    let (min, max) = (min.min(0.0), max.max(0.0));
    let entries = size_ticks(min, max)
        .into_iter()
        .map(|(value, label)| VegaLegendEntry {
            label,
            symbol: context.size_symbol(
                shape,
                super::scaled_size(&context.mark, value, min, max),
                color,
            ),
        })
        .collect();
    Some((title.clone(), entries))
}

/// The symbol a point series is plotted with.
fn plotted_shape(spec: &ChartSpec, index: usize) -> Option<DatasetPointStyle> {
    spec.series.get(index)?.line_style.as_ref()?.point_style
}

/// The entries of a color legend, cut like Vega-Lite's. `symbol` draws the entry at an
/// index in its color.
pub(super) fn color_legend(
    values: Vec<(String, Color)>,
    symbol: impl Fn(usize, Color) -> VegaLegendSymbol,
) -> Vec<VegaLegendEntry> {
    let shown = values.len().min(SYMBOL_LIMIT);
    let hidden = values.len() - shown;
    values
        .into_iter()
        .take(shown)
        .enumerate()
        .map(|(index, (label, color))| VegaLegendEntry {
            label: if hidden > 0 && index + 1 == shown {
                format!("\u{2026}{} entries", hidden + 1)
            } else {
                label
            },
            symbol: symbol(index, color),
        })
        .collect()
}

/// d3's `ticks(min, max, 5)` with the labels of its default tick format.
fn size_ticks(min: f64, max: f64) -> Vec<(f64, String)> {
    let raw_step = max / SIZE_TICKS - min / SIZE_TICKS;
    if raw_step.is_nan() || raw_step <= 0.0 {
        return vec![(min, crate::d3format::js_to_string(min))];
    }
    let power = raw_step.log10().floor();
    let error = raw_step / 10f64.powf(power);
    let factor = if error >= 50f64.sqrt() {
        10.0
    } else if error >= 10f64.sqrt() {
        5.0
    } else if error >= 2f64.sqrt() {
        2.0
    } else {
        1.0
    };
    // Below one, d3 divides by the inverse step to keep the ticks exact.
    let inverse = power < 0.0;
    let unit = if inverse {
        10f64.powf(-power) / factor
    } else {
        10f64.powf(power) * factor
    };
    if !unit.is_finite() || unit <= 0.0 {
        return vec![(max, crate::d3format::js_to_string(max))];
    }
    let index = |value: f64| if inverse { value * unit } else { value / unit };
    let value = |index: f64| if inverse { index / unit } else { index * unit };
    let mut first = index(min).round();
    let mut last = index(max).round();
    if value(first) < min {
        first += 1.0;
    }
    if value(last) > max {
        last -= 1.0;
    }
    let step = if inverse { 1.0 / unit } else { unit };
    let digits = (-step.log10().floor()).clamp(0.0, 20.0);
    let format = NumberFormat::parse(&format!(",.{digits}f")).ok();
    let count = (last - first).clamp(0.0, 2.0 * SIZE_TICKS) as usize;
    (0..=count)
        .map(|offset| {
            // `+ 0.0` turns -0 into 0.
            let tick = value(first + offset as f64) + 0.0;
            let label = format.as_ref().map_or_else(
                || crate::d3format::js_to_string(tick),
                |format| format.format(tick),
            );
            (tick, label)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn labels(min: f64, max: f64) -> Vec<String> {
        size_ticks(min, max)
            .into_iter()
            .map(|(_, label)| label)
            .collect()
    }

    #[test]
    fn size_ticks_follow_d3() {
        assert_eq!(labels(0.0, 37.0), ["0", "10", "20", "30"]);
        assert_eq!(labels(0.0, 0.93), ["0.0", "0.2", "0.4", "0.6", "0.8"]);
        assert_eq!(
            labels(0.0, 93000.0),
            ["0", "20,000", "40,000", "60,000", "80,000"]
        );
        assert_eq!(labels(0.0, 0.0), ["0"]);
        assert_eq!(size_ticks(0.0, f64::MAX).len(), 4);
        assert!(!size_ticks(0.0, f64::MIN_POSITIVE).is_empty());
    }

    #[test]
    fn titles_follow_the_channel_transform() {
        let title = |channel: Value| channel_title(&channel);
        assert_eq!(title(json!({"field":"a"})).as_deref(), Some("a"));
        assert_eq!(
            title(json!({"field":"a","aggregate":"mean"})).as_deref(),
            Some("Mean of a")
        );
        assert_eq!(
            title(json!({"aggregate":"count"})).as_deref(),
            Some("Count of Records")
        );
        assert_eq!(
            title(json!({"field":"a","timeUnit":"utcyearmonth"})).as_deref(),
            Some("a (year-month)")
        );
        assert_eq!(
            title(json!({"field":"a","bin":true})).as_deref(),
            Some("a (binned)")
        );
        assert_eq!(title(json!({"field":"a","title":null})), None);
        assert_eq!(
            title(json!({"field":"a","title":"T"})).as_deref(),
            Some("T")
        );
    }
}
