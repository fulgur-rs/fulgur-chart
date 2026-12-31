//! Numbers written as text (`"p": "0.14"`), as data read from a CSV file has them.
//!
//! The scales, bins and aggregates of Vega read such text as the number it spells. A field
//! that only quantitative channels read is turned into numbers here. One that something else
//! reads as well, such as a category axis or an expression, keeps its text, and so does one
//! with any text that is no number: the marks report it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

const MAX_DEPTH: usize = 64;

/// The keys that hold the views of a composition.
const VIEWS: [&str; 5] = ["layer", "hconcat", "vconcat", "concat", "spec"];

/// How the views below some data read its fields.
#[derive(Default)]
struct Uses {
    numbers: BTreeSet<String>,
    others: BTreeSet<String>,
    /// The expressions, which may name any field.
    expressions: Vec<String>,
}

impl Uses {
    fn append(&mut self, other: &mut Uses) {
        self.numbers.append(&mut other.numbers);
        self.others.append(&mut other.others);
        self.expressions.append(&mut other.expressions);
    }

    /// Everything named in a definition that is not known to be read as a number.
    fn add_others(&mut self, value: &Value, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        match value {
            Value::Array(items) => items
                .iter()
                .for_each(|item| self.add_others(item, depth + 1)),
            Value::Object(members) => {
                for (key, member) in members {
                    match (key.as_str(), member) {
                        ("field", Value::String(field)) => {
                            self.others.insert(field.clone());
                        }
                        ("test" | "expr", Value::String(expression)) => {
                            self.expressions.push(expression.clone());
                        }
                        _ => self.add_others(member, depth + 1),
                    }
                }
            }
            _ => {}
        }
    }

    fn add_channel(&mut self, channel: &str, definition: &Value, kind: Option<&str>) {
        // Nothing draws these.
        if matches!(channel, "tooltip" | "href" | "url" | "description" | "key") {
            return;
        }
        let Value::Object(definition) = definition else {
            self.add_others(definition, 0);
            return;
        };
        let field = definition.get("field").and_then(Value::as_str);
        let is_number = kind == Some("quantitative")
            && !matches!(channel, "detail" | "order")
            && definition.get("timeUnit").is_none_or(Value::is_null)
            // These tell the text of the values apart, or read another field.
            && match definition.get("aggregate") {
                None | Some(Value::Null) => true,
                Some(Value::String(name)) => {
                    !matches!(name.as_str(), "count" | "distinct" | "missing" | "valid")
                }
                Some(_) => false,
            };
        match field {
            Some(field) if is_number => {
                self.numbers.insert(field.to_owned());
            }
            Some(field) => {
                self.others.insert(field.to_owned());
            }
            None => {}
        }
        for (key, member) in definition {
            if key != "field" {
                self.add_others(member, 0);
            }
        }
    }
}

/// The encodings around a view, whose channels give the type of its own.
struct Around<'a> {
    encoding: Option<&'a Map<String, Value>>,
    outer: Option<&'a Around<'a>>,
}

impl Around<'_> {
    fn kind(&self, channel: &str) -> Option<&str> {
        let own = self
            .encoding
            .and_then(|encoding| encoding.get(channel))
            .and_then(|definition| definition.get("type"))
            .and_then(Value::as_str);
        own.or_else(|| self.outer?.kind(channel))
    }
}

/// Turn the text of quantitative fields into the numbers it spells.
pub(super) fn read_numbers(spec: &mut Value) {
    read_view(spec, None, 0);
}

