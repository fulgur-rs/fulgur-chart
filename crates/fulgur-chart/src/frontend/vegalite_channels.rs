//! Channels that give each drawn record a look of its own.
//!
//! - `size`, `opacity`, `fillOpacity`, `strokeOpacity`, `strokeWidth` and `angle` fields on
//!   `point`, `circle` and `square` marks, through a scale of numbers whose `type`
//!   (`linear`, `sqrt`, `pow`), `domain` and `range` a spec can set. The defaults are
//!   Vega-Lite's: areas from 4 px² to (0.95 steps)² with zero in the domain, opacities from
//!   0.3 to 0.8, widths from 1 to 4 px and angles from 0 to 360 degrees over the values.
//! - `condition`s that test the data and switch to a constant, on those channels and on the
//!   colors of points, bars, texts and heatmap cells. `vegalite_condition.rs` has brought
//!   them into that form.
//!
//! - `shape` on points (`vegalite_shape.rs`).
//!
//! The channels are taken out of the encoding once the records are the drawn ones
//! ([`take_channels`]), and applied with the style of the mark (`vegalite_mark.rs`).

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use serde_json::{Map, Value};

use super::condition::MARK_DEFAULT;
use super::shape::{ShapeDefinition, Shapes};
use crate::color::parse_color;
use crate::ir::{
    ChartKind, ChartSpec, Color, DatasetLineStyle, DatasetPointStyle, VegaNumberScale,
    VegaNumberScaleKind,
};

/// The largest number a scale of numbers may give: far past any image, and small enough
/// for the layout to compute with.
const MAX_RANGE: f64 = 1e8;

/// The color of a mark without one.
const DEFAULT_COLOR: &str = "#4c78a8";

/// A channel of numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Number {
    Size,
    Opacity,
    FillOpacity,
    StrokeOpacity,
    StrokeWidth,
    Angle,
}

impl Number {
    const ALL: [Self; 6] = [
        Self::Size,
        Self::Opacity,
        Self::FillOpacity,
        Self::StrokeOpacity,
        Self::StrokeWidth,
        Self::Angle,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Opacity => "opacity",
            Self::FillOpacity => "fillOpacity",
            Self::StrokeOpacity => "strokeOpacity",
            Self::StrokeWidth => "strokeWidth",
            Self::Angle => "angle",
        }
    }

    /// The values a mark can be drawn with.
    fn limit(self, value: f64) -> f64 {
        match self {
            Self::Size => value.clamp(0.0, MAX_RANGE),
            Self::Opacity | Self::FillOpacity | Self::StrokeOpacity => value.clamp(0.0, 1.0),
            Self::StrokeWidth => value.clamp(0.0, 100.0),
            Self::Angle => value.rem_euclid(360.0),
        }
    }
}

/// A channel of colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Paint {
    Color,
    Fill,
    Stroke,
}

impl Paint {
    const ALL: [Self; 3] = [Self::Color, Self::Fill, Self::Stroke];

    fn name(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::Fill => "fill",
            Self::Stroke => "stroke",
        }
    }
}

/// The color a channel gives one record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RecordColor {
    /// What the mark has without the channel.
    Default,
    /// `null`: nothing is painted.
    Nothing,
    Set(Color),
}

/// What the channels say about one record. `None` leaves the mark (or its series) alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct RecordStyle {
    paints: [Option<RecordColor>; Paint::ALL.len()],
    numbers: [Option<f64>; Number::ALL.len()],
    /// Whether a condition gives the record what the mark has without the channel.
    defaults: [bool; Number::ALL.len()],
    /// The symbol, where it is not the one of the mark.
    pub(super) shape: Option<DatasetPointStyle>,
}

impl RecordStyle {
    pub(super) fn paint(&self, channel: Paint) -> Option<RecordColor> {
        self.paints[channel as usize]
    }

    pub(super) fn without(&self, channel: Number) -> Self {
        let mut style = self.clone();
        style.numbers[channel as usize] = None;
        style
    }

    pub(super) fn number(&self, channel: Number) -> Option<f64> {
        self.numbers[channel as usize]
    }

    pub(super) fn is_default(&self, channel: Number) -> bool {
        self.defaults[channel as usize]
    }
}

/// The looks of the drawn records of a unit.
#[derive(Debug, Default)]
pub(in crate::frontend) struct RecordStyles {
    rows: Vec<RecordStyle>,
    /// Where each record is drawn, as far as the chart has series or cells to find it by.
    keys: Vec<Key>,
    /// The scales with a legend.
    scales: Vec<(Number, VegaNumberScale)>,
    /// A condition sets the size or the width of the outline and nothing else does. Vega
    /// then uses its own default instead of the one Vega-Lite gives the mark.
    pub(super) bare_size: bool,
    pub(super) bare_stroke_width: bool,
    /// The symbol of points without one of their own.
    shape: Option<DatasetPointStyle>,
    /// `rows` by series, then by point or bar.
    placed: Vec<Vec<Option<RecordStyle>>>,
}

#[derive(Debug)]
struct Key {
    /// The series, or the row of a heatmap. `None` when there is only one.
    group: Option<String>,
    /// The bar of a series, or the column of a heatmap.
    category: String,
}

/// What a channel holds before the records are known.
#[derive(Debug)]
struct Definition {
    path: String,
    source: Source,
    /// The constants that the conditions switch to.
    outcomes: Vec<Value>,
    /// The field with the index of the condition that a record meets.
    met: Option<String>,
}

#[derive(Debug)]
enum Source {
    Nothing,
    Field(String, Map<String, Value>),
    Constant(Value),
}

#[derive(Debug, Default)]
struct Definitions {
    shape: ShapeDefinition,
    paints: Vec<(Paint, Definition)>,
    numbers: Vec<(Number, Definition)>,
}

pub(super) fn is_symbol(mark: &str) -> bool {
    matches!(mark, "point" | "circle" | "square")
}

/// Whether the `condition` of `channel` is drawn on `mark`.
pub(super) fn takes_condition(mark: &str, channel: &str) -> bool {
    match mark {
        "point" | "circle" | "square" => {
            Paint::ALL.iter().any(|paint| paint.name() == channel)
                || takes_field(mark, channel)
                || (mark == "point" && channel == "shape")
        }
        "bar" => matches!(channel, "color" | "fill" | "opacity" | "fillOpacity"),
        "text" => matches!(channel, "color" | "size" | "opacity"),
        "rect" => channel == "color",
        "rule" => matches!(channel, "color" | "stroke" | "opacity" | "strokeOpacity"),
        RANGED => matches!(channel, "color" | "fill" | "opacity" | "fillOpacity"),
        _ => false,
    }
}

/// Stands for a bar or a rect between ends of its own.
pub(super) const RANGED: &str = "ranged";

/// The mark of a view as [`takes_field`] and [`takes_condition`] know it.
pub(in crate::frontend) fn drawn_mark(top: &Map<String, Value>) -> Option<&str> {
    if super::is_ranged_bar_or_rect(top) {
        return Some(RANGED);
    }
    super::read_mark_name(top)
}

/// Whether `paint` colors the side of a bar, a ranged mark or a rule that `color` paints as well.
fn is_own_side(mark: Option<&str>, paint: Paint) -> bool {
    matches!(
        (mark, paint),
        (Some(RANGED | "bar"), Paint::Fill) | (Some("rule"), Paint::Stroke)
    )
}

