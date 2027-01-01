//! Drops the columns of the data that a spec never names.
//!
//! The views of a composition copy the records they share, more than once each. Data often has
//! many more columns than a chart reads, and copying those would take most of the time.
//!
//! A column stays if its name is part of any text of the spec outside the data, which also
//! finds nested fields (`"a.b"`), expressions and names in arrays. Specs that may read records
//! in other ways keep all columns.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Map, Value};

/// The most bytes of text to search for all names together.
const MAX_SEARCH: usize = 32 * 1024 * 1024;

const MAX_DEPTH: usize = 64;

/// The columns of a GeoJSON feature are in here, and scales look for them.
const PROPERTIES: &str = "properties";

/// Names mentioned outside an inline table, when the spec cannot read columns dynamically.
pub(super) fn reference_text(spec: &Value) -> Option<String> {
    let mut text = Text::default();
    text.read(spec, 0).then_some(text.names)
}

/// Keep the same derived-name collision and nested-field rules as [`drop_unread_columns`].
pub(super) fn name_is_read(text: &str, name: &str) -> bool {
    let source = name
        .strip_suffix(')')
        .and_then(|name| name.rsplit_once(" ("))
        .map_or(name, |(source, _)| source);
    name == PROPERTIES
        || if source.contains('\\') {
            text.contains(&source.replace('\\', ""))
        } else {
            text.contains(source)
        }
}

/// Takes the columns out that no text of `spec` names. Transforms have to be applied before.
pub(super) fn drop_unread_columns(spec: &mut Value) {
    let mut text = Text::default();
    if !text.read(spec, 0) {
        return;
    }
    let mut views = Vec::new();
    collect_records(spec, 0, &mut views);
    let Some(reads) = find_reads(&views, &text.names) else {
        return;
    };
    if reads.values().all(|is_read| *is_read) || !keeps_apart(&views, &reads) {
        return;
    }
    let reads: HashMap<String, bool> = reads
        .into_iter()
        .map(|(name, is_read)| (name.to_owned(), is_read))
        .collect();
    drop_columns(spec, 0, &reads);
}

/// Everything a spec says outside of its data.
#[derive(Default)]
struct Text {
    /// Without backslashes, which escape dots and quotes in names.
    names: String,
}

impl Text {
    /// Returns false if the spec may read columns it does not name.
    fn read(&mut self, node: &Value, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        match node {
            // The parts of a shape have fixed names.
            Value::String(text) if text == "geoshape" => false,
            Value::String(text) => {
                self.push(text);
                names_its_columns(text)
            }
            Value::Array(items) => items.iter().all(|item| self.read(item, depth + 1)),
            Value::Object(object) => object.iter().all(|(key, value)| {
                self.push(key);
                match records_of(key, value) {
                    Some(data) => {
                        data.iter()
                            .filter(|(key, _)| *key != "values")
                            .all(|(key, value)| {
                                self.push(key);
                                self.read(value, depth + 1)
                            })
                    }
                    None => self.read(value, depth + 1),
                }
            }),
            _ => true,
        }
    }

    fn push(&mut self, text: &str) {
        self.names.extend(text.chars().filter(|c| *c != '\\'));
        self.names.push('\n');
    }
}

/// The definition of the data if `key` holds one with records.
fn records_of<'a>(key: &str, value: &'a Value) -> Option<&'a Map<String, Value>> {
    let data = value.as_object().filter(|_| key == "data")?;
    data.get("values")?.is_array().then_some(data)
}

/// Whether every `datum` in a text, which may be an expression, is followed by the name of a
/// column, written with no escapes but those of quotes, backslashes, dots and brackets.
pub(super) fn names_its_columns(text: &str) -> bool {
    let mut rest = text;
    let mut has_datum = false;
    while let Some((_, after)) = rest.split_once("datum") {
        has_datum = true;
        rest = after.trim_start();
        if let Some(index) = rest.strip_prefix('[') {
            // The search goes on inside of the name: this `datum` may be in a quoted text
            // itself, and then what looks like its name holds the next one.
            let after = after_quoted(index.trim_start());
            if !after.is_some_and(|after| after.trim_start().starts_with(']')) {
                return false;
            }
        } else if !rest.starts_with('.') {
            return false;
        }
    }
    // Others write a name in another way, such as `\u0061` or a line that goes on.
    let is_plain = |c: char| matches!(c, '"' | '\'' | '\\' | '.' | '[' | ']');
    let mut chars = text.chars();
    while has_datum && let Some(c) = chars.next() {
        if c == '\\' && !chars.next().is_some_and(is_plain) {
            return false;
        }
    }
    true
}

/// What follows the quoted text at the start of `text`.
fn after_quoted(text: &str) -> Option<&str> {
    let mut chars = text.chars();
    let quote = chars.next().filter(|c| matches!(c, '"' | '\''))?;
    while let Some(c) = chars.next() {
        if c == quote {
            return Some(chars.as_str());
        }
        if c == '\\' {
            chars.next();
        }
    }
    None
}

