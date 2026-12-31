//! Vega-Lite `encoding.<x|y>.axis` on position channels, with the axis titles.
//!
//! The axes are taken out of the channels before any mark is parsed and applied to the
//! parsed chart, so every mark and every view of a composition takes the same properties.
//! Layers that share an axis merge its properties one by one: the first layer that sets one
//! wins (Vega-Lite's `mergeAxisComponents`).
//!
//! Properties that are not supported yet are rejected rather than silently ignored:
//! signals, and the ones that [`SUPPORTED_KEYS`] and [`WITHOUT_EFFECT`] do not name.

use super::axis_condition as condition;
use super::axis_config::{AxisConfig, GRID_OFFSET, LABEL_SIDE, ScaleClass};
use super::axis_defaults::{self, BLACK, LINE_COLOR};
use super::axis_titles::AxisTitles;
use super::timeunit::{ColorTimeKeys, TimeUnit};
use crate::d3format::NumberFormat;
use crate::d3time::{TimeFormat, VegaTimeFormat};
use crate::ir::{
    AxisSpec, AxisTickFormat, AxisTitleAlign, ChartSpec, Color, ScaleKind, TextBaseline,
    VegaAxisValue, VegaLabelExpr, VegaLabelFlush, VegaLabelOverlap, VegaLabelText, VegaLabelValue,
    VegaTextAlign, VegaTickRule, VegaTimeNice,
};
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// Axis properties accepted on a position channel, besides `title`.
const SUPPORTED_KEYS: &[&str] = &[
    "bandPosition",
    "domain",
    "domainColor",
    "domainDash",
    "domainOpacity",
    "domainWidth",
    "format",
    "formatType",
    "grid",
    "gridColor",
    "gridDash",
    "gridOpacity",
    "gridWidth",
    "labelAlign",
    "labelAngle",
    "labelBaseline",
    "labelBound",
    "labelColor",
    "labelFlush",
    "labelFlushOffset",
    "labelFont",
    "labelFontSize",
    "labelFontStyle",
    "labelFontWeight",
    "labelLimit",
    "labelOffset",
    "labelOpacity",
    "labelOverlap",
    "labelPadding",
    "labelSeparation",
    "labels",
    "maxExtent",
    "minExtent",
    "offset",
    "orient",
    "position",
    "tickBand",
    "tickColor",
    "tickCount",
    "tickDash",
    "tickMinStep",
    "tickOffset",
    "tickOpacity",
    "tickSize",
    "tickWidth",
    "ticks",
    "titleAlign",
    "titleAnchor",
    "titleAngle",
    "titleBaseline",
    "titleColor",
    "titleFont",
    "titleFontSize",
    "titleFontStyle",
    "titleFontWeight",
    "titleLimit",
    "titleOpacity",
    "titlePadding",
    "titleX",
    "titleY",
    "values",
    "zindex",
];

/// Properties that change nothing in a static image.
const WITHOUT_EFFECT: &[&str] = &["aria", "description"];

/// The key under which `axis: null` is kept, like the `disable` of Vega-Lite's axis
/// component. An `axis` object holds `false` there.
const DISABLE: &str = "disable";

const LABEL_EXPRESSION: &str = "labelExpr";

/// How many numbers or dates of the data a `labelExpr` is tried on.
const EXPRESSION_SAMPLES: usize = 50;

/// The key of a title from `config`. That of a channel is not among its properties.
const TITLE: &str = "title";

/// Axis properties that `config` cannot set.
const CHANNEL_KEYS: &[&str] = &["format", "formatType", "values"];

/// The most ticks a `tickCount` or `values` may ask for.
const MAX_TICKS: usize = 1_000;

/// The axis of one channel as the spec sets it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ChannelAxis {
    /// Two layers want this axis on different sides, so each of them keeps its own.
    apart: bool,
    /// The view has no such channel, or one without a scale.
    absent: bool,
    /// The declared type of the channel.
    kind: Option<String>,
    /// The time unit of the channel.
    unit: Option<TimeUnit>,
    /// The members of `axis` that are set, without its title and `labelExpr`.
    properties: Map<String, Value>,
    expression: Option<VegaLabelExpr>,
    /// How much the tests of properties that depend on the tick may cost for one tick.
    rule_work: u64,
    /// The different `orient`s of the layers that show the axis, in their order.
    orients: Vec<Option<String>>,
    /// Whether all layers have a time unit for which Vega chooses the number of ticks, once
    /// there is a layer.
    ten_ticks: Option<bool>,
    /// Whether the first layer, once there is one, and whether any shows the percents of
    /// `stack: "normalize"`.
    is_share: Option<bool>,
    has_share: bool,
    /// What the categories stand for that are no strings in the data, if the labels need it:
    /// where that is not what the whole spec says, and what that says.
    own_values: Arc<BTreeMap<String, VegaLabelValue>>,
    values: Vec<Arc<BTreeMap<String, VegaLabelValue>>>,
}

/// The x / y axes of a unit spec, or those that the layers of a view share.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct PositionAxes {
    titles: AxisTitles,
    x: ChannelAxis,
    y: ChannelAxis,
    /// What the axes look like where no view says it.
    config: AxisConfig,
}

impl PositionAxes {
    /// Take the axes and their titles out of a unit spec whose aggregates are still in
    /// place, so that no mark has to handle them itself.
    pub(in crate::frontend) fn take(
        value: &mut Value,
        data: Option<&Value>,
        keys: &ColorTimeKeys,
        strict: bool,
    ) -> Result<Self, String> {
        let titles = AxisTitles::take(value, keys, strict)?;
        let [x_share, y_share] = axis_defaults::share_axes(value);
        let Some(top) = value.as_object_mut() else {
            return Ok(Self::default());
        };
        let mut encoding = top.remove("encoding");
        let records = data
            .or_else(|| top.get("data"))
            .and_then(|data| data.get("values")?.as_array());
        let mut axis = |channel: &str| {
            let definition = encoding
                .as_mut()
                .and_then(|encoding| encoding.get_mut(channel)?.as_object_mut());
            ChannelAxis::take(
                definition,
                channel,
                records.map(Vec::as_slice),
                keys,
                strict,
            )
        };
        // A secondary channel shares the axis of its main one.
        axis("x2")?;
        axis("y2")?;
        let axes = Self {
            titles,
            x: axis("x")?.with_share(x_share),
            y: axis("y")?.with_share(y_share),
            config: keys.axes.clone(),
        };
        if let Some(encoding) = encoding {
            top.insert("encoding".to_owned(), encoding);
        }
        Ok(axes)
    }

    /// The axes that this view and a later layer share.
    pub(in crate::frontend) fn merge(self, other: Self) -> Self {
        Self {
            titles: self.titles.merge(other.titles),
            x: self.x.merge(other.x),
            y: self.y.merge(other.y),
            // All views have the same, or none if they have no axes.
            config: if self.config.is_empty() {
                other.config
            } else {
                self.config
            },
        }
    }