/// Whether `mark` draws `channel` from a field here.
pub(in crate::frontend) fn takes_field(mark: &str, channel: &str) -> bool {
    match mark {
        RANGED => matches!(channel, "opacity" | "fillOpacity"),
        _ => is_symbol(mark) && Number::ALL.iter().any(|number| number.name() == channel),
    }
}

/// The side of a mark that its `color` paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColoredSide {
    Fill,
    Stroke,
}

/// Views nested deeper are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;

/// Turn a `fill` or `stroke` field into the `color` field where the two paint the same, so
/// that one path reads the scale and the legend of either:
///
/// - `fill` on filled marks and `stroke` on lines and hollow points, where they win over
///   `color`.
/// - `fill` alone on a hollow point, which becomes a filled one with the default outline.
///
/// Both are merged in the encoding that holds them, when no view below has colors of its
/// own and all of them are painted on the same side. Others stay, and are reported as
/// unsupported.
///
/// Vega-Lite gives `color`, `fill` and `stroke` a scale each, so views that share none of
/// them get independent color scales.
pub(super) fn merge_paint_fields(value: &mut Value) -> Result<(), String> {
    if mixes_paints(value, 0, &mut [false; Paint::ALL.len()]) {
        split_paint_scales(value, PaintContext::default(), 0)?;
    }
    merge_paints(value, 0);
    Ok(())
}

/// Whether a composition reads scales of several color channels, or resolves them. Others need
/// no look at their data.
fn mixes_paints(node: &Value, depth: usize, seen: &mut [bool; Paint::ALL.len()]) -> bool {
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    for (paint, seen) in Paint::ALL.iter().zip(seen.iter_mut()) {
        let definition = object
            .get("encoding")
            .and_then(|encoding| encoding.get(paint.name()));
        *seen |= definition.is_some_and(reads_field);
    }
    let resolves = object
        .get("resolve")
        .and_then(|resolve| resolve.get("scale")?.get("color"))
        .is_some();
    resolves
        || seen.iter().filter(|seen| **seen).count() > 1
        || ["layer", "hconcat", "vconcat", "concat"]
            .iter()
            .filter_map(|operator| object.get(*operator)?.as_array())
            .flatten()
            .any(|child| mixes_paints(child, depth + 1, seen))
}

/// What a view gives one channel of [`Paint::ALL`].
#[derive(Clone, Copy)]
enum PaintSource {
    Constant,
    /// A definition with a scale, by its hash.
    Scaled {
        definition: u64,
        /// See [`has_default_ramp`].
        has_default_ramp: bool,
    },
}

/// What the encodings and the data around a view give it.
#[derive(Clone, Copy, Default)]
struct PaintContext {
    paints: [Option<PaintSource>; Paint::ALL.len()],
    data: u64,
    /// Whether the views are drawn once for each part of a facet.
    is_divided: bool,
}

impl PaintContext {
    fn within(self, node: &Map<String, Value>) -> Self {
        let encoding = node.get("encoding");
        let own = Paint::ALL.map(|paint| {
            let definition = encoding?.get(paint.name())?;
            (!definition.is_null()).then(|| match reads_field(definition) {
                true => PaintSource::Scaled {
                    definition: hash_of(definition),
                    has_default_ramp: has_default_ramp(definition),
                },
                false => PaintSource::Constant,
            })
        });
        Self {
            paints: std::array::from_fn(|index| own[index].or(self.paints[index])),
            data: node.get("data").map_or(self.data, hash_of),
            // vegalite_facet.rs keeps the definition beside a `concat` of the one view.
            is_divided: self.is_divided || node.contains_key("facet"),
        }
    }
}

fn hash_of(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The channels that give the views of a node their color scales.
#[derive(Default)]
struct PaintUse {
    /// How many children read each channel of [`Paint::ALL`].
    children: [usize; Paint::ALL.len()],
    /// The distinct definitions, each with its data.
    definitions: HashSet<u64>,
    /// Whether views below one of the children differ in their channels.
    is_mixed: bool,
}

/// Whether numbers take their colors from the default range, which differs between heatmaps
/// and the other marks.
fn has_default_ramp(definition: &Value) -> bool {
    let has_numbers = match definition.get("type").and_then(Value::as_str) {
        Some(kind) => matches!(kind, "quantitative" | "temporal"),
        None => ["aggregate", "bin", "timeUnit"]
            .iter()
            .any(|key| definition.get(*key).is_some_and(|value| !value.is_null())),
    };
    let scale = definition.get("scale");
    has_numbers
        && ["scheme", "range"]
            .iter()
            .all(|key| scale.and_then(|scale| scale.get(*key)).is_none())
}

/// Make the color scales independent where the views below take them from different
/// channels. Equal definitions have equal scales, and one legend.
fn split_paint_scales(
    node: &mut Value,
    around: PaintContext,
    depth: usize,
) -> Result<PaintUse, String> {
    let mut used = PaintUse::default();
    let Some(object) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(used);
    };
    let context = around.within(object);
    let mut is_leaf = true;
    for operator in ["layer", "hconcat", "vconcat", "concat"] {
        let children = object.get_mut(operator).and_then(Value::as_array_mut);
        for child in children.into_iter().flatten() {
            is_leaf = false;
            let below = split_paint_scales(child, context, depth + 1)?;
            for (count, below) in used.children.iter_mut().zip(below.children) {
                *count += usize::from(below > 0);
            }
            used.definitions.extend(below.definitions);
            let channels = below.children.iter().filter(|count| **count > 0);
            used.is_mixed |= below.is_mixed || channels.count() > 1;
        }
    }
    if is_leaf {
        let of = |paint: Paint| context.paints[paint as usize];
        let own = colored_side(object).map(|side| match side {
            ColoredSide::Fill => Paint::Fill,
            ColoredSide::Stroke => Paint::Stroke,
        });
        let read = own.filter(|own| of(*own).is_some()).unwrap_or(Paint::Color);
        if let Some(PaintSource::Scaled {
            definition,
            has_default_ramp,
        }) = of(read)
        {
            let is_heatmap = matches!(super::read_mark_name(object), Some("rect" | "geoshape"));
            used.children[read as usize] = 1;
            used.definitions.insert(hash_of(&(
                definition,
                context.data,
                has_default_ramp && is_heatmap,
            )));
        }
        return Ok(used);
    }
    let channels = used.children.iter().filter(|count| **count > 0).count();
    if channels == 1 && used.children[Paint::Color as usize] == 0 {
        // `resolve.scale.color` says nothing about the scales of `fill` and `stroke`.
        let scales = object
            .get_mut("resolve")
            .and_then(|resolve| resolve.get_mut("scale"));
        if let Some(Value::Object(scales)) = scales
            && scales
                .get("color")
                .is_some_and(|mode| mode == "independent")
        {
            scales.remove("color");
        }
    }
    if channels < 2 || used.definitions.len() < 2 {
        return Ok(used);
    }
    if context.is_divided {
        return Err(
            "layers of a facet must all take their colors from the same channel: \
             color, fill or stroke"
                .to_owned(),
        );
    }
    let is_split = object
        .get("resolve")
        .and_then(|resolve| resolve.get("scale")?.get("color"))
        .is_some_and(|mode| mode == "independent");
    let shares = |paint: &Paint| {
        let is_apart = is_split && !used.is_mixed && matches!(paint, Paint::Color);
        used.children[*paint as usize] > 1 && !is_apart
    };
    if Paint::ALL.iter().any(shares) {
        return Err(
            "views that share a color scale must all take it from the same channel: \
             color, fill or stroke"
                .to_owned(),
        );
    }
    let mut scales = object;
    for key in ["resolve", "scale"] {
        let Value::Object(inner) = scales
            .entry(key)
            .or_insert_with(|| Value::Object(Map::new()))
        else {
            // The composition reports what is wrong with it.
            return Ok(used);
        };
        scales = inner;
    }
    scales.insert("color".into(), "independent".into());
    Ok(used)
}

