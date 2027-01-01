//! Vega-Lite `shape` on `point` marks.
//!
//! - A `shape` field gives each point the symbol of its value: Vega's default `symbol` range
//!   (`circle`, `square`, `triangle-up`, `cross`, `diamond`, `triangle-right`,
//!   `triangle-down`, `triangle-left`, repeated) in the order of the sorted values, or the
//!   `scale.range` over the `scale.domain`. With `scale: null` the values name the symbols.
//! - A constant, a `condition` on the data or `mark.shape` sets the symbol instead.
//! - Symbols are Vega's own or SVG paths (`crate::symbol_path`).
//! - The views of a layer, a concatenation or a facet share one scale, as in Vega-Lite.
//!
//! The channel is evaluated for each record with those of `vegalite_channels.rs`. Its legend
//! merges with the one of a color on the same field (`vegalite_guides.rs`).
//!
//! `sort`, `timeUnit`, `bin` and `aggregate` on the channel, scale options other than the
//! domain and the range, views that share the scale with different options, and values of
//! different types sharing a label are rejected for now.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::condition::MARK_DEFAULT;
use crate::ir::DatasetPointStyle;
use crate::symbol_path::SymbolPath;

const SHAPE_TYPES: &[&str] = &["nominal", "ordinal"];

/// Vega's default `symbol` range (`vega-parser` config `range.symbol`).
const DEFAULT_SYMBOLS: [DatasetPointStyle; 8] = [
    DatasetPointStyle::Circle,
    DatasetPointStyle::Rect,
    DatasetPointStyle::VegaTriangleUp,
    DatasetPointStyle::VegaCross,
    DatasetPointStyle::RectRot,
    DatasetPointStyle::VegaTriangleRight,
    DatasetPointStyle::VegaTriangleDown,
    DatasetPointStyle::VegaTriangleLeft,
];

/// What the points of all views have for symbols.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct Shapes {
    /// `None` when no point has a `shape` field with a scale.
    pub(super) scale: Option<Rc<ShapeScale>>,
    /// The symbols that the views and their data name, each read once.
    named: RefCell<HashMap<String, DatasetPointStyle>>,
    /// How many lines and curves those have.
    commands: Cell<usize>,
}

/// The symbols of the values of a `shape` field.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frontend) struct ShapeScale {
    domain: Vec<String>,
    /// The place in the domain of every label a value can have.
    ranks: HashMap<String, usize>,
    range: Vec<DatasetPointStyle>,
    is_listed: bool,
}

impl Shapes {
    /// The symbols of `views`, units with their data.
    pub(in crate::frontend) fn shared<'a>(
        views: impl IntoIterator<Item = &'a Map<String, Value>> + Clone,
    ) -> Result<Self, String> {
        check_fields(views.clone())?;
        let mut shapes = Self::default();
        shapes.scale = ShapeScale::shared(views, &shapes)?.map(Rc::new);
        Ok(shapes)
    }

    /// The symbol with the name or the SVG path `raw`.
    fn read(&self, raw: &Value, path: &str) -> Result<DatasetPointStyle, String> {
        let known = raw
            .as_str()
            .map(|name| self.named.borrow().get(name).cloned());
        if let Some(known) = known.flatten() {
            return Ok(known);
        }
        let read = symbol(raw, path)?;
        let commands = self.commands.get() + crate::guard::path_commands(&read);
        crate::guard::check_symbol_path_commands(commands)?;
        self.commands.set(commands);
        if let Some(name) = raw.as_str() {
            self.named
                .borrow_mut()
                .insert(name.to_owned(), read.clone());
        }
        Ok(read)
    }
}

/// Check a list of names and SVG paths of symbols.
pub(super) fn check_symbols(symbols: &[Value], path: &str) -> Result<(), String> {
    let mut commands = 0;
    for (index, raw) in symbols.iter().enumerate() {
        commands += crate::guard::path_commands(&symbol(raw, &format!("{path}[{index}]"))?);
        crate::guard::check_symbol_path_commands(commands)?;
    }
    Ok(())
}