    /// Whether layers want the `(x, y)` axis on different sides. Vega-Lite does not share
    /// such an axis, whatever `resolve` says.
    pub(in crate::frontend) fn are_apart(&self) -> (bool, bool) {
        (self.x.apart, self.y.apart)
    }

    /// These axes without the ones not asked for.
    pub(in crate::frontend) fn only(self, x: bool, y: bool) -> Self {
        let keep = |axis: ChannelAxis, keep: bool| if keep { axis } else { Default::default() };
        Self {
            titles: self.titles.only(x, y),
            x: keep(self.x, x),
            y: keep(self.y, y),
            config: self.config,
        }
    }

    /// Set the axes of the unit view that they were taken from.
    pub(in crate::frontend) fn apply(&self, spec: &mut ChartSpec) -> Result<(), String> {
        for (axis, own) in [(&mut spec.x_axis, &self.x), (&mut spec.y_axis, &self.y)] {
            if own.absent {
                axis.ticks.vega_look_mut().absent = true;
            }
        }
        self.apply_shared(spec, true, true)
    }

    /// Set the axes that a view of a layer shares with the other ones.
    pub(in crate::frontend) fn apply_shared(
        &self,
        spec: &mut ChartSpec,
        x: bool,
        y: bool,
    ) -> Result<(), String> {
        if !axis_defaults::is_cartesian(&spec.kind) {
            return Ok(());
        }
        let continuous = axis_defaults::continuous_axes(spec);
        for (channel, shared, continuous) in [("x", x, continuous.0), ("y", y, continuous.1)] {
            if !shared {
                continue;
            }
            let (own, axis) = if channel == "x" {
                (&self.x, &spec.x_axis)
            } else {
                (&self.y, &spec.y_axis)
            };
            let set = own.with_defaults(&self.config, axis, channel, continuous, false);
            // A layer can move the axis to its other side, which takes other defaults.
            let moved = (self.config.has_sides(channel) && !own.properties.contains_key("orient"))
                .then(|| own.with_defaults(&self.config, axis, channel, continuous, true));
            let axis = if channel == "x" {
                &mut spec.x_axis
            } else {
                &mut spec.y_axis
            };
            // What the config says about another side must not stay.
            let plain = (!self.config.is_empty()).then(|| {
                let Some(plain) = axis.ticks.vega_look_mut().plain.take() else {
                    return Box::new(axis.clone());
                };
                axis.title.clone_from(&plain.title);
                axis.restyle((*plain).clone());
                plain
            });
            let axis = if channel == "x" {
                self.titles.apply_x(spec, set.properties.get(TITLE));
                &mut spec.x_axis
            } else {
                self.titles.apply_y(spec, set.properties.get(TITLE));
                &mut spec.y_axis
            };
            let other_side = match moved {
                None => None,
                Some(moved) => {
                    let mut other = Box::new(axis.clone());
                    moved.apply(&mut other, channel, continuous)?;
                    Some(other)
                }
            };
            set.apply(axis, channel, continuous)?;
            if set.properties.is_empty() {
                continue;
            }
            let look = axis.ticks.vega_look_mut();
            look.plain = plain;
            look.other_side = other_side;
            look.grid_set |= own.properties.contains_key("grid");
            if !own.properties.contains_key("orient") {
                look.default_opposite = look.opposite.take() == Some(true);
            }
        }
        Ok(())
    }
}

/// What a property of an axis is read from.
pub(super) struct Reader<'a> {
    pub(super) properties: &'a Map<String, Value>,
    pub(super) path: String,
}

impl Reader<'_> {
    pub(super) fn error<T>(&self, key: &str, expected: &str) -> Result<T, String> {
        Err(match self.properties.get(key) {
            // Vega-Lite's conditional values are objects.
            Some(Value::Object(_)) => format!(
                "{}.{key} with a condition or a signal is not supported yet",
                self.path
            ),
            _ => format!("{}.{key} must be {expected}", self.path),
        })
    }

    pub(super) fn read<'v, T>(
        &'v self,
        key: &str,
        expected: &str,
        parse: impl FnOnce(&'v Value) -> Option<T>,
    ) -> Result<Option<T>, String> {
        match self.properties.get(key) {
            None => Ok(None),
            Some(value) => match parse(value) {
                Some(parsed) => Ok(Some(parsed)),
                None => self.error(key, expected),
            },
        }
    }

    pub(super) fn boolean(&self, key: &str) -> Result<Option<bool>, String> {
        self.read(key, "a boolean", Value::as_bool)
    }

    pub(super) fn number(&self, key: &str) -> Result<Option<f64>, String> {
        self.read(key, "a number", finite)
    }

    pub(super) fn length(&self, key: &str) -> Result<Option<f64>, String> {
        self.read(key, "a number that is not negative", |value| {
            finite(value).filter(|length| *length >= 0.0)
        })
    }

    pub(super) fn color(&self, key: &str) -> Result<Option<Color>, String> {
        self.read(key, "a color", |value| {
            crate::color::parse_color(value.as_str()?)
        })
    }

    /// The color of a part of the axis with its opacity. `None` if neither is set.
    pub(super) fn paint(&self, part: &str, default: Color) -> Result<Option<Color>, String> {
        let color = self.color(&format!("{part}Color"))?;
        let opacity = self.opacity(part)?;
        if color.is_none() && opacity.is_none() {
            return Ok(None);
        }
        let color = color.unwrap_or(default);
        Ok(Some(color.faded(opacity.unwrap_or(1.0))))
    }

    pub(super) fn opacity(&self, part: &str) -> Result<Option<f64>, String> {
        self.read(&format!("{part}Opacity"), "a number from 0 to 1", |value| {
            finite(value).filter(|opacity| (0.0..=1.0).contains(opacity))
        })
    }

    pub(super) fn dash(&self, key: &str) -> Result<Option<Vec<f64>>, String> {
        let limit = crate::guard::MAX_BORDER_DASH_ELEMENTS;
        self.read(
            key,
            &format!("at most {limit} numbers that are not negative"),
            |value| {
                let dash = value.as_array().filter(|dash| dash.len() <= limit)?;
                dash.iter()
                    .map(|length| finite(length).filter(|length| *length >= 0.0))
                    .collect()
            },
        )
    }

    pub(super) fn text(&self, key: &str) -> Result<Option<String>, String> {
        self.read(key, "a string", |value| value.as_str().map(str::to_owned))
    }

    pub(super) fn weight(&self, key: &str) -> Result<Option<String>, String> {
        let path = format!("{}.{key}", self.path);
        super::view::font_weight(self.properties.get(key), &path)
    }

    pub(super) fn font_size(&self, key: &str) -> Result<Option<f64>, String> {
        self.read(key, "a positive number", |value| {
            finite(value).filter(|size| *size > 0.0)
        })
    }

    pub(super) fn align(&self, key: &str) -> Result<Option<VegaTextAlign>, String> {
        self.read(key, "left, center or right", |value| {
            Some(match value.as_str()? {
                "left" => VegaTextAlign::Left,
                "center" => VegaTextAlign::Center,
                "right" => VegaTextAlign::Right,
                _ => return None,
            })
        })
    }

    pub(super) fn baseline(&self, key: &str) -> Result<Option<TextBaseline>, String> {
        self.read(key, "alphabetic, top, middle or bottom", |value| {
            Some(match value.as_str()? {
                "alphabetic" => TextBaseline::Alphabetic,
                "top" => TextBaseline::Top,
                "middle" => TextBaseline::Middle,
                "bottom" => TextBaseline::Bottom,
                _ => return None,
            })
        })
    }
}