/// Whether a channel definition reads the data or a constant of its scale.
pub(super) fn reads_field(definition: &Value) -> bool {
    ["field", "aggregate", "datum"]
        .iter()
        .any(|key| definition.get(*key).is_some_and(|value| !value.is_null()))
}

/// The side the views in `node` paint, unless they differ or one has its own colors.
fn merge_paints(node: &mut Value, depth: usize) -> Option<ColoredSide> {
    let object = node.as_object_mut().filter(|_| depth <= MAX_DEPTH)?;
    let mut sides = Vec::new();
    for operator in ["layer", "hconcat", "vconcat", "concat"] {
        if let Some(children) = object.get_mut(operator).and_then(Value::as_array_mut) {
            for child in children {
                let own_colors = child
                    .get("encoding")
                    .and_then(Value::as_object)
                    .is_some_and(|encoding| {
                        Paint::ALL
                            .iter()
                            .any(|paint| encoding.contains_key(paint.name()))
                    });
                let side = merge_paints(child, depth + 1);
                sides.push(side.filter(|_| !own_colors));
            }
        }
    }
    let is_leaf = sides.is_empty();
    let side = if is_leaf {
        colored_side(object)
    } else {
        sides[0].filter(|first| sides.iter().all(|side| side == &Some(*first)))
    };
    let encoding = object.get_mut("encoding").and_then(Value::as_object_mut);
    let Some((side, encoding)) = side.zip(encoding) else {
        return side;
    };
    let reads_field = |encoding: &Map<String, Value>, channel: &str| {
        encoding.get(channel).is_some_and(reads_field)
    };
    let holds = |encoding: &Map<String, Value>, channel: &str| {
        encoding.get(channel).is_some_and(|value| !value.is_null())
    };
    let (own, other) = match side {
        ColoredSide::Fill => ("fill", "stroke"),
        ColoredSide::Stroke => ("stroke", "fill"),
    };
    if reads_field(encoding, own) {
        if let Some(definition) = encoding.remove(own) {
            encoding.insert("color".into(), definition);
        }
        // The channel wins over the property of the same name, unlike `color`.
        if let Some(Value::Object(mark)) = object.get_mut("mark").filter(|_| is_leaf) {
            mark.remove(own);
        }
    } else if is_leaf
        && side == ColoredSide::Stroke
        && reads_field(encoding, other)
        && !holds(encoding, own)
        && !holds(encoding, "color")
        && super::read_mark_name(object) == Some("point")
    {
        fill_hollow_point(object);
    }
    Some(side)
}

fn colored_side(object: &Map<String, Value>) -> Option<ColoredSide> {
    let option = |key: &str| object.get("mark").and_then(|mark| mark.get(key));
    let filled = option("filled").and_then(Value::as_bool);
    // The overlays of a line or an area read `color` on their own.
    if ["point", "line"].iter().any(|key| {
        option(key).is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
    }) {
        return None;
    }
    match super::read_mark_name(object)? {
        "point" if filled == Some(true) => Some(ColoredSide::Fill),
        "point" => Some(ColoredSide::Stroke),
        "circle" | "square" | "bar" | "rect" if filled == Some(false) => Some(ColoredSide::Stroke),
        "line" if filled != Some(true) => Some(ColoredSide::Stroke),
        "rule" => Some(ColoredSide::Stroke),
        "bar" | "area" | "rect" | "arc" | "trail" | "circle" | "square"
            if filled != Some(false) =>
        {
            Some(ColoredSide::Fill)
        }
        _ => None,
    }
}

/// Draw a hollow point with a `fill` field as a filled one that keeps its outline.
fn fill_hollow_point(object: &mut Map<String, Value>) {
    let Some(encoding) = object.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    if let Some(fill) = encoding.remove("fill") {
        encoding.insert("color".into(), fill);
    }
    let Some(mark) = object.get_mut("mark") else {
        return;
    };
    if let Value::String(name) = mark {
        let name = Value::String(std::mem::take(name));
        *mark = Value::Object(Map::from_iter([("type".to_string(), name)]));
    }
    if let Some(mark) = mark.as_object_mut() {
        mark.insert("filled".into(), Value::Bool(true));
        if mark.get("stroke").is_none_or(Value::is_null) {
            let color = mark.get("color").filter(|color| !color.is_null()).cloned();
            mark.insert(
                "stroke".into(),
                color.unwrap_or_else(|| Value::from(DEFAULT_COLOR)),
            );
        }
    }
}

/// Take the channels this module draws out of `encoding`, so that the parsers of the marks
/// and their strict checks see only what is left.
fn take_definitions(
    top: &mut Map<String, Value>,
    strict: bool,
    shapes: &Shapes,
) -> Result<Definitions, String> {
    let mut taken = Definitions::default();
    let Some(mark) = drawn_mark(top).map(str::to_owned) else {
        return Ok(taken);
    };
    taken.shape = super::shape::take_shape(top, strict, shapes)?;
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return Ok(taken);
    };
    for paint in Paint::ALL {
        if takes_condition(&mark, paint.name())
            && let Some(definition) = take_conditions(encoding, paint.name(), mark == "text")?
        {
            taken.paints.push((paint, definition));
        }
    }
    for number in Number::ALL {
        let name = number.name();
        if !takes_field(&mark, name) {
            if takes_condition(&mark, name)
                && let Some(definition) = take_conditions(encoding, name, mark == "text")?
            {
                taken.numbers.push((number, definition));
            }
            continue;
        }
        let path = format!("encoding.{name}");
        let mut channel = match encoding.remove(name) {
            None | Some(Value::Null) => continue,
            Some(Value::Object(channel)) => channel,
            Some(other) => {
                return Err(format!(
                    "{path} must be an object, got {}",
                    super::json_value_type(&other)
                ));
            }
        };
        let (outcomes, met) = take_outcomes(&mut channel);
        let source = match (channel.get("field"), channel.contains_key("value")) {
            (Some(Value::String(field)), false) => {
                if strict {
                    super::check_object(
                        &channel,
                        &["field", "type", "scale", "legend", "title"],
                        &path,
                    )?;
                }
                Source::Field(field.clone(), channel)
            }
            (Some(Value::String(_)), true) => {
                return Err(format!("{path} cannot have both a field and a value"));
            }
            (Some(other), _) => {
                return Err(format!(
                    "{path}.field must be a string, got {}",
                    super::json_value_type(other)
                ));
            }
            (None, true) => {
                if strict {
                    super::check_object(&channel, &["value"], &path)?;
                }
                Source::Constant(channel.remove("value").unwrap_or_default())
            }
            (None, false) if channel.contains_key("datum") => {
                return Err(format!("{path}.datum is not supported on {mark} marks yet"));
            }
            (None, false) if outcomes.is_empty() => {
                return Err(format!("{path}.field is required"));
            }
            (None, false) => Source::Nothing,
        };
        taken.numbers.push((
            number,
            Definition {
                path,
                source,
                outcomes,
                met,
            },
        ));
    }
    Ok(taken)
}

