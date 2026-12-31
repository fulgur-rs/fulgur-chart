//! Vega-Lite's default type of a position with text: `"y": {"field": "genre"}` is nominal.
//!
//! The parsers of symbols and texts take a position without a type for a number, so those
//! whose field holds text get their type here.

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
}

/// Write the type of the positions that name categories.
pub(super) fn write_position_types(spec: &mut Value) {
    write(spec, None, None, 0);
}

fn write(view: &mut Value, outer: Option<&Around<'_>>, data: Option<&Value>, depth: usize) {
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
                .for_each(|child| write(child, Some(&around), data, depth + 1)),
            Some(child) => write(child, Some(&around), data, depth + 1),
            None => {}
        }
    }
    if is_placed {
        let nominal = ["x", "y"].map(|channel| names_categories(&around, channel, data));
        for (channel, _) in ["x", "y"].into_iter().zip(nominal).filter(|(_, is)| *is) {
            let encoding = encoding.get_or_insert_with(|| Value::Object(Map::new()));
            let definition = encoding.as_object_mut().map(|encoding| {
                encoding
                    .entry(channel)
                    .or_insert_with(|| Value::Object(Map::new()))
            });
            if let Some(Value::Object(definition)) = definition {
                definition.insert("type".into(), "nominal".into());
            }
        }
    }
    for (key, value) in [("data", own_data), ("encoding", encoding)] {
        if let Some(value) = value {
            view.insert(key.into(), value);
        }
    }
}

fn names_categories(around: &Around<'_>, channel: &str, data: Option<&Value>) -> bool {
    let is_plain = ["type", "aggregate", "bin", "timeUnit"]
        .iter()
        .all(|key| around.member(channel, key).is_none());
    // An explicit scale type decides as well.
    let has_scale_type = around
        .member(channel, "scale")
        .is_some_and(|scale| scale.get("type").is_some());
    let Some(field) = around.member(channel, "field").and_then(Value::as_str) else {
        return false;
    };
    is_plain
        && !has_scale_type
        && data
            .and_then(|data| data.get("values")?.as_array())
            .is_some_and(|records| {
                records
                    .iter()
                    .any(|record| record.get(field).is_some_and(Value::is_string))
            })
}
