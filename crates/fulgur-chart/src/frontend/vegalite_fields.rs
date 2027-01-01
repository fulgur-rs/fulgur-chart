//! Values that a view reads other than from a plain column of its data:
//!
//! - `{"datum": 5}` is a constant on the scale of its channel. It becomes a field that every
//!   record of the view shares, with the default type of its value.
//! - `"record.low"` reads a member of a nested record. It becomes a column of that name.
//!
//! Both columns go into the data of the view, or of the nearest view around it.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use serde_json::{Map, Value};

/// Starts the name of a field that holds a constant. No title shows it.
const CONSTANT_PREFIX: &str = "\u{1}datum:";

/// The most bytes the new columns may take, as an estimate.
const MAX_COLUMN_BYTES: usize = 128 * 1024 * 1024;

const MAX_DEPTH: usize = 64;

/// The keys that hold the views of a composition.
const VIEWS: [&str; 5] = ["layer", "hconcat", "vconcat", "concat", "spec"];

/// The marks that place every record by itself, so that a constant is one more position.
const PLACED_MARKS: [&str; 6] = ["rule", "text", "point", "circle", "square", "tick"];

const POSITIONS: [&str; 4] = ["x", "y", "x2", "y2"];

const CONSTANT_CHANNELS: [&str; 9] = [
    "x", "y", "x2", "y2", "xOffset", "yOffset", "color", "fill", "stroke",
];

/// What fills a new column.
enum Source {
    Constant(Value),
    Path(Vec<String>),
}

type Columns = BTreeMap<String, Source>;

/// The columns of the encodings around a view.
struct Inherited<'a> {
    columns: &'a Columns,
    outer: Option<&'a Inherited<'a>>,
}

/// The constant of a category that no text names.
const NAMELESS: &str = "\u{1}";

/// A position on a scale of one category without an axis.
pub(super) fn nameless_category() -> Value {
    serde_json::json!({"datum": NAMELESS, "type": "nominal", "axis": null})
}

/// Whether `field` holds the constant of a `datum`.
pub(in crate::frontend) fn is_constant(field: &str) -> bool {
    field.starts_with(CONSTANT_PREFIX)
}

/// Whether `field` is a column that a view adds to its data for itself.
fn is_hidden(field: &str) -> bool {
    is_constant(field) || super::color_dates::is_dates(field) || super::color_bins::is_bins(field)
}

/// Write the constants in an error as `datum "a"`.
pub(super) fn name_constants(error: String) -> String {
    let error = super::color_bins::name_fields(error);
    super::color_dates::name_fields(error.replace(CONSTANT_PREFIX, "datum "))
}

/// A copy of the `data` for a view with this `encoding`, without the constants and the ends of
/// time units that only others read: many layers with one each would copy them all.
///
/// Borrowed if there is nothing to leave out: the data may be a large table.
pub(in crate::frontend) fn data_of<'a>(
    data: &'a Value,
    encoding: Option<&Value>,
) -> Cow<'a, Value> {
    let read: Vec<&str> = encoding
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::values)
        .filter_map(|definition| definition.get("field")?.as_str())
        .collect();
    if !has_other_constants(data, &read) {
        return Cow::Borrowed(data);
    }
    match data {
        Value::Object(data) => Cow::Owned(Value::Object(
            data.iter()
                .map(|(key, value)| match (key.as_str(), value) {
                    ("values", Value::Array(records)) => {
                        let records = records
                            .iter()
                            .map(|record| without_constants(record, &read));
                        (key.clone(), Value::Array(records.collect()))
                    }
                    _ => (key.clone(), value.clone()),
                })
                .collect(),
        )),
        data => Cow::Borrowed(data),
    }
}

/// Whether a view adds the column for itself, and `kept` does not have it.
fn is_left_out(name: &str, kept: &[&str]) -> bool {
    let is_added = is_hidden(name) || super::time_bars::is_end(name) || super::geo::is_place(name);
    is_added && !kept.contains(&name)
}