/// Take the conditions of a channel whose field or constant the mark's parser reads.
/// `keeps_constant` leaves the constant to it as well.
fn take_conditions(
    encoding: &mut Map<String, Value>,
    name: &str,
    keeps_constant: bool,
) -> Result<Option<Definition>, String> {
    let path = format!("encoding.{name}");
    let Some(channel) = encoding
        .get_mut(name)
        .and_then(Value::as_object_mut)
        .filter(|channel| channel.contains_key("condition"))
    else {
        return Ok(None);
    };
    let (outcomes, met) = take_outcomes(channel);
    let source = if keeps_constant {
        Source::Nothing
    } else {
        match channel.remove("value") {
            Some(value) => Source::Constant(value),
            None => Source::Nothing,
        }
    };
    if channel.is_empty() {
        encoding.remove(name);
    }
    Ok(Some(Definition {
        path,
        source,
        outcomes,
        met,
    }))
}

/// The constants of the conditions of a channel, and the field that
/// [`evaluate_conditions`] wrote for it.
pub(super) fn take_outcomes(channel: &mut Map<String, Value>) -> (Vec<Value>, Option<String>) {
    match channel.remove("condition") {
        Some(Value::Object(mut evaluated)) => {
            let met = evaluated.get("met").and_then(Value::as_str);
            let met = met.map(str::to_owned);
            match evaluated.remove("outcomes") {
                Some(Value::Array(outcomes)) => (outcomes, met),
                _ => (Vec::new(), met),
            }
        }
        // Without records there is nothing to evaluate them on.
        Some(Value::Array(conditions)) => {
            let outcomes = conditions.into_iter();
            let outcomes =
                outcomes.filter_map(|mut condition| Some(condition.get_mut("value")?.take()));
            (outcomes.collect(), None)
        }
        _ => (Vec::new(), None),
    }
}

/// Run the tests of the conditions that the mark draws, once its records are aggregated.
/// Each record keeps the index of the condition it meets in a field of its own, which
/// follows it when others are dropped, and the channel keeps the constants.
pub(super) fn evaluate_conditions(
    top: &mut Map<String, Value>,
    strict: bool,
    keys: &super::timeunit::ColorTimeKeys,
) -> Result<(), String> {
    super::mark_expr::evaluate(top, strict, keys)?;
    let Some(mark) = drawn_mark(top).map(str::to_owned) else {
        return Ok(());
    };
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(());
    };
    let open: Vec<(&str, &Vec<Value>)> = encoding
        .iter()
        .filter(|(channel, _)| takes_condition(&mark, channel))
        .filter_map(|(channel, definition)| {
            Some((channel.as_str(), definition.get("condition")?.as_array()?))
        })
        .collect();
    let records = top
        .get("data")
        .and_then(|data| data.get("values"))
        .and_then(Value::as_array);
    let Some(records) = records.filter(|_| !open.is_empty()) else {
        return Ok(());
    };
    if mark == "rect" && encoding["color"].get("field").is_none() {
        return Err("encoding.color of a rect mark needs a field next to its condition".into());
    }
    let mut tests = super::transform::Tests::new(strict, &keys.test_meter);
    let mut channels = Vec::with_capacity(open.len());
    for (channel, conditions) in open {
        let path = format!("encoding.{channel}.condition.test");
        let mut indexes = Vec::with_capacity(conditions.len());
        let mut outcomes = Vec::with_capacity(conditions.len());
        for condition in conditions {
            let test = condition.get("test").unwrap_or(&Value::Null);
            reject_derived_names(test, encoding, records, keys, &path)?;
            indexes.push(tests.add(test, &path)?);
            outcomes.push(condition.get("value").cloned().unwrap_or_default());
        }
        let met = format!("\u{0}condition of {channel}");
        channels.push((channel.to_owned(), met, indexes, outcomes));
    }
    let dates = date_fields(encoding, records, keys);
    let Some(Value::Array(records)) = top.get_mut("data").and_then(|data| data.get_mut("values"))
    else {
        return Ok(());
    };
    for record in records.iter_mut().filter_map(Value::as_object_mut) {
        let results = tests.run(record, &dates)?;
        for (_, met, indexes, _) in &channels {
            match indexes.iter().position(|&index| results[index]) {
                Some(index) => record.insert(met.clone(), Value::from(index)),
                None => record.remove(met),
            };
        }
    }
    for (channel, met, _, outcomes) in channels {
        if let Some(definition) = top
            .get_mut("encoding")
            .and_then(|encoding| encoding.get_mut(&channel))
            .and_then(Value::as_object_mut)
        {
            let evaluated = serde_json::json!({"met": met, "outcomes": outcomes});
            definition.insert("condition".into(), evaluated);
        }
    }
    Ok(())
}

/// Report a test that reads a field Vega-Lite derives for a `bin` or a `timeUnit`: the
/// records here have it under another name, and the test would find nothing.
pub(super) fn reject_derived_names(
    test: &Value,
    encoding: &Map<String, Value>,
    records: &[Value],
    keys: &super::timeunit::ColorTimeKeys,
    path: &str,
) -> Result<(), String> {
    let derived: Vec<(&str, Option<&str>)> = encoding
        .values()
        .filter_map(|definition| definition.get("field")?.as_str())
        .filter_map(|field| {
            let unit = keys
                .source(field)
                .map(|(source, name)| (source, Some(name)));
            unit.or_else(|| Some((super::bin::binned_source(field)?, None)))
        })
        .collect();
    if derived.is_empty() {
        return Ok(());
    }
    let text = test.to_string();
    keys.test_meter.charge(text.len() * derived.len())?;
    let words = text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$')));
    for word in words.filter(|word| word.contains('_')) {
        let name = word.strip_suffix("_end").unwrap_or(word);
        let is_derived = derived.iter().any(|(source, unit)| match unit {
            Some(unit) => name.strip_prefix("utc").unwrap_or(name) == *unit,
            None => name
                .strip_prefix("bin_")
                .and_then(|rest| rest.strip_suffix(source))
                .is_some_and(|rest| rest.ends_with('_')),
        });
        if is_derived && !records.iter().any(|record| record.get(word).is_some()) {
            return Err(format!(
                "{path} reads {}, which is not supported yet: test the field itself",
                crate::temporal::bounded_error_fragment(word)
            ));
        }
    }
    Ok(())
}

/// Take the channels out of a unit without reading its data, for the strict check of
/// composed views.
pub(in crate::frontend) fn strip_channels(value: &mut Value) -> Result<(), String> {
    match value.as_object_mut() {
        Some(top) => {
            // The symbols are read once the views share them.
            if drawn_mark(top) == Some("point") {
                for part in ["mark", "encoding"] {
                    if let Some(part) = top.get_mut(part).and_then(Value::as_object_mut) {
                        part.remove("shape");
                    }
                }
            }
            take_definitions(top, true, &Shapes::default()).map(drop)
        }
        None => Ok(()),
    }
}

