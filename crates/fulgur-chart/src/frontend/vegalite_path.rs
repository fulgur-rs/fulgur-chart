//! Vertices of Vega-Lite `line`, `area` and `trail` paths.
//!
//! Vega-Lite draws one vertex per record. Records are ordered by their position on x and,
//! where they share it, stay in data order; only an explicit `aggregate` merges them.

use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Nested views deeper than this are rejected by the parsers behind this pass.
const MAX_DEPTH: usize = 64;

/// The continuous x scale of a path. Without one its x values are categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PathScale {
    Temporal,
    Linear,
}

impl PathScale {
    /// The scale that the declared type of `encoding.x` asks for.
    pub(super) fn of(encoding: &Map<String, Value>) -> Option<Self> {
        match super::channel_type(encoding, "x") {
            Some("temporal") => Some(Self::Temporal),
            Some("quantitative") => Some(Self::Linear),
            _ => None,
        }
    }

    pub(super) fn expected_value(self) -> &'static str {
        match self {
            Self::Temporal => "a date string or epoch milliseconds",
            Self::Linear => "a number",
        }
    }

    /// A key that sorts like the position of `value`: an instant, or [`key_of_number`].
    pub(super) fn key(self, field: &str, value: &Value) -> Result<i64, String> {
        match self {
            Self::Temporal => crate::temporal::vega_millis(field, value),
            Self::Linear => value
                .as_f64()
                .filter(|value| value.is_finite())
                .map(key_of_number)
                .ok_or_else(|| {
                    format!(
                        "field {} must be a finite number",
                        bounded_error_fragment(field)
                    )
                }),
        }
    }
}

/// The bits of a finite number, turned so that the keys sort like the numbers.
fn key_of_number(value: f64) -> i64 {
    // `-0.0` and `0.0` are one position.
    let bits = (value + 0.0).to_bits() as i64;
    flip_negative(bits)
}

pub(super) fn number_of_key(key: i64) -> f64 {
    f64::from_bits(flip_negative(key) as u64)
}

fn flip_negative(bits: i64) -> i64 {
    bits ^ (((bits >> 63) as u64) >> 1) as i64
}

/// `encoding.order` of a line or trail: the order in which it connects its records, which
/// is along x without one.
pub(super) struct PathOrder {
    /// The place of each record.
    ranks: Vec<usize>,
}

/// Settles what the `order` of each line and trail of `view` means, which takes the other
/// channels as they are written:
///
/// - One with a `timeUnit` is dropped. The only one that `vegalite_ignored.rs` lets through
///   is the one along x, which paths are drawn in anyway.
/// - Vega-Lite reads a field as dates everywhere in a view once one channel does, so the
///   order by such a field becomes `temporal`.
///
/// `encodings` are those of the enclosing views.
pub(super) fn prepare_orders(
    view: &mut Value,
    encodings: &mut Vec<Map<String, Value>>,
    depth: usize,
) {
    let Some(object) = view.as_object_mut() else {
        return;
    };
    if depth > MAX_DEPTH {
        return;
    }
    let own = object
        .get("encoding")
        .and_then(Value::as_object)
        .map(definitions_only)
        .unwrap_or_default();
    encodings.push(own);
    if matches!(super::read_mark_name(object), Some("line" | "trail"))
        && let Some(order) = prepared_order(encodings)
    {
        let encoding = object
            .entry("encoding")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(encoding) = encoding.as_object_mut() {
            encoding.insert("order".into(), order);
        }
    }
    for operator in ["layer", "hconcat", "vconcat", "concat"] {
        if let Some(children) = object.get_mut(operator).and_then(Value::as_array_mut) {
            for child in children {
                prepare_orders(child, encodings, depth + 1);
            }
        }
    }
    encodings.pop();
}

/// The keys of an encoding that [`prepared_order`] reads.
fn definitions_only(encoding: &Map<String, Value>) -> Map<String, Value> {
    encoding
        .iter()
        .map(|(name, channel)| {
            let channel = match channel.as_object() {
                Some(channel) if name != "order" => ["field", "type", "timeUnit"]
                    .iter()
                    .filter_map(|key| Some((key.to_string(), channel.get(*key)?.clone())))
                    .collect::<Map<_, _>>()
                    .into(),
                _ => channel.clone(),
            };
            (name.clone(), channel)
        })
        .collect()
}