/// The records of a unit.
fn records(view: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    let values = view.get("data").and_then(|data| data.get("values"));
    values.and_then(Value::as_array).into_iter().flatten()
}

/// Report a `shape` field that no record of any view has, which is a typo.
fn check_fields<'a>(views: impl IntoIterator<Item = &'a Map<String, Value>>) -> Result<(), String> {
    let mut fields: Vec<(&str, bool)> = Vec::new();
    for view in views {
        let Some((field, _)) = shape_field(view) else {
            continue;
        };
        let mut records = records(view).peekable();
        if fields.contains(&(field, true)) || records.peek().is_none() {
            continue;
        }
        let is_known = records.any(|record| record.get(field).is_some());
        match fields.iter_mut().find(|(name, _)| *name == field) {
            Some(known) => known.1 |= is_known,
            None => fields.push((field, is_known)),
        }
    }
    match fields.iter().find(|(_, is_known)| !is_known) {
        Some((field, _)) => Err(format!("フィールド {field} が見つかりません(typo?)")),
        None => Ok(()),
    }
}

impl ShapeScale {
    /// The scale that `views` share: units with their data. `None` when no point has a
    /// `shape` field with a scale.
    fn shared<'a>(
        views: impl IntoIterator<Item = &'a Map<String, Value>>,
        shapes: &Shapes,
    ) -> Result<Option<Self>, String> {
        // Missing values are categories too.
        let undefined = Value::from(super::missing::UNDEFINED_LABEL);
        let null = Value::from(super::missing::NULL_LABEL);
        let mut values: Vec<&Value> = Vec::new();
        let mut seen: HashSet<(u8, String)> = HashSet::new();
        // The options of the views, which have to agree.
        let mut domain: Option<&Value> = None;
        let mut range: Option<&Value> = None;
        let mut default_range: Option<&Value> = None;
        let mut is_used = false;
        for view in views {
            let Some((field, channel)) = scaled_field(view) else {
                continue;
            };
            is_used = true;
            default_range = default_range.or(channel.get(super::range_config::DEFAULTS_KEY));
            for (key, known) in [("domain", &mut domain), ("range", &mut range)] {
                let own = channel.get("scale").and_then(|scale| scale.get(key));
                let own = own.filter(|value| !value.is_null());
                if own.is_some() && known.is_some() && *known != own {
                    return Err(format!(
                        "encoding.shape.scale.{key} differs between views that share the scale: \
                         give them the same one"
                    ));
                }
                *known = known.or(own);
            }
            for record in records(view) {
                let value = match record.get(field) {
                    None => &undefined,
                    Some(Value::Null) => &null,
                    Some(value) => value,
                };
                let kind = match value {
                    Value::String(_) => 0,
                    Value::Number(_) => 1,
                    Value::Bool(_) => 2,
                    _ => 3,
                };
                let is_new = match value {
                    Value::String(text) => !seen.contains(&(kind, text.clone())),
                    _ => true,
                };
                if is_new && seen.insert((kind, super::category_value(value))) {
                    values.push(value);
                }
            }
        }
        if !is_used {
            return Ok(None);
        }
        let is_listed = domain.is_some();
        let (domain, ranks) = match domain {
            Some(listed) => {
                // Values that share a label cannot be told apart here either.
                super::stroke_dash::ascending_domain(&values, "shape")?;
                let listed = listed
                    .as_array()
                    .ok_or("encoding.shape.scale.domain must be an array of values")?;
                listed_domain(listed)?
            }
            None => super::stroke_dash::ascending_domain(&values, "shape")?,
        };
        let range = match range.or(default_range) {
            None => DEFAULT_SYMBOLS.to_vec(),
            Some(Value::Array(symbols)) if !symbols.is_empty() => symbols
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    shapes.read(value, &format!("encoding.shape.scale.range[{index}]"))
                })
                .collect::<Result<_, _>>()?,
            Some(_) => {
                return Err("encoding.shape.scale.range must be an array of symbols".into());
            }
        };
        Ok(Some(Self {
            domain,
            ranks,
            range,
            is_listed,
        }))
    }

    /// The symbol of the value with `label`. Vega draws a circle for one that is not in the
    /// domain.
    pub(super) fn symbol(&self, label: &str) -> DatasetPointStyle {
        self.ranks
            .get(label)
            .map_or(DatasetPointStyle::Circle, |rank| {
                self.range[rank % self.range.len()].clone()
            })
    }

    /// Whether a `domain` lists the values.
    pub(super) fn is_listed(&self) -> bool {
        self.is_listed
    }

    /// The labels of the values in the order of the scale.
    pub(super) fn domain(&self) -> &[String] {
        &self.domain
    }
}