/// Whether [`without_constants`] changes a record of `data`.
fn has_other_constants(data: &Value, kept: &[&str]) -> bool {
    let records = data.get("values").and_then(Value::as_array);
    let mut records = records.into_iter().flatten().filter_map(Value::as_object);
    // Most records have the columns of the one before, in the same order.
    let mut last: Option<&Map<String, Value>> = None;
    records.any(|record| {
        let is_same = last.is_some_and(|last| last.keys().eq(record.keys()));
        last = Some(record);
        !is_same && record.keys().any(|name| is_left_out(name, kept))
    })
}

/// A record without the columns that views add for themselves, but for the ones in `kept`.
fn without_constants(record: &Value, kept: &[&str]) -> Value {
    let Value::Object(record) = record else {
        return record.clone();
    };
    record
        .iter()
        .filter(|(name, _)| !is_left_out(name, kept))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// The records of the data of a view, as they were before the constants.
fn plain_records(data: &Value) -> Option<impl Iterator<Item = Vec<(&String, &Value)>>> {
    let records = data.get("values")?.as_array()?;
    Some(records.iter().map(|record| {
        let cells = record.as_object().into_iter().flatten();
        cells
            .filter(|(name, _)| !is_hidden(name) && !super::geo::is_place(name))
            .collect()
    }))
}

/// What data says besides its records.
fn options(data: &Value) -> impl Iterator<Item = (&String, &Value)> {
    let members = data.as_object().into_iter().flatten();
    members.filter(|(name, _)| *name != "values")
}

/// Whether two views have the same data, whatever constants they read.
pub(in crate::frontend) fn is_same_data(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if std::ptr::eq(a, b) => true,
        (Some(a), Some(b)) => match (plain_records(a), plain_records(b)) {
            (Some(records), Some(others)) => options(a).eq(options(b)) && records.eq(others),
            _ => a == b,
        },
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Hashes what [`is_same_data`] compares.
pub(in crate::frontend) fn hash_data(data: Option<&Value>, hasher: &mut impl Hasher) {
    match data.and_then(plain_records) {
        Some(records) => records.for_each(|record| record.hash(hasher)),
        None => data.hash(hasher),
    }
}

/// Turn the constants and nested fields of all views into columns of their data.
pub(super) fn write_columns(spec: &mut Value, strict: bool) -> Result<(), String> {
    let mut budget = MAX_COLUMN_BYTES;
    write_view(spec, 0, strict, None, &mut budget).map(|_| ())
}

/// Returns the columns that the data around the view has to give. `inherited` are the ones of
/// the encodings around it, which data of its own has to give as well.
fn write_view(
    view: &mut Value,
    depth: usize,
    strict: bool,
    inherited: Option<&Inherited<'_>>,
    budget: &mut usize,
) -> Result<Columns, String> {
    let mut columns = Columns::new();
    // Deeper compositions are errors of their own.
    if depth > MAX_DEPTH {
        return Ok(columns);
    }
    let is_placed = only_placed_marks(view, 0);
    let Some(view) = view.as_object_mut() else {
        return Ok(columns);
    };
    let split_color = splits_color(view);
    if let Some(Value::Object(encoding)) = view.get_mut("encoding") {
        for (channel, definition) in encoding.iter_mut() {
            if !(split_color && channel == "color")
                && CONSTANT_CHANNELS.contains(&channel.as_str())
                && (is_placed
                    || !POSITIONS.contains(&channel.as_str())
                    || definition
                        .get("datum")
                        .is_some_and(|datum| datum == NAMELESS))
                && let Value::Object(definition) = definition
            {
                take_constant(channel, definition, strict, &mut columns)?;
            }
            take_paths(definition, 0, &mut columns)?;
        }
    }
    let mut below = Columns::new();
    let around = Inherited {
        columns: &columns,
        outer: inherited,
    };
    for key in VIEWS {
        match view.get_mut(key) {
            Some(Value::Array(children)) => {
                for child in children {
                    below.append(&mut write_view(
                        child,
                        depth + 1,
                        strict,
                        Some(&around),
                        budget,
                    )?);
                }
            }
            Some(child @ Value::Object(_)) => {
                below.append(&mut write_view(
                    child,
                    depth + 1,
                    strict,
                    Some(&around),
                    budget,
                )?);
            }
            _ => {}
        }
    }
    columns.append(&mut below);
    let Some(records) = view
        .get_mut("data")
        .and_then(|data| data.get_mut("values"))
        .and_then(Value::as_array_mut)
    else {
        return Ok(columns);
    };
    let mut needed: BTreeMap<&String, &Source> = columns.iter().collect();
    let mut outer = inherited;
    while let Some(around) = outer {
        needed.extend(around.columns);
        outer = around.outer;
    }
    for record in records.iter_mut().filter_map(Value::as_object_mut) {
        for (&name, &source) in &needed {
            let value = match source {
                Source::Constant(value) => value.clone(),
                Source::Path(_) if record.contains_key(name) => continue,
                Source::Path(path) => match read(record, path) {
                    // The marks draw no objects and lists.
                    Some(value) if !value.is_object() && !value.is_array() => value.clone(),
                    _ => continue,
                },
            };
            let text = value.as_str().map_or(0, str::len);
            *budget = budget
                .checked_sub(name.len() + text + 128)
                .ok_or("the constants and nested fields of the encodings take too much memory")?;
            record.insert(name.clone(), value);
        }
    }
    Ok(Columns::new())
}

/// Drop the positions of a text or a rule that name nothing to place it by, such as the shared
/// `{"type": "quantitative", "scale": ...}` of the layers around it.
pub(in crate::frontend) fn drop_empty_positions(view: &mut Value) {
    let Some(view) = view.as_object_mut() else {
        return;
    };
    let is_rule = match super::read_mark_name(view) {
        Some("rule") => true,
        Some("text") => false,
        _ => return,
    };
    if let Some(Value::Object(encoding)) = view.get_mut("encoding") {
        for channel in ["x", "y"] {
            let is_empty = encoding
                .get(channel)
                .and_then(Value::as_object)
                .is_some_and(|definition| {
                    ["field", "aggregate", "datum", "value", "bin", "timeUnit"]
                        .iter()
                        .all(|key| !definition.contains_key(*key))
                        // The parser of rules reports what it does not know.
                        && (!is_rule
                            || definition.keys().all(|key| {
                                matches!(key.as_str(), "type" | "title" | "axis" | "scale")
                            }))
                });
            if is_empty {
                encoding.remove(channel);
            }
        }
    }
}

/// Whether a `fill` or `stroke` constant paints a line or an area while the points or the
/// line drawn over it keep the color channel, whose constant the overlay does not draw yet.
fn splits_color(view: &Map<String, Value>) -> bool {
    let is_set = |value: Option<&Value>| {
        value.is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
    };
    let mark = view.get("mark");
    let channel = |name: &str| view.get("encoding").and_then(|encoding| encoding.get(name));
    [("point", "stroke", "fill"), ("line", "fill", "stroke")]
        .iter()
        .any(|(overlay, own, over)| {
            is_set(mark.and_then(|mark| mark.get(*overlay)))
                && is_set(channel(own))
                && !is_set(channel(over))
        })
}

fn only_placed_marks(view: &Value, depth: usize) -> bool {
    if view.get("mark").is_some() {
        return view
            .as_object()
            .and_then(super::read_mark_name)
            .is_some_and(|mark| PLACED_MARKS.contains(&mark));
    }
    depth <= MAX_DEPTH
        && VIEWS.iter().all(|key| match view.get(*key) {
            Some(Value::Array(children)) => children
                .iter()
                .all(|child| only_placed_marks(child, depth + 1)),
            Some(child) => only_placed_marks(child, depth + 1),
            None => true,
        })
}

fn take_constant(
    channel: &str,
    definition: &mut Map<String, Value>,
    strict: bool,
    columns: &mut Columns,
) -> Result<(), String> {
    let kind = match definition.get("datum") {
        Some(Value::Number(_)) => "quantitative",
        Some(Value::String(_) | Value::Bool(_)) => "nominal",
        // Others (a date object) are errors of the mark.
        _ => return Ok(()),
    };
    // Vega-Lite gives an offset channel no room between bars for a number.
    let is_offset = matches!(channel, "xOffset" | "yOffset");
    let is_nominal = matches!(definition.get("type"), None | Some(Value::Null))
        || definition.get("type").and_then(Value::as_str) == Some("nominal");
    if is_offset && (kind != "nominal" || !is_nominal) {
        return Ok(());
    }
    let is_plain = [
        "field",
        "aggregate",
        "value",
        "bin",
        "timeUnit",
        "condition",
    ]
    .iter()
    .all(|key| !definition.contains_key(*key));
    let Some(value) = is_plain.then(|| definition.remove("datum")).flatten() else {
        return Ok(());
    };
    let known: &[&str] = match channel {
        "x" | "y" => &["type", "title", "axis", "scale"],
        "x2" | "y2" => &[],
        "xOffset" | "yOffset" => &["type"],
        _ => &["type", "title", "legend", "scale"],
    };
    let unknown = definition.keys().find(|key| !known.contains(&key.as_str()));
    if strict && let Some(key) = unknown {
        return Err(format!(
            "strict violation: unknown key: encoding.{channel}.{key} beside datum"
        ));
    }
    let name = format!("{CONSTANT_PREFIX}{value}");
    // The ends of a range have the type of its start.
    if !matches!(channel, "x2" | "y2") && definition.get("type").is_none_or(Value::is_null) {
        definition.insert("type".into(), kind.into());
    }
    // Vega-Lite reads the title of the axis of a constant from `axis` alone.
    if matches!(channel, "x" | "y") {
        definition.remove("title");
    }
    // A scale of constants alone lists them as they come, whatever `sort` says.
    if matches!(channel, "color" | "xOffset" | "yOffset") {
        definition.insert("sort".into(), Value::Null);
    }
    definition.insert("field".into(), name.clone().into());
    columns.insert(name, Source::Constant(value));
    Ok(())
}

/// Collect the nested fields of a channel, its conditions and its sort.
fn take_paths(definition: &Value, depth: usize, columns: &mut Columns) -> Result<(), String> {
    match definition {
        Value::Array(items) if depth < 4 => items
            .iter()
            .try_for_each(|item| take_paths(item, depth + 1, columns)),
        Value::Object(definition) if depth < 4 => {
            if let Some(Value::String(field)) = definition.get("field")
                && !is_constant(field)
                && field.contains(['.', '['])
                && !columns.contains_key(field)
                // Names that are no path ("a[") keep their plain meaning.
                && let Ok(path) = super::transform::split_access_path(field)
                && path.len() > 1
            {
                columns.insert(field.clone(), Source::Path(path));
            }
            ["condition", "sort"]
                .iter()
                .filter_map(|key| definition.get(*key))
                .try_for_each(|inner| take_paths(inner, depth + 1, columns))
        }
        _ => Ok(()),
    }
}

fn read<'a>(record: &'a Map<String, Value>, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    rest.iter()
        .try_fold(record.get(first)?, |value, part| match value {
            Value::Object(object) => object.get(part),
            Value::Array(items) => items.get(part.parse::<usize>().ok()?),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_view_copies_only_the_constants_it_reads() {
        let mut spec = json!({
            "data": {"values": [{"q": 1}]},
            "layer": [
                {"mark": "rule", "encoding": {"y": {"datum": 1}}},
                {"mark": "rule", "encoding": {"y": {"datum": 2}}}
            ]
        });
        write_columns(&mut spec, true).unwrap();
        let copy = |layer: usize| {
            let encoding = spec["layer"][layer].get("encoding");
            data_of(&spec["data"], encoding).into_owned()
        };
        assert_eq!(spec["data"]["values"][0].as_object().unwrap().len(), 3);
        for (layer, value) in [(0, 1), (1, 2)] {
            let name = format!("{CONSTANT_PREFIX}{value}");
            assert_eq!(copy(layer), json!({"values": [{"q": 1, name: value}]}));
        }
        // The copies still count as the same data.
        assert!(is_same_data(Some(&copy(0)), Some(&copy(1))));
        assert!(!is_same_data(Some(&copy(0)), Some(&json!({"values": []}))));
    }

    #[test]
    fn data_is_only_copied_to_leave_constants_out() {
        let name = format!("{CONSTANT_PREFIX}1");
        let data = json!({"values": [{"q": 1}, {"q": 2, name.clone(): 1}]});
        let reader = json!({"y": {"field": name}});
        assert!(matches!(data_of(&data, Some(&reader)), Cow::Borrowed(_)));
        let copy = data_of(&data, None);
        assert!(matches!(copy, Cow::Owned(_)));
        assert_eq!(*copy, json!({"values": [{"q": 1}, {"q": 2}]}));
    }
}
