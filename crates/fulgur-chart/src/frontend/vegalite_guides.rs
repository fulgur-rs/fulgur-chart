//! The legends of a Vega-Lite unit chart, as `crate::layout::vega_legend` draws them.
//!
//! A color field (or a `shape`, `strokeDash` or `strokeWidth` field) gets a legend of its
//! values, and a quantitative `size` field one of round sizes. Each entry shows the symbol
//! Vega-Lite picks for the mark: squares for bars, lines for lines, outlined circles for
//! points, and so on (`compile/legend/encode.ts` and the composite marks' normalizers).
//!
//! What the legends need of the spec is read before parsing, since the parser rewrites
//! time units, aggregates, and mark properties ([`LegendContext::capture`]).

use super::color_range::{ColorRange, color_at};
use super::composed_legends::{Channel, ComposedLegend, Entries, draw, ranked};
use super::field_titles::FieldTitles;
use super::legend::{ExplicitLegend, LegendProperties, parse_legend};
use super::mark_config::LegendDefaults;
use super::shape::{ShapeScale, Shapes};
use super::timeunit::ColorTimeKeys;
use crate::color::parse_color;
use crate::d3format::NumberFormat;
use crate::d3time::TimeFormat;
use crate::ir::VegaRampDates;
use crate::ir::{
    ChartKind, ChartSpec, Color, DatasetPointStyle, LegendPos, VegaClasses, VegaColorRamp,
    VegaLegend, VegaLegendEntry, VegaLegendGradient, VegaLegendOrient, VegaLegendShape,
    VegaLegendSymbol, VegaNumberBins, VegaNumberScale,
};
use crate::layout::vega_legend::single_value_label;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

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

/// The labeled values of a legend of symbols for a scale of colors.
pub(super) fn ramp_labels(
    ramp: &VegaColorRamp,
    options: &EntryOptions,
    shown: impl Fn(usize) -> usize,
) -> Vec<(f64, String)> {
    if let Some(classes) = &ramp.classes {
        return options.class_labels(classes, shown);
    }
    if let Some(dates) = &ramp.dates {
        let format = options.dates_format(dates);
        let count = options.tick_count.unwrap_or(SYMBOL_TICKS);
        let values = options.numbers();
        let values =
            values.unwrap_or_else(|| crate::temporal::vega_dates(ramp.min, ramp.max, count));
        return values
            .into_iter()
            .map(|value| (value, format.format(value as i64).unwrap_or_default()))
            .collect();
    }
    let mut labeled = options.labeled(ramp.min, ramp.max, SYMBOL_TICKS);
    if ramp.min == ramp.max {
        if options.values.is_none() {
            labeled = vec![(ramp.min, String::new())];
        }
        for (value, label) in &mut labeled {
            *label = options.single_label(*value);
        }
    }
    labeled
}

/// What a legend shows, which decides where its symbols take their colors from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LegendKind {
    /// The color scale, which paints the symbols.
    Color,
    /// Another scale. The symbols show the constant color of the marks, or Vega-Lite's base
    /// colors next to a color field.
    Other,
}

/// How the symbols of a legend are painted.
#[derive(Clone, Debug)]
pub(super) struct SymbolStyle {
    shape: VegaLegendShape,
    /// The color scale fills the symbols.
    fills: bool,
    /// The color scale outlines the symbols.
    strokes: bool,
    encoding: SymbolEncoding,
}

/// What the marks set themselves (Vega-Lite's `encode.symbols`), which wins over the
/// options of the legend.
#[derive(Clone, Debug, Default, PartialEq)]
struct SymbolEncoding {
    opacity: Option<f64>,
    /// `Some(None)` leaves the symbols hollow.
    fill: Option<Option<Color>>,
    stroke: Option<Color>,
    /// The look from the defaults of marks in `config`.
    stroke_width: Option<f64>,
    stroke_opacity: Option<f64>,
    fill_opacity: Option<f64>,
    dash: Vec<f64>,
}

impl SymbolEncoding {
    /// The encoding of the first layer that sets anything, as Vega-Lite merges them.
    fn or(self, other: Self) -> Self {
        if self == Self::default() { other } else { self }
    }
}

impl SymbolStyle {
    /// The symbol of one entry whose color is `color` in the color scale, if the legend has
    /// one that holds the entry.
    pub(super) fn symbol(
        &self,
        color: Option<Color>,
        overrides: &SymbolOverrides,
    ) -> VegaLegendSymbol {
        let encoding = &self.encoding;
        let opacity = encoding.opacity.or(overrides.opacity).unwrap_or(1.0);
        let faded = |color: Color, own: Option<f64>| Color {
            a: color.a * (opacity * own.unwrap_or(1.0)) as f32,
            ..color
        };
        let fill = if self.fills {
            color
        } else {
            encoding.fill.unwrap_or(overrides.fill_color)
        };
        // Vega-Lite makes the outline of symbols with a constant fill transparent.
        let bare = encoding.fill.flatten().is_some() && encoding.stroke.is_none();
        let clear = Color {
            a: 0.0,
            ..BASE_FILL
        };
        let stroke = if self.strokes {
            color
        } else {
            encoding
                .stroke
                .or(bare.then_some(clear))
                .or(overrides.stroke_color)
                .or((!self.fills).then_some(BASE_STROKE))
        };
        VegaLegendSymbol {
            shape: self.shape.clone(),
            radius: SYMBOL_RADIUS,
            fill: fill.map(|fill| faded(fill, encoding.fill_opacity)),
            stroke: stroke
                .filter(|stroke| *stroke != clear)
                .map(|stroke| faded(stroke, encoding.stroke_opacity)),
            stroke_width: encoding.stroke_width.unwrap_or(SYMBOL_STROKE_WIDTH),
            dash: encoding.dash.clone(),
            // Vega measures transparent outlines, but not those of invisible symbols.
            outline_room: stroke.is_some() && opacity != 0.0,
        }
    }

    pub(super) fn fills_and_strokes(&self) -> bool {
        self.fills && self.strokes
    }

    /// Let the color scale also paint what it paints in another layer.
    pub(super) fn merge_paint(&mut self, other: &Self) {
        self.fills |= other.fills;
        self.strokes |= other.strokes;
    }

    /// Take in the style of a later layer that shares the legend.
    pub(super) fn merge(&mut self, other: Self) {
        self.merge_paint(&other);
        if other.shape == VegaLegendShape::Point(DatasetPointStyle::Circle) {
            self.shape = other.shape;
        }
        self.encoding = std::mem::take(&mut self.encoding).or(other.encoding);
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
    pub(super) fill_color: Option<Color>,
    pub(super) stroke_color: Option<Color>,
    pub(super) opacity: Option<f64>,
}

/// One of `legend.values`.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frontend) enum LegendValue {
    Number {
        number: f64,
        /// How a discrete scale names it.
        category: String,
    },
    Text(String),
}