/// What the scales of the channels depend on besides the records.
pub(super) struct ScaleContext {
    /// The symbols of the values of `encoding.shape`.
    pub(super) shapes: Rc<Shapes>,
    /// The domains of scales shared with other views.
    pub(super) size_domain: Option<(f64, f64)>,
    pub(super) opacity_domain: Option<(f64, f64)>,
    /// The steps between categories on x and y.
    pub(super) steps: (f64, f64),
    /// Whether the unit is a view of a composition.
    pub(super) composed: bool,
    /// `config.scale.clamp`.
    pub(super) clamp: bool,
    /// The ranges that `config.scale` sets.
    pub(super) ranges: super::scale_config::NumberRanges,
    /// The sizes are widths of a trail, which checks them itself.
    pub(super) sizes_are_widths: bool,
}

/// Take the channels out of a unit whose records are the drawn ones, and evaluate them.
pub(super) fn take_channels(
    top: &mut Map<String, Value>,
    strict: bool,
    context: &ScaleContext,
) -> Result<RecordStyles, String> {
    let definitions = take_definitions(top, strict, &context.shapes)?;
    let mut styles = RecordStyles::default();
    styles.shape.clone_from(&definitions.shape.base);
    if definitions.paints.is_empty()
        && definitions.numbers.is_empty()
        && !definitions.shape.varies()
    {
        return Ok(styles);
    }
    let records: Vec<&Map<String, Value>> =
        match top.get("data").and_then(|data| data.get("values")) {
            Some(Value::Array(rows)) => rows.iter().filter_map(Value::as_object).collect(),
            // The mark's parser reports it.
            _ => return Ok(styles),
        };
    styles.rows = vec![RecordStyle::default(); records.len()];

    // The condition that each record meets on a channel (`evaluate_conditions`).
    let first_match = |row: usize, definition: &Definition| {
        let met = records[row].get(definition.met.as_deref()?)?.as_u64()?;
        usize::try_from(met)
            .ok()
            .filter(|&index| index < definition.outcomes.len())
    };

    for (paint, definition) in &definitions.paints {
        let color = |value: &Value, key: &str| match value {
            Value::Null => Ok(RecordColor::Nothing),
            Value::String(text) if text == MARK_DEFAULT => Ok(RecordColor::Default),
            value => value
                .as_str()
                .and_then(parse_color)
                .map(RecordColor::Set)
                .ok_or_else(|| format!("{}.{key} must be a valid color", definition.path)),
        };
        let base = match &definition.source {
            Source::Constant(value) => Some(color(value, "value")?),
            // Vega-Lite falls back to the mark, not to `color`.
            Source::Nothing if is_own_side(drawn_mark(top), *paint) => Some(RecordColor::Default),
            Source::Nothing | Source::Field(..) => None,
        };
        let switched = definition
            .outcomes
            .iter()
            .map(|value| color(value, "condition.value"))
            .collect::<Result<Vec<_>, _>>()?;
        for (row, style) in styles.rows.iter_mut().enumerate() {
            style.paints[*paint as usize] =
                first_match(row, definition).map_or(base, |index| Some(switched[index]));
        }
    }
    for (channel, definition) in &definitions.numbers {
        let limit = |value: f64| match channel {
            Number::Size if context.sizes_are_widths => value,
            _ => channel.limit(value),
        };
        let number = |value: &Value, key: &str| match value {
            Value::String(text) if text == MARK_DEFAULT => Ok(None),
            value => value
                .as_f64()
                .filter(|value| value.is_finite())
                .map(|value| Some(limit(value)))
                .ok_or_else(|| format!("{}.{key} must be a number", definition.path)),
        };
        let switched = definition
            .outcomes
            .iter()
            .map(|value| number(value, "condition.value"))
            .collect::<Result<Vec<_>, _>>()?;
        let bare = matches!(definition.source, Source::Nothing) || switched.contains(&None);
        match channel {
            Number::Size => styles.bare_size = bare,
            Number::StrokeWidth => styles.bare_stroke_width = bare,
            _ => {}
        }
        let mut constant = None;
        let mut values = Vec::new();
        match &definition.source {
            Source::Nothing => {}
            Source::Constant(value) => {
                constant = number(value, "value")?;
                // The same limits as without a condition.
                let limit = match channel {
                    Number::Opacity | Number::FillOpacity | Number::StrokeOpacity => 1.0,
                    Number::StrokeWidth => 100.0,
                    Number::Size | Number::Angle => f64::INFINITY,
                };
                if limit.is_finite()
                    && value
                        .as_f64()
                        .is_some_and(|value| !(0.0..=limit).contains(&value))
                {
                    return Err(format!(
                        "{}.value must be a number from 0 to {limit}",
                        definition.path
                    ));
                }
            }
            Source::Field(field, settings) => {
                // A scale covers all records, but numbers without one are read only where
                // no condition takes their place.
                let is_unscaled = settings.get("scale") == Some(&Value::Null);
                let is_read = |row| !is_unscaled || first_match(row, definition).is_none();
                values = field_values(top, &records, *channel, field, settings, is_read)?;
                let scale = number_scale(top, *channel, settings, &values, context)?;
                if let Some(scale) = scale {
                    for value in &mut values {
                        *value = scale.map(*value);
                        if value.is_nan() || (value.is_infinite() && *channel == Number::Angle) {
                            return Err(format!(
                                "{} is out of range for its scale",
                                definition.path
                            ));
                        }
                    }
                    if matches!(
                        channel,
                        Number::Size | Number::Opacity | Number::StrokeWidth
                    ) {
                        styles.scales.push((*channel, scale));
                    }
                }
            }
        }
        for (row, style) in styles.rows.iter_mut().enumerate() {
            let base = values.get(row).map(|value| limit(*value)).or(constant);
            let met = first_match(row, definition).map(|index| switched[index]);
            style.numbers[*channel as usize] = met.unwrap_or(base);
            style.defaults[*channel as usize] = met == Some(None);
        }
    }
    if definitions.shape.varies() {
        for (style, record) in styles.rows.iter_mut().zip(&records) {
            style.shape = definitions.shape.of(record, &context.shapes)?;
        }
    }
    styles.keys = keys(top, &records)?;
    Ok(styles)
}

/// The fields of the data that a channel reads as dates.
pub(super) fn date_fields(
    encoding: &Map<String, Value>,
    records: &[Value],
    keys: &super::timeunit::ColorTimeKeys,
) -> Vec<Rc<str>> {
    let mut fields: Vec<Rc<str>> = Vec::new();
    for channel in encoding.values() {
        let Some(field) = channel.get("field").and_then(Value::as_str) else {
            continue;
        };
        let field = match keys.source(field) {
            // Aggregated records have only the derived field.
            Some((source, _)) if records.iter().any(|record| record.get(source).is_some()) => {
                source
            }
            None if channel.get("type").and_then(Value::as_str) == Some("temporal") => field,
            _ => continue,
        };
        if !fields.iter().any(|known| **known == *field) {
            fields.push(field.into());
        }
    }
    fields
}