/// What replaces the `order` in effect in the innermost of `encodings`, if anything.
fn prepared_order(encodings: &[Map<String, Value>]) -> Option<Value> {
    let in_effect = |name: &str| encodings.iter().rev().find_map(|own| own.get(name));
    let has_unit = |channel: &Value| channel.get("timeUnit").is_some_and(|unit| !unit.is_null());
    let order = in_effect("order")?;
    if has_unit(order) {
        return Some(Value::Null);
    }
    let field = order.get("field").filter(|field| field.is_string())?;
    let is_date = encodings
        .iter()
        .flat_map(Map::keys)
        .filter(|name| *name != "order")
        .filter_map(|name| in_effect(name))
        .any(|channel| {
            channel.get("field") == Some(field)
                && (has_unit(channel)
                    || channel.get("type").and_then(Value::as_str) == Some("temporal"))
        });
    // A type that Vega-Lite does not have stays, for its error.
    let is_known = match order.get("type") {
        None | Some(Value::Null) => true,
        Some(kind) => matches!(kind.as_str(), Some("nominal" | "ordinal" | "quantitative")),
    };
    (is_date && is_known).then(|| {
        let mut order = order.clone();
        order["type"] = "temporal".into();
        order
    })
}

/// How the records of a chart form paths, next to its colors: `encoding.order` and
/// `encoding.detail`.
#[derive(Default)]
pub(super) struct PathPlan {
    order: Option<PathOrder>,
    /// The group of each record by its `detail` fields, or empty without any.
    groups: Vec<usize>,
}

impl PathPlan {
    pub(super) fn of(
        encoding: &Map<String, Value>,
        records: &[Map<String, Value>],
        strict: bool,
        limits: &crate::guard::InputLimits,
    ) -> Result<Self, String> {
        let mut known = HashSet::new();
        let mut fields = super::detail::fields(encoding.get("detail"), strict)?;
        fields.retain(|field| known.insert(*field));
        let values = fields.len().saturating_mul(records.len());
        if values > limits.max_categorical_primitives {
            return Err(format!(
                "encoding.detail has {values} values, which exceeds max_categorical_primitives \
                 limit {}",
                limits.max_categorical_primitives
            ));
        }
        // Each field divides the groups of those before it.
        let mut groups = if fields.is_empty() {
            Vec::new()
        } else {
            vec![0; records.len()]
        };
        for field in &fields {
            if super::missing::is_unknown_field(records, field) {
                return Err(format!(
                    "encoding.detail.field {} is not in the data",
                    bounded_error_fragment(field)
                ));
            }
            let mut parts = HashMap::new();
            for (group, record) in groups.iter_mut().zip(records) {
                let next = parts.len();
                let key = (*group, super::field_category(record, Some(field)));
                *group = *parts.entry(key).or_insert(next);
            }
        }
        Ok(Self {
            order: PathOrder::of(encoding, records)?,
            groups,
        })
    }

    /// Whether the records have an order of their own.
    pub(super) fn is_ordered(&self) -> bool {
        self.order.is_some()
    }

    /// The group of the record at `index`, and where it comes in its path.
    pub(super) fn place(&self, index: usize) -> (usize, usize) {
        (
            self.groups.get(index).copied().unwrap_or(0),
            self.order.as_ref().map_or(0, |order| order.ranks[index]),
        )
    }
}

/// The field of an `encoding.order`: a value per record. A missing value comes first.
enum OrderKeys<'a> {
    Numbers(Vec<Option<f64>>),
    Texts(Vec<Option<&'a str>>),
}

