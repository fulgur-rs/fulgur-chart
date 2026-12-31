//! Properties of a text mark that an expression sets for each record:
//! `"dx": {"expr": "datum.b < 0 ? -2 : 2"}`.
//!
//! The results are kept in a column of their own, which follows the records when others are
//! dropped, and the property names the column.

use serde_json::{Map, Value, json};

/// The properties that take an expression.
const PROPERTIES: [&str; 10] = [
    "align",
    "baseline",
    "angle",
    "dx",
    "dy",
    "xOffset",
    "yOffset",
    "fontSize",
    "fontWeight",
    "fontStyle",
];

const COLUMN: &str = "column";

/// Evaluate the expressions of the mark on its records.
pub(super) fn evaluate(
    top: &mut Map<String, Value>,
    strict: bool,
    keys: &super::timeunit::ColorTimeKeys,
) -> Result<(), String> {
    if super::read_mark_name(top) != Some("text") {
        return Ok(());
    }
    let Some(mark) = top.get("mark").and_then(Value::as_object) else {
        return Ok(());
    };
    let records = top.get("data").and_then(|data| data.get("values"));
    let Some(records) = records.and_then(Value::as_array) else {
        return Ok(());
    };
    let empty = Map::new();
    let encoding = top.get("encoding").and_then(Value::as_object);
    let encoding = encoding.unwrap_or(&empty);
    let mut expressions = super::transform::Tests::new(strict, &keys.test_meter);
    let mut columns = Vec::new();
    for property in PROPERTIES {
        let Some(definition) = mark.get(property).and_then(Value::as_object) else {
            continue;
        };
        let Some(Value::String(source)) = definition.get("expr").filter(|_| definition.len() == 1)
        else {
            continue;
        };
        let path = format!("mark.{property}.expr");
        super::channels::reject_derived_names(
            &Value::from(source.as_str()),
            encoding,
            records,
            keys,
            &path,
        )?;
        expressions
            .add_expression(source)
            .map_err(|error| format!("{path}: {error}"))?;
        columns.push((property, format!("\u{0}mark {property}")));
    }
    if columns.is_empty() {
        return Ok(());
    }
    let dates = super::channels::date_fields(encoding, records, keys);
    let records = top.get_mut("data").and_then(|data| data.get_mut("values"));
    let records = records.and_then(Value::as_array_mut).into_iter().flatten();
    for record in records.filter_map(Value::as_object_mut) {
        let values = expressions.values(record, &dates)?;
        for ((_, column), value) in columns.iter().zip(values) {
            record.insert(column.clone(), value);
        }
    }
    if let Some(mark) = top.get_mut("mark").and_then(Value::as_object_mut) {
        for (property, column) in columns {
            mark.insert(property.into(), json!({COLUMN: column}));
        }
    }
    Ok(())
}

/// The column with the values of the property, if an expression sets it.
pub(super) fn column(value: &Value) -> Option<&str> {
    value.get(COLUMN)?.as_str()
}

/// Whether an expression sets a property of the mark.
pub(super) fn has_columns(mark: &Map<String, Value>) -> bool {
    mark.values().any(|value| column(value).is_some())
}

/// The value of a property for a record.
pub(super) fn value_for<'a>(
    mark: Option<&'a Map<String, Value>>,
    property: &str,
    record: Option<&'a Map<String, Value>>,
) -> Option<&'a Value> {
    let value = mark?.get(property)?;
    let value = match column(value) {
        Some(column) => record?.get(column)?,
        None => value,
    };
    Some(value).filter(|value| !value.is_null())
}
