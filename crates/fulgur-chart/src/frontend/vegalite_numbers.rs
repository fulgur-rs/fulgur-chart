//! Numbers written as text (`"p": "0.14"`), as data read from a CSV file has them.
//!
//! The scales, bins and aggregates of Vega read such text as the number it spells. A field
//! that only quantitative channels read is turned into numbers here. One that something else
//! reads as well, such as a category axis or an expression, keeps its text, and so does one
//! with any text that is no number: the marks report it. Vega splits and stacks paths by the text
//! of their colors, so these keep it where that shows: `"5"` and `"5.0"` are two paths.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

const MAX_DEPTH: usize = 64;

/// The most bytes of expressions to search for all names together.
const MAX_SEARCH: usize = 64 * 1024 * 1024;

/// The keys that hold the views of a composition.
const VIEWS: [&str; 5] = ["layer", "hconcat", "vconcat", "concat", "spec"];

/// The channels of colors.
const PAINTS: [&str; 3] = ["color", "fill", "stroke"];

/// How the views below some data read its fields.
#[derive(Default)]
struct Uses {
    numbers: BTreeSet<String>,
    others: BTreeSet<String>,
    /// The fields by channel, and the channels something is sorted by.
    fields: BTreeSet<(String, String)>,
    sorts: BTreeSet<String>,
    /// The colors of paths, and those of areas among them.
    paths: BTreeSet<String>,
    /// Those of trails, which merge the texts of one number, have no others.
    lines: BTreeSet<String>,
    areas: BTreeSet<String>,
    /// What must be numbers for more than the colors of paths.
    values: BTreeSet<String>,
    /// The expressions, which may name any field.
    expressions: Vec<String>,
}

impl Uses {
    fn append(&mut self, other: &mut Uses) {
        self.numbers.append(&mut other.numbers);
        self.others.append(&mut other.others);
        self.fields.append(&mut other.fields);
        self.sorts.append(&mut other.sorts);
        self.paths.append(&mut other.paths);
        self.lines.append(&mut other.lines);
        self.areas.append(&mut other.areas);
        self.values.append(&mut other.values);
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
                // An aggregate is a number whatever it reads.
                let is_aggregate = definition.get("aggregate").is_some_and(|op| !op.is_null());
                if !is_aggregate {
                    self.fields.insert((channel.to_owned(), field.to_owned()));
                }
                if is_aggregate || !PAINTS.contains(&channel) {
                    self.values.insert(field.to_owned());
                }
                self.numbers.insert(field.to_owned());
            }
            Some(field) => {
                self.others.insert(field.to_owned());
            }
            None => {}
        }
        // Categories sorted by a channel can follow the order of its texts.
        let sort = definition.get("sort");
        let sort = sort.and_then(|sort| sort.get("encoding")).or(sort);
        if let Some(Value::String(sort)) = sort {
            self.sorts.insert(sort.trim_start_matches('-').to_owned());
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

    fn field(&self, channel: &str) -> Option<&str> {
        let own = self
            .encoding
            .and_then(|encoding| encoding.get(channel))
            .and_then(|definition| definition.get("field"))
            .and_then(Value::as_str);
        own.or_else(|| self.outer?.field(channel))
    }
}

/// Turn the text of quantitative fields into the numbers it spells.
pub(super) fn read_numbers(spec: &mut Value) -> Result<(), String> {
    read_view(spec, None, 0).map(|_| ())
}