type Interval = (crate::ir::TimeUnit, i32);

/// The number of ticks or the interval between them that a time interval stands for.
fn parse_interval(interval: &Value) -> Option<(Option<f64>, Option<Interval>)> {
    if !interval.is_string() && !interval.is_object() {
        return None;
    }
    match super::scale::parse_time_nice(interval)? {
        VegaTimeNice::Every { unit, step } => Some((None, Some((unit, step)))),
        // Vega does not know every name that Vega-Lite allows.
        VegaTimeNice::Count(count) => Some((Some(count), None)),
        VegaTimeNice::Off => None,
    }
}

/// The values that the labels of a channel can stand for.
#[derive(Default)]
struct LabelValues {
    /// The categories of the view that are strings.
    names: Vec<String>,
    /// Its other ones with their label.
    others: Vec<(VegaLabelValue, String)>,
    /// These by label, without those that `shared` has.
    own: BTreeMap<String, VegaLabelValue>,
    /// What all views show, by label.
    shared: Vec<Arc<BTreeMap<String, VegaLabelValue>>>,
}

impl LabelValues {
    fn shared_value(&self, label: &str) -> Option<VegaLabelValue> {
        self.shared
            .iter()
            .find_map(|values| values.get(label))
            .copied()
    }

    /// The values to try an expression on. The ticks of numbers and dates stand elsewhere,
    /// so that some of them are enough.
    fn samples(&self, kind: Option<&str>) -> &[(VegaLabelValue, String)] {
        let most = match kind {
            Some("quantitative" | "temporal") => EXPRESSION_SAMPLES,
            _ => usize::MAX,
        };
        &self.others[..self.others.len().min(most)]
    }
}

fn label_values(
    field: Option<&str>,
    kind: Option<&str>,
    unit: Option<&TimeUnit>,
    records: Option<&[Value]>,
    keys: &ColorTimeKeys,
) -> LabelValues {
    let mut values = LabelValues::default();
    if let Some(dates) = unit
        .filter(|_| kind != Some("temporal"))
        .and_then(|unit| keys.label_dates(unit))
    {
        let dates: BTreeMap<_, _> = dates
            .iter()
            .map(|(label, millis)| (label.clone(), VegaLabelValue::Date(*millis)))
            .collect();
        let others = dates.iter();
        values.others = others
            .map(|(label, value)| (*value, label.clone()))
            .collect();
        values.own = dates;
        return values;
    }
    // It holds no numbers of continuous scales.
    if kind != Some("quantitative") {
        values.shared = keys.categories.of(kind, field);
    }
    let mut seen = HashSet::new();
    for record in records.unwrap_or_default() {
        let Some(value) = field.and_then(|field| record.get(field)) else {
            continue;
        };
        let label = super::category_value(value);
        if !seen.insert(label.clone()) {
            continue;
        }
        // Missing values have become names by now.
        let typed = label_value(value, kind).or_else(|| {
            let known = values.shared_value(&label);
            known.filter(|known| matches!(known, VegaLabelValue::Null | VegaLabelValue::Undefined))
        });
        let Some(typed) = typed else {
            if value.is_string() {
                values.names.push(label);
            }
            continue;
        };
        if values.shared_value(&label) != Some(typed) {
            values.own.insert(label.clone(), typed);
        }
        values.others.push((typed, label));
    }
    // The result of an aggregate, for instance.
    if values.names.is_empty() && values.others.is_empty() {
        let one = (VegaLabelValue::Number(1.0), "1".to_owned());
        values.others.push(one);
    }
    values
}

/// What `value` stands for on an axis, unless it is a string there.
fn label_value(value: &Value, kind: Option<&str>) -> Option<VegaLabelValue> {
    Some(match value {
        _ if kind == Some("temporal") => {
            VegaLabelValue::Date(crate::temporal::vega_millis("label", value).ok()?)
        }
        Value::Null => VegaLabelValue::Null,
        Value::Bool(value) => VegaLabelValue::Bool(*value),
        Value::Number(number) => VegaLabelValue::Number(number.as_f64()?),
        _ => return None,
    })
}

/// Categories that are no strings, by label.
type Categories = BTreeMap<String, VegaLabelValue>;

/// What the categories of a whole spec stand for that are no strings. The same text can be a
/// string in one field and a number in another, and a number a date on one axis only.
#[derive(Clone, Debug, Default)]
pub(super) struct CategoryValues {
    dates: Arc<Categories>,
    others: Arc<Categories>,
    /// The ones that are no dates by field, if there are several fields.
    fields: BTreeMap<String, Arc<Categories>>,
}

impl CategoryValues {
    /// Where to look for the categories of an axis, one after the other.
    fn of(&self, kind: Option<&str>, field: Option<&str>) -> Vec<Arc<Categories>> {
        if kind == Some("temporal") {
            return vec![self.dates.clone()];
        }
        let own = field.and_then(|field| self.fields.get(field));
        own.into_iter().chain([&self.others]).cloned().collect()
    }
}

/// The categories of the position channels of a whole spec that are no strings, by label, if
/// the labels of an axis may need them. Labels that are strings somewhere stay strings,
/// unless the field or the view itself knows better.
pub(super) fn category_values(spec: &Value, keys: &ColorTimeKeys) -> CategoryValues {
    let mut sources = CategorySources {
        needed: keys.axes.has_conditions(),
        ..CategorySources::default()
    };
    sources.visit(spec, keys);
    if !sources.needed {
        return CategoryValues::default();
    }
    let mut dates = Categories::new();
    let mut others = Categories::new();
    let mut names = HashSet::new();
    let mut fields = BTreeMap::new();
    let several = sources.fields.len() > 1;
    for (field, source) in sources.fields {
        let mut own = Categories::new();
        let mut own_names = HashSet::new();
        let mut absent = false;
        let mut read = |value: &'_ Value, kind: Option<&str>| match label_value(value, kind) {
            Some(typed @ VegaLabelValue::Date(_)) => {
                dates.insert(super::category_value(value), typed);
            }
            Some(typed) => {
                own.insert(super::category_value(value), typed);
            }
            None => {
                if let Value::String(name) = value
                    && !own_names.contains(name.as_str())
                {
                    own_names.insert(name.clone());
                }
            }
        };
        for records in &sources.tables {
            for record in *records {
                match record.get(field) {
                    Some(value) => source.kinds.iter().for_each(|kind| read(value, *kind)),
                    None => absent = true,
                }
            }
        }
        for (domain, kind) in source.domains {
            domain.iter().for_each(|value| read(value, kind));
        }
        if absent {
            own.insert("undefined".to_owned(), VegaLabelValue::Undefined);
        }
        own.retain(|label, _| !own_names.contains(label));
        if several {
            others.extend(own.iter().map(|(label, value)| (label.clone(), *value)));
            fields.insert(field.to_owned(), Arc::new(own));
            names.extend(own_names);
        } else {
            others = own;
        }
    }
    others.retain(|label, _| !names.contains(label));
    CategoryValues {
        dates: Arc::new(dates),
        others: Arc::new(others),
        fields,
    }
}