/// Which entries a `legend` asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct EntryOptions {
    pub(super) values: Option<Vec<LegendValue>>,
    pub(super) tick_count: Option<f64>,
    pub(super) gradient_opacity: Option<f64>,
    /// How the labels that are numbers are written.
    pub(super) format: Option<NumberFormat>,
    /// `config.numberFormat`, which is only for scales of numbers.
    pub(super) default_format: Option<NumberFormat>,
    /// The two formats of dates (vegalite_color_dates.rs).
    pub(super) time_format: Option<String>,
    pub(super) default_time_format: Option<String>,
    /// The length of the bins, for categories that are bins.
    pub(super) bin_step: Option<f64>,
}

impl VegaLegendGradient {
    /// Whether the bar consists of the blocks of no classes.
    pub(super) fn is_empty(&self) -> bool {
        self.ramp.classes.is_some() && self.values.as_ref().is_some_and(Vec::is_empty)
    }
}

impl EntryOptions {
    /// Whether a text is among the chosen values.
    pub(super) fn has_text(&self) -> bool {
        let mut values = self.values.iter().flatten();
        values.any(|value| matches!(value, LegendValue::Text(_)))
    }

    /// Take what is not set from `other`.
    pub(super) fn or(self, other: Self) -> Self {
        Self {
            values: self.values.or(other.values),
            tick_count: self.tick_count.or(other.tick_count),
            gradient_opacity: self.gradient_opacity.or(other.gradient_opacity),
            format: self.format.or(other.format),
            default_format: self.default_format.or(other.default_format),
            time_format: self.time_format.or(other.time_format),
            default_time_format: self.default_time_format.or(other.default_time_format),
            bin_step: self.bin_step.or(other.bin_step),
        }
    }

    /// The format of the labels on a scale of numbers.
    fn scale_format(&self) -> Option<&NumberFormat> {
        self.format.as_ref().or(self.default_format.as_ref())
    }

    /// The format of the labels on a scale of dates.
    fn dates_format(&self, dates: &VegaRampDates) -> TimeFormat {
        let (own, config) = (&self.time_format, &self.default_time_format);
        super::color_dates::format(dates, own.as_deref(), config.as_deref())
    }

    /// The label of the only value of a scale of numbers.
    pub(super) fn single_label(&self, value: f64) -> String {
        single_value_label(value, self.scale_format())
    }

    /// The label of a category. Like in Vega, a format takes it for a number.
    fn category_label(&self, label: String) -> String {
        if let Some(step) = self.bin_step {
            let Ok(start) = label.parse() else {
                return label;
            };
            return super::color_bins::category_label(start, step, self.default_format.as_ref());
        }
        let Some(format) = &self.format else {
            return label;
        };
        format.format(match label.as_str() {
            "false" | "null" => 0.0,
            "true" => 1.0,
            text => super::expr::string_to_number(text),
        })
    }

    /// The `values` of a scale of numbers, also those outside its domain.
    fn numbers(&self) -> Option<Vec<f64>> {
        let values = self.values.as_ref()?.iter();
        Some(
            values
                .filter_map(|value| match value {
                    LegendValue::Number { number, .. } => Some(*number),
                    LegendValue::Text(_) => None,
                })
                .collect(),
        )
    }

    /// The labeled numbers of a legend of symbols for a scale from `min` to `max`, about
    /// `count` of them by default.
    pub(super) fn labeled(&self, min: f64, max: f64, count: f64) -> Vec<(f64, String)> {
        let count = self.tick_count.unwrap_or(count);
        let ticks = (count > 0.0)
            .then(|| crate::scale::D3Ticks::new(min, max, count).with_format(self.scale_format()));
        if min == max && ticks.is_some() {
            // A single number has no step to round by either.
            let values = self.numbers().unwrap_or_else(|| vec![min]);
            return values
                .into_iter()
                .map(|value| (value, self.single_label(value)))
                .collect();
        }
        match (self.numbers(), ticks) {
            (Some(values), ticks) => values
                .into_iter()
                .map(|value| {
                    let label = ticks.as_ref().map_or_else(
                        // Without ticks there is no step to round by.
                        || self.single_label(value),
                        |ticks| ticks.label(value),
                    );
                    (value, label)
                })
                .collect(),
            (None, Some(ticks)) => ticks.labeled(),
            (None, None) => Vec::new(),
        }
    }

    /// The classes of a scale with the number each begins with, which is no number for the
    /// first one. `shown` tells how many entries fit; the last one then stands for the rest.
    pub(super) fn class_labels(
        &self,
        classes: &VegaClasses,
        shown: impl Fn(usize) -> usize,
    ) -> Vec<(f64, String)> {
        let starts = std::iter::once(classes.start()).chain(classes.bounds.iter().copied());
        let end = classes.is_binned.then_some(classes.span.1);
        let labels = classes.labels(self.scale_format(), self.tick_count);
        self.range_labels(starts.collect(), end, labels, shown)
    }

    /// The bins whose middles a scale of numbers takes. Vega writes their ends as precisely as
    /// the ticks between the ends of the domain.
    fn bin_labels(
        &self,
        bins: &VegaNumberBins,
        is_open: bool,
        shown: impl Fn(usize) -> usize,
    ) -> Vec<(f64, String)> {
        let count = self.tick_count.unwrap_or(SYMBOL_TICKS);
        let count = count.max(bins.edges.len() as f64);
        let (first, last) = bins.ends;
        let ticks = crate::scale::D3Ticks::new(first.min(last), first.max(last), count)
            .with_format(self.scale_format());
        let (end, starts) = match bins.edges.split_last() {
            Some((end, starts)) => ((!is_open).then_some(*end), starts.to_vec()),
            None => (None, Vec::new()),
        };
        self.range_labels(starts, end, |value| ticks.label(value), shown)
    }