/// Returns how the view reads the data around it.
fn read_view(view: &mut Value, outer: Option<&Around<'_>>, depth: usize) -> Result<Uses, String> {
    let mut uses = Uses::default();
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(uses);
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
    if let Some(mark @ ("line" | "area" | "trail" | "rule")) = super::read_mark_name(view) {
        for field in PAINTS.iter().filter_map(|channel| around.field(channel)) {
            let read = match mark {
                "rule" => &mut uses.values,
                _ => &mut uses.paths,
            };
            read.insert(field.to_owned());
            if matches!(mark, "line" | "area") {
                uses.lines.insert(field.to_owned());
            }
            if mark == "area" {
                uses.areas.insert(field.to_owned());
            }
        }
    }
    // Vega-Lite reads the lengths of stacked bars and areas as numbers before it sorts by them.
    let is_stacked = around.encoding.is_some_and(|encoding| {
        !encoding.contains_key("x2")
            && !encoding.contains_key("y2")
            && !["x", "y"].iter().any(|channel| {
                let stack = encoding.get(*channel).and_then(|own| own.get("stack"));
                matches!(stack, Some(Value::Null | Value::Bool(false)))
            })
    });
    if is_stacked && matches!(super::read_mark_name(view), Some("bar" | "area")) {
        let is_length = |channel: &str| matches!(channel, "x" | "y");
        // Lengths are not stacked by their own field.
        let by: BTreeSet<String> = uses
            .fields
            .iter()
            .filter(|(channel, _)| !is_length(channel))
            .map(|(_, field)| field.clone())
            .collect();
        uses.fields
            .retain(|(channel, field)| !is_length(channel) || by.contains(field));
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
                    uses.append(&mut read_view(child, Some(&around), depth + 1)?);
                }
            }
            Some(child @ Value::Object(_)) => {
                uses.append(&mut read_view(child, Some(&around), depth + 1)?);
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
        // A definition with a field takes over the other properties of the one around it.
        let own = encoding.as_ref().and_then(Value::as_object);
        let mut replaced: BTreeSet<&str> = channels_with_fields(own).collect();
        while let Some(around) = outer {
            for (channel, definition) in around.encoding.into_iter().flatten() {
                let mut rest = definition.clone();
                if replaced.contains(channel.as_str())
                    && let Some(rest) = rest.as_object_mut()
                {
                    rest.remove("field");
                }
                let main = channel.strip_suffix('2');
                let kind = around
                    .kind(channel)
                    .or_else(|| main.and_then(|main| around.kind(main)));
                read.add_channel(channel, &rest, kind);
            }
            replaced.extend(channels_with_fields(around.encoding));
            outer = around.outer;
        }
        convert(records, &read)?;
    }
    if let Some(encoding) = encoding {
        view.insert("encoding".into(), encoding);
    }
    Ok(uses)
}

fn channels_with_fields(encoding: Option<&Map<String, Value>>) -> impl Iterator<Item = &str> {
    encoding
        .into_iter()
        .flatten()
        .filter(|(_, definition)| definition.get("field").is_some_and(Value::is_string))
        .map(|(channel, _)| channel.as_str())
}

fn convert(records: &mut [Value], uses: &Uses) -> Result<(), String> {
    if uses.numbers.is_empty() {
        return Ok(());
    }
    // Those with text in the data, and with nothing else that is no number.
    let mut fields = BTreeSet::new();
    let mut others = BTreeSet::new();
    let columns = || records.iter().filter_map(Value::as_object).flatten();
    for (field, value) in columns() {
        if let Value::String(text) = value
            && uses.numbers.contains(field)
            && !others.contains(field.as_str())
        {
            if number(text).is_some() {
                fields.insert(field.as_str());
            } else {
                others.insert(field.as_str());
            }
        }
    }
    fields.retain(|field| {
        let colors_paths = uses.paths.contains(*field) && !uses.values.contains(*field);
        !colors_paths || !shows_text(records, field, uses)
    });
    let sorts = |field: &str| {
        let mut channels = uses.fields.iter().filter(|(_, name)| name == field);
        channels.any(|(channel, _)| uses.sorts.contains(channel))
    };
    fields
        .retain(|field| !others.contains(field) && !uses.others.contains(*field) && !sorts(field));
    if fields.is_empty() {
        return Ok(());
    }
    let length: usize = uses.expressions.iter().map(String::len).sum();
    if length.saturating_mul(fields.len()) > MAX_SEARCH
        // An expression may put the name of a column together.
        || !uses.expressions.iter().all(|text| super::columns::names_its_columns(text))
    {
        return Ok(());
    }
    let fields: Vec<String> = fields
        .into_iter()
        .filter(|field| !uses.expressions.iter().any(|text| names(text, field)))
        .map(str::to_owned)
        .collect();
    let merges = |field: &&String| uses.lines.contains(*field) && shows_text(records, field, uses);
    if let Some(field) = fields.iter().find(merges) {
        return Err(format!(
            "encoding.color.field: {} holds numbers as text whose spelling tells the paths apart, \
             and other channels read it as numbers too: write the data as numbers",
            crate::temporal::bounded_error_fragment(field)
        ));
    }
    for record in records.iter_mut().filter_map(Value::as_object_mut) {
        for field in &fields {
            if let Some(value) = record.get_mut(field)
                && let Some(number) = value.as_str().and_then(number)
            {
                *value = number;
            }
        }
    }
    Ok(())
}

