//! Vega-Lite's default type of a position with text: `"y": {"field": "genre"}` is nominal.
//!
//! The parsers of symbols and texts take a position without a type for a number, so those
//! whose field holds text get their type here.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

const MAX_DEPTH: usize = 64;

/// The keys that hold the views of a composition.
const VIEWS: [&str; 5] = ["layer", "hconcat", "vconcat", "concat", "spec"];

/// The marks that place each record by itself.
const MARKS: [&str; 4] = ["point", "circle", "square", "text"];

/// What a view takes from the ones around it.
#[derive(Clone, Copy)]
struct Around<'a> {
    encoding: Option<&'a Map<String, Value>>,
    outer: Option<&'a Around<'a>>,
}

impl<'a> Around<'a> {
    fn member(&self, channel: &str, key: &str) -> Option<&'a Value> {
        self.encoding
            .and_then(|encoding| encoding.get(channel)?.get(key))
            .filter(|value| !value.is_null())
            .or_else(|| self.outer?.member(channel, key))
    }

    /// Whether the nearest definition of a channel has no field, whatever the ones around it
    /// name: only a definition with a field takes over their properties.
    fn lacks_field(&self, channel: &str) -> bool {
        match self.encoding.and_then(|encoding| encoding.get(channel)) {
            Some(Value::Object(own)) => own.get("field").is_none_or(Value::is_null),
            Some(Value::Null) => true,
            Some(_) => false,
            None => self.outer.is_some_and(|outer| outer.lacks_field(channel)),
        }
    }
}

/// Write the type of the positions that name categories.
pub(super) fn write_position_types(spec: &mut Value) {
    write(spec, None, None, &mut TextColumns::default(), 0);
}

/// The columns with text of the data seen so far, by the place of its records in memory.
#[derive(Default)]
struct TextColumns(HashMap<*const Value, HashSet<String>>);

impl TextColumns {
    fn has(&mut self, data: Option<&Value>, field: &str) -> bool {
        let Some(records) = data.and_then(|data| data.get("values")?.as_array()) else {
            return false;
        };
        let columns = self.0.entry(records.as_ptr()).or_insert_with(|| {
            let mut columns = HashSet::new();
            for (name, value) in records.iter().filter_map(Value::as_object).flatten() {
                if value.is_string() && !columns.contains(name) {
                    columns.insert(name.clone());
                }
            }
            columns
        });
        columns.contains(field)
    }
}

fn write(
    view: &mut Value,
    outer: Option<&Around<'_>>,
    data: Option<&Value>,
    columns: &mut TextColumns,
    depth: usize,
) {
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    let own_data = view.shift_remove("data");
    let data = own_data.as_ref().or(data);
    let is_placed = super::read_mark_name(view).is_some_and(|mark| MARKS.contains(&mark));
    let mut encoding = view.shift_remove("encoding");
    let around = Around {
        encoding: encoding.as_ref().and_then(Value::as_object),
        outer,
    };
    for key in VIEWS {
        match view.get_mut(key) {
            Some(Value::Array(children)) => children
                .iter_mut()
                .for_each(|child| write(child, Some(&around), data, columns, depth + 1)),
            Some(child) => write(child, Some(&around), data, columns, depth + 1),
            None => {}
        }
    }
    let types = if is_placed {
        ["x", "y"].map(|channel| category_field(&around, channel, data, columns))
    } else if super::read_mark_name(view) == Some("line") {
        [free_line_category(&around), None]
    } else {
        [None, None]
    };
    for (channel, found) in ["x", "y"].into_iter().zip(types) {
        let Some(field) = found else { continue };
        let encoding = encoding.get_or_insert_with(|| Value::Object(Map::new()));
        let definition = encoding.as_object_mut().map(|encoding| {
            encoding
                .entry(channel)
                .or_insert_with(|| Value::Object(Map::new()))
        });
        if let Some(Value::Object(definition)) = definition {
            // A definition without a field would replace the inherited one.
            definition.insert("field".into(), field.into());
            definition.insert("type".into(), "nominal".into());
        }
    }
    for (key, value) in [("data", own_data), ("encoding", encoding)] {
        if let Some(value) = value {
            view.insert(key.into(), value);
        }
    }
}

/// The field of x on a line whose y is not a measure (vegalite_free_path.rs), if it names
/// categories. Numbers do as well, as the type tells the direction of the line.
fn free_line_category(around: &Around<'_>) -> Option<String> {
    let kind = around.member("y", "type").and_then(Value::as_str);
    let is_free = matches!(kind, Some("nominal" | "ordinal" | "temporal"));
    plain_field(around, "x")
        .filter(|_| is_free)
        .map(str::to_owned)
}

/// The field of a position that names categories.
fn category_field(
    around: &Around<'_>,
    channel: &str,
    data: Option<&Value>,
    columns: &mut TextColumns,
) -> Option<String> {
    let field = plain_field(around, channel)?;
    columns.has(data, field).then(|| field.to_owned())
}

/// The field of a position without anything that tells its type.
fn plain_field<'a>(around: &Around<'a>, channel: &str) -> Option<&'a str> {
    if around.lacks_field(channel) {
        return None;
    }
    let is_plain = ["type", "aggregate", "bin", "timeUnit"]
        .iter()
        .all(|key| around.member(channel, key).is_none());
    // An explicit scale type decides as well.
    let has_scale_type = around
        .member(channel, "scale")
        .is_some_and(|scale| scale.get("type").is_some());
    let field = around.member(channel, "field").and_then(Value::as_str)?;
    (is_plain && !has_scale_type).then_some(field)
}