    /// The ranges that begin with each of `starts`, or with the `values`. The last one ends at
    /// `end`, if it is the last of all.
    fn range_labels(
        &self,
        starts: Vec<f64>,
        end: Option<f64>,
        labels: impl Fn(f64) -> String,
        shown: impl Fn(usize) -> usize,
    ) -> Vec<(f64, String)> {
        let values = self.numbers().unwrap_or(starts);
        let fits = shown(values.len());
        // Vega takes the last one before the rest for the end of the scale.
        let named = if fits < values.len() {
            fits.saturating_sub(1)
        } else {
            values.len()
        };
        let text = |value: f64| value.is_finite().then(|| labels(value));
        // Only the whole list tells where the last bin ends.
        let is_whole = self.values.is_none() && named == values.len();
        let end = end.filter(|_| is_whole).and_then(text);
        (0..values.len())
            .map(|index| {
                let next = values[..named].get(index + 1);
                let next = match next {
                    Some(value) => text(*value),
                    None => end.clone().filter(|_| index + 1 == values.len()),
                };
                let label = match (text(values[index]), next) {
                    (Some(low), Some(high)) => format!("{low} \u{2013} {high}"),
                    (None, Some(high)) => format!("< {high}"),
                    (low, None) => format!("\u{2265} {}", low.unwrap_or_else(|| "null".into())),
                };
                (values[index], label)
            })
            .collect()
    }

    /// The `values` of a color scale with their place and color among its `entries`.
    /// Values the scale does not hold stay in the legend without its color, as in Vega.
    fn pick(&self, entries: Vec<(String, Color)>) -> Vec<ColorEntry> {
        let Some(values) = &self.values else {
            return entries
                .into_iter()
                .enumerate()
                .map(|(index, (label, color))| ColorEntry {
                    label,
                    scaled: Some((index, color)),
                })
                .collect();
        };
        let mut places = std::collections::HashMap::with_capacity(entries.len());
        for (index, (label, color)) in entries.iter().enumerate() {
            places.entry(label.as_str()).or_insert((index, *color));
        }
        values
            .iter()
            .map(|value| match value {
                LegendValue::Number { category: text, .. } | LegendValue::Text(text) => {
                    text.clone()
                }
            })
            .map(|label| {
                let scaled = places.get(label.as_str()).copied();
                ColorEntry { label, scaled }
            })
            .collect()
    }
}

/// One entry of a color legend.
struct ColorEntry {
    label: String,
    /// Its place in the color scale and its color there, if the scale holds it.
    scaled: Option<(usize, Color)>,
}

impl SymbolOverrides {
    /// Take what is not set from `other`.
    pub(super) fn or(self, other: Self) -> Self {
        Self {
            shape: self.shape.or(other.shape),
            size: self.size.or(other.size),
            stroke_width: self.stroke_width.or(other.stroke_width),
            limit: self.limit.or(other.limit),
            fill_color: self.fill_color.or(other.fill_color),
            stroke_color: self.stroke_color.or(other.stroke_color),
            opacity: self.opacity.or(other.opacity),
        }
    }

    /// Change the shape and size of a color legend's symbol.
    pub(super) fn apply(&self, symbol: &mut VegaLegendSymbol) {
        if let Some(shape) = &self.shape {
            symbol.shape = shape.clone();
        }
        symbol.radius = self.size.map_or(symbol.radius, |size| size.sqrt() / 2.0);
        symbol.stroke_width = self.stroke_width.unwrap_or(symbol.stroke_width);
    }

    /// Drop the entries past the limit of a legend of numbers.
    fn cut(&self, entries: &mut Vec<VegaLegendEntry>) {
        let shown = self.shown(entries.len());
        let hidden = entries.len() - shown;
        entries.truncate(shown);
        if let Some(last) = entries.last_mut().filter(|_| hidden > 0) {
            last.label = more_entries(hidden + 1);
            last.is_rest = true;
        }
    }

    pub(super) fn shown(&self, count: usize) -> usize {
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
    /// What the symbols take from the defaults of marks in `config`.
    defaults: LegendDefaults,
    paint: SymbolPaint,
    shape: DatasetPointStyle,
    opacity: f64,
    /// Whether the view sets that opacity itself, so that no later layer changes it.
    opacity_is_explicit: bool,
    /// Whether `encoding.color` names a field.
    color_field: bool,
    /// Whether `encoding.strokeWidth` names a field.
    stroke_width_field: bool,
    /// The default colors of that field.
    color_range: ColorRange,
    /// `encoding.color.legend` is `null` or `false`.
    color_hidden: bool,
    /// The default title of the color or stroke legend.
    title: Option<String>,
    /// Whether the channel sets that title itself.
    title_is_explicit: bool,
    /// The constant color of the marks; `None` is the theme's first color.
    mark_color: Option<Color>,
    /// The fill an outlined symbol keeps.
    base_fill: Option<Color>,
    /// The outline a filled symbol gets.
    base_stroke: Option<Color>,
    /// The channels of numbers with a legend of symbols, in the order Vega-Lite draws them.
    numbers: Vec<FieldChannel>,
    /// The `shape` field, which has a legend of its own unless the color shares it.
    shape_channel: Option<FieldChannel>,
    /// The symbols of its values.
    shapes: Rc<Shapes>,
    /// The field of the color, and the `legend` it sets.
    color_source: Option<String>,
    /// Whether the color scale lists its values.
    color_is_listed: bool,
    color_legend: Option<LegendProperties>,
    /// `config.legend`.
    config: LegendProperties,
}

/// A `size`, `strokeWidth`, `opacity` or `shape` channel with a legend.
#[derive(Clone, Debug, PartialEq)]
struct FieldChannel {
    channel: Channel,
    /// The field. Channels that agree on it share a legend.
    field: Option<String>,
    title: Option<String>,
    /// Whether the channel sets that title itself.
    title_is_explicit: bool,
    /// The `legend` of the channel, when it is set.
    legend: Option<LegendProperties>,
}

impl FieldChannel {
    fn capture(
        channel: Channel,
        path: &str,
        definition: &Value,
        titles: &FieldTitles,
        keys: Option<&ColorTimeKeys>,
    ) -> Option<Self> {
        let set = |key: &str| definition.get(key).is_some_and(|value| !value.is_null());
        // `scale: null` takes the numbers as they are. A shape without a scale still has a say
        // in the legend of the other views.
        let unscaled =
            channel != Channel::Shape && definition.get("scale").is_some_and(Value::is_null);
        if !(set("field") || set("aggregate")) || unscaled {
            return None;
        }
        // vegalite_legend.rs reports what is wrong with it.
        let legend = definition
            .get("legend")
            .and_then(|legend| parse_legend(legend, path).ok());
        let title = legend.as_ref().and_then(|legend| legend.title.clone());
        Some(Self {
            channel,
            field: field_of(definition).map(|field| super::number_bins::source(field).to_owned()),
            title_is_explicit: definition.get("title").is_some() || title.is_some(),
            title: title.unwrap_or_else(|| channel_title(definition, titles, keys)),
            legend,
        })
    }