/// Where the categories of a spec come from.
#[derive(Default)]
struct CategorySources<'a> {
    needed: bool,
    /// The fields of position channels. The one without a name stands for channels that
    /// have none.
    fields: BTreeMap<&'a str, CategorySource<'a>>,
    tables: Vec<&'a [Value]>,
}

/// The channels of a field: their types, and the domains of their scales.
#[derive(Default)]
struct CategorySource<'a> {
    kinds: BTreeSet<Option<&'a str>>,
    domains: Vec<(&'a [Value], Option<&'a str>)>,
}

impl<'a> CategorySources<'a> {
    fn visit(&mut self, spec: &'a Value, keys: &ColorTimeKeys) {
        let Some(object) = spec.as_object() else {
            return;
        };
        let records = object.get("data").and_then(|data| data.get("values"));
        let records = records.and_then(Value::as_array).map(Vec::as_slice);
        self.tables.extend(records);
        for channel in ["x", "y"] {
            let Some(channel) = object
                .get("encoding")
                .and_then(|encoding| encoding.get(channel))
            else {
                continue;
            };
            let kind = channel.get("type").and_then(Value::as_str);
            let field = channel.get("field").and_then(Value::as_str);
            self.needed |= channel.get("axis").is_some_and(|axis| {
                [LABEL_EXPRESSION, "format", "formatType"]
                    .iter()
                    .any(|key| axis.get(*key).is_some())
                    || axis.as_object().is_some_and(condition::any)
            });
            if kind == Some("quantitative") {
                continue;
            }
            self.needed |=
                kind == Some("temporal") && field.is_some_and(|field| keys.unit(field).is_some());
            let source = self.fields.entry(field.unwrap_or_default()).or_default();
            source.kinds.insert(kind);
            let domain = channel.get("scale").and_then(|scale| scale.get("domain"));
            let domain = domain.and_then(Value::as_array).map(Vec::as_slice);
            source.domains.extend(domain.map(|domain| (domain, kind)));
        }
        for (key, child) in object {
            match (key.as_str(), child) {
                ("layer" | "concat" | "hconcat" | "vconcat", Value::Array(views)) => {
                    views.iter().for_each(|view| self.visit(view, keys));
                }
                ("spec", view) => self.visit(view, keys),
                _ => {}
            }
        }
    }
}

fn finite(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite())
}

/// Set `slot` to a property that the spec has.
fn set<T>(slot: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *slot = value;
    }
}

/// [`set`] for a slot whose `None` is the default.
fn set_some<T>(slot: &mut Option<T>, value: Option<T>) {
    if value.is_some() {
        *slot = value;
    }
}

impl ChannelAxis {
    fn take(
        definition: Option<&mut Map<String, Value>>,
        channel: &str,
        records: Option<&[Value]>,
        keys: &ColorTimeKeys,
        strict: bool,
    ) -> Result<Self, String> {
        let Some(definition) = definition else {
            return Ok(Self {
                absent: true,
                ..Self::default()
            });
        };
        let field = definition.get("field").and_then(Value::as_str);
        let unit = field.and_then(|field| keys.unit(field)).cloned();
        let field = field.map(str::to_owned);
        let kind = definition
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let mut properties = Map::new();
        let mut expression = None;
        match definition.remove("axis") {
            None => {}
            Some(Value::Null) => {
                properties.insert(DISABLE.into(), Value::Bool(true));
            }
            Some(Value::Object(axis)) => {
                properties = axis;
                properties.retain(|key, value| key != "title" && !value.is_null());
                expression = properties.remove(LABEL_EXPRESSION);
                if let Some(key) = properties.keys().find(|key| {
                    !SUPPORTED_KEYS.contains(&key.as_str())
                        && !WITHOUT_EFFECT.contains(&key.as_str())
                }) {
                    return Err(format!(
                        "encoding.{channel}.axis.{} is not supported yet",
                        bounded_error_fragment(key)
                    ));
                }
                properties.insert(DISABLE.into(), Value::Bool(false));
            }
            Some(_) => return Err(format!("encoding.{channel}.axis must be an object or null")),
        }
        let disabled = properties.get(DISABLE) == Some(&Value::Bool(true));
        let defaults = || {
            let members = keys
                .axes
                .conditional(channel, kind.as_deref(), unit.is_some());
            members.filter(|_| !disabled)
        };
        let depends = condition::any(&properties) || defaults().next().is_some();
        let values = if expression.is_some()
            || depends
            || (unit.is_some() && kind.as_deref() == Some("temporal"))
            || ["format", "formatType"]
                .iter()
                .any(|key| properties.contains_key(*key))
        {
            label_values(
                field.as_deref(),
                kind.as_deref(),
                unit.as_ref(),
                records,
                keys,
            )
        } else {
            // The labels of another layer can show its categories.
            LabelValues {
                shared: keys.categories.of(kind.as_deref(), field.as_deref()),
                ..LabelValues::default()
            }
        };
        let expression = match expression {
            None => None,
            Some(Value::String(source)) => Some(
                super::label_text::parse_expression(
                    &source,
                    values.samples(kind.as_deref()),
                    &values.names,
                    &keys.test_meter,
                )
                .map_err(|error| format!("encoding.{channel}.axis.labelExpr: {error}"))?,
            ),
            Some(_) => {
                return Err(format!(
                    "encoding.{channel}.axis.labelExpr must be a string"
                ));
            }
        };
        let mut rule_work = 0;
        if depends {
            let samples = values.samples(kind.as_deref());
            let path = format!("encoding.{channel}.axis");
            rule_work = super::label_text::try_tests(
                condition::tests(&properties, &path, None),
                samples,
                &values.names,
                strict,
                &keys.test_meter,
            )?;
            // Which of these apply is only known with the scale and the other layers.
            for (name, member) in defaults() {
                rule_work += super::label_text::try_tests(
                    condition::tests(member, &format!("config.{name}"), Some(&properties)),
                    samples,
                    &values.names,
                    false,
                    &keys.test_meter,
                )?;
            }
        }
        let orients = if disabled {
            Vec::new()
        } else {
            let orient = properties.get("orient").and_then(Value::as_str);
            vec![orient.map(str::to_owned)]
        };
        Ok(Self {
            is_share: None,
            has_share: false,
            orients,
            // A constant `value` is a position in pixels and has no scale.
            absent: definition.get("scale").is_some_and(Value::is_null)
                || !["field", "aggregate", "datum"]
                    .iter()
                    .any(|key| definition.get(*key).is_some_and(|value| !value.is_null())),
            kind,
            ten_ticks: Some(unit.as_ref().is_some_and(TimeUnit::has_ten_ticks)),
            unit,
            properties,
            expression,
            rule_work,
            own_values: Arc::new(values.own),
            values: values.shared,
            apart: false,
        })
    }