fn collect_records<'a>(node: &'a Value, depth: usize, found: &mut Vec<&'a [Value]>) {
    if depth > MAX_DEPTH {
        return;
    }
    match node {
        Value::Array(items) => {
            for item in items {
                collect_records(item, depth + 1, found);
            }
        }
        Value::Object(object) => {
            for (key, value) in object {
                match records_of(key, value).and_then(|data| data.get("values")?.as_array()) {
                    Some(records) => found.push(records),
                    None => collect_records(value, depth + 1, found),
                }
            }
        }
        _ => {}
    }
}

/// Which columns the text names. `None` if there are too many to look for.
fn find_reads<'a>(views: &[&'a [Value]], text: &str) -> Option<HashMap<&'a str, bool>> {
    let mut reads: HashMap<&str, bool> = HashMap::new();
    let mut searched = 0_usize;
    for records in views {
        // Most records have the columns of the one before, in the same order.
        let mut last: Vec<&str> = Vec::new();
        for record in records.iter().filter_map(Value::as_object) {
            let is_same = record.len() == last.len()
                && record.keys().map(String::as_str).eq(last.iter().copied());
            if is_same {
                continue;
            }
            last.clear();
            for name in record.keys() {
                last.push(name);
                if reads.contains_key(name.as_str()) {
                    continue;
                }
                searched = searched.saturating_add(text.len() + name.len());
                if searched > MAX_SEARCH {
                    return None;
                }
                // `a (binned)` or `a (year)` in the data collides with what `bin` and `timeUnit`
                // derive from `a`, which is an error.
                let is_read = name_is_read(text, name);
                reads.insert(name, is_read);
            }
        }
    }
    Some(reads)
}

/// Whether views with different data still differ without the columns nobody reads. Vega-Lite
/// treats views of the same data in another way.
fn keeps_apart(views: &[&[Value]], reads: &HashMap<&str, bool>) -> bool {
    let mut by_length: HashMap<usize, Vec<&[Value]>> = HashMap::new();
    for records in views {
        by_length.entry(records.len()).or_default().push(records);
    }
    // Some comparisons of data read the columns in their order, others in any.
    let compare = |alike: &Vec<&[Value]>, is_sorted: bool| {
        let hash = |records: &[Value], only_read: bool| {
            let mut hasher = DefaultHasher::new();
            for record in records {
                match record.as_object() {
                    Some(record) => {
                        let cells = record.iter();
                        let mut cells: Vec<_> = cells
                            .filter(|(name, _)| !only_read || reads[name.as_str()])
                            .collect();
                        if is_sorted {
                            cells.sort_unstable_by_key(|(name, _)| name.as_str());
                        }
                        cells.hash(&mut hasher);
                    }
                    None => record.hash(&mut hasher),
                }
                0xff_u8.hash(&mut hasher);
            }
            hasher.finish()
        };
        let mut pairs = HashMap::new();
        alike.len() < 2
            || alike.iter().all(|records| {
                let whole = hash(records, false);
                *pairs.entry(hash(records, true)).or_insert(whole) == whole
            })
    };
    by_length
        .values()
        .all(|alike| compare(alike, false) && compare(alike, true))
}