/// Returns how the view reads the data around it.
fn read_view(view: &mut Value, outer: Option<&Around<'_>>, depth: usize) -> Uses {
    let mut uses = Uses::default();
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return uses;
    };
    let encoding = view.shift_remove("encoding");
    let around = Around {
        encoding: encoding.as_ref().and_then(Value::as_object),
        outer,
    };
    for (channel, definition) in around.encoding.into_iter().flatten() {
        // The ends of a range have the type of its start.
        let main = channel.strip_suffix('2');
        let kind = around
            .kind(channel)
            .or_else(|| main.and_then(|main| around.kind(main)));
        uses.add_channel(channel, definition, kind);
    }
    for key in ["mark", "facet"] {
        if let Some(value) = view.get(key) {
            uses.add_others(value, 0);
        }
    }
    for key in VIEWS {
        match view.get_mut(key) {
            Some(Value::Array(children)) => {
                for child in children {
                    uses.append(&mut read_view(child, Some(&around), depth + 1));
                }
            }
            Some(child @ Value::Object(_)) => {
                uses.append(&mut read_view(child, Some(&around), depth + 1));
            }
            _ => {}
        }
    }
    if let Some(records) = view
        .get_mut("data")
        .and_then(|data| data.get_mut("values"))
        .and_then(Value::as_array_mut)
    {
        // Channels around the view read its data as well.
        let mut read = std::mem::take(&mut uses);
        let mut outer = outer;
        while let Some(around) = outer {
            for (channel, definition) in around.encoding.into_iter().flatten() {
                read.add_channel(channel, definition, around.kind(channel));
            }
            outer = around.outer;
        }
        convert(records, &read);
    }
    if let Some(encoding) = encoding {
        view.insert("encoding".into(), encoding);
    }
    uses
}

fn convert(records: &mut [Value], uses: &Uses) {
    let is_read_as_text = |field: &str| {
        uses.others.contains(field)
            || uses
                .expressions
                .iter()
                .any(|expression| names(expression, field))
    };
    for field in uses.numbers.iter().filter(|field| !is_read_as_text(field)) {
        let mut numbers = BTreeMap::new();
        let all_numbers =
            records
                .iter()
                .enumerate()
                .all(|(index, record)| match record.get(field.as_str()) {
                    Some(Value::String(text)) => match number(text) {
                        Some(number) => {
                            numbers.insert(index, number);
                            true
                        }
                        None => false,
                    },
                    _ => true,
                });
        if !all_numbers {
            continue;
        }
        for (index, number) in numbers {
            if let Some(record) = records[index].as_object_mut() {
                record.insert(field.clone(), number);
            }
        }
    }
}

/// Whether an expression has the name, and not just as a part of a longer one.
fn names(expression: &str, field: &str) -> bool {
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    expression.match_indices(field).any(|(start, _)| {
        let before = expression[..start].chars().next_back();
        let after = expression[start + field.len()..].chars().next();
        // A name of other characters is quoted, and may hold escapes: take any match.
        !field.chars().all(is_name) || !(before.is_some_and(is_name) || after.is_some_and(is_name))
    })
}

/// The finite decimal number that text spells, as JavaScript's `Number` reads it.
fn number(text: &str) -> Option<Value> {
    let text = text.trim();
    let is_decimal = |byte| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E');
    if !text.bytes().all(is_decimal) {
        return None;
    }
    if let Ok(number) = text.parse::<i64>()
        && number != 0
    {
        return Some(number.into());
    }
    let number = text
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())?;
    serde_json::Number::from_f64(number).map(Value::Number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_becomes_the_number_it_spells() {
        for (text, expected) in [
            ("0.60", Some(json!(0.6))),
            (" 12 ", Some(json!(12))),
            ("-1e3", Some(json!(-1000.0))),
            (".5", Some(json!(0.5))),
            ("", None),
            ("1,000", None),
            ("inf", None),
            ("1e999", None),
        ] {
            assert_eq!(number(text), expected, "{text:?}");
        }
    }

    #[test]
    fn only_fields_that_are_nothing_but_numbers_change() {
        let mut spec = json!({
            "data": {"values": [{"a": "1", "b": "2", "c": "3", "d": "4", "e": "5"},
                                {"a": "6", "b": "7", "c": "8", "d": "x", "e": null}]},
            "encoding": {"x": {"type": "quantitative"}, "y": {"field": "b", "type": "nominal"}},
            "layer": [
                {"mark": "point", "encoding": {"x": {"field": "a"}, "size": {"field": "b", "type": "quantitative"}}},
                {"mark": {"type": "text", "dx": {"expr": "datum['c'] + 1"}}, "encoding": {"x": {"field": "c"}}},
                {"mark": "point", "encoding": {"x": {"field": "d"}, "x2": {"field": "e"}}}
            ]
        });
        read_numbers(&mut spec);
        assert_eq!(
            spec["data"]["values"],
            json!([{"a": 1, "b": "2", "c": "3", "d": "4", "e": 5},
                   {"a": 6, "b": "7", "c": "8", "d": "x", "e": null}])
        );
    }
}