    fn with_share(self, is_share: bool) -> Self {
        Self {
            is_share: Some(is_share),
            has_share: is_share,
            ..self
        }
    }

    fn merge(mut self, other: Self) -> Self {
        if self.absent {
            return other;
        }
        if other.absent {
            return self;
        }
        self.is_share = self.is_share.or(other.is_share);
        self.has_share |= other.has_share;
        let sides = (
            self.properties.get("orient"),
            other.properties.get("orient"),
        );
        self.apart |=
            other.apart || matches!(sides, (Some(first), Some(second)) if first != second);
        self.kind = self.kind.or(other.kind);
        self.unit = self.unit.or(other.unit);
        self.expression = self.expression.or(other.expression);
        // The merged axis can take conditions of both.
        self.rule_work = self.rule_work.saturating_add(other.rule_work);
        self.ten_ticks = match (self.ten_ticks, other.ten_ticks) {
            (Some(first), Some(second)) => Some(first && second),
            (first, second) => first.or(second),
        };
        // The fields of the other layers come after those of the first one, and before the
        // whole spec.
        if self.values.is_empty() {
            self.values = other.values;
        } else {
            for values in other.values {
                if !self.values.iter().any(|known| Arc::ptr_eq(known, &values)) {
                    self.values.insert(self.values.len() - 1, values);
                }
            }
        }
        if self.own_values.is_empty() {
            self.own_values = other.own_values;
        } else if !other.own_values.is_empty() {
            let values = Arc::make_mut(&mut self.own_values);
            for (label, value) in &*other.own_values {
                values.entry(label.clone()).or_insert(*value);
            }
        }
        for orient in other.orients {
            if !self.orients.contains(&orient) {
                self.orients.push(orient);
            }
        }
        for (key, value) in other.properties {
            self.properties.entry(key).or_insert(value);
        }
        self
    }

    /// The properties of `config.<member>`, which are read once here to report errors under
    /// their own name.
    pub(super) fn check_config(
        mut properties: Map<String, Value>,
        member: &str,
        strict: bool,
    ) -> Result<Map<String, Value>, String> {
        let known = |key: &str| {
            key == DISABLE
                || key == TITLE
                || (SUPPORTED_KEYS.contains(&key) && !CHANNEL_KEYS.contains(&key))
        };
        if strict
            && let Some(key) = properties
                .keys()
                .find(|key| !known(key) && !WITHOUT_EFFECT.contains(&key.as_str()))
        {
            return Err(format!(
                "unknown key: config.{member}.{}",
                bounded_error_fragment(key)
            ));
        }
        properties.retain(|key, value| known(key) && (key == TITLE || !value.is_null()));
        if properties
            .get(TITLE)
            .is_some_and(|title| !title.is_null() && !title.is_string())
        {
            return Err(format!("config.{member}.title must be a string or null"));
        }
        // `orient` names the sides of one of the axes.
        let vertical = member.starts_with("axisY")
            || matches!(
                properties.get("orient").and_then(Value::as_str),
                Some("left" | "right")
            ) && !member.starts_with("axisX");
        let channel = if vertical { "y" } else { "x" };
        // Only time scales take an interval, see `with_defaults`.
        let interval = properties
            .get("tickCount")
            .filter(|count| !count.is_number())
            .cloned();
        if let Some(interval) = &interval {
            if parse_interval(interval).is_none() {
                return Err(format!(
                    "config.{member}.tickCount must be a number or a time interval"
                ));
            }
            properties.remove("tickCount");
        }
        let mut axis = Self {
            properties,
            ..Self::default()
        };
        let path = format!("config.{member}");
        condition::check_tests(&axis.properties, &path, strict)?;
        axis.apply_as(&mut super::plain_axis_spec(), channel, true, path)?;
        if let Some(interval) = interval {
            axis.properties.insert("tickCount".to_owned(), interval);
        }
        Ok(axis.properties)
    }

    /// This axis with what `config` says about the properties it does not set. `moved` is
    /// whether a layer moves it to its other side.
    fn with_defaults(
        &self,
        config: &AxisConfig,
        axis: &AxisSpec,
        channel: &str,
        continuous: bool,
        moved: bool,
    ) -> Self {
        let mut own = self.clone();
        if own.absent || config.is_empty() {
            return own;
        }
        let kind = self.kind.as_deref();
        let scale = if axis.time.is_some() || kind == Some("temporal") {
            ScaleClass::Temporal
        } else if continuous || kind == Some("quantitative") {
            ScaleClass::Quantitative
        } else if axis_defaults::is_point_scale(axis) {
            ScaleClass::Point
        } else {
            ScaleClass::Band
        };
        let defaults = config.defaults(channel, scale, &self.properties, &self.orients, moved);
        for (key, value) in defaults {
            // Only the ticks of numbers can be counted, see `apply_ticks`.
            let applies = match key.as_str() {
                "tickCount" => {
                    !self.is_drawn_as_categories(continuous)
                        && axis.scale_kind != ScaleKind::Logarithmic
                        && (value.is_number() || axis.time.is_some())
                }
                "tickMinStep" => continuous,
                _ => true,
            };
            if applies {
                own.properties.entry(key).or_insert(value);
            }
        }
        if continuous
            && axis.time.is_none()
            && self.is_quantitative()
            && !own.properties.contains_key("format")
            && own.properties.get("formatType").and_then(Value::as_str) != Some("time")
            && let Some(format) = config.number_format(self.is_share == Some(true), self.has_share)
        {
            own.properties.insert("format".to_owned(), format.into());
        }
        own
    }

    /// Set the axis of a chart. Every property only depends on what the spec says, not on
    /// what the axis had, so that the merged axis of a layer can follow a view's own.
    fn apply(&self, axis: &mut AxisSpec, channel: &str, continuous: bool) -> Result<(), String> {
        self.apply_as(
            axis,
            channel,
            continuous,
            format!("encoding.{channel}.axis"),
        )
    }

    fn apply_as(
        &self,
        axis: &mut AxisSpec,
        channel: &str,
        continuous: bool,
        path: String,
    ) -> Result<(), String> {
        if self.properties.is_empty() && self.unit.is_none() && self.expression.is_none() {
            return Ok(());
        }
        let plain;
        let properties = if condition::any(&self.properties) {
            plain = condition::unconditional(&self.properties);
            &plain
        } else {
            &self.properties
        };
        let read = Reader { properties, path };
        let rules = condition::rules(&self.properties, &read)?;
        axis.ticks.vega_look_mut().disabled = read.boolean(DISABLE)?.unwrap_or(false);
        self.apply_lines(axis, &read)?;
        self.apply_ticks(axis, &read, continuous, rules)?;
        self.apply_labels(axis, &read)?;
        self.apply_title(axis, &read)?;
        self.apply_placement(axis, &read, channel)
    }

