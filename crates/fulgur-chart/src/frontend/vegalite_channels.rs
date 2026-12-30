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
//! The channels are taken out of the encoding once the records are the drawn ones
//! ([`take_channels`]), and applied with the style of the mark (`vegalite_mark.rs`).

use std::collections::HashMap;
use std::rc::Rc;

use serde_json::{Map, Value};

use super::condition::MARK_DEFAULT;
use crate::color::parse_color;
use crate::ir::{ChartKind, ChartSpec, Color, VegaNumberScale, VegaNumberScaleKind};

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
}

/// The looks of the drawn records of a unit.
#[derive(Debug, Default)]
pub(in crate::frontend) struct RecordStyles {
    rows: Vec<RecordStyle>,
    /// Where each record is drawn, as far as the chart has series or cells to find it by.
    keys: Vec<Key>,
    /// The scales with a legend.
    scales: Vec<(Number, VegaNumberScale)>,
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
    /// The tests with the constant each switches to, the first that holds wins.
    conditions: Vec<(Value, Value)>,
}

#[derive(Debug)]
enum Source {
    Nothing,
    Field(String, Map<String, Value>),
    Constant(Value),
}

#[derive(Debug, Default)]
struct Definitions {
    paints: Vec<(Paint, Definition)>,
    numbers: Vec<(Number, Definition)>,
}

fn is_symbol(mark: &str) -> bool {
    matches!(mark, "point" | "circle" | "square")
}

/// Whether the `condition` of `channel` is drawn on `mark`.
pub(super) fn takes_condition(mark: &str, channel: &str) -> bool {
    match mark {
        "point" | "circle" | "square" => {
            Paint::ALL.iter().any(|paint| paint.name() == channel) || takes_field(mark, channel)
        }
        "bar" => matches!(channel, "color" | "fill" | "opacity" | "fillOpacity"),
        "text" => matches!(channel, "color" | "size" | "opacity"),
        "rect" => channel == "color",
        _ => false,
    }
}