fn field_values(
    top: &Map<String, Value>,
    records: &[&Map<String, Value>],
    channel: Number,
    field: &str,
    settings: &Map<String, Value>,
    is_read: impl Fn(usize) -> bool,
) -> Result<Vec<f64>, String> {
    let name = channel.name();
    match settings.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if kind == "quantitative" => {}
        Some(Value::String(_)) => {
            return Err(format!("encoding.{name}.type must be \"quantitative\""));
        }
        Some(other) => {
            return Err(format!(
                "encoding.{name}.type must be a string, got {}",
                super::json_value_type(other)
            ));
        }
    }
    if let Some(key) = ["bin", "aggregate", "timeUnit"].iter().find(|key| {
        settings
            .get(**key)
            .is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
    }) {
        let mark = super::read_mark_name(top).unwrap_or_default();
        return Err(format!(
            "encoding.{name}.{key} is not supported on {mark} marks yet"
        ));
    }
    records
        .iter()
        .enumerate()
        .map(
            |(row, record)| match record.get(field).and_then(Value::as_f64) {
                Some(value) if value.is_finite() => Ok(value),
                _ if !is_read(row) => Ok(f64::NAN),
                Some(_) => Err(format!("{name} field {field} must contain finite numbers")),
                None => Err(format!("{name} field {field} must contain numbers")),
            },
        )
        .collect()
}

/// The scale of a field of numbers; `None` for `scale: null`, which uses the numbers as
/// they are.
fn number_scale(
    top: &Map<String, Value>,
    channel: Number,
    settings: &Map<String, Value>,
    values: &[f64],
    context: &ScaleContext,
) -> Result<Option<VegaNumberScale>, String> {
    let path = format!("encoding.{}.scale", channel.name());
    let empty = Map::new();
    let options = match settings.get("scale") {
        None => &empty,
        Some(Value::Null) => return Ok(None),
        Some(Value::Object(options)) => options,
        Some(_) => return Err(format!("{path} must be an object")),
    };
    const KEYS: [&str; 13] = [
        "type",
        "domain",
        "domainMin",
        "domainMax",
        "range",
        "rangeMin",
        "rangeMax",
        "zero",
        "nice",
        "clamp",
        "reverse",
        "exponent",
        "round",
    ];
    let edges = options.get(super::color_bins::EDGES_KEY);
    let is_known = |key: &str| {
        KEYS.contains(&key)
            || key == super::classes::QUANTILES_KEY
            || key == super::color_bins::EDGES_KEY
            || key == super::number_bins::ENDS_KEY
    };
    if let Some(key) = options.keys().find(|key| !is_known(key)) {
        return Err(format!(
            "{path}.{} is not supported yet",
            crate::temporal::bounded_error_fragment(key)
        ));
    }
    let given = |key: &str| options.get(key).filter(|value| !value.is_null());
    let flag = |key: &str| match given(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{path}.{key} must be a boolean")),
    };
    let number = |key: &str| match given(key) {
        None => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{path}.{key} must be a number")),
    };
    let numbers = |key: &str| match given(key) {
        None => Ok(None),
        Some(value) => value
            .as_array()
            .filter(|values| values.len() >= 2)
            .and_then(|values| {
                values
                    .iter()
                    .map(|value| value.as_f64().filter(|value| value.is_finite()))
                    .collect::<Option<Vec<f64>>>()
            })
            .map(Some)
            .ok_or_else(|| format!("{path}.{key} must be an array of numbers")),
    };
    for key in ["nice", "round"] {
        if flag(key)? == Some(true) {
            return Err(format!("{path}.{key} is not supported yet"));
        }
    }
    if edges.is_none()
        && let Some(scale) = class_scale(top, channel, options, values, context)?
    {
        return Ok(Some(scale));
    }
    let exponent = number("exponent")?;
    let kind = match given("type").map(Value::as_str) {
        None | Some(Some("linear")) => VegaNumberScaleKind::Linear,
        Some(Some("sqrt")) => VegaNumberScaleKind::Pow(0.5),
        Some(Some("pow")) => VegaNumberScaleKind::Pow(exponent.unwrap_or(1.0)),
        Some(_) => return Err(format!("{path}.type must be linear, sqrt or pow for now")),
    };
    if exponent.is_some_and(|exponent| exponent <= 0.0 || exponent > 100.0) {
        return Err(format!("{path}.exponent must be a number from 0 to 100"));
    }

    let explicit = numbers("domain")?;
    let shared = match channel {
        Number::Size => context.size_domain,
        Number::Opacity => context.opacity_domain,
        _ if context.composed && explicit.is_none() => {
            return Err(format!(
                "encoding.{} from data needs a scale.domain in layered or concatenated views",
                channel.name()
            ));
        }
        _ => None,
    };
    let zero = flag("zero")?.unwrap_or(channel == Number::Size && explicit.is_none());
    let mut domain = explicit.unwrap_or_else(|| {
        let (min, max) = shared
            .or_else(|| super::extent_of(values.iter().copied()))
            .unwrap_or((0.0, 1.0));
        vec![min, max]
    });
    let last = domain.len() - 1;
    if zero {
        // Vega extends the smaller end down and the larger one up to zero.
        let (low, high) = if domain[last] < domain[0] {
            (last, 0)
        } else {
            (0, last)
        };
        domain[low] = domain[low].min(0.0);
        domain[high] = domain[high].max(0.0);
    }
    domain[0] = number("domainMin")?.unwrap_or(domain[0]);
    domain[last] = number("domainMax")?.unwrap_or(domain[last]);
    let ordered = domain.windows(2).all(|pair| pair[0] <= pair[1])
        || domain.windows(2).all(|pair| pair[0] >= pair[1]);
    if !ordered {
        return Err(format!("{path}.domain must be sorted"));
    }

    let mut range = match numbers("range")? {
        Some(range) => range,
        None => {
            let (min, max) = default_range(top, channel, context);
            vec![
                number("rangeMin")?.unwrap_or(min),
                number("rangeMax")?.unwrap_or(max),
            ]
        }
    };
    if range.iter().any(|value| value.abs() > MAX_RANGE) {
        return Err(format!("{path} has a range of too large numbers"));
    }
    if flag("reverse")? == Some(true) {
        range.reverse();
    }
    // d3 ignores the values without a partner.
    let pieces = domain.len().min(range.len());
    domain.truncate(pieces);
    range.truncate(pieces);
    let bins = match edges {
        None => None,
        Some(edges) => {
            let ends = (domain[0], domain[domain.len() - 1]);
            let bins = super::classes::bins_within(edges, ends);
            Some(bins.ok_or_else(|| format!("{path}.domain holds no whole bin"))?)
        }
    };
    Ok(Some(VegaNumberScale {
        domain,
        range,
        kind,
        clamp: flag("clamp")?.unwrap_or(context.clamp),
        classes: None,
        bins,
    }))
}