fn listed_domain(listed: &[Value]) -> Result<(Vec<String>, HashMap<String, usize>), String> {
    let mut domain = Vec::with_capacity(listed.len());
    let mut ranks = HashMap::with_capacity(listed.len());
    for value in listed {
        let labels = super::stroke_dash::value_labels(value);
        let label = labels
            .first()
            .ok_or("encoding.shape.scale.domain must hold strings, numbers and booleans")?;
        if ranks.contains_key(label) {
            continue;
        }
        let rank = domain.len();
        domain.push(label.clone());
        for label in labels {
            ranks.entry(label).or_insert(rank);
        }
    }
    Ok((domain, ranks))
}

/// The field of a `shape` channel, and the channel.
fn shape_field(top: &Map<String, Value>) -> Option<(&str, &Map<String, Value>)> {
    if super::read_mark_name(top) != Some("point") {
        return None;
    }
    let channel = top.get("encoding")?.get("shape")?.as_object()?;
    Some((channel.get("field")?.as_str()?, channel))
}

/// [`shape_field`] of a channel with a scale.
fn scaled_field(top: &Map<String, Value>) -> Option<(&str, &Map<String, Value>)> {
    shape_field(top).filter(|(_, channel)| channel.get("scale") != Some(&Value::Null))
}

/// A symbol by its Vega name, or as an SVG path.
pub(super) fn symbol(raw: &Value, path: &str) -> Result<DatasetPointStyle, String> {
    let Some(name) = raw.as_str() else {
        return Err(format!("{path} must be a string"));
    };
    named_symbol(name).map_err(|error| {
        format!(
            "{path} {} is not a symbol (circle, square, cross, diamond, triangle, \
             triangle-up / -down / -left / -right, arrow, wedge or stroke) and as an SVG \
             path it {error}",
            crate::temporal::bounded_error_fragment(name)
        )
    })
}

/// [`symbol`], with only what is wrong with the path.
pub(crate) fn named_symbol(name: &str) -> Result<DatasetPointStyle, String> {
    let height = 3.0_f64.sqrt() / 2.0;
    // The centroid of Vega's upright triangles stands on the point.
    let (top, bottom) = {
        let shift = height - 0.577_350_269_189_625_7;
        (-height - shift, height - shift)
    };
    let polygon =
        |points: &[(f64, f64)]| DatasetPointStyle::VegaPath(Arc::new(SymbolPath::polygon(points)));
    Ok(match name {
        "circle" => DatasetPointStyle::Circle,
        "square" => DatasetPointStyle::Rect,
        "triangle-up" => DatasetPointStyle::VegaTriangleUp,
        "cross" => DatasetPointStyle::VegaCross,
        "diamond" => DatasetPointStyle::RectRot,
        "triangle-right" => DatasetPointStyle::VegaTriangleRight,
        "triangle-down" => DatasetPointStyle::VegaTriangleDown,
        "triangle-left" => DatasetPointStyle::VegaTriangleLeft,
        "triangle" => polygon(&[(0.0, top), (-1.0, bottom), (1.0, bottom)]),
        "wedge" => polygon(&[(0.0, top), (-0.25, bottom), (0.25, bottom)]),
        "arrow" => {
            let (shaft, head, neck) = (1.0 / 7.0, 0.4, -0.125);
            polygon(&[
                (-shaft, 1.0),
                (shaft, 1.0),
                (shaft, neck),
                (head, neck),
                (0.0, -1.0),
                (-head, neck),
                (-shaft, neck),
            ])
        }
        "stroke" => DatasetPointStyle::VegaPath(Arc::new(SymbolPath::parse("M-1 0L1 0")?)),
        path => DatasetPointStyle::VegaPath(Arc::new(SymbolPath::parse(path)?)),
    })
}