    /// The grid lines, the axis line and the look of the tick marks.
    fn apply_lines(&self, axis: &mut AxisSpec, read: &Reader<'_>) -> Result<(), String> {
        let grid = read.boolean("grid")?;
        set(&mut axis.grid.display, grid);
        let grid_default = crate::palette::vegalite_theme().grid_color;
        set_some(&mut axis.grid.color, read.paint("grid", grid_default)?);
        set(&mut axis.grid.line_width, read.length("gridWidth")?);
        set(&mut axis.grid.draw_ticks, read.boolean("ticks")?);
        set_some(&mut axis.grid.tick_color, read.paint("tick", LINE_COLOR)?);
        set_some(&mut axis.grid.tick_width, read.length("tickWidth")?);
        set(&mut axis.grid.tick_length, read.length("tickSize")?);
        // Tick marks do not take the width of the grid lines.
        axis.grid.tick_width.get_or_insert(1.0);
        set(&mut axis.border.display, read.boolean("domain")?);
        set_some(&mut axis.border.color, read.paint("domain", LINE_COLOR)?);
        set(&mut axis.border.width, read.length("domainWidth")?);
        set(&mut axis.border.dash, read.dash("domainDash")?);
        let look = axis.ticks.vega_look_mut();
        set(&mut look.grid_dash, read.dash("gridDash")?);
        set(&mut look.tick_dash, read.dash("tickDash")?);
        Ok(())
    }

    /// Which ticks there are, where they stand and how their numbers are written.
    fn apply_ticks(
        &self,
        axis: &mut AxisSpec,
        read: &Reader<'_>,
        continuous: bool,
        rules: Vec<VegaTickRule>,
    ) -> Result<(), String> {
        let path = &read.path;
        let temporal = axis.time.is_some() || axis.ticks.vega.is_some() && !self.is_quantitative();
        let linear = continuous && !temporal && axis.scale_kind == ScaleKind::Linear;
        let kind = read.text("formatType")?;
        if let Some(kind) = &kind
            && !matches!(kind.as_str(), "number" | "time")
        {
            return Err(format!(
                "{path}.formatType {} is not supported yet",
                bounded_error_fragment(kind)
            ));
        }
        let in_time = temporal
            || match kind.as_deref() {
                Some(kind) => kind == "time",
                None => self.unit.is_some() || self.kind.as_deref() == Some("temporal"),
            };
        let mut text = VegaLabelText {
            expr: self.expression.clone(),
            rules,
            ..VegaLabelText::default()
        };
        let mut format = None;
        if in_time {
            text.time = self.time_format(read, continuous, kind.is_some())?;
        } else {
            format = read.text("format")?;
            if format.is_some() && self.is_drawn_as_categories(continuous) {
                return Err(self.no_scale(&format!("{path}.format")));
            }
            if format.is_some() && continuous && !(linear && self.is_quantitative()) {
                return Err(format!(
                    "{path}.format is only supported on linear and discrete scales yet"
                ));
            }
        }
        let whole = format.as_deref() == Some("d");
        if let Some(format) = format {
            let format =
                NumberFormat::parse(&format).map_err(|error| format!("{path}.format: {error}"))?;
            if continuous {
                axis.ticks.format = Some(AxisTickFormat {
                    d3: Some(format),
                    ..AxisTickFormat::default()
                });
            } else {
                text.number = Some(format);
            }
        }
        if text != VegaLabelText::default() {
            text.rule_work = self.rule_work;
            text.own_values = self.own_values.clone();
            text.values = self.values.clone();
            axis.ticks.vega_look_mut().labels.text = Some(Arc::new(text));
        }
        let (count, every) = match read.properties.get("tickCount") {
            Some(interval @ (Value::String(_) | Value::Object(_))) => {
                if !temporal {
                    return Err(format!(
                        "{path}.tickCount must be a number unless the scale is a time scale"
                    ));
                }
                parse_interval(interval).ok_or_else(|| {
                    format!("{path}.tickCount must be a number or a time interval")
                })?
            }
            _ => {
                let count = read.read("tickCount", "a number", |value| {
                    finite(value).filter(|count| *count >= 0.0)
                })?;
                (count, None)
            }
        };
        if count.is_some_and(|count| count > MAX_TICKS as f64) {
            return Err(format!("{path}.tickCount must be at most {MAX_TICKS}"));
        }
        let min_step = read
            .length("tickMinStep")?
            .or((whole && linear).then_some(1.0))
            .or_else(|| self.unit.as_ref().filter(|_| temporal)?.length());
        if self.is_drawn_as_categories(continuous) {
            for (key, set) in [
                ("tickCount", count.is_some()),
                ("tickMinStep", min_step.is_some()),
            ] {
                if set {
                    return Err(self.no_scale(&format!("{path}.{key}")));
                }
            }
        }
        if let Some(vega) = axis.ticks.vega.as_mut() {
            if count.is_some() && axis.scale_kind == ScaleKind::Logarithmic {
                return Err(format!(
                    "{path}.tickCount is not supported on a logarithmic scale yet"
                ));
            }
            if min_step.is_some() && !linear && !temporal {
                return Err(format!(
                    "{path}.tickMinStep is only supported on linear and time scales yet"
                ));
            }
            let ten = self.ten_ticks == Some(true) && temporal;
            // Another layer can take back what a time unit asked for.
            vega.count = count.or(ten.then_some(10.0));
            // Vega only knows the shortest distance between a number of ticks.
            let min_step = min_step.filter(
                |_| !matches!(read.properties.get("tickCount"), Some(count) if !count.is_number()),
            );
            set_some(&mut vega.every, every);
            set_some(&mut vega.min_step, min_step);
        }
        let values = self.values(read, continuous, temporal)?;
        let look = axis.ticks.vega_look_mut();
        set_some(&mut look.values, values);
        set(&mut look.band_position, read.number("bandPosition")?);
        let band = read.read("tickBand", "center or extent", |value| {
            Some(match value.as_str()? {
                "center" => false,
                "extent" => true,
                _ => return None,
            })
        })?;
        set_some(&mut look.tick_extent, band);
        set_some(&mut look.tick_count, count);
        set_some(&mut look.tick_offset, read.number("tickOffset")?);
        Ok(())
    }