    fn field(&self) -> Option<&str> {
        self.field.as_deref()
    }
}

/// The scales of numbers that a legend shows, and how its symbols look.
#[derive(Clone, Debug)]
pub(super) struct SizeScale {
    context: LegendContext,
    shape: DatasetPointStyle,
    encoding: SymbolEncoding,
    /// The first one names the values.
    scales: Vec<(Channel, VegaNumberScale)>,
    /// The scale of colors that the legend also shows.
    color: Option<SharedColor>,
    /// Whether the look of a bar, which symbols do not have, came before `encoding`.
    looks_like_a_bar: bool,
}

/// The scale of colors in a legend of sizes.
#[derive(Clone, Debug)]
struct SharedColor {
    ramp: VegaColorRamp,
    /// How it paints the symbols.
    style: SymbolStyle,
    /// The side that the legend of the colors asks for.
    orient: Option<VegaLegendOrient>,
}

/// The legend of a color scale that joins one of sizes.
pub(super) struct ColorPart<'a> {
    pub(super) ramp: &'a VegaColorRamp,
    pub(super) style: &'a SymbolStyle,
    /// Whether the legend sets the look of its bar.
    pub(super) looks: bool,
    pub(super) orient: Option<VegaLegendOrient>,
    pub(super) is_first: bool,
}

/// The symbol of a legend for two marks: the first one, unless the second is a circle.
fn first_shape(first: &DatasetPointStyle, second: &DatasetPointStyle) -> DatasetPointStyle {
    match second {
        DatasetPointStyle::Circle => DatasetPointStyle::Circle,
        _ => first.clone(),
    }
}

impl SizeScale {
    /// Take in the scale of a later layer that shares the legend.
    pub(super) fn merge(&mut self, other: &Self) {
        if other.shape == DatasetPointStyle::Circle && other.context.paint != SymbolPaint::Line {
            // The sizes of the circles, not the line widths of a trail.
            let encoding = std::mem::take(&mut self.encoding);
            *self = other.clone();
            self.encoding = encoding.or(other.encoding.clone());
        } else if self.encoding == SymbolEncoding::default() {
            self.encoding = other.encoding.clone();
        }
    }

    /// The legend that also shows the colors of a scale. The first legend that sets the look of
    /// its symbols, or of its bar, decides about the symbols.
    pub(super) fn colored(&self, color: &ColorPart) -> Self {
        let (own, theirs) = (self.encoding.clone(), color.style.encoding.clone());
        let encoding = match (color.is_first, color.ramp.classes.is_some()) {
            (true, true) => theirs.or(own),
            (true, false) if color.looks => SymbolEncoding::default(),
            _ if self.looks_like_a_bar => own,
            (false, true) => own.or(theirs),
            _ => own,
        };
        // A continuous scale would have a bar and names no symbol.
        let shape = match &color.style.shape {
            VegaLegendShape::Point(shape) if color.ramp.classes.is_some() => match color.is_first {
                true => first_shape(shape, &self.shape),
                false => first_shape(&self.shape, shape),
            },
            _ => self.shape.clone(),
        };
        Self {
            encoding,
            shape,
            looks_like_a_bar: self.looks_like_a_bar
                || (color.is_first && color.looks && color.ramp.classes.is_none()),
            color: Some(SharedColor {
                ramp: color.ramp.clone(),
                style: color.style.clone(),
                orient: color.orient,
            }),
            ..self.clone()
        }
    }

    /// The legend that also shows the scales of `other`, a later one.
    pub(super) fn with(&self, other: &Self) -> Self {
        let mut scales = self.scales.clone();
        for scale in &other.scales {
            if scales.iter().all(|(channel, _)| *channel != scale.0) {
                scales.push(scale.clone());
            }
        }
        // The sizes name the values.
        scales.sort_by_key(|(channel, _)| *channel != Channel::Size);
        let color = match (self.color.clone(), &other.color) {
            (Some(mut color), Some(other)) => {
                color.style.merge_paint(&other.style);
                Some(color)
            }
            (own, other) => own.or_else(|| other.clone()),
        };
        let encoding = self.encoding.clone();
        Self {
            encoding: if self.looks_like_a_bar {
                encoding
            } else {
                encoding.or(other.encoding.clone())
            },
            shape: first_shape(&self.shape, &other.shape),
            scales,
            color,
            ..self.clone()
        }
    }

    /// Whether the legend runs like the bar of its colors would. `orient` is the default side.
    pub(super) fn runs_like_a_bar(&self, orient: Option<VegaLegendOrient>) -> bool {
        self.color.as_ref().is_some_and(|color| {
            let orient = color.orient.or(orient).unwrap_or_default();
            color.ramp.classes.is_none() && orient.is_corner()
        })
    }

    /// The entries of the legend with the properties it is drawn with.
    pub(super) fn entries(&self, properties: &LegendProperties) -> Vec<VegaLegendEntry> {
        let Some((channel, first)) = self.scales.first() else {
            return Vec::new();
        };
        let shown = |count: usize| properties.symbols.shown(count);
        // Vega names the values by the scale of the sizes, or else by that of the colors.
        let labeled = match &self.color {
            Some(color) if *channel != Channel::Size => {
                ramp_labels(&color.ramp, &properties.entries, shown)
            }
            _ => match (&first.classes, &first.bins) {
                (Some(classes), _) => properties.entries.class_labels(classes, shown),
                (None, Some(bins)) => {
                    // Without its first value, the list no longer tells where it ends.
                    let start = bins.edges.first();
                    let is_open = start.is_some_and(|start| first.map(*start) == 0.0);
                    properties.entries.bin_labels(bins, is_open, shown)
                }
                (None, None) => {
                    let (min, max) = first.extent();
                    properties.entries.labeled(min, max, SYMBOL_TICKS)
                }
            },
        };
        // Vega leaves out a first value that the scale makes zero.
        let names_by_color = self.color.is_some() && *channel != Channel::Size;
        let drops_first = !names_by_color
            && properties.entries.values.is_none()
            && labeled
                .first()
                .is_some_and(|(value, _)| first.map(*value) == 0.0);
        let mut entries: Vec<VegaLegendEntry> = labeled
            .into_iter()
            .map(|(value, label)| {
                let scaled = |channel| {
                    let (_, scale) = self.scales.iter().find(|(known, _)| *known == channel)?;
                    Some(scale.map(value).max(0.0))
                };
                let mut encoding = self.encoding.clone();
                if let Some(opacity) = scaled(Channel::Opacity) {
                    encoding.opacity = Some(opacity.min(1.0));
                }
                let mut style =
                    self.context
                        .style(self.shape.clone(), LegendKind::Other, &encoding);
                let mut color = None;
                if let Some(shared) = &self.color {
                    style.merge_paint(&shared.style);
                    color = Some(color_at(&shared.ramp, value));
                }
                let mut symbol = style.symbol(color, &properties.symbols);
                properties.symbols.apply(&mut symbol);
                if let Some(width) = scaled(Channel::StrokeWidth) {
                    symbol.stroke_width = width;
                }
                match scaled(Channel::Size) {
                    Some(size) if self.context.paint == SymbolPaint::Line => {
                        symbol.stroke_width = size;
                    }
                    Some(size) => symbol.radius = size.sqrt() / 2.0,
                    None => {}
                }
                VegaLegendEntry {
                    label,
                    symbol,
                    is_rest: false,
                }
            })
            .collect();
        let count = entries.len();
        if !drops_first || properties.symbols.shown(count) == count {
            properties.symbols.cut(&mut entries);
            entries.drain(..usize::from(drops_first));
        } else {
            // The rest then begins with the last entry that Vega lists before it.
            let kept = properties.symbols.shown(count).saturating_sub(2);
            entries.truncate(kept + 1);
            let mut rest = entries[kept].clone();
            rest.label = more_entries(count - kept);
            rest.is_rest = true;
            entries.push(rest);
            entries.remove(0);
        }
        entries
    }
}