/// The `shape` of a point, taken out of its spec.
#[derive(Debug, Default)]
pub(super) struct ShapeDefinition {
    /// The symbol of points that nothing else gives one.
    pub(super) base: Option<DatasetPointStyle>,
    source: ShapeSource,
    /// What the conditions give; `None` is what the mark has without the channel.
    outcomes: Vec<Option<DatasetPointStyle>>,
    /// The field that holds which condition a record meets.
    met: Option<String>,
}

#[derive(Debug, Default)]
enum ShapeSource {
    #[default]
    Nothing,
    Field {
        name: String,
        /// Whether the values name the symbols.
        is_unscaled: bool,
    },
}

/// Take `mark.shape` and `encoding.shape` out of a point.
pub(super) fn take_shape(
    top: &mut Map<String, Value>,
    strict: bool,
    shapes: &Shapes,
) -> Result<ShapeDefinition, String> {
    let mut taken = ShapeDefinition::default();
    if super::read_mark_name(top) != Some("point") {
        return Ok(taken);
    }
    if let Some(Value::Object(mark)) = top.get_mut("mark") {
        taken.base = match mark.remove("shape") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(shapes.read(&raw, "mark.shape")?),
        };
    }
    let channel = top
        .get_mut("encoding")
        .and_then(Value::as_object_mut)
        .and_then(|encoding| encoding.remove("shape"));
    let mut channel = match channel {
        None | Some(Value::Null) => return Ok(taken),
        Some(Value::Object(channel)) => channel,
        Some(_) => return Err("encoding.shape must be an object".into()),
    };
    let (outcomes, met) = super::channels::take_outcomes(&mut channel);
    taken.met = met;
    taken.outcomes = outcomes
        .iter()
        .map(|value| match value {
            Value::String(text) if text == MARK_DEFAULT => Ok(None),
            value => shapes
                .read(value, "encoding.shape.condition.value")
                .map(Some),
        })
        .collect::<Result<_, _>>()?;
    let field = match channel.get("field") {
        None | Some(Value::Null) => None,
        Some(Value::String(field)) => Some(field.clone()),
        Some(_) => return Err("encoding.shape.field must be a string".into()),
    };
    let value = channel.get("value").filter(|value| !value.is_null());
    let Some(field) = field else {
        // A constant takes no field options; reject them rather than drop them.
        if let Some(key) = channel.keys().find(|key| key.as_str() != "value") {
            return Err(format!(
                "encoding.shape.{} needs a field",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
        match value {
            None if taken.outcomes.is_empty() => {
                return Err("encoding.shape needs a field or a value".into());
            }
            None => {}
            Some(raw) => {
                let constant = shapes.read(raw, "encoding.shape.value")?;
                // A condition falls back to the mark, not to the constant.
                let base = taken.base.replace(constant);
                for outcome in &mut taken.outcomes {
                    outcome
                        .get_or_insert_with(|| base.clone().unwrap_or(DatasetPointStyle::Circle));
                }
            }
        }
        return Ok(taken);
    };
    if value.is_some() {
        return Err("encoding.shape cannot have both a field and a value".into());
    }
    check_field_channel(&channel, strict)?;
    taken.source = ShapeSource::Field {
        name: field,
        is_unscaled: channel.get("scale") == Some(&Value::Null),
    };
    Ok(taken)
}

/// The symbol that the legends of other channels show for a point: the constant, that of the
/// first condition or that of the mark, unless `shows_mark` is not set.
pub(in crate::frontend) fn legend_symbol(
    top: &Map<String, Value>,
    shows_mark: bool,
    shapes: &Shapes,
) -> Result<Option<DatasetPointStyle>, String> {
    let shape = top
        .get("encoding")
        .and_then(|encoding| encoding.get("shape"));
    let mut alone = Map::new();
    alone.extend(top.get("mark").map(|mark| ("mark".into(), mark.clone())));
    let encoding: Map<String, Value> = shape
        .map(|shape| ("shape".into(), shape.clone()))
        .into_iter()
        .collect();
    alone.insert("encoding".into(), Value::Object(encoding));
    let has_constant = shape.and_then(|shape| shape.get("value")).is_some();
    if !shows_mark && let Some(mark) = alone.get_mut("mark").and_then(Value::as_object_mut) {
        mark.remove("shape");
    }
    let taken = take_shape(&mut alone, false, shapes)?;
    let conditional = taken.outcomes.into_iter().next().flatten();
    Ok(conditional.filter(|_| !has_constant).or(taken.base))
}

/// Report what is not drawn of a `shape` field.
fn check_field_channel(channel: &Map<String, Value>, strict: bool) -> Result<(), String> {
    if strict {
        super::check_object(
            channel,
            &["field", "type", "scale", "legend", "title"],
            "encoding.shape",
        )?;
    }
    for key in ["sort", "timeUnit", "bin", "aggregate"] {
        let value = channel.get(key);
        // `sort: null` is an order too: that of the data.
        let is_unset =
            |value: &Value| key != "sort" && matches!(value, Value::Null | Value::Bool(false));
        if value.is_some_and(|value| !is_unset(value)) {
            return Err(format!("encoding.shape.{key} is not supported yet"));
        }
    }
    match channel.get("type") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if SHAPE_TYPES.contains(&kind.as_str()) => {}
        Some(Value::String(_)) => {
            return Err(
                "encoding.shape.type other than nominal or ordinal is not supported yet".into(),
            );
        }
        Some(_) => return Err("encoding.shape.type must be a string".into()),
    }
    match channel.get("scale") {
        None | Some(Value::Null) => {}
        Some(Value::Object(scale)) => {
            for (key, value) in scale {
                let is_known = match key.as_str() {
                    "domain" | "range" => true,
                    "type" => value.is_null() || value == "ordinal",
                    _ => false,
                };
                if !is_known {
                    return Err(format!(
                        "encoding.shape.scale.{} is not supported yet",
                        crate::temporal::bounded_error_fragment(key)
                    ));
                }
            }
        }
        Some(_) => return Err("encoding.shape.scale must be an object or null".into()),
    }
    if let Some(legend) = channel.get("legend") {
        super::legend::parse_legend(legend, "encoding.shape.legend")?;
    }
    Ok(())
}

impl ShapeDefinition {
    /// Whether the points differ in more than what the mark and a constant say.
    pub(super) fn varies(&self) -> bool {
        !matches!(self.source, ShapeSource::Nothing) || !self.outcomes.is_empty()
    }

    /// The symbol of a record, when it is not `base`.
    pub(super) fn of(
        &self,
        record: &Map<String, Value>,
        shapes: &Shapes,
    ) -> Result<Option<DatasetPointStyle>, String> {
        let met = self
            .met
            .as_deref()
            .and_then(|met| record.get(met)?.as_u64());
        let met = met.and_then(|met| self.outcomes.get(usize::try_from(met).ok()?));
        if let Some(outcome) = met {
            return Ok(outcome.clone());
        }
        let ShapeSource::Field { name, is_unscaled } = &self.source else {
            return Ok(None);
        };
        if *is_unscaled {
            return match record.get(name) {
                None | Some(Value::Null) => Ok(Some(DatasetPointStyle::Circle)),
                Some(value) => shapes
                    .read(value, "the value of encoding.shape.field")
                    .map(Some),
            };
        }
        let label = super::field_category(record, Some(name));
        let scale = shapes.scale.as_ref();
        Ok(Some(scale.map_or(DatasetPointStyle::Circle, |scale| {
            scale.symbol(&label)
        })))
    }
}