/// Whether paths in the colors of `field` differ from those of the numbers its texts spell.
fn shows_text(records: &[Value], field: &str, uses: &Uses) -> bool {
    let texts = records
        .iter()
        .filter_map(|record| record.get(field)?.as_str());
    let texts: BTreeSet<&str> = texts.collect();
    let numbers = texts
        .iter()
        .filter_map(|text| number(text).and_then(|number| number.as_f64()));
    let numbers: Vec<f64> = numbers.collect();
    // Areas are stacked in the order of the texts.
    if uses.areas.contains(field) && !numbers.is_sorted() {
        return true;
    }
    let mut sorted = numbers;
    let own = records
        .iter()
        .filter_map(|record| record.get(field)?.as_f64());
    let own: BTreeSet<u64> = own.map(f64::to_bits).collect();
    sorted.extend(own.into_iter().map(f64::from_bits));
    sorted.sort_by(f64::total_cmp);
    // Two texts of one number make two paths, and so do a text and the number itself.
    sorted.windows(2).any(|pair| pair[0] == pair[1])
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
pub(super) fn number(text: &str) -> Option<Value> {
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
        read_numbers(&mut spec).unwrap();
        assert_eq!(
            spec["data"]["values"],
            json!([{"a": 1, "b": "2", "c": "3", "d": "4", "e": 5},
                   {"a": 6, "b": "7", "c": "8", "d": "x", "e": null}])
        );
    }

    #[test]
    fn replaced_fields_are_not_read_and_sorted_ones_are_texts() {
        let spec = |x: Value| {
            json!({
                "encoding": {"x": {"field": "a", "type": "nominal", "sort": x}},
                "layer": [{
                    "mark": "point",
                    "data": {"values": [{"a": "1", "b": "2"}]},
                    "encoding": {
                        "x": {"field": "a", "type": "quantitative"},
                        "y": {"field": "b", "type": "quantitative"}
                    }
                }]
            })
        };
        for (sort, values) in [
            (Value::Null, json!([{"a": 1, "b": 2}])),
            (json!("-y"), json!([{"a": 1, "b": "2"}])),
            (
                json!({"encoding": "y", "order": "descending"}),
                json!([{"a": 1, "b": "2"}]),
            ),
            (json!({"field": "b"}), json!([{"a": 1, "b": "2"}])),
        ] {
            let mut spec = spec(sort);
            read_numbers(&mut spec).unwrap();
            assert_eq!(spec["layer"][0]["data"]["values"], values);
        }
    }

    #[test]
    fn stacked_lengths_are_numbers_before_they_sort() {
        for (length, end, value) in [
            (json!({}), Value::Null, json!(2)),
            (json!({"aggregate": "sum"}), Value::Null, json!(2)),
            (json!({"stack": null}), Value::Null, json!("2")),
            (json!({"stack": false}), Value::Null, json!("2")),
            (json!({}), json!({"field": "c"}), json!("2")),
        ] {
            let mut y = json!({"field": "b", "type": "quantitative"});
            let more = length.as_object().unwrap().clone();
            y.as_object_mut().unwrap().extend(more);
            let mut encoding = json!({
                "x": {"field": "a", "type": "nominal", "sort": "-y"},
                "y": y
            });
            if !end.is_null() {
                encoding["y2"] = end;
            }
            let mut spec = json!({
                "data": {"values": [{"a": "p", "b": "2", "c": 1}]},
                "mark": "bar",
                "encoding": encoding
            });
            read_numbers(&mut spec).unwrap();
            assert_eq!(spec["data"]["values"][0]["b"], value, "{spec}");
        }
    }

    #[test]
    fn names_put_together_and_inherited_ends_count() {
        let mut spec = json!({
            "encoding": {"x": {"field": "a", "type": "quantitative"}, "x2": {"field": "b"}},
            "layer": [{"mark": "rule", "data": {"values": [{"a": "1", "b": "2"}]}}]
        });
        read_numbers(&mut spec).unwrap();
        let values = json!([{"a": 1, "b": 2}]);
        assert_eq!(spec["layer"][0]["data"]["values"], values);
        let mut spec = json!({
            "data": {"values": [{"ab": "1"}]},
            "mark": {"type": "text", "dx": {"expr": "datum['a' + 'b'] + 1"}},
            "encoding": {"x": {"field": "ab", "type": "quantitative"}}
        });
        let before = spec.clone();
        read_numbers(&mut spec).unwrap();
        assert_eq!(spec["data"], before["data"]);
    }
}
