//! The legends of a Vega-Lite unit chart, as `crate::layout::vega_legend` draws them.
//!
//! A color field (or a `shape`, `strokeDash` or `strokeWidth` field) gets a legend of its
//! values, and a quantitative `size` field one of round sizes. Each entry shows the symbol
//! Vega-Lite picks for the mark: squares for bars, lines for lines, outlined circles for
//! points, and so on (`compile/legend/encode.ts` and the composite marks' normalizers).
//!
//! What the legends need of the spec is read before parsing, since the parser rewrites
//! time units, aggregates, and mark properties ([`LegendContext::capture`]).

use super::color_range::ColorRange;
use super::composed_legends::{Channel, ComposedLegend, Entries, ranked};
use super::legend::{ExplicitLegend, LegendProperties, parse_legend};
use crate::color::parse_color;
use crate::ir::{
    ChartKind, ChartSpec, Color, DatasetPointStyle, LegendPos, VegaLegend, VegaLegendEntry,
    VegaLegendGradient, VegaLegendShape, VegaLegendSymbol,
};
use serde_json::{Map, Value};

/// `config.legend.symbolSize` as half a symbol side.
const SYMBOL_RADIUS: f64 = 5.0;
/// `config.legend.symbolStrokeWidth`.
const SYMBOL_STROKE_WIDTH: f64 = 1.5;
/// `config.legend.symbolLimit`.
const SYMBOL_LIMIT: usize = 30;
/// Vega's default legend tick count for symbols on a continuous scale.
pub(super) const SYMBOL_TICKS: f64 = 5.0;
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

    pub(super) fn fills_and_strokes(&self) -> bool {
        self.fills && self.strokes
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

/// The symbols a `legend` asks for instead of the mark's.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct SymbolOverrides {
    pub(super) shape: Option<VegaLegendShape>,
    /// Vega's `size`, an area.
    pub(super) size: Option<f64>,
    pub(super) stroke_width: Option<f64>,
    /// The most entries shown; zero shows all.
    pub(super) limit: Option<usize>,
}

impl SymbolOverrides {
    /// Take what is not set from `other`.
    pub(super) fn or(self, other: Self) -> Self {
        Self {
            shape: self.shape.or(other.shape),
            size: self.size.or(other.size),
            stroke_width: self.stroke_width.or(other.stroke_width),
            limit: self.limit.or(other.limit),
        }
    }

    /// Change the symbol of a color legend.
    pub(super) fn apply(&self, symbol: &mut VegaLegendSymbol) {
        symbol.shape = self.shape.unwrap_or(symbol.shape);
        symbol.radius = self.size.map_or(symbol.radius, |size| size.sqrt() / 2.0);
        symbol.stroke_width = self.stroke_width.unwrap_or(symbol.stroke_width);
    }

    /// Change the symbols of a size legend, whose scale sets the size of the symbols, or
    /// their width in a legend of lines.
    pub(super) fn apply_to_sizes(&self, entries: &mut Vec<VegaLegendEntry>) {
        for VegaLegendEntry { symbol, .. } in entries.iter_mut() {
            let (radius, stroke_width) = (symbol.radius, symbol.stroke_width);
            let sizes_width = symbol.shape == VegaLegendShape::Stroke;
            self.apply(symbol);
            if sizes_width {
                symbol.stroke_width = stroke_width;
            } else {
                symbol.radius = radius;
            }
        }
        let shown = self.shown(entries.len());
        let hidden = entries.len() - shown;
        entries.truncate(shown);
        if let Some(last) = entries.last_mut().filter(|_| hidden > 0) {
            last.label = more_entries(hidden + 1);
            last.is_rest = true;
        }
    }

    fn shown(&self, count: usize) -> usize {
        match self.limit.unwrap_or(SYMBOL_LIMIT) {
            0 => count,
            limit => count.min(limit),
        }
    }
}

/// The label of the last entry of a legend that is cut.
fn more_entries(count: usize) -> String {
    format!("\u{2026}{count} entries")
}