fn drop_columns(node: &mut Value, depth: usize, reads: &HashMap<String, bool>) {
    if depth > MAX_DEPTH {
        return;
    }
    match node {
        Value::Array(items) => {
            for item in items {
                drop_columns(item, depth + 1, reads);
            }
        }
        Value::Object(object) => {
            for (key, value) in object {
                if records_of(key, value).is_none() {
                    drop_columns(value, depth + 1, reads);
                    continue;
                }
                let records = value.get_mut("values").and_then(Value::as_array_mut);
                for record in records.into_iter().flatten() {
                    if let Value::Object(record) = record {
                        record.retain(|name, _| reads.get(name).copied().unwrap_or(true));
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn columns_left(mut spec: Value) -> Vec<String> {
        drop_unread_columns(&mut spec);
        let record = spec["data"]["values"][0].as_object().unwrap();
        record.keys().cloned().collect()
    }

    fn unit(channel: Value) -> Value {
        json!({
            "data": {"values": [{"low": 1, "b.c": 2, "it's": 3, "nest": {"m": 4}, "unread": 5}]},
            "mark": "bar",
            "encoding": {"x": channel}
        })
    }

    #[test]
    fn columns_that_are_named_stay() {
        for (channel, left) in [
            (json!({"field": "low"}), vec!["low"]),
            (json!({"field": "b\\.c"}), vec!["b.c"]),
            (json!({"field": "nest.m"}), vec!["nest"]),
            (json!({"field": "nest[m]"}), vec!["nest"]),
            (json!({"test": "datum['it\\'s'] > 2"}), vec!["it's"]),
            (
                json!({"test": "datum . low + datum[ \"nest\" ].m"}),
                vec!["low", "nest"],
            ),
            (json!({"sort": {"field": "low"}, "datum": 5}), vec!["low"]),
        ] {
            assert_eq!(columns_left(unit(channel.clone())), left, "{channel}");
        }
    }

    #[test]
    fn columns_named_like_derived_ones_stay() {
        let mut spec = unit(json!({"field": "low", "bin": true}));
        spec["data"]["values"] = json!([{"low": 1, "low (binned)": 2, "unread (binned)": 3}]);
        assert_eq!(columns_left(spec), ["low", "low (binned)"]);
    }

    #[test]
    fn binned_aggregate_units_ignore_unencoded_columns() {
        let charts = [
            (
                "bar",
                json!({"x": {"field": "x", "bin": true}, "y": {"aggregate": "count"}}),
            ),
            (
                "circle",
                json!({"x": {"field": "x", "bin": true}, "y": {"field": "y", "bin": true}, "size": {"aggregate": "count"}}),
            ),
            (
                "rect",
                json!({"x": {"field": "x", "bin": true}, "y": {"field": "y", "bin": true}, "color": {"aggregate": "count", "type": "quantitative"}}),
            ),
        ];
        for (mark, encoding) in charts {
            let lean = json!({
                "mark": mark,
                "data": {"values": [{"x": 1, "y": 2}, {"x": 2, "y": 3}, {"x": 4, "y": 5}]},
                "encoding": encoding,
            });
            let mut wide = lean.clone();
            wide["data"]["values"] = json!([
                {"x": 1, "y": 2, "unused": "a", "extra": 10},
                {"x": 2, "y": 3, "unused": "b", "extra": 20},
                {"x": 4, "y": 5, "unused": "c", "extra": 30}
            ]);
            for strict in [false, true] {
                let expected = super::super::parse(&lean.to_string(), strict).unwrap();
                let actual = super::super::parse(&wide.to_string(), strict).unwrap();
                assert_eq!(actual, expected, "{mark} strict={strict}");
            }
        }
    }

    #[test]
    fn records_read_in_other_ways_stay_whole() {
        for test in [
            "keys(datum)",
            "datum",
            "datum['un' + 'read']",
            "datum[datum.low]",
            "datum['\\u0075nread']",
            "datum['unr\\\nead']",
            "datum['unr\\\r\nead']",
            "datum['unr\\\u{2028}ead']",
            "datum['low'] + datum['unread",
            "length('datum[\"') > 0 && datum['un'+'read'] > 2 && length('\"]') > 0",
        ] {
            let left = columns_left(unit(json!({"field": "low", "test": test})));
            assert_eq!(left.len(), 5, "{test}");
        }
        let mut shapes = unit(json!({"field": "low"}));
        shapes["mark"] = json!("geoshape");
        assert_eq!(columns_left(shapes).len(), 5);
    }

    #[test]
    fn many_names_in_one_text_are_read_once() {
        let start = std::time::Instant::now();
        assert!(names_its_columns(&"datum['low']".repeat(200_000)));
        assert!(!names_its_columns(&"datum['low".repeat(200_000)));
        assert!(start.elapsed().as_secs() < 20);
    }

    #[test]
    fn different_data_stays_different() {
        let layer = |unread: i32, a: i32| {
            json!({
                "data": {"values": [{"a": a, "unread": unread}]},
                "mark": "bar",
                "encoding": {"x": {"field": "a"}}
            })
        };
        let left = |mut spec: Value| {
            drop_unread_columns(&mut spec);
            let first = spec["layer"][0]["data"]["values"][0].as_object();
            first.unwrap().len()
        };
        assert_eq!(left(json!({"layer": [layer(1, 1), layer(2, 1)]})), 2);
        assert_eq!(left(json!({"layer": [layer(1, 1), layer(1, 1)]})), 1);
        assert_eq!(left(json!({"layer": [layer(1, 1), layer(1, 2)]})), 1);
        let mut views = json!({"layer": [layer(1, 1), layer(2, 1)]});
        views["layer"][1]["data"]["values"][0] = json!({"unread": 2, "a": 1});
        assert_eq!(left(views.clone()), 2);
        // Only the order of the columns is different.
        views["layer"][1]["data"]["values"][0] = json!({"unread": 1, "a": 1});
        assert_eq!(left(views), 2);
    }

    #[test]
    fn too_many_names_are_not_looked_for() {
        let record: Map<String, Value> = (0..20_000)
            .map(|index| (format!("unread{index}"), Value::from(index)))
            .collect();
        let mut spec = unit(json!({"field": "a", "title": "t".repeat(10_000)}));
        spec["data"]["values"] = json!([record]);
        assert_eq!(columns_left(spec).len(), 20_000);
    }
}