fn field_of(channel: &Value) -> Option<&str> {
    channel.get("field").and_then(Value::as_str)
}

/// Vega-Lite's title of a field definition: its own `title`, else one derived from the
/// field and its transform. `None` stands for `null`, and an empty title stays one.
fn channel_title(
    channel: &Value,
    titles: &FieldTitles,
    keys: Option<&ColorTimeKeys>,
) -> Option<String> {
    match channel.get("title") {
        Some(Value::Null) => return None,
        Some(title) => {
            if let Some(text) = super::axis_titles::title_text(title) {
                return Some(text);
            }
        }
        None => {}
    }
    titles.title(channel.as_object()?, keys)
}

impl LegendContext {
    /// Read the legend settings of a unit spec as written.
    pub(in crate::frontend) fn capture(
        value: &Value,
        config: &LegendProperties,
        titles: &FieldTitles,
        keys: Option<&ColorTimeKeys>,
    ) -> Self {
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
            .filter(|_| {
                let marks = [
                    "point", "circle", "square", "arc", "bar", "rect", "geoshape",
                ];
                marks.contains(&name)
            })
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
        let defaults = LegendDefaults::of(mark);
        let own_opacity = mark
            .get("opacity")
            .and_then(Value::as_f64)
            .filter(|_| !defaults.hides_opacity);
        let default_opacity = match name {
            _ if defaults.hides_opacity => 1.0,
            "point" | "circle" | "square" | "tick"
                if !aggregated && mark.get("fillOpacity").is_none() =>
            {
                0.7
            }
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
        // A count needs no field.
        let counted = encoding
            .get("color")
            .is_some_and(|color| color.get("aggregate").is_some_and(|op| op == "count"));
        let color_field =
            (has_field("color") || counted) && !super::mark::color_is_overridden(value);
        let color_range = encoding
            .get("color")
            .filter(|_| color_field)
            .map(|color| ColorRange::of(name, color))
            .unwrap_or_default();
        let color_hidden = encoding
            .get("color")
            .and_then(|color| color.get("legend"))
            .is_some_and(|legend| matches!(legend, Value::Null | Value::Bool(false)));
        let title_channel = if color_field {
            Some("color")
        } else {
            ["strokeDash", "strokeWidth"]
                .into_iter()
                .filter(|channel| {
                    *channel != "strokeWidth" || !matches!(name, "point" | "circle" | "square")
                })
                .find(|channel| has_field(channel))
        };
        let title =
            title_channel.and_then(|channel| channel_title(&encoding[channel], titles, keys));

        let titled = |channel: &str| {
            encoding
                .get(channel)
                .is_some_and(|channel| channel.get("title").is_some())
                // Vega-Lite takes the title of a constant for a default one.
                && !encoding[channel]
                    .get("field")
                    .and_then(Value::as_str)
                    .is_some_and(super::fields::is_constant)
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
            as_color(constant("fill").filter(|_| !defaults.hides_fill || encoded("fill").is_some()))
        };
        // Lines and composite marks keep their stroke to themselves.
        let base_stroke = as_color(constant("stroke")).filter(|_| paint == SymbolPaint::Fill);

        let symbols = matches!(name, "point" | "circle" | "square");
        let numbers = [
            (Channel::Size, "size", "encoding.size.legend"),
            (
                Channel::StrokeWidth,
                "strokeWidth",
                "encoding.strokeWidth.legend",
            ),
            (Channel::Opacity, "opacity", "encoding.opacity.legend"),
        ]
        .into_iter()
        .filter(|(channel, ..)| match channel {
            Channel::Size => true,
            Channel::Opacity => symbols || matches!(name, "bar" | "rect" | "tick"),
            _ => symbols,
        })
        .filter_map(|(channel, name, path)| {
            FieldChannel::capture(channel, path, encoding.get(name)?, titles, keys)
        })
        .collect();
        Self {
            mark: name.to_string(),
            paint,
            shape,
            opacity,
            opacity_is_explicit: explicit_opacity.is_some(),
            color_field,
            stroke_width_field: has_field("strokeWidth") && !symbols,
            color_range,
            color_hidden,
            title,
            title_is_explicit: title_channel.is_some_and(titled),
            mark_color,
            base_fill,
            base_stroke,
            numbers,
            shape_channel: encoding
                .get("shape")
                .filter(|_| name == "point")
                .and_then(|shape| {
                    let path = "encoding.shape.legend";
                    FieldChannel::capture(Channel::Shape, path, shape, titles, keys)
                }),
            shapes: Rc::default(),
            color_source: encoding
                .get("color")
                .filter(|_| color_field)
                .and_then(field_of)
                .map(str::to_owned),
            color_is_listed: encoding
                .get("color")
                .and_then(|color| color.get("scale")?.get("domain"))
                .is_some_and(Value::is_array),
            color_legend: encoding
                .get("color")
                .and_then(|color| parse_legend(color.get("legend")?, "encoding.color.legend").ok()),
            defaults,
            config: config.clone(),
        }
    }

    /// Let the color scale fill the symbols too, as it fills the marks of another layer.
    pub(super) fn fill_with_colors(&mut self) {
        if self.paint == SymbolPaint::Outline {
            self.paint = SymbolPaint::Both;
        }
    }

    pub(super) fn config(&self) -> &LegendProperties {
        &self.config
    }

    /// Take the symbols of the values of the shape, and the one that points without a value
    /// have in the legends.
    pub(in crate::frontend) fn set_shapes(
        &mut self,
        shapes: Rc<Shapes>,
        plain: Option<DatasetPointStyle>,
    ) {
        self.shapes = shapes;
        if let Some(plain) = plain {
            self.shape = plain;
        }
    }

    pub(in crate::frontend) fn shapes(&self) -> &Rc<Shapes> {
        &self.shapes
    }

    pub(super) fn title(&self) -> Option<&str> {
        let kept = self.title_is_explicit || !self.config.removes_titles();
        self.title.as_deref().filter(|_| kept)
    }

    pub(in crate::frontend) fn color_range(&self) -> ColorRange {
        self.color_range.clone()
    }

    /// Read the listed colors again once their dates are labels.
    pub(super) fn reread_color_domain(&mut self, value: &Value) {
        let color = value.get("encoding").and_then(|all| all.get("color"));
        if self.color_range.listed_values().is_some()
            && let Some(color) = color
        {
            self.color_range = ColorRange::of(&self.mark, color);
        }
    }

    /// Give a scale of quantiles the numbers of the records of the unit `value`.
    pub(super) fn set_numbers_of(&mut self, value: &Value) {
        if self.color_range.needs_numbers() {
            let mut numbers = super::classes::numbers_in(value, "color");
            numbers.sort_by(f64::total_cmp);
            self.set_numbers(Rc::new(numbers));
        }
    }

    /// The same with the numbers of all views that share the scale, in ascending order.
    pub(in crate::frontend) fn set_numbers(&mut self, numbers: Rc<Vec<f64>>) {
        if !numbers.is_empty() {
            self.color_range.set_numbers(numbers);
        }
    }

    /// Whether a channel of numbers has the field of the colors, whose legend it shares.
    fn shares_color_legend(&self) -> bool {
        self.color_range.is_continuous()
            && self.color_source.is_some()
            && self
                .numbers
                .iter()
                .any(|channel| channel.field() == self.color_source.as_deref())
    }

    /// Whether two channels of numbers have the same field.
    fn shares_number_legend(&self) -> bool {
        let fields = || self.numbers.iter().filter_map(FieldChannel::field);
        fields()
            .enumerate()
            .any(|(index, field)| fields().take(index).any(|other| other == field))
    }

    /// Whether the symbols take the shape of the mark, which they do not from `config`.
    pub(in crate::frontend) fn shows_mark_shape(&self) -> bool {
        !self.defaults.hides_shape
    }

    /// Whether no record has a number for the continuous scale of the colors.
    fn lacks_colors(&self, spec: &ChartSpec) -> bool {
        self.color_field
            && self.color_range.is_continuous()
            && spec.legend_options.vega_color_ramp.is_none()
    }

    pub(super) fn hides_color(&self) -> bool {
        self.color_hidden
    }

    /// The opacity the view gives its legends, unless they set their own.
    fn own_opacity(&self, override_opacity: Option<f64>) -> Option<f64> {
        let set = self.opacity_is_explicit || self.opacity != 1.0;
        // Vega-Lite takes an opacity of zero for none.
        (set && self.opacity != 0.0 && override_opacity.is_none()).then_some(self.opacity)
    }

    /// What the marks set of the symbols of a legend. `overrides` are the options of the
    /// view's own legend and of `config.legend`.
    fn encoding(
        &self,
        kind: LegendKind,
        mark_color: Color,
        overrides: &SymbolOverrides,
    ) -> SymbolEncoding {
        let fills = matches!(self.paint, SymbolPaint::Fill | SymbolPaint::Both);
        let outlines = self.paint != SymbolPaint::Fill;
        let shows_color = kind == LegendKind::Color && self.color_field;
        let kept_fill = match self.paint {
            SymbolPaint::Outline => Some(self.base_fill),
            _ => self.base_fill.map(Some),
        };
        let fill = if !fills {
            kept_fill
        } else if shows_color {
            None
        } else if !self.color_field {
            Some(Some(mark_color))
        } else if overrides.fill_color.is_some() {
            None
        } else {
            // Vega-Lite sets the opacity on the base fill and on the symbol.
            let opacity = overrides.opacity.map_or(self.opacity as f32, |_| 1.0);
            Some(Some(Color {
                a: opacity,
                ..BASE_FILL
            }))
        };
        let stroke = if !outlines {
            self.base_stroke
        } else {
            (!self.color_field).then_some(mark_color)
        };
        SymbolEncoding {
            stroke_width: self.defaults.stroke_width,
            stroke_opacity: self.defaults.stroke_opacity,
            fill_opacity: self.defaults.fill_opacity,
            dash: self.defaults.dash.clone(),
            opacity: self.own_opacity(overrides.opacity),
            fill,
            stroke: stroke.filter(|_| overrides.stroke_color.is_none()),
        }
    }

    fn style(
        &self,
        shape: DatasetPointStyle,
        kind: LegendKind,
        encoding: &SymbolEncoding,
    ) -> SymbolStyle {
        let scaled = kind == LegendKind::Color && self.color_field;
        SymbolStyle {
            shape: if self.paint == SymbolPaint::Line {
                VegaLegendShape::Stroke
            } else {
                VegaLegendShape::Point(shape)
            },
            fills: scaled && matches!(self.paint, SymbolPaint::Fill | SymbolPaint::Both),
            strokes: scaled && self.paint != SymbolPaint::Fill,
            encoding: encoding.clone(),
        }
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
    if context.shape_channel.is_some()
        || context.shares_color_legend()
        || context.shares_number_legend()
        || context.color_range.has_dates()
        // Vega draws no bar for a scale that fills and strokes.
        || context.paint == SymbolPaint::Both && context.color_range.is_continuous()
    {
        // The legend of the shapes or sizes may be that of the colors as well.
        let own = context.color_legend.clone().unwrap_or_default();
        let explicit = ExplicitLegend {
            hidden: context
                .color_legend
                .as_ref()
                .map(|own| own.is_null)
                .or(context.hides_color().then_some(true)),
            title: own.title.is_some(),
        };
        let config = &context.config;
        let legends = take_composed_legends(spec, context, explicit, own, entries, None, config);
        spec.legend_options.vega_legends = draw(legends, config);
        return;
    }
    if context.lacks_colors(spec) {
        spec.legend = LegendPos::None;
    }
    let bar_style = properties.bar_style();
    let LegendProperties {
        orient,
        style,
        symbols,
        entries: mut options,
        ..
    } = properties;
    options.bin_step = context.color_range.bin_step();
    let mut legends = Vec::new();
    // Charts without a color or dash field have one series without a name.
    let named = |(label, _): &(String, Color)| context.color_field || !label.is_empty();
    let gradient = color_gradient(spec, context, &options);
    if let Some(gradient) = gradient {
        let bar = VegaLegend {
            orient: orient.unwrap_or_default(),
            title: spec.legend_title.clone(),
            style: bar_style,
            entries: Vec::new(),
            gradient: Some(gradient).filter(|bar| !bar.is_empty()),
            view: 0,
            own_side: None,
        };
        legends.extend((spec.legend != LegendPos::None).then_some(bar));
    } else if spec.legend != LegendPos::None && entries.iter().any(named) {
        let strokes = spec.legend_options.legend_strokes.as_ref();
        let encoding = context.encoding(LegendKind::Color, mark_color(spec, context), &symbols);
        // The order of the scale's domain, where the spec lists it, is not that of the series.
        let series: HashMap<&str, usize> = spec
            .series
            .iter()
            .enumerate()
            .map(|(index, series)| (series.name.as_str(), index))
            .collect();
        let listed = &spec.legend_options.vega_color_domain;
        let place = |index: usize| match listed.get(index) {
            Some((value, _)) if !series.is_empty() => series.get(value.as_str()).copied(),
            _ => Some(index),
        };
        let entries = color_legend(entries, &symbols, &options, |index, color| {
            let index = index.and_then(place);
            let style = context.style(context.shape.clone(), LegendKind::Color, &encoding);
            let mut symbol = style.symbol(color, &symbols);
            let stroke = strokes.and_then(|strokes| strokes.get(index?));
            if let Some(stroke) = stroke {
                symbol.shape = VegaLegendShape::Stroke;
                // Only `symbolFillColor` fills the symbols of lines.
                symbol.fill = symbol.fill.filter(|_| context.paint == SymbolPaint::Line);
                symbol.stroke_width = context.defaults.stroke_width.unwrap_or(stroke.width);
                symbol.dash.clone_from(&stroke.dash);
            }
            symbols.apply(&mut symbol);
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
            view: 0,
            own_side: None,
        });
    }
    // Vega-Lite puts the legend of a shape or a line style after the size legend.
    for (index, (channel, scale)) in number_scales(spec, context).into_iter().enumerate() {
        let properties = channel.legend.clone().unwrap_or_default();
        let properties = properties.or_config(&context.config);
        let hidden = channel.legend.as_ref().unwrap_or(&context.config).hidden;
        if hidden || properties.hidden {
            continue;
        }
        let kept = channel.title_is_explicit || !context.config.removes_titles();
        let legend = VegaLegend {
            orient: properties.orient.unwrap_or_default(),
            title: channel
                .title
                .clone()
                .filter(|title| kept && !title.is_empty()),
            entries: {
                let scale = (channel.channel, scale);
                size_scale(spec, context, &properties.symbols, scale).entries(&properties)
            },
            style: properties.style,
            gradient: None,
            view: 0,
            own_side: None,
        };
        if index == 0 && channel.channel == Channel::Size && !context.color_field {
            legends.insert(0, legend);
        } else {
            legends.push(legend);
        }
    }
    spec.legend_options.vega_legends = legends;
}

/// The entries of the values with `labels`, each with its symbol in the scale of the shapes
/// and its color, if there is a scale of those that holds it.
pub(super) fn shape_entries(
    style: &SymbolStyle,
    labels: &[String],
    colors: &HashMap<String, Color>,
    shapes: &ShapeScale,
    properties: &LegendProperties,
) -> Vec<VegaLegendEntry> {
    let symbols = &properties.symbols;
    let mut labels = labels.to_vec();
    if properties.entries.values.is_some() {
        // A chosen value may be one that only the color scale knows.
        let known: HashSet<&String> = labels.iter().collect();
        let others = colors.keys().filter(|label| !known.contains(label));
        let others: Vec<String> = others.cloned().collect();
        labels.extend(others);
    }
    let values = labels.iter().map(|label| (label.clone(), BASE_FILL));
    color_legend(
        values.collect(),
        symbols,
        &properties.entries,
        |index, _| {
            let label = index.and_then(|index| labels.get(index));
            let color = label.and_then(|label| colors.get(label));
            let mut symbol = style.symbol(color.copied(), symbols);
            symbols.apply(&mut symbol);
            let shape = label.map_or(DatasetPointStyle::Circle, |label| shapes.symbol(label));
            symbol.shape = VegaLegendShape::Point(shape);
            symbol
        },
    )
}

/// The bar that shows the color scale of a field of numbers, with the options of the
/// view's own legend.
fn color_gradient(
    spec: &ChartSpec,
    context: &LegendContext,
    options: &EntryOptions,
) -> Option<VegaLegendGradient> {
    let ramp = spec.legend_options.vega_color_ramp.as_ref()?;
    context.color_field.then(|| {
        gradient(
            ramp.clone(),
            // The bar of classes does not follow the marks.
            context
                .own_opacity(options.gradient_opacity)
                .filter(|_| ramp.classes.is_none()),
            options,
        )
    })
}

/// The bar with the labels a `legend` asks for. The `opacity` of the marks wins over that
/// of the legend.
pub(super) fn gradient(
    ramp: VegaColorRamp,
    opacity: Option<f64>,
    options: &EntryOptions,
) -> VegaLegendGradient {
    VegaLegendGradient {
        opacity: opacity.or(options.gradient_opacity).unwrap_or(1.0),
        // Vega falls back to its own count for zero.
        tick_count: options.tick_count.filter(|count| *count > 0.0),
        values: options.numbers(),
        format: options.scale_format().cloned(),
        time_format: ramp.dates.as_ref().map(|dates| options.dates_format(dates)),
        ramp,
    }
}

/// Take the legends out of the parsed chart of a layered or concatenated view, to be
/// merged with those of the other views. `domain` is the color scale's shared domain, and
/// `config` is `config.legend`, which the merged legends take their other options from.
pub(in crate::frontend) fn take_composed_legends(
    spec: &mut ChartSpec,
    context: &LegendContext,
    explicit: ExplicitLegend,
    properties: LegendProperties,
    entries: Vec<(String, Color)>,
    domain: Option<&[String]>,
    config: &LegendProperties,
) -> Vec<ComposedLegend> {
    let mut legends = Vec::new();
    spec.legend_title = None;
    let title = properties.title.clone();
    let title = title.unwrap_or_else(|| context.title().map(str::to_owned));
    // What a view sets also depends on `config.legend`, which is not part of its legend yet.
    let symbols_of = |own: &LegendProperties| own.symbols.clone().or(config.symbols.clone());
    let mark_color = mark_color(spec, context);
    if context.color_field && !context.lacks_colors(spec) {
        let shape = context.shape.clone();
        let values = if spec.legend == LegendPos::None && !explicit.hidden() {
            Default::default()
        } else {
            ranked(entries, domain)
        };
        let encoding = context.encoding(LegendKind::Color, mark_color, &symbols_of(&properties));
        let bar_opacity = properties.entries.gradient_opacity;
        let bar_opacity = bar_opacity.or(config.entries.gradient_opacity);
        let ramp = spec.legend_options.vega_color_ramp.clone();
        legends.push(ComposedLegend {
            channel: Channel::Color,
            field: context.color_source.clone(),
            is_listed: context.color_is_listed,
            view: 0,
            own_side: None,
            takes_config_side: false,
            disabled: explicit.hidden.unwrap_or(config.hidden),
            hidden: explicit.hidden,
            orient: properties.orient,
            title,
            title_is_explicit: explicit.title || context.title_is_explicit,
            style: properties.style,
            symbols: properties.symbols,
            options: EntryOptions {
                bin_step: context.color_range.bin_step(),
                ..properties.entries
            },
            entries: match ramp {
                _ if context.color_range.is_unscaled() => Entries::Unscaled(SymbolStyle {
                    fills: false,
                    strokes: false,
                    ..context.style(shape, LegendKind::Color, &encoding)
                }),
                Some(ramp) => Entries::Gradient {
                    opacity: context
                        .own_opacity(bar_opacity)
                        .filter(|_| ramp.classes.is_none()),
                    looks: context.own_opacity(bar_opacity).is_some(),
                    style: if !ramp.has_bar() {
                        context.style(shape, LegendKind::Color, &encoding)
                    } else {
                        context.style(
                            DatasetPointStyle::Circle,
                            LegendKind::Color,
                            &SymbolEncoding::default(),
                        )
                    },
                    ramp,
                },
                None => Entries::Color {
                    style: context.style(shape, LegendKind::Color, &encoding),
                    values,
                },
            },
        });
    }
    for (channel, scale) in number_scales(spec, context) {
        let options = channel.legend.clone().unwrap_or_default();
        let scale = (channel.channel, scale);
        let scale = size_scale(spec, context, &symbols_of(&options), scale);
        legends.push(ComposedLegend {
            channel: channel.channel,
            field: channel.field().map(str::to_owned),
            is_listed: false,
            view: 0,
            own_side: None,
            takes_config_side: false,
            disabled: channel
                .legend
                .as_ref()
                .map_or(config.hidden, |own| own.is_null),
            hidden: channel.legend.is_some().then_some(options.is_null),
            orient: options.orient,
            title: channel.title.clone(),
            title_is_explicit: channel.title_is_explicit,
            style: options.style,
            symbols: options.symbols,
            options: options.entries,
            entries: Entries::Size(Box::new(scale)),
        });
    }
    if let Some(channel) = &context.shape_channel {
        let options = channel.legend.clone().unwrap_or_default();
        let encoding = context.encoding(LegendKind::Other, mark_color, &symbols_of(&options));
        let style = context.style(DatasetPointStyle::Circle, LegendKind::Other, &encoding);
        legends.push(ComposedLegend {
            channel: Channel::Shape,
            field: channel.field().map(str::to_owned),
            is_listed: context
                .shapes
                .scale
                .as_ref()
                .is_some_and(|shapes| shapes.is_listed()),
            view: 0,
            own_side: None,
            takes_config_side: false,
            disabled: channel
                .legend
                .as_ref()
                .map_or(config.hidden, |own| own.is_null),
            hidden: channel.legend.is_some().then_some(options.is_null),
            orient: options.orient,
            title: channel.title.clone(),
            title_is_explicit: channel.title_is_explicit,
            style: options.style,
            symbols: options.symbols,
            options: options.entries,
            entries: match &context.shapes.scale {
                Some(scale) => Entries::Shape {
                    style,
                    scale: Rc::clone(scale),
                },
                None => Entries::Unscaled(style),
            },
        });
    }
    spec.legend = LegendPos::None;
    legends
}

/// The channels of numbers with a legend of their own, each with the scales it shows:
/// channels of the same field share the legend of the first.
fn number_scales<'a>(
    spec: &ChartSpec,
    context: &'a LegendContext,
) -> Vec<(&'a FieldChannel, VegaNumberScale)> {
    let options = &spec.legend_options;
    let scale_of = |channel: &FieldChannel| match channel.channel {
        Channel::StrokeWidth => options.vega_stroke_width_scale.clone(),
        Channel::Opacity => options.vega_opacity_scale.clone(),
        Channel::Size | Channel::Color | Channel::Shape => options.vega_size_scale.clone(),
    };
    let numbers = context.numbers.iter();
    numbers
        .filter_map(|channel| Some((channel, scale_of(channel)?)))
        .collect()
}

/// The look of a legend of numbers, with the symbol options of the view.
fn size_scale(
    spec: &ChartSpec,
    context: &LegendContext,
    overrides: &SymbolOverrides,
    scale: (Channel, VegaNumberScale),
) -> SizeScale {
    SizeScale {
        context: context.clone(),
        shape: context.shape.clone(),
        encoding: context.encoding(LegendKind::Other, mark_color(spec, context), overrides),
        scales: vec![scale],
        color: None,
        looks_like_a_bar: false,
    }
}

/// The entries of a color legend, cut like Vega-Lite's. `symbol` draws the entry of the
/// value at an index of the color scale in its color, or that of a value it does not hold.
pub(super) fn color_legend(
    scale: Vec<(String, Color)>,
    overrides: &SymbolOverrides,
    options: &EntryOptions,
    symbol: impl Fn(Option<usize>, Option<Color>) -> VegaLegendSymbol,
) -> Vec<VegaLegendEntry> {
    let values = options.pick(scale);
    let shown = overrides.shown(values.len());
    let hidden = values.len() - shown;
    values
        .into_iter()
        .take(shown)
        .enumerate()
        .map(|(place, entry)| VegaLegendEntry {
            label: if hidden > 0 && place + 1 == shown {
                more_entries(hidden + 1)
            } else {
                options.category_label(entry.label)
            },
            symbol: symbol(
                entry.scaled.map(|(index, _)| index),
                entry.scaled.map(|(_, color)| color),
            ),
            is_rest: hidden > 0 && place + 1 == shown,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn titles_follow_the_channel_transform() {
        let title = |channel: Value| channel_title(&channel, &FieldTitles::default(), None);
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