/// What a unit spec says about its legends.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frontend) struct LegendContext {
    mark: String,
    paint: SymbolPaint,
    shape: DatasetPointStyle,
    opacity: f64,
    /// Whether the view sets that opacity itself, so that no later layer changes it.
    opacity_is_explicit: bool,
    /// Whether `encoding.color` names a field.
    color_field: bool,
    /// Whether `encoding.shape` names a field.
    shape_field: bool,
    /// Whether `encoding.strokeWidth` names a field.
    stroke_width_field: bool,
    /// The default colors of that field.
    color_range: ColorRange,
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
    /// `encoding.size.legend`, when it is set.
    size_legend: Option<LegendProperties>,
    /// The default title of the legend of a shape field.
    shape_title: Option<String>,
    /// The legend of a shape field beside the gradient of its color.
    pub(super) shape_legend: Option<LegendProperties>,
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
        let explicit_opacity = encoded("opacity")
            .and_then(Value::as_f64)
            .or(band_opacity)
            .or(own_opacity)
            // The points over a line are opaque.
            .or((name == "line" && on("point")).then_some(1.0));
        let opacity = explicit_opacity.unwrap_or(default_opacity).clamp(0.0, 1.0);

        let has_field =
            |channel: &str| encoding.get(channel).is_some_and(|c| field_of(c).is_some());
        let color_field = has_field("color") && !super::mark::color_is_overridden(value);
        let color_range = encoding
            .get("color")
            .filter(|_| color_field)
            .map(|color| ColorRange::of(name, color))
            .unwrap_or_default();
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
        // vegalite_legend.rs reports what is wrong with it.
        let size_legend = size
            .and_then(|size| size.get("legend"))
            .and_then(|legend| parse_legend(legend, "encoding.size.legend").ok());
        let size_title = size_legend.as_ref().and_then(|legend| legend.title.clone());
        let size_title_is_explicit = titled("size") || size_title.is_some();
        let size = size.map(|size| size_title.unwrap_or_else(|| channel_title(size)));
        Self {
            mark: name.to_string(),
            paint,
            shape,
            opacity,
            opacity_is_explicit: explicit_opacity.is_some(),
            color_field,
            shape_field: has_field("shape"),
            stroke_width_field: has_field("strokeWidth"),
            color_range,
            color_hidden,
            title,
            title_is_explicit: titled("color"),
            mark_color,
            base_fill,
            base_stroke,
            size,
            size_title_is_explicit,
            size_legend,
            shape_title: encoding.get("shape").and_then(|shape| {
                match shape.get("title") {
                    Some(Value::Null) => None,
                    title => title.and_then(Value::as_str).or(field_of(shape)),
                }
                .map(str::to_string)
            }),
            shape_legend: None,
        }
    }

    /// Whether the color field is shown by a gradient.
    pub(super) fn has_gradient(&self) -> bool {
        self.color_field && self.color_range.is_continuous()
    }

    /// The default title of the legend of the color, shape or stroke field.
    pub(super) fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub(in crate::frontend) fn color_range(&self) -> ColorRange {
        self.color_range
    }

    /// Whether `encoding.size.legend` hides the size legend.
    fn hides_size(&self) -> bool {
        self.size_legend
            .as_ref()
            .is_some_and(|legend| legend.hidden)
    }

    pub(super) fn hides_color(&self) -> bool {
        self.color_hidden
    }

    /// Whether the view gives its legends an opacity.
    fn sets_opacity(&self) -> bool {
        self.opacity_is_explicit || self.opacity != 1.0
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
            encoding: (outline || self.sets_opacity() || self.base_stroke.is_some()).then_some(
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
    properties: LegendProperties,
) {
    let LegendProperties {
        orient,
        style,
        symbols,
        ..
    } = properties;
    let mut legends = Vec::new();
    // Charts without a color, shape or dash field have one series without a name.
    let named = |(label, _): &(String, Color)| context.color_field || !label.is_empty();
    let gradient = color_gradient(spec, context);
    if let Some(gradient) = gradient {
        let shapes = shape_legend(spec, context, entries);
        let bar = VegaLegend {
            orient: orient.unwrap_or_default(),
            title: spec.legend_title.clone(),
            style,
            entries: Vec::new(),
            gradient: Some(gradient),
        };
        legends.extend((spec.legend != LegendPos::None).then_some(bar));
        legends.extend(shapes);
    } else if spec.legend != LegendPos::None && entries.iter().any(named) {
        let options = &spec.legend_options;
        let mark_color = mark_color(spec, context);
        let entries = color_legend(entries, &symbols, |index, color| {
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
            let scaled_shape = symbol.shape;
            let stroke = options
                .legend_strokes
                .as_ref()
                .and_then(|strokes| strokes.get(index));
            if let Some(stroke) = stroke {
                symbol.shape = VegaLegendShape::Stroke;
                symbol.fill = None;
                symbol.stroke_width = stroke.width;
                symbol.dash.clone_from(&stroke.dash);
            }
            symbols.apply(&mut symbol);
            if context.shape_field {
                symbol.shape = scaled_shape;
            }
            if let Some(stroke) = stroke.filter(|_| context.stroke_width_field) {
                symbol.stroke_width = stroke.width;
            }
            symbol
        });
        legends.push(VegaLegend {
            orient: orient.unwrap_or_default(),
            title: spec.legend_title.clone(),
            style,
            entries,
            gradient: None,
        });
    }
    if let Some((title, mut entries)) = size_legend(spec, context).filter(|_| !context.hides_size())
    {
        let options = context.size_legend.clone().unwrap_or_default();
        options.symbols.apply_to_sizes(&mut entries);
        legends.push(VegaLegend {
            orient: options.orient.unwrap_or_default(),
            title,
            style: options.style,
            entries,
            gradient: None,
        });
    }
    if !context.color_field {
        // Vega-Lite puts a shape legend after the size legend.
        legends.reverse();
    }
    spec.legend_options.vega_legends = legends;
}

/// The legend of a shape field whose color has a gradient. `values` are the shape's.
fn shape_legend(
    spec: &ChartSpec,
    context: &LegendContext,
    values: Vec<(String, Color)>,
) -> Option<VegaLegend> {
    let properties = context.shape_legend.as_ref()?;
    if properties.hidden {
        return None;
    }
    // The numbers in ascending order, like the shapes they get.
    let mut ranked: Vec<_> = values.into_iter().enumerate().collect();
    let number = |label: &str| label.parse().unwrap_or(f64::INFINITY);
    ranked.sort_by(|(_, a), (_, b)| number(&a.0).total_cmp(&number(&b.0)));
    let (indices, values): (Vec<_>, Vec<_>) = ranked.into_iter().unzip();
    let entries = color_legend(values, &properties.symbols, |rank, _| {
        let shape = plotted_shape(spec, indices[rank]).unwrap_or(context.shape);
        let size = 4.0 * SYMBOL_RADIUS * SYMBOL_RADIUS;
        let mut symbol = context.size_symbol(shape, size, mark_color(spec, context));
        let scaled_shape = symbol.shape;
        properties.symbols.apply(&mut symbol);
        symbol.shape = scaled_shape;
        symbol
    });
    (!entries.is_empty()).then(|| VegaLegend {
        orient: properties.orient.unwrap_or_default(),
        title: properties
            .title
            .clone()
            .unwrap_or_else(|| context.shape_title.clone()),
        style: properties.style.clone(),
        entries,
        gradient: None,
    })
}

/// The bar that shows the color scale of a field of numbers.
fn color_gradient(spec: &ChartSpec, context: &LegendContext) -> Option<VegaLegendGradient> {
    let ramp = spec.legend_options.vega_color_ramp.as_ref()?;
    context.color_field.then(|| VegaLegendGradient {
        ramp: ramp.clone(),
        opacity: context.opacity,
    })
}

/// Take the legends out of the parsed chart of a layered or concatenated view, to be
/// merged with those of the other views. `domain` is the color scale's shared domain.
pub(in crate::frontend) fn take_composed_legends(
    spec: &mut ChartSpec,
    context: &LegendContext,
    explicit: ExplicitLegend,
    properties: LegendProperties,
    entries: Vec<(String, Color)>,
    domain: Option<&[String]>,
) -> Vec<ComposedLegend> {
    let mut legends = Vec::new();
    let title = spec.legend_title.take();
    if context.color_field {
        let shape = plotted_shape(spec, 0)
            .filter(|_| context.mark == "point")
            .unwrap_or(context.shape);
        let values = if spec.legend == LegendPos::None && !explicit.hidden() {
            Default::default()
        } else {
            ranked(entries, domain)
        };
        legends.push(ComposedLegend {
            channel: Channel::Color,
            hidden: explicit.hidden,
            off_chart: explicit.off_chart,
            orient: properties.orient,
            title,
            title_is_explicit: explicit.title || context.title_is_explicit,
            style: properties.style,
            symbols: properties.symbols,
            entries: match color_gradient(spec, context) {
                Some(gradient) => Entries::Gradient {
                    ramp: gradient.ramp,
                    opacity: context.sets_opacity().then_some(gradient.opacity),
                    style: SymbolStyle {
                        encoding: None,
                        ..context.style(DatasetPointStyle::Circle)
                    },
                },
                None => Entries::Color {
                    style: context.style(shape),
                    values,
                },
            },
        });
    }
    if let Some((title, entries)) = size_legend(spec, context) {
        let options = context.size_legend.clone().unwrap_or_default();
        legends.push(ComposedLegend {
            channel: Channel::Size,
            hidden: context.size_legend.is_some().then_some(options.is_null),
            off_chart: options.is_off_chart(),
            orient: options.orient,
            title,
            title_is_explicit: context.size_title_is_explicit,
            style: options.style,
            symbols: options.symbols,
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
    let ticks = crate::scale::D3Ticks::new(min, max, SYMBOL_TICKS);
    let entries = ticks
        .labeled()
        .into_iter()
        .map(|(value, label)| VegaLegendEntry {
            label,
            symbol: context.size_symbol(
                shape,
                super::scaled_size(&context.mark, value, min, max),
                color,
            ),
            is_rest: false,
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
    overrides: &SymbolOverrides,
    symbol: impl Fn(usize, Color) -> VegaLegendSymbol,
) -> Vec<VegaLegendEntry> {
    let shown = overrides.shown(values.len());
    let hidden = values.len() - shown;
    values
        .into_iter()
        .take(shown)
        .enumerate()
        .map(|(index, (label, color))| VegaLegendEntry {
            label: if hidden > 0 && index + 1 == shown {
                more_entries(hidden + 1)
            } else {
                label
            },
            symbol: symbol(index, color),
            is_rest: hidden > 0 && index + 1 == shown,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