impl PathOrder {
    pub(super) fn of(
        encoding: &Map<String, Value>,
        records: &[Map<String, Value>],
    ) -> Result<Option<Self>, String> {
        let definition = match encoding.get("order") {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::Object(definition)) => definition,
            // Vega-Lite takes a list of fields and drops it.
            Some(_) => return Err("encoding.order must be an object on lines and trails".into()),
        };
        if let Some(value) = definition.get("value") {
            super::check_object(definition, &["value"], "encoding.order")?;
            // Vega-Lite's way to ask for the order of the data.
            let data_order = match value {
                Value::Null | Value::Bool(false) => true,
                Value::Bool(true) => false,
                _ => return Err("encoding.order.value must be null or a boolean".into()),
            };
            return Ok(data_order.then(|| Self {
                ranks: (0..records.len()).collect(),
            }));
        }
        super::check_object(
            definition,
            &["field", "type", "sort", "title"],
            "encoding.order",
        )?;
        let Some(field) = definition.get("field").and_then(Value::as_str) else {
            return Err("encoding.order.field must be a string".into());
        };
        let descending = match definition.get("sort") {
            None | Some(Value::Null) => false,
            Some(Value::String(sort)) if sort == "ascending" => false,
            Some(Value::String(sort)) if sort == "descending" => true,
            Some(_) => {
                return Err("encoding.order.sort must be \"ascending\" or \"descending\"".into());
            }
        };
        if super::missing::is_unknown_field(records, field) {
            return Err(format!(
                "encoding.order.field {} is not in the data",
                bounded_error_fragment(field)
            ));
        }
        let temporal = match definition.get("type") {
            None | Some(Value::Null) => false,
            Some(Value::String(kind)) if kind == "temporal" => true,
            Some(Value::String(kind))
                if matches!(kind.as_str(), "nominal" | "ordinal" | "quantitative") =>
            {
                false
            }
            Some(_) => return Err("encoding.order.type is not a type of Vega-Lite".into()),
        };
        let is_labelled = encoding
            .iter()
            .any(|(name, channel)| name != "order" && channel.get("field") == Some(&field.into()));
        let keys = OrderKeys::of(field, temporal, is_labelled, records)?;
        let mut order: Vec<usize> = (0..records.len()).collect();
        // Stable: ties stay in data order.
        order.sort_by(|&a, &b| {
            let order = keys.compare(a, b);
            if descending { order.reverse() } else { order }
        });
        let mut ranks = vec![0; order.len()];
        for (rank, record) in order.into_iter().enumerate() {
            ranks[record] = rank;
        }
        Ok(Some(Self { ranks }))
    }
}

impl<'a> OrderKeys<'a> {
    /// `is_labelled`: the field is on another channel, where a missing value became the name
    /// of its category (`vegalite_missing.rs`).
    fn of(
        field: &str,
        temporal: bool,
        is_labelled: bool,
        records: &'a [Map<String, Value>],
    ) -> Result<Self, String> {
        let is_missing = |value: &Value| match value {
            Value::Null => true,
            Value::String(text) => is_labelled && super::missing::is_missing_label(text),
            _ => false,
        };
        let values = || {
            records
                .iter()
                .map(|record| record.get(field).filter(|value| !is_missing(value)))
        };
        if temporal {
            return values()
                .map(|value| {
                    let millis = |value| crate::temporal::vega_millis(field, value);
                    Ok(value.map(millis).transpose()?.map(|millis| millis as f64))
                })
                .collect::<Result<_, String>>()
                .map(Self::Numbers);
        }
        if values().flatten().all(Value::is_string) {
            return Ok(Self::Texts(
                values()
                    .map(|value| value.and_then(Value::as_str))
                    .collect(),
            ));
        }
        let number = |value: &Value| match value {
            Value::Bool(value) => Some(f64::from(u8::from(*value))),
            value => value.as_f64().filter(|value| value.is_finite()),
        };
        values()
            .map(|value| match value {
                None => Ok(None),
                Some(value) => number(value).map(Some).ok_or_else(|| {
                    format!(
                        "encoding.order field {} must hold only numbers or only strings",
                        bounded_error_fragment(field)
                    )
                }),
            })
            .collect::<Result<_, String>>()
            .map(Self::Numbers)
    }

    fn compare(&self, a: usize, b: usize) -> Ordering {
        match self {
            // The numbers are finite, and `-0.0` equals `0.0`.
            Self::Numbers(keys) => keys[a].partial_cmp(&keys[b]).unwrap_or(Ordering::Equal),
            // JavaScript compares UTF-16 code units.
            Self::Texts(keys) => match (keys[a], keys[b]) {
                (Some(a), Some(b)) => a.encode_utf16().cmp(b.encode_utf16()),
                (a, b) => a.is_some().cmp(&b.is_some()),
            },
        }
    }
}

/// One record of a path. A missing value or trail size is NaN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PathRow {
    pub category: usize,
    /// The path it belongs to among those of its series.
    pub group: usize,
    /// Where it comes in the path, from [`PathPlan::place`]; 0 to follow the categories.
    pub rank: usize,
    pub value: f64,
    pub size: f64,
}