/// Whether `mark` draws `channel` from a field here.
pub(super) fn takes_field(mark: &str, channel: &str) -> bool {
    is_symbol(mark) && Number::ALL.iter().any(|number| number.name() == channel)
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
pub(super) fn merge_paint_fields(value: &mut Value) {
    merge_paints(value, 0);
}

/// The side the views in `node` paint, unless they differ or one has its own colors.
fn merge_paints(node: &mut Value, depth: usize) -> Option<ColoredSide> {
    let object = node.as_object_mut().filter(|_| depth <= MAX_DEPTH)?;
    let mut sides = Vec::new();
    for operator in ["layer", "hconcat", "vconcat"] {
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
        encoding.get(channel).is_some_and(|definition| {
            ["field", "aggregate"]
                .iter()
                .any(|key| definition.get(*key).is_some_and(|value| !value.is_null()))
        })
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
        "circle" | "square" if filled == Some(false) => Some(ColoredSide::Stroke),
        "line" if filled != Some(true) => Some(ColoredSide::Stroke),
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
fn take_definitions(top: &mut Map<String, Value>, strict: bool) -> Result<Definitions, String> {
    let mut taken = Definitions::default();
    if super::is_ranged_bar_or_rect(top) {
        return Ok(taken);
    }
    let Some(mark) = super::read_mark_name(top).map(str::to_owned) else {
        return Ok(taken);
    };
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
        let conditions = conditions(&mut channel, &path)?;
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
            (None, false) if conditions.is_empty() => {
                return Err(format!("{path}.field is required"));
            }
            (None, false) => Source::Nothing,
        };
        taken.numbers.push((
            number,
            Definition {
                path,
                source,
                conditions,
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
    let conditions = conditions(channel, &path)?;
    let source = if keeps_constant || channel.contains_key("field") {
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
        conditions,
    }))
}

fn conditions(channel: &mut Map<String, Value>, path: &str) -> Result<Vec<(Value, Value)>, String> {
    let Some(Value::Array(conditions)) = channel.remove("condition") else {
        return Ok(Vec::new());
    };
    conditions
        .into_iter()
        .map(|mut condition| {
            let mut take = |key: &str| condition.get_mut(key).map(Value::take);
            take("test")
                .zip(take("value"))
                .ok_or_else(|| format!("{path}.condition needs a test and a value"))
        })
        .collect()
}

/// Take the channels out of a unit without reading its data, for the strict check of
/// composed views.
pub(in crate::frontend) fn strip_channels(value: &mut Value) -> Result<(), String> {
    match value.as_object_mut() {
        Some(top) => take_definitions(top, true).map(drop),
        None => Ok(()),
    }
}

/// What the scales of the channels depend on besides the records.
pub(super) struct ScaleContext {
    /// The domains of scales shared with other views.
    pub(super) size_domain: Option<(f64, f64)>,
    pub(super) opacity_domain: Option<(f64, f64)>,
    /// The steps between categories on x and y.
    pub(super) steps: (f64, f64),
    /// Whether the unit is a view of a composition.
    pub(super) composed: bool,
}

/// Take the channels out of a unit whose records are the drawn ones, and evaluate them.
pub(super) fn take_channels(
    top: &mut Map<String, Value>,
    strict: bool,
    context: &ScaleContext,
) -> Result<RecordStyles, String> {
    let definitions = take_definitions(top, strict)?;
    let mut styles = RecordStyles::default();
    if definitions.paints.is_empty() && definitions.numbers.is_empty() {
        return Ok(styles);
    }
    let records: Vec<&Map<String, Value>> =
        match top.get("data").and_then(|data| data.get("values")) {
            Some(Value::Array(rows)) => rows.iter().filter_map(Value::as_object).collect(),
            // The mark's parser reports it.
            _ => return Ok(styles),
        };
    styles.rows = vec![RecordStyle::default(); records.len()];

    // All tests run once over the records.
    let mut tests = super::transform::Tests::new(strict);
    let mut index = |definition: &Definition| {
        definition
            .conditions
            .iter()
            .map(|(test, _)| tests.add(test, &format!("{}.condition.test", definition.path)))
            .collect::<Result<Vec<_>, _>>()
    };
    let paint_tests = definitions
        .paints
        .iter()
        .map(|(_, definition)| index(definition))
        .collect::<Result<Vec<_>, _>>()?;
    let number_tests = definitions
        .numbers
        .iter()
        .map(|(_, definition)| index(definition))
        .collect::<Result<Vec<_>, _>>()?;
    let tested = paint_tests
        .iter()
        .chain(&number_tests)
        .any(|tests| !tests.is_empty());
    let mut results = Vec::new();
    if tested {
        let dates = date_fields(top);
        results = records
            .iter()
            .map(|record| tests.run(record, &dates))
            .collect::<Result<_, _>>()?;
    }
    let first_match = |row: usize, tests: &[usize]| {
        tests
            .iter()
            .position(|&test| results.get(row).is_some_and(|results| results[test]))
    };

    for ((paint, definition), tests) in definitions.paints.iter().zip(&paint_tests) {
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
            Source::Nothing | Source::Field(..) => None,
        };
        let switched = definition
            .conditions
            .iter()
            .map(|(_, value)| color(value, "condition.value"))
            .collect::<Result<Vec<_>, _>>()?;
        for (row, style) in styles.rows.iter_mut().enumerate() {
            style.paints[*paint as usize] =
                first_match(row, tests).map_or(base, |index| Some(switched[index]));
        }
    }
    for ((channel, definition), tests) in definitions.numbers.iter().zip(&number_tests) {
        let number = |value: &Value, key: &str| match value {
            Value::String(text) if text == MARK_DEFAULT => Ok(None),
            value => value
                .as_f64()
                .filter(|value| value.is_finite())
                .map(|value| Some(channel.limit(value)))
                .ok_or_else(|| format!("{}.{key} must be a number", definition.path)),
        };
        let switched = definition
            .conditions
            .iter()
            .map(|(_, value)| number(value, "condition.value"))
            .collect::<Result<Vec<_>, _>>()?;
        let mut constant = None;
        let mut values = Vec::new();
        match &definition.source {
            Source::Nothing => {}
            Source::Constant(value) => constant = number(value, "value")?,
            Source::Field(field, settings) => {
                values = field_values(top, &records, *channel, field, settings)?;
                let scale = number_scale(top, *channel, settings, &values, &records, context)?;
                if let Some(scale) = scale {
                    for value in &mut values {
                        *value = scale.map(*value);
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
            let base = values
                .get(row)
                .map(|value| channel.limit(*value))
                .or(constant);
            style.numbers[*channel as usize] =
                first_match(row, tests).map_or(base, |index| switched[index]);
        }
    }
    styles.keys = keys(top, &records)?;
    Ok(styles)
}

/// The plain fields that a channel reads as dates.
fn date_fields(top: &Map<String, Value>) -> Vec<Rc<str>> {
    let mut fields: Vec<Rc<str>> = Vec::new();
    for channel in top
        .get("encoding")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::values)
    {
        if channel.get("type").and_then(Value::as_str) == Some("temporal")
            && let Some(field) = channel.get("field").and_then(Value::as_str)
            && !fields.iter().any(|known| **known == *field)
        {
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
        .map(|record| match record.get(field).and_then(Value::as_f64) {
            Some(value) if value.is_finite() => Ok(value),
            Some(_) => Err(format!("{name} field {field} must contain finite numbers")),
            None => Err(format!("{name} field {field} must contain numbers")),
        })
        .collect()
}

/// The scale of a field of numbers; `None` for `scale: null`, which uses the numbers as
/// they are.
fn number_scale(
    top: &Map<String, Value>,
    channel: Number,
    settings: &Map<String, Value>,
    values: &[f64],
    records: &[&Map<String, Value>],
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
    if let Some(key) = options.keys().find(|key| !KEYS.contains(&key.as_str())) {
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
    for key in ["nice", "round"] {
        if flag(key)? == Some(true) {
            return Err(format!("{path}.{key} is not supported yet"));
        }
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
            let (min, max) = default_range(top, channel, records, context);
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
    Ok(Some(VegaNumberScale {
        domain,
        range,
        kind,
        clamp: flag("clamp")?.unwrap_or(false),
    }))
}

fn default_range(
    top: &Map<String, Value>,
    channel: Number,
    records: &[&Map<String, Value>],
    context: &ScaleContext,
) -> (f64, f64) {
    match channel {
        Number::Size => {
            let x = bin_step(top, records, "x", "x2", "width").unwrap_or(context.steps.0);
            let y = bin_step(top, records, "y", "y2", "height").unwrap_or(context.steps.1);
            (4.0, (0.95 * x.min(y)).powi(2))
        }
        Number::Opacity | Number::FillOpacity | Number::StrokeOpacity => (0.3, 0.8),
        Number::StrokeWidth => (1.0, 4.0),
        Number::Angle => (0.0, 360.0),
    }
}

/// The width of a bin in pixels when `bin` cuts the channel into bins.
fn bin_step(
    top: &Map<String, Value>,
    records: &[&Map<String, Value>],
    channel: &str,
    secondary: &str,
    side: &str,
) -> Option<f64> {
    let encoding = top.get("encoding")?.as_object()?;
    let [start, end] = [channel, secondary].map(|name| encoding.get(name)?.as_object());
    let (start, end) = (start?, end?);
    if !super::bin::is_derived_end(start, end) {
        return None;
    }
    let bins = super::point_scale::Bins::of(
        records.iter().copied(),
        start.get("field")?.as_str()?,
        end.get("field")?.as_str()?,
    )?;
    let (low, high) = bins.extent;
    Some(top.get(side)?.as_f64()? * bins.step? / (high - low))
}

/// Where the records are drawn, for the marks that sort them into series or cells.
fn keys(top: &Map<String, Value>, records: &[&Map<String, Value>]) -> Result<Vec<Key>, String> {
    let mark = super::read_mark_name(top).unwrap_or_default();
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
            for (style, key) in rows.iter().zip(&keys) {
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
                        return Err(format!(
                            "a condition gives the records of one bar ({}) different looks, \
                             which is not supported yet",
                            crate::temporal::bounded_error_fragment(&key.category)
                        ));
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

fn places(labels: &[String]) -> HashMap<&str, usize> {
    let mut places = HashMap::with_capacity(labels.len());
    for (index, label) in labels.iter().enumerate() {
        places.entry(label.as_str()).or_insert(index);
    }
    places
}