    /// How the labels of dates are written. `None` keeps those that they have.
    fn time_format(
        &self,
        read: &Reader<'_>,
        continuous: bool,
        typed: bool,
    ) -> Result<Option<VegaTimeFormat>, String> {
        let path = format!("{}.format", read.path);
        let error = |error: String| format!("{path}: {error}");
        let one = |format: &str| Ok(Some(VegaTimeFormat::One(TimeFormat::parse(format)?)));
        match read.properties.get("format") {
            Some(Value::String(format)) => one(format).map_err(error),
            Some(Value::Object(formats)) => {
                if let Some((name, _)) = formats.iter().find(|(name, format)| {
                    !VegaTimeFormat::is_precision(name) || !format.is_string()
                }) {
                    return Err(format!(
                        "{path}.{} must be the format of a time unit",
                        bounded_error_fragment(name)
                    ));
                }
                VegaTimeFormat::multi(|name| formats.get(name)?.as_str())
                    .map(Some)
                    .map_err(error)
            }
            Some(_) => Err(format!("{path} must be a string or an object")),
            None => match &self.unit {
                // Bars draw dates as categories, too.
                Some(unit) if continuous || self.kind.as_deref() == Some("temporal") => {
                    one(&unit.specifier()).map_err(error)
                }
                // Their labels are written already.
                Some(_) => Ok(None),
                None if typed && self.kind.as_deref() != Some("temporal") => {
                    VegaTimeFormat::multi(|_| None).map(Some).map_err(error)
                }
                None => Ok(None),
            },
        }
    }

    fn is_quantitative(&self) -> bool {
        self.kind
            .as_deref()
            .is_none_or(|kind| kind == "quantitative")
    }

    /// Bars write some continuous channels as categories.
    fn is_drawn_as_categories(&self, continuous: bool) -> bool {
        !continuous && matches!(self.kind.as_deref(), Some("quantitative" | "temporal"))
    }

    fn no_scale(&self, path: &str) -> String {
        format!(
            "{path} is not supported yet on a {} channel that is drawn as categories",
            self.kind.as_deref().unwrap_or_default()
        )
    }

    fn values(
        &self,
        read: &Reader<'_>,
        continuous: bool,
        temporal: bool,
    ) -> Result<Option<Vec<VegaAxisValue>>, String> {
        let path = format!("{}.values", read.path);
        let Some(values) = read.read("values", "an array", Value::as_array)? else {
            return Ok(None);
        };
        if values.len() > MAX_TICKS {
            return Err(format!("{path} must have at most {MAX_TICKS} entries"));
        }
        if self.is_drawn_as_categories(continuous) {
            return Err(self.no_scale(&path));
        }
        let value = |value: &Value| {
            Ok(match value {
                Value::Object(date) if temporal => {
                    VegaAxisValue::Number(super::transform::date_time(date)?)
                }
                Value::Object(_) => {
                    return Err("dates are only supported on temporal axes yet".to_owned());
                }
                value if temporal => {
                    VegaAxisValue::Number(crate::temporal::vega_millis("values", value)? as f64)
                }
                value if continuous => VegaAxisValue::Number(
                    finite(value).ok_or("the values of a quantitative axis must be numbers")?,
                ),
                value => VegaAxisValue::Category(super::category_value(value)),
            })
        };
        values
            .iter()
            .map(value)
            .collect::<Result<_, String>>()
            .map(Some)
            .map_err(|error| format!("{path}: {error}"))
    }

    fn apply_labels(&self, axis: &mut AxisSpec, read: &Reader<'_>) -> Result<(), String> {
        let ticks = &mut axis.ticks;
        if let Some(labels) = read.boolean("labels")? {
            ticks.hide_labels = !labels;
        }
        set_some(&mut ticks.label_color, read.paint("label", BLACK)?);
        set_some(&mut ticks.label_font_size, read.font_size("labelFontSize")?);
        set_some(&mut ticks.label_font_family, read.text("labelFont")?);
        set_some(
            &mut ticks.label_font_weight,
            read.weight("labelFontWeight")?,
        );
        set_some(&mut ticks.label_font_style, read.text("labelFontStyle")?);
        set_some(&mut ticks.label_padding, read.number("labelPadding")?);
        let labels = &mut ticks.vega_look_mut().labels;
        let angle = read.number("labelAngle")?;
        set_some(
            &mut labels.angle,
            angle.map(|angle| angle.rem_euclid(360.0)),
        );
        set_some(&mut labels.align, read.align("labelAlign")?);
        set_some(&mut labels.baseline, read.baseline("labelBaseline")?);
        set(&mut labels.offset, read.number("labelOffset")?);
        set(&mut labels.limit, read.length("labelLimit")?);
        let flush = read.read("labelFlush", "a boolean or a number", |value| match value {
            Value::Bool(false) => Some(VegaLabelFlush::Off),
            Value::Bool(true) => Some(VegaLabelFlush::Within(1.0)),
            value => finite(value).map(VegaLabelFlush::Within),
        })?;
        set_some(&mut labels.flush, flush);
        set(&mut labels.flush_offset, read.number("labelFlushOffset")?);
        let overlap = read.read(
            "labelOverlap",
            "a boolean, parity or greedy",
            |value| match value {
                Value::Bool(false) => Some(VegaLabelOverlap::Off),
                Value::Bool(true) => Some(VegaLabelOverlap::Parity),
                Value::String(method) if method == "parity" => Some(VegaLabelOverlap::Parity),
                Value::String(method) if method == "greedy" => Some(VegaLabelOverlap::Greedy),
                _ => None,
            },
        )?;
        set_some(&mut labels.overlap, overlap);
        set(&mut labels.separation, read.number("labelSeparation")?);
        let bound = read.read("labelBound", "a boolean or a number", |value| match value {
            Value::Bool(bound) => Some(bound.then_some(1.0)),
            value => finite(value).map(Some),
        })?;
        set(&mut labels.bound, bound);
        Ok(())
    }

    fn apply_title(&self, axis: &mut AxisSpec, read: &Reader<'_>) -> Result<(), String> {
        // Every property is checked, whether there is a title or not.
        let color = read.paint("title", BLACK)?;
        let size = read.font_size("titleFontSize")?;
        let font = read.text("titleFont")?;
        let weight = read.weight("titleFontWeight")?;
        let style = read.text("titleFontStyle")?;
        let anchor = read.read("titleAnchor", "start, middle or end", |value| {
            Some(match value.as_str()? {
                "start" => AxisTitleAlign::Start,
                "middle" => AxisTitleAlign::Center,
                "end" => AxisTitleAlign::End,
                _ => return None,
            })
        })?;
        if let Some(title) = axis.title.as_mut() {
            set_some(&mut title.color, color);
            set_some(&mut title.font_size, size);
            set_some(&mut title.font_family, font);
            set_some(&mut title.font_weight, weight);
            set_some(&mut title.font_style, style);
            set(&mut title.align, anchor);
        }
        let look = &mut axis.ticks.vega_look_mut().title;
        set(&mut look.padding, read.number("titlePadding")?);
        let angle = read.number("titleAngle")?;
        set_some(&mut look.angle, angle.map(|angle| angle.rem_euclid(360.0)));
        set_some(&mut look.align, read.align("titleAlign")?);
        set_some(&mut look.baseline, read.baseline("titleBaseline")?);
        set_some(&mut look.x, read.number("titleX")?);
        set_some(&mut look.y, read.number("titleY")?);
        set_some(&mut look.limit, read.length("titleLimit")?);
        Ok(())
    }