/// The scale of a field of numbers that `options` sort into classes. The options that
/// Vega-Lite drops from such scales have no effect.
fn class_scale(
    top: &Map<String, Value>,
    channel: Number,
    options: &Map<String, Value>,
    values: &[f64],
    context: &ScaleContext,
) -> Result<Option<VegaNumberScale>, String> {
    let path = format!("encoding.{}.scale", channel.name());
    if super::classes::ClassRule::parse(options, &path)?.is_none() {
        return Ok(None);
    }
    let given = |key: &str| options.get(key).filter(|value| !value.is_null());
    let flag = |key: &str| given(key).and_then(Value::as_bool);
    let explicit = given("domain").map(|domain| {
        let end = |index: usize| domain.get(index)?.as_f64();
        end(0).zip(end(1).or(end(0)))
    });
    let shared = match channel {
        Number::Size => context.size_domain,
        Number::Opacity => context.opacity_domain,
        _ if context.composed && explicit.is_none() => {
            return Err(format!(
                "encoding.{} from data needs a scale.domain in layered or concatenated views",
                channel.name()
            ));
        }
        _ => None,
    };
    let mut domain = match explicit {
        Some(ends) => ends.ok_or_else(|| format!("{path}.domain must be an array of numbers"))?,
        None => shared
            .or_else(|| super::extent_of(values.iter().copied()))
            .unwrap_or((0.0, 1.0)),
    };
    if flag("zero") == Some(true) {
        domain = (domain.0.min(0.0), domain.1.max(0.0));
    }
    let default_range = |count: usize| {
        let (min, max) = default_range(top, channel, context);
        if channel != Number::Size || count < 2 {
            return vec![min, max];
        }
        let step = (max - min) / (count - 1) as f64;
        (0..count).map(|index| min + step * index as f64).collect()
    };
    let classes = super::classes::number_classes(options, &path, values, domain, default_range)?;
    let Some((classes, mut range)) = classes else {
        return Ok(None);
    };
    if range.iter().any(|value| value.abs() > MAX_RANGE) {
        return Err(format!("{path} has a range of too large numbers"));
    }
    if flag("reverse") == Some(true) {
        range.reverse();
    }
    Ok(Some(VegaNumberScale {
        domain: vec![classes.span.0, classes.span.1],
        range,
        kind: VegaNumberScaleKind::Linear,
        clamp: false,
        classes: Some(classes),
        bins: None,
    }))
}

fn default_range(top: &Map<String, Value>, channel: Number, context: &ScaleContext) -> (f64, f64) {
    let ranges = &context.ranges;
    let configured = |[min, max]: [Option<f64>; 2], default: (f64, f64)| {
        (min.unwrap_or(default.0), max.unwrap_or(default.1))
    };
    match channel {
        Number::Size if context.sizes_are_widths => {
            let [(_, min), (_, max)] = super::free_path::TRAIL_WIDTHS;
            configured(ranges.width, (min, max))
        }
        Number::Size => {
            let x = bin_step(top, "x", "x2", "width").unwrap_or(context.steps.0);
            let y = bin_step(top, "y", "y2", "height").unwrap_or(context.steps.1);
            configured(ranges.size, (4.0, (0.95 * x.min(y)).powi(2)))
        }
        Number::Opacity | Number::FillOpacity | Number::StrokeOpacity => {
            configured(ranges.opacity, (0.3, 0.8))
        }
        Number::StrokeWidth => configured(ranges.width, (1.0, 4.0)),
        Number::Angle => (0.0, 360.0),
    }
}

/// The width of a bin in pixels when `bin` cuts the channel into bins.
fn bin_step(top: &Map<String, Value>, channel: &str, secondary: &str, side: &str) -> Option<f64> {
    let encoding = top.get("encoding")?.as_object()?;
    let [start, end] = [channel, secondary].map(|name| encoding.get(name)?.as_object());
    let (start, end) = (start?, end?);
    if !super::bin::is_derived_end(start, end) {
        return None;
    }
    let bins = super::point_scale::Bins::derived(end)?;
    let (low, high) = bins.extent;
    Some(top.get(side)?.as_f64()? * bins.step? / (high - low))
}

/// Where the records are drawn, for the marks that sort them into series or cells.
fn keys(top: &Map<String, Value>, records: &[&Map<String, Value>]) -> Result<Vec<Key>, String> {
    let mark = drawn_mark(top).unwrap_or_default();
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let field = |channel: &str| super::channel_field(encoding, channel);
    let (group, category) = match mark {
        "point" | "circle" | "square" => (field("color"), None),
        "bar" => {
            let horizontal =
                super::bar_is_horizontal(top.get("mark"), encoding, records.iter().copied())?;
            let (band, offset) = if horizontal {
                ("y", "yOffset")
            } else {
                ("x", "xOffset")
            };
            (field("color").or_else(|| field(offset)), field(band))
        }
        "rect" => (field("y"), field("x")),
        _ => return Ok(Vec::new()),
    };
    Ok(records
        .iter()
        .map(|record| {
            let label = |field: &Option<String>| {
                field
                    .as_deref()
                    .map(|field| super::field_category(record, Some(field)))
            };
            Key {
                group: label(&group),
                category: label(&category).unwrap_or_default(),
            }
        })
        .collect())
}

impl RecordStyles {
    /// What the channels say about the record at `index`.
    pub(super) fn row(&self, index: usize) -> Option<&RecordStyle> {
        self.rows.get(index)
    }

