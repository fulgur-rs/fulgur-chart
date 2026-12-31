//! Vega-Lite's default type of a position with text: `"y": {"field": "genre"}` is nominal.
//!
//! The parsers of symbols and texts take a position without a type for a number, so those
//! whose field holds text get their type here. So do the ones of lines and trails.

use std::collections::HashMap;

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
pub(super) fn write_position_types(spec: &mut Value) -> Result<(), String> {
    let mut columns = Columns::default();
    write(spec, None, None, &mut columns, 0);
    match columns.unknown {
        Some(field) => Err(format!(
            "encoding.x.field: no record has the field {}",
            super::bounded_error_fragment(&field)
        )),
        None => Ok(()),
    }
}

/// The columns of the data seen so far, by the place of its records in memory.
#[derive(Default)]
struct Columns {
    /// Whether each holds text.
    known: HashMap<*const Value, HashMap<String, bool>>,
    /// The x of a line that is in no record. Later, the views of a facet cannot tell it
    /// from one without values.
    unknown: Option<String>,
}

impl Columns {
    /// Whether a column holds text. `None` if no record has it.
    fn has_text(&mut self, data: Option<&Value>, field: &str) -> Option<bool> {
        let records = data?.get("values")?.as_array()?;
        let columns = self.known.entry(records.as_ptr()).or_insert_with(|| {
            let mut columns = HashMap::<String, bool>::new();
            for (name, value) in records.iter().filter_map(Value::as_object).flatten() {
                match columns.get_mut(name) {
                    Some(has_text) => *has_text |= value.is_string(),
                    None => {
                        columns.insert(name.clone(), value.is_string());
                    }
                }
            }
            columns
        });
        columns.get(field).copied()
    }

    /// Note the x of a line if the data has records, none of which has it.
    fn check(&mut self, data: Option<&Value>, field: &str) {
        let has_records = data
            .and_then(|data| data.get("values")?.as_array())
            .is_some_and(|records| !records.is_empty());
        if has_records && self.has_text(data, field).is_none() {
            self.unknown.get_or_insert_with(|| field.to_owned());
        }
    }
}

fn write(
    view: &mut Value,
    outer: Option<&Around<'_>>,
    data: Option<&Value>,
    columns: &mut Columns,
    depth: usize,
) {
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    let own_data = view.shift_remove("data");
    let data = own_data.as_ref().or(data);
    let is_placed = super::read_mark_name(view).is_some_and(|mark| MARKS.contains(&mark));
    let mut encoding = view.shift_remove("encoding");
    if let Some(Value::Object(encoding)) = &mut encoding {
        encoding.values_mut().for_each(write_scale_type);
    }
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
    } else if let Some(mark @ ("line" | "trail")) = super::read_mark_name(view) {
        let y = category_field(&around, "y", data, columns);
        let is_free = y.is_some() || has_free_y(&around);
        if is_free
            && !around.lacks_field("x")
            // Aggregates report unknown fields, and a count takes any.
            && around.member("x", "aggregate").is_none()
            && let Some(field) = around.member("x", "field").and_then(Value::as_str)
        {
            columns.check(data, field);
        }
        // Numbers name categories as well, and the type tells the direction of the line. Trails
        // may be drawn as points on any y.
        let x = plain_field(&around, "x").filter(|_| is_free || mark == "trail");
        [x.map(str::to_owned), y]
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

/// A field without a type takes it from the type of its own scale.
fn write_scale_type(definition: &mut Value) {
    let Some(definition) = definition.as_object_mut() else {
        return;
    };
    let given = |key: &str| definition.get(key).filter(|value| !value.is_null());
    let tells = ["type", "aggregate", "bin", "timeUnit"];
    if given("field").is_none()
        || tells.iter().any(|key| given(key).is_some())
        || given("sort").is_some_and(Value::is_array)
    {
        return;
    }
    let scale = given("scale").and_then(|scale| scale.get("type")?.as_str());
    let kind = match scale {
        Some(
            "linear" | "log" | "pow" | "sqrt" | "symlog" | "identity" | "sequential" | "quantile"
            | "quantize" | "threshold",
        ) => "quantitative",
        Some("time" | "utc") => "temporal",
        _ => return,
    };
    definition.insert("type".into(), kind.into());
}

/// Whether the y of a line is not a measure (vegalite_free_path.rs).
fn has_free_y(around: &Around<'_>) -> bool {
    let kind = around.member("y", "type").and_then(Value::as_str);
    matches!(kind, Some("nominal" | "ordinal" | "temporal"))
}

/// The field of a position that names categories.
fn category_field(
    around: &Around<'_>,
    channel: &str,
    data: Option<&Value>,
    columns: &mut Columns,
) -> Option<String> {
    let field = plain_field(around, channel)?;
    (columns.has_text(data, field) == Some(true)).then(|| field.to_owned())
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