/// The vertices of one series, in drawing order.
#[derive(Debug, Default)]
pub(super) struct PathVertices {
    pub values: Vec<f64>,
    pub sizes: Vec<f64>,
    /// Whether each value stands for a category without a record.
    pub absent: Vec<bool>,
    /// Category of each vertex, or empty when `values` holds one entry per category.
    pub row_categories: Vec<usize>,
    /// The rows came with an order of their own.
    pub ordered: bool,
    /// See [`crate::ir::DatasetLineStyle::path_groups`].
    pub groups: Vec<usize>,
}

/// Order the records of a path. The categories without a record become zeros if
/// `fill_absent`; else the path passes over them.
pub(super) fn path_vertices(
    mut rows: Vec<PathRow>,
    category_count: usize,
    fill_absent: bool,
    plan: &PathPlan,
) -> PathVertices {
    let ordered = plan.order.is_some();
    let grouped = !plan.groups.is_empty();
    if grouped {
        // Paths are drawn in the order of their first records.
        let mut places = HashMap::new();
        for row in &mut rows {
            let next = places.len();
            row.group = *places.entry(row.group).or_insert(next);
        }
    }
    // Stable: records of one category keep the data order.
    rows.sort_by_key(|row| (row.group, row.rank, row.category));
    if !ordered
        && !grouped
        && rows
            .windows(2)
            .all(|pair| pair[0].category < pair[1].category)
    {
        let mut vertices = PathVertices {
            values: vec![if fill_absent { 0.0 } else { f64::NAN }; category_count],
            sizes: vec![f64::NAN; category_count],
            absent: vec![true; category_count],
            row_categories: Vec::new(),
            ordered,
            groups: Vec::new(),
        };
        for row in rows {
            vertices.values[row.category] = row.value;
            vertices.sizes[row.category] = row.size;
            vertices.absent[row.category] = false;
        }
        return vertices;
    }
    let mut rows: Vec<(PathRow, bool)> = rows.into_iter().map(|row| (row, false)).collect();
    if fill_absent {
        let mut present = vec![false; category_count];
        for (row, _) in &rows {
            present[row.category] = true;
        }
        rows.extend(
            present
                .iter()
                .enumerate()
                .filter(|(_, present)| !**present)
                .map(|(category, _)| {
                    let row = PathRow {
                        category,
                        group: 0,
                        rank: 0,
                        value: 0.0,
                        size: f64::NAN,
                    };
                    (row, true)
                }),
        );
        rows.sort_by_key(|(row, _)| row.category);
    }
    PathVertices {
        values: rows.iter().map(|(row, _)| row.value).collect(),
        sizes: rows.iter().map(|(row, _)| row.size).collect(),
        absent: rows.iter().map(|(_, absent)| *absent).collect(),
        row_categories: rows.iter().map(|(row, _)| row.category).collect(),
        ordered,
        groups: if grouped {
            rows.iter().map(|(row, _)| row.group).collect()
        } else {
            Vec::new()
        },
    }
}

/// Turn the paths of a chart around if its quantitative x axis runs the other way: they are
/// drawn from left to right, unless they have an order of their own.
pub(in crate::frontend) fn follow_axis(spec: &mut crate::ir::ChartSpec) {
    let crate::ir::XPositions::Linear { values } = &mut spec.x_positions else {
        return;
    };
    let descends = values.windows(2).any(|pair| pair[0] > pair[1]);
    if values.len() < 2 || descends == spec.x_axis.ticks.reverse {
        return;
    }
    values.reverse();
    spec.categories.reverse();
    let turned: Vec<Option<usize>> = (0..spec.categories.len()).rev().map(Some).collect();
    for series in &mut spec.series {
        if series.row_categories().is_some() {
            crate::layout::vega_composition::remap_path_rows(series, &turned);
            continue;
        }
        series.values.reverse();
        if let Some(widths) = series.trail_widths.as_deref_mut() {
            widths.reverse();
        }
        if let Some(style) = series.line_style.as_deref_mut() {
            style.absent_categories.reverse();
        }
    }
}

/// Record that `series` has several vertices in some category, several paths, or an order of
/// its own.
pub(super) fn set_row_categories(
    series: &mut crate::ir::Series,
    rows: Vec<usize>,
    ordered: bool,
    groups: Vec<usize>,
) {
    if !rows.is_empty() {
        let style = crate::layout::common::line_style(series);
        style.row_categories = rows;
        style.ordered = ordered;
        style.path_groups = groups;
    }
}