    fn apply_placement(
        &self,
        axis: &mut AxisSpec,
        read: &Reader<'_>,
        channel: &str,
    ) -> Result<(), String> {
        let sides = if channel == "x" {
            ["bottom", "top"]
        } else {
            ["left", "right"]
        };
        let expected = format!("{} or {}", sides[0], sides[1]);
        let is_opposite = |value: &Value| {
            let side = value.as_str()?;
            Some(sides.iter().position(|name| *name == side)? == 1)
        };
        let opposite = read.read("orient", &expected, is_opposite)?;
        let label_side = read.read(LABEL_SIDE, &expected, is_opposite)?;
        let look = axis.ticks.vega_look_mut();
        set_some(&mut look.opposite, opposite);
        look.labels.opposite = label_side;
        set(&mut look.offset, read.number("offset")?);
        set(&mut look.grid_offset, read.number(GRID_OFFSET)?);
        set(&mut look.position, read.number("position")?);
        set(&mut look.min_extent, read.number("minExtent")?);
        set(&mut look.max_extent, read.number("maxExtent")?);
        let zindex = read.number("zindex")?;
        set(&mut look.above_marks, zindex.map(|zindex| zindex > 0.0));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn channel(definition: Value) -> Result<ChannelAxis, String> {
        let Value::Object(mut definition) = definition else {
            panic!("object")
        };
        ChannelAxis::take(
            Some(&mut definition),
            "y",
            None,
            &ColorTimeKeys::default(),
            true,
        )
    }

    fn chart(encoding: Value) -> Result<ChartSpec, String> {
        let spec = json!({
            "mark": "point",
            "data": {"values": [{"a": 1, "b": 2, "c": "k", "t": "2020-01-01"}]},
            "encoding": encoding
        });
        crate::frontend::vegalite::parse(&spec.to_string(), false)
    }

    fn y_axis(axis: Value) -> Result<AxisSpec, String> {
        chart(json!({
            "x": {"field": "a", "type": "quantitative"},
            "y": {"field": "b", "type": "quantitative", "axis": axis}
        }))
        .map(|spec| spec.y_axis)
    }

    #[test]
    fn sets_the_look_of_an_axis() {
        let axis = y_axis(json!({
            "title": "Price", "titleColor": "#336699", "titleFontSize": 14,
            "grid": false, "domain": false, "format": "$,.2f", "formatType": "number",
            "ticks": false, "tickCount": 3, "labelAngle": -45, "orient": "right",
            "gridColor": "#ff0000", "gridOpacity": 0.5, "labelFlush": 4, "zindex": 1
        }))
        .unwrap();
        let title = axis.title.as_ref().unwrap();
        assert_eq!(title.text, "Price");
        assert_eq!(title.font_size, Some(14.0));
        assert!(!axis.grid.display && !axis.border.display && !axis.grid.draw_ticks);
        assert_eq!(axis.grid.color.unwrap().a, 0.5);
        assert_eq!(axis.ticks.vega.unwrap().count, Some(3.0));
        let format = axis.ticks.format.as_ref().unwrap();
        assert_eq!(format.d3.as_ref().unwrap().format(1234.5), "$1,234.50");
        let look = axis.ticks.vega_look.as_ref().unwrap();
        assert_eq!(look.labels.angle, Some(315.0));
        assert_eq!(look.labels.flush, Some(VegaLabelFlush::Within(4.0)));
        assert_eq!(look.opposite, Some(true));
        assert!(look.above_marks && !look.disabled);
        assert!(y_axis(json!({"title": null})).unwrap().title.is_none());
        let hidden = y_axis(Value::Null).unwrap();
        assert!(hidden.ticks.vega_look.unwrap().disabled);
    }

    #[test]
    fn rejects_unsupported_or_invalid_axes() {
        for axis in [
            json!(true),
            json!({"labelExpr": "datum."}),
            json!({"labelColor": {"condition": {"test": "true", "value": "red"}}}),
            json!({"titleColor": {"condition": {"test": "true", "value": "red"}, "value": "blue"}}),
            json!({"orient": "top"}),
            json!({"titleColor": "not a color"}),
            json!({"titleFontSize": -1}),
            json!({"titleFontSize": 0}),
            json!({"grid": "yes"}),
            json!({"format": ".2.f"}),
            json!({"format": 2}),
            json!({"formatType": "mine"}),
            json!({"tickCount": 1e9}),
            json!({"tickCount": "month"}),
            json!({"values": ["a"]}),
            json!({"values": vec![1; MAX_TICKS + 1]}),
            json!({"gridDash": [-1]}),
            json!({"tickOpacity": 2}),
        ] {
            assert!(y_axis(axis.clone()).is_err(), "{axis}");
        }
    }

    #[test]
    fn values_follow_the_scale() {
        let values = |definition: Value, values: Value| {
            let mut definition = definition;
            definition["axis"] = json!({ "values": values });
            let spec = chart(json!({
                "x": definition, "y": {"field": "b", "type": "quantitative"}
            }))?;
            Ok::<_, String>(spec.x_axis.ticks.vega_look.unwrap().values.unwrap())
        };
        let number = VegaAxisValue::Number;
        assert_eq!(
            values(
                json!({"field": "a", "type": "quantitative"}),
                json!([1, 2.5])
            ),
            Ok(vec![number(1.0), number(2.5)])
        );
        assert_eq!(
            values(
                json!({"field": "t", "type": "temporal"}),
                json!([{"year": 1970}, "1970-01-02", 5])
            ),
            Ok(vec![number(0.0), number(86_400_000.0), number(5.0)])
        );
        assert_eq!(
            values(json!({"field": "c", "type": "nominal"}), json!(["k", 1.0])),
            Ok(vec![
                VegaAxisValue::Category("k".into()),
                VegaAxisValue::Category("1".into())
            ])
        );
    }

    #[test]
    fn layers_keep_the_first_value_of_each_property() {
        let field = |axis: Value| channel(json!({"field": "a", "axis": axis})).unwrap();
        let merged = field(json!({"grid": false, "ticks": null}))
            .merge(field(json!({"grid": true, "ticks": false})));
        assert_eq!(merged.properties["grid"], json!(false));
        assert_eq!(merged.properties["ticks"], json!(false));
        // `axis: null` hides an axis that no layer before it describes.
        let plain = || channel(json!({"field": "a"})).unwrap();
        let disabled = |axis: ChannelAxis| axis.properties.get(DISABLE).cloned();
        assert_eq!(
            disabled(plain().merge(field(Value::Null))),
            Some(json!(true))
        );
        assert_eq!(
            disabled(field(json!({})).merge(field(Value::Null))),
            Some(json!(false))
        );
        // Channels without a scale have no say.
        let constant = channel(json!({"value": 3, "axis": null})).unwrap();
        assert!(constant.absent);
        assert_eq!(disabled(constant.merge(plain())), None);
    }
}