    /// Find the series and points of the records in the chart just parsed from them, and
    /// give points their sizes and heatmaps their colors. The other looks wait for
    /// those of the mark.
    pub(super) fn place(&mut self, spec: &mut ChartSpec) -> Result<(), String> {
        for (channel, scale) in self.scales.drain(..) {
            let slot = match channel {
                Number::Size => &mut spec.legend_options.vega_size_scale,
                Number::StrokeWidth => &mut spec.legend_options.vega_stroke_width_scale,
                _ => &mut spec.legend_options.vega_opacity_scale,
            };
            *slot = Some(scale);
        }
        if let Some(shape) = self.shape.take() {
            for series in &mut spec.series {
                let look = series
                    .line_style
                    .get_or_insert_with(|| Box::new(DatasetLineStyle::markers_only()));
                look.point_style = Some(shape.clone());
            }
        }
        if self.rows.is_empty() || self.keys.is_empty() {
            return Ok(());
        }
        let rows = std::mem::take(&mut self.rows);
        let keys = std::mem::take(&mut self.keys);
        if let ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } = &mut spec.kind
        {
            let (columns, lines) = (places(x_labels), places(y_labels));
            let mut known: HashMap<(Option<&str>, &str), &RecordStyle> = HashMap::new();
            for (style, key) in rows.iter().zip(&keys) {
                let place = (key.group.as_deref(), key.category.as_str());
                if *known.entry(place).or_insert(style) != style {
                    return Err(different_looks("cell", &key.category));
                }
                let cell = lines
                    .get(key.group.as_deref().unwrap_or_default())
                    .and_then(|&line| cells.get_mut(line))
                    .zip(columns.get(key.category.as_str()))
                    .and_then(|(line, &column)| line.get_mut(column));
                match (cell, style.paint(Paint::Color)) {
                    (Some(cell), Some(RecordColor::Set(color))) => *cell = Some(color),
                    (Some(cell), Some(RecordColor::Nothing)) => *cell = None,
                    (Some(cell), Some(RecordColor::Default)) => {
                        *cell = spec.theme.palette.first().copied();
                    }
                    _ => {}
                }
            }
            return Ok(());
        }
        let names: Vec<String> = spec
            .series
            .iter()
            .map(|series| series.name.clone())
            .collect();
        let series = places(&names);
        self.placed = vec![Vec::new(); names.len()];
        if matches!(spec.kind, ChartKind::Bar { .. }) {
            let categories = places(&spec.categories);
            for (style, key) in rows.into_iter().zip(keys) {
                let series = match &key.group {
                    Some(group) => series.get(group.as_str()).copied(),
                    None => (!names.is_empty()).then_some(0),
                };
                let Some((series, &category)) = series.zip(categories.get(key.category.as_str()))
                else {
                    continue;
                };
                let bars = &mut self.placed[series];
                if bars.len() <= category {
                    bars.resize(category + 1, None);
                }
                match &bars[category] {
                    Some(known) if *known != style => {
                        return Err(different_looks("bar", &key.category));
                    }
                    _ => bars[category] = Some(style),
                }
            }
            // The stack order moves the series before the looks are applied.
            for (index, series) in spec.series.iter_mut().enumerate() {
                series.color_index_offset = index;
            }
            return Ok(());
        }
        let mut sized = false;
        for (style, key) in rows.into_iter().zip(keys) {
            let index = match &key.group {
                Some(group) => series.get(group.as_str()).copied(),
                None => (!names.is_empty()).then_some(0),
            };
            let Some(index) = index else {
                continue;
            };
            let points = &mut self.placed[index];
            if let Some(size) = style.number(Number::Size)
                && let Some(point) = spec.series[index].points.get_mut(points.len())
            {
                point.r = Some(size.sqrt() / 2.0);
                sized = true;
            }
            points.push(Some(style));
        }
        if sized && matches!(spec.kind, ChartKind::Scatter) {
            spec.kind = ChartKind::Bubble;
        }
        Ok(())
    }

    /// Whether some records have a look of their own.
    pub(super) fn is_empty(&self) -> bool {
        self.placed.is_empty()
    }

    /// The looks of the points or bars of the series that was parsed as the one at `index`.
    pub(super) fn of_series(&self, index: usize) -> &[Option<RecordStyle>] {
        self.placed
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

fn different_looks(mark: &str, category: &str) -> String {
    format!(
        "a condition gives the records of one {mark} ({}) different looks, which is not \
         supported yet",
        crate::temporal::bounded_error_fragment(category)
    )
}

fn places(labels: &[String]) -> HashMap<&str, usize> {
    let mut places = HashMap::with_capacity(labels.len());
    for (index, label) in labels.iter().enumerate() {
        places.entry(label.as_str()).or_insert(index);
    }
    places
}

/// Give the views that share the scale of a channel the scale options of each other, as
/// their symbols draw the channel on one scale. `views` are the encodings of these views.
///
/// Options that contradict each other are an error; Vega-Lite takes one of them.
pub(in crate::frontend) fn share_scale_options(
    views: &mut [&mut Map<String, Value>],
    channel: &str,
    keys: &super::timeunit::ColorTimeKeys,
) -> Result<(), String> {
    let differs = |option: &str| {
        // The composition resolves no other scales of these channels.
        let advice = match channel {
            "size" | "opacity" => ", or resolve the scale as independent",
            _ => "",
        };
        format!(
            "encoding.{channel}.scale.{} differs between views that share the scale: give \
             them the same one{advice}",
            crate::temporal::bounded_error_fragment(option)
        )
    };
    let other_bins = || {
        format!(
            "encoding.{channel}.bin makes other numbers than those of a view that shares the \
             scale: give them the same bins"
        )
    };
    super::number_bins::share_ends(
        views
            .iter_mut()
            .filter_map(|encoding| encoding.get_mut(channel))
            .filter(|channel| channel.get("field").is_some_and(Value::is_string))
            .filter_map(|channel| channel.get_mut("scale")?.as_object_mut())
            .collect(),
    );
    let mut merged = Map::new();
    let mut sharing = Vec::with_capacity(views.len());
    for (index, encoding) in views.iter().enumerate() {
        let Some(definition) = encoding
            .get(channel)
            .and_then(Value::as_object)
            .filter(|definition| definition.get("field").is_some_and(Value::is_string))
        else {
            continue;
        };
        let options = match definition.get("scale") {
            None => None,
            Some(Value::Object(options)) => Some(options),
            // Drawn without a scale, or reported by the view.
            Some(_) => continue,
        };
        sharing.push(index);
        for (key, value) in options.into_iter().flatten() {
            match merged.get(key) {
                None => {
                    merged.insert(key.clone(), value.clone());
                }
                Some(known) if known != value => {
                    let is_binned =
                        options.is_some_and(|own| own.contains_key(super::color_bins::EDGES_KEY));
                    if is_binned && (key == "domain" || key == super::color_bins::EDGES_KEY) {
                        return Err(other_bins());
                    }
                    return Err(differs(key));
                }
                Some(_) => {}
            }
        }
    }
    if merged.is_empty() || sharing.len() < 2 {
        return Ok(());
    }
    let has_bins = |index: &usize| {
        let scale = views[*index].get(channel).and_then(|own| own.get("scale"));
        scale.is_some_and(|scale| scale.get(super::color_bins::EDGES_KEY).is_some())
    };
    if merged.contains_key(super::color_bins::EDGES_KEY) && !sharing.iter().all(has_bins) {
        return Err(other_bins());
    }
    // One view's bound does not move the whole range or domain of another.
    for (whole, bounds) in [
        ("range", ["rangeMin", "rangeMax"]),
        ("domain", ["domainMin", "domainMax"]),
    ] {
        let splits = |options: &Value| {
            options.get(whole).is_some() != bounds.iter().any(|bound| options.get(bound).is_some())
        };
        if merged.contains_key(whole)
            && bounds.iter().any(|bound| merged.contains_key(*bound))
            && sharing
                .iter()
                .filter_map(|&index| views[index].get(channel)?.get("scale"))
                .any(splits)
        {
            return Err(differs(whole));
        }
    }
    // A scale of classes is no scale of the other views.
    let is_classed = |options: &Value| {
        let kind = options.get("type").and_then(Value::as_str);
        matches!(kind, Some("quantize" | "quantile" | "threshold"))
    };
    let mut kinds = sharing.iter().map(|&index| {
        let options = views[index].get(channel).and_then(|own| own.get("scale"));
        options.is_some_and(is_classed)
    });
    let first = kinds.next();
    if kinds.any(|kind| Some(kind) != first) {
        return Err(differs("type"));
    }
    let merged = Value::Object(merged);
    let bytes = merged.to_string().len();
    for index in sharing {
        let Some(definition) = views[index]
            .get_mut(channel)
            .and_then(Value::as_object_mut)
            .filter(|definition| definition.get("scale") != Some(&merged))
        else {
            continue;
        };
        keys.test_meter.charge(bytes)?;
        keys.test_meter.allocate(bytes.saturating_mul(16))?;
        definition.insert("scale".into(), merged.clone());
    }
    Ok(())
}

/// The channels of numbers that symbols draw from a field.
pub(in crate::frontend) const NUMBER_CHANNELS: [&str; 6] = [
    "size",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "strokeWidth",
    "angle",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::vegalite::expr::Meter;
    use crate::frontend::vegalite::timeunit::ColorTimeKeys;

    #[test]
    fn the_views_of_a_spec_share_the_budget_for_tests() {
        let view = serde_json::json!({
            "data": {"values": vec![serde_json::json!({"a": 1}); 20]},
            "mark": "point",
            "encoding": {"color": {"condition": [{"test": "datum.a > 2", "value": "red"}]}}
        });
        let evaluate = |keys: &ColorTimeKeys| {
            evaluate_conditions(view.clone().as_object_mut().unwrap(), true, keys)
        };
        // Enough for one view, and for less than two more.
        let mut budget = 16;
        while evaluate(&keys_with(budget)).is_err() {
            budget *= 2;
        }
        let keys = keys_with(budget);
        let failed = (0..3).any(|_| evaluate(&keys).is_err());
        assert!(failed);
    }

    // The other fields are private, so there is no struct update.
    #[allow(clippy::field_reassign_with_default)]
    fn keys_with(work: u64) -> ColorTimeKeys {
        let mut keys = ColorTimeKeys::default();
        keys.test_meter = Rc::new(Meter::with(work, 1 << 20));
        keys
    }
}
