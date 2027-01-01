//! Guarded selective decoding of large inline Vega-Lite tables.
//!
//! This only handles static bar/text/circle views over one root `data.values` table. Anything that
//! might read a column implicitly, or a row we cannot safely project, uses the ordinary decoder.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, value::RawValue};

const MIN_INPUT_BYTES: usize = 64 * 1024;
const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_REFERENCE_TEXT_BYTES: usize = 64 * 1024;
const MAX_DISTINCT_FIELDS: usize = 256;
const MAX_SPEC_DEPTH: usize = 32;

/// Decode only columns that a static chart can name. `None` means the ordinary parser must
/// handle the input, including its exact syntax or validation error.
pub(super) fn try_parse(json: &str) -> Option<Value> {
    // Reject common dynamic specs before the RawValue prepass scans their large table.
    const DYNAMIC_KEYS: [&str; 11] = [
        "\"datasets\"",
        "\"params\"",
        "\"selection\"",
        "\"facet\"",
        "\"tooltip\"",
        "\"condition\"",
        "\"test\"",
        "\"expr\"",
        "\"projection\"",
        "\"lookup\"",
        "\"url\"",
    ];
    if !(MIN_INPUT_BYTES..=MAX_INPUT_BYTES).contains(&json.len())
        || DYNAMIC_KEYS.iter().any(|key| json.contains(key))
        || !["\"bar\"", "\"text\"", "\"circle\"", "\"rect\"", "\"area\""]
            .iter()
            .any(|mark| json.contains(mark))
    {
        return None;
    }
    // RawValue validates the JSON but borrows the large table rather than building its maps.
    let raw: BTreeMap<String, &RawValue> = serde_json::from_str(json).ok()?;
    let data = raw.get("data")?.get();
    // Avoid a second decoding pass that would fail on the common compact forms of nested
    // values. A false positive only selects the ordinary decoder.
    let rows = data.split_once('[')?.1;
    if !rows.trim_start().starts_with('{') || rows.contains("\":[") || rows.contains("\":{") {
        return None;
    }
    let mut without_data = Map::new();
    for (key, value) in raw {
        if key != "data" {
            without_data.insert(key, serde_json::from_str(value.get()).ok()?);
        }
    }
    let without_data = Value::Object(without_data);
    let mut marks = 0;
    if !static_views(&without_data, 0, &mut marks) || marks == 0 {
        return None;
    }
    let mut text = super::columns::reference_text(&without_data)?;
    // The ordinary column pass also sees these two envelope keys.
    text.push_str("data\nvalues\n");
    if text.len() > MAX_REFERENCE_TEXT_BYTES {
        return None;
    }

    let mut selector = Selector {
        text,
        decisions: HashMap::new(),
    };
    let mut decoder = serde_json::Deserializer::from_str(json);
    let value = RootSeed {
        selector: &mut selector,
    }
    .deserialize(&mut decoder)
    .ok()?;
    decoder.end().ok()?;
    Some(value)
}

/// Only transforms whose input fields are named literally in the spec can use the projected
/// source rows. Other transform operations retain the ordinary input decoder.
fn static_transforms(value: &Value) -> bool {
    let Some(steps) = value.as_array() else {
        return false;
    };
    steps.iter().all(|step| {
        let Some(step) = step.as_object() else {
            return false;
        };
        if let Some(filter) = step.get("filter") {
            if step.len() != 1 {
                return false;
            }
            return match filter {
                Value::Object(filter) => {
                    let Some(tests) = filter.get("and").and_then(Value::as_array) else {
                        return false;
                    };
                    filter.len() == 1
                        && !tests.is_empty()
                        && tests.iter().all(|test| {
                            test.as_object().is_some_and(|test| {
                                test.len() == 2
                                    && test.get("field").is_some_and(Value::is_string)
                                    && test.get("valid") == Some(&Value::Bool(true))
                            })
                        })
                }
                Value::String(filter) => filter
                    .strip_prefix("datum.")
                    .and_then(|field| field.strip_suffix(" !== null"))
                    .is_some_and(|field| {
                        !field.is_empty()
                            && field
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    }),
                _ => false,
            };
        }
        if let Some(aggregate) = step.get("aggregate") {
            let Some(measures) = aggregate.as_array() else {
                return false;
            };
            let Some(groupby) = step.get("groupby").and_then(Value::as_array) else {
                return false;
            };
            return step.len() == 2
                && !measures.is_empty()
                && groupby.iter().all(Value::is_string)
                && measures.iter().all(|measure| {
                    measure.as_object().is_some_and(|measure| {
                        (measure.len() == 2 || measure.len() == 3)
                            && measure.get("op").and_then(Value::as_str) == Some("count")
                            && measure.get("as").is_some_and(Value::is_string)
                            && measure
                                .get("field")
                                .is_none_or(|field| field.as_str() == Some("*"))
                    })
                });
        }
        if step.contains_key("bin") {
            return step.len() == 3
                && step.get("bin") == Some(&Value::Bool(true))
                && step.get("field").is_some_and(Value::is_string)
                && step.get("as").is_some_and(Value::is_string);
        }
        if let Some(window) = step.get("window") {
            let Some(window) = window.as_array() else {
                return false;
            };
            let Some(sort) = step.get("sort").and_then(Value::as_array) else {
                return false;
            };
            let Some(frame) = step.get("frame").and_then(Value::as_array) else {
                return false;
            };
            return step.len() == 3
                && sort.len() == 1
                && sort[0].as_object().is_some_and(|sort| {
                    sort.len() == 1 && sort.get("field").is_some_and(Value::is_string)
                })
                && window.len() == 1
                && window[0].as_object().is_some_and(|measure| {
                    measure.len() == 3
                        && measure.get("op").and_then(Value::as_str) == Some("sum")
                        && measure.get("field").is_some_and(Value::is_string)
                        && measure.get("as").is_some_and(Value::is_string)
                })
                && frame.as_slice() == [Value::Null, Value::from(0)];
        }
        false
    })
}

fn static_views(node: &Value, depth: usize, marks: &mut usize) -> bool {
    if depth > MAX_SPEC_DEPTH {
        return false;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .all(|item| static_views(item, depth + 1, marks)),
        Value::Object(object) => object.iter().all(|(key, value)| {
            if matches!(
                key.as_str(),
                "data"
                    | "datasets"
                    | "params"
                    | "selection"
                    | "facet"
                    | "tooltip"
                    | "condition"
                    | "test"
                    | "expr"
                    | "projection"
                    | "lookup"
                    | "url"
            ) {
                return false;
            }
            if key == "transform" {
                return depth == 0 && static_transforms(value);
            }
            if key == "mark" {
                let mark = match value {
                    Value::String(mark) => Some(mark.as_str()),
                    Value::Object(mark) => {
                        let kind = mark.get("type").and_then(Value::as_str);
                        if kind.is_some()
                            && mark
                                .values()
                                .any(|value| value.is_array() || value.is_object())
                        {
                            return false;
                        }
                        kind
                    }
                    _ => return false,
                };
                if let Some(mark) = mark {
                    if !matches!(mark, "bar" | "text" | "circle" | "rect" | "area") {
                        return false;
                    }
                    *marks += 1;
                }
            }
            static_views(value, depth + 1, marks)
        }),
        _ => true,
    }
}

struct Selector {
    text: String,
    decisions: HashMap<String, bool>,
}

impl Selector {
    fn keeps(&mut self, name: &str) -> Option<bool> {
        if let Some(&keeps) = self.decisions.get(name) {
            return Some(keeps);
        }
        if self.decisions.len() >= MAX_DISTINCT_FIELDS {
            return None;
        }
        let keeps = super::columns::name_is_read(&self.text, name);
        self.decisions.insert(name.to_owned(), keeps);
        Some(keeps)
    }
}

struct RootSeed<'a> {
    selector: &'a mut Selector,
}

impl<'de> DeserializeSeed<'de> for RootSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<Value, D::Error> {
        decoder.deserialize_map(RootVisitor {
            selector: self.selector,
        })
    }
}

struct RootVisitor<'a> {
    selector: &'a mut Selector,
}

impl<'de> Visitor<'de> for RootVisitor<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a Vega-Lite object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Value, A::Error> {
        let mut output = Map::new();
        let mut saw_data = false;
        while let Some(key) = input.next_key::<String>()? {
            let value = if key == "data" {
                if saw_data {
                    return Err(A::Error::custom("duplicate data"));
                }
                saw_data = true;
                input.next_value_seed(DataSeed {
                    selector: &mut *self.selector,
                })?
            } else {
                input.next_value()?
            };
            output.insert(key, value);
        }
        if !saw_data {
            return Err(A::Error::custom("missing data"));
        }
        Ok(Value::Object(output))
    }
}

struct DataSeed<'a> {
    selector: &'a mut Selector,
}

impl<'de> DeserializeSeed<'de> for DataSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<Value, D::Error> {
        decoder.deserialize_map(DataVisitor {
            selector: self.selector,
        })
    }
}

struct DataVisitor<'a> {
    selector: &'a mut Selector,
}

impl<'de> Visitor<'de> for DataVisitor<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("data.values")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Value, A::Error> {
        let mut output = Map::new();
        let mut saw_values = false;
        while let Some(key) = input.next_key::<String>()? {
            if key != "values" || saw_values {
                return Err(A::Error::custom("data has other options"));
            }
            saw_values = true;
            output.insert(
                key,
                input.next_value_seed(RowsSeed {
                    selector: &mut *self.selector,
                })?,
            );
        }
        if !saw_values {
            return Err(A::Error::custom("missing values"));
        }
        Ok(Value::Object(output))
    }
}

struct RowsSeed<'a> {
    selector: &'a mut Selector,
}

impl<'de> DeserializeSeed<'de> for RowsSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<Value, D::Error> {
        decoder.deserialize_seq(RowsVisitor {
            selector: self.selector,
        })
    }
}

struct RowsVisitor<'a> {
    selector: &'a mut Selector,
}

impl<'de> Visitor<'de> for RowsVisitor<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("data.values array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> Result<Value, A::Error> {
        let mut output = Vec::new();
        while let Some(row) = input.next_element_seed(RowSeed {
            selector: &mut *self.selector,
        })? {
            output.push(row);
        }
        Ok(Value::Array(output))
    }
}

struct RowSeed<'a> {
    selector: &'a mut Selector,
}

impl<'de> DeserializeSeed<'de> for RowSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<Value, D::Error> {
        decoder.deserialize_map(RowVisitor {
            selector: self.selector,
        })
    }
}

struct RowVisitor<'a> {
    selector: &'a mut Selector,
}

impl<'de> Visitor<'de> for RowVisitor<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("data.values row object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Value, A::Error> {
        let mut output = Map::new();
        while let Some(key) = input.next_key::<&str>()? {
            let keeps = self
                .selector
                .keeps(key)
                .ok_or_else(|| A::Error::custom("too many distinct columns"))?;
            if keeps {
                output.insert(key.to_owned(), input.next_value()?);
            } else {
                input.next_value_seed(PrimitiveSeed)?;
            }
        }
        Ok(Value::Object(output))
    }
}

struct PrimitiveSeed;

impl<'de> DeserializeSeed<'de> for PrimitiveSeed {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<(), D::Error> {
        decoder.deserialize_any(PrimitiveVisitor)
    }
}

struct PrimitiveVisitor;

impl<'de> Visitor<'de> for PrimitiveVisitor {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a primitive unused value")
    }

    fn visit_unit<E: Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E: Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E: Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E: Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<(), A::Error> {
        Err(A::Error::custom("complex unused value"))
    }

    fn visit_map<A: MapAccess<'de>>(self, _: A) -> Result<(), A::Error> {
        Err(A::Error::custom("complex unused value"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::InputLimits;
    use serde_json::json;

    fn wide_layer() -> Value {
        let rows: Vec<_> = (0..800)
            .map(|i| {
                json!({
                    "genre": if i % 2 == 0 { "A" } else { "B" },
                    "rating": i % 10,
                    "unused_one": i,
                    "unused_two": "some other value",
                    "unused_three": i + 10,
                    "unused_four": "another unused value",
                    "unused_bool": i % 2 == 0,
                    "unused_negative": -(i as i64) - 1,
                    "unused_fraction": i as f64 + 0.25,
                    "unused_null": null
                })
            })
            .collect();
        json!({
            "data": {"values": rows},
            "encoding": {"y": {"field": "genre", "type": "nominal"}},
            "layer": [
                {"mark": "bar", "encoding": {"x": {"field": "rating", "aggregate": "mean"}}},
                {"mark": "text", "encoding": {"text": {"field": "genre"}, "detail": {"aggregate": "count"}}}
            ]
        })
    }

    #[test]
    fn wide_static_layer_decodes_only_referenced_columns() {
        let source = wide_layer().to_string();
        assert!(source.len() > 64 * 1024);
        let selected = try_parse(&source).expect("wide static layer uses selective decoding");
        let row = selected["data"]["values"][0].as_object().unwrap();
        assert_eq!(row.len(), 2);
        assert!(row.contains_key("genre"));
        assert!(row.contains_key("rating"));
    }

    #[test]
    fn transforms_and_complex_omitted_values_use_the_normal_decoder() {
        let mut spec = wide_layer();
        spec["transform"] = json!([{"filter": "datum.rating > 0"}]);
        assert!(try_parse(&spec.to_string()).is_none());
        spec.as_object_mut().unwrap().remove("transform");
        spec["data"]["values"][0]["unused_one"] = json!({"nested": 1});
        assert!(try_parse(&spec.to_string()).is_none());
        spec["data"]["values"][0]["unused_one"] = json!([1, 2]);
        assert!(try_parse(&spec.to_string()).is_none());
        spec["data"]["values"][0]["unused_one"] = json!(1);
        spec["data"]["format"] = json!({"parse": {"rating": "number"}});
        assert!(try_parse(&spec.to_string()).is_none());
        spec["data"].as_object_mut().unwrap().remove("format");
        spec["layer"][0]["data"] = json!({"values": [{"rating": 2}]});
        assert!(try_parse(&spec.to_string()).is_none());
        let escaped = wide_layer()
            .to_string()
            .replace("\"unused_one\"", "\"\\u0075nused_one\"");
        assert!(try_parse(&escaped).is_none());
        let mut unsupported_mark = wide_layer();
        unsupported_mark["layer"][1]["mark"] = json!("line");
        assert!(try_parse(&unsupported_mark.to_string()).is_none());
    }

    #[test]
    fn size_and_row_shape_limits_fall_back() {
        assert!(try_parse(r#"{"mark":"bar"}"#).is_none());
        let mut large = wide_layer();
        large["description"] = json!("x".repeat(MAX_INPUT_BYTES));
        assert!(try_parse(&large.to_string()).is_none());
        let mut long_description = wide_layer();
        long_description["description"] = json!("x".repeat(MAX_REFERENCE_TEXT_BYTES));
        assert!(try_parse(&long_description.to_string()).is_none());
        let mut scalar_row = wide_layer();
        scalar_row["data"]["values"][0] = json!(1);
        assert!(try_parse(&scalar_row.to_string()).is_none());
        let mut many_fields = wide_layer();
        let first = many_fields["data"]["values"][0].as_object_mut().unwrap();
        for i in 0..MAX_DISTINCT_FIELDS {
            first.insert(format!("extra_{i}"), json!(i));
        }
        assert!(try_parse(&many_fields.to_string()).is_none());
    }

    #[test]
    fn envelope_names_and_derived_collision_names_are_retained() {
        let mut spec = wide_layer();
        spec["data"]["values"][0]["data"] = json!(1);
        spec["data"]["values"][0]["values"] = json!(2);
        spec["data"]["values"][0]["rating (binned)"] = json!(3);
        let selected = try_parse(&spec.to_string()).unwrap();
        let row = selected["data"]["values"][0].as_object().unwrap();
        assert!(row.contains_key("data"));
        assert!(row.contains_key("values"));
        assert!(row.contains_key("rating (binned)"));
    }

    #[test]
    fn invalid_number_in_an_omitted_column_uses_the_normal_error() {
        let source = wide_layer().to_string();
        let overflow = source.replacen("\"unused_one\":0", "\"unused_one\":1e400", 1);
        assert_ne!(overflow, source);
        assert!(try_parse(&overflow).is_none());
        let expected = serde_json::from_str::<Value>(&overflow)
            .unwrap_err()
            .to_string();
        assert_eq!(super::super::parse(&overflow, false).unwrap_err(), expected);
    }

    fn compare_paths(source: &str, strict: bool, limits: &InputLimits) {
        let full: Value = serde_json::from_str(source).unwrap();
        let baseline = super::super::parse_value_with_limits(full, strict, limits);
        let selected = super::super::parse_with_limits(source, strict, limits);
        // Some IR fields contain NaN sentinels, for which PartialEq is not reflexive.
        assert_eq!(format!("{selected:?}"), format!("{baseline:?}"));
        #[cfg(feature = "default-font")]
        if let (Ok(chart), Ok(baseline)) = (selected, baseline) {
            assert_eq!(
                crate::render::render_chart(&chart),
                crate::render::render_chart(&baseline)
            );
            assert_eq!(
                crate::raster_direct::render_chart_to_png_default(&chart, 1.0).unwrap(),
                crate::raster_direct::render_chart_to_png_default(&baseline, 1.0).unwrap()
            );
        }
    }

    #[test]
    fn selected_and_full_paths_render_the_same_layer_and_repeat() {
        let layer = wide_layer().to_string();
        assert!(try_parse(&layer).is_some());
        let values: Vec<_> = (0..800)
            .map(|i| {
                json!({
                    "genre": if i % 2 == 0 { "A" } else { "B" },
                    "gross_a": i,
                    "gross_b": i + 10,
                    "unused_one": "some other value",
                    "unused_two": i + 20,
                    "unused_three": "another unused value"
                })
            })
            .collect();
        let repeat = json!({
            "data": {"values": values},
            "repeat": {"layer": ["gross_a", "gross_b"]},
            "spec": {
                "mark": "bar",
                "encoding": {
                    "x": {"field": "genre", "type": "nominal"},
                    "y": {"field": {"repeat": "layer"}, "aggregate": "sum", "type": "quantitative"},
                    "color": {"datum": {"repeat": "layer"}},
                    "xOffset": {"datum": {"repeat": "layer"}}
                }
            }
        })
        .to_string();
        assert!(try_parse(&repeat).is_some());
        for source in [&layer, &repeat] {
            for strict in [false, true] {
                compare_paths(source, strict, &InputLimits::default());
            }
        }
    }

    #[test]
    fn static_binned_circle_keeps_only_its_position_fields() {
        let mut circle = wide_layer();
        circle.as_object_mut().unwrap().remove("layer");
        circle.as_object_mut().unwrap().remove("encoding");
        circle["mark"] = json!("circle");
        circle["encoding"] = json!({
            "x": {"field": "rating", "bin": true},
            "y": {"field": "unused_one", "bin": true},
            "size": {"aggregate": "count"}
        });
        let source = circle.to_string();
        let selected = try_parse(&source).expect("static binned circle uses selective decoding");
        assert_eq!(selected["data"]["values"][0].as_object().unwrap().len(), 2);
        compare_paths(&source, false, &InputLimits::default());
    }

    #[test]
    fn static_filter_aggregate_bin_and_window_keep_source_fields() {
        let data = wide_layer()["data"].clone();
        let rect = json!({
            "data": data,
            "transform": [{"filter": {"and": [
                {"field": "rating", "valid": true},
                {"field": "unused_one", "valid": true}
            ]}}],
            "mark": "rect",
            "encoding": {
                "x": {"field": "rating", "bin": true},
                "y": {"field": "unused_one", "bin": true},
                "color": {"aggregate": "count"}
            }
        });
        let data = wide_layer()["data"].clone();
        let area = json!({
            "data": data,
            "transform": [
                {"aggregate": [{"op": "count", "field": "*", "as": "count"}], "groupby": ["rating"]},
                {"sort": [{"field": "rating"}], "window": [{"op": "sum", "field": "count", "as": "Cumulative Count"}], "frame": [null, 0]}
            ],
            "mark": "area",
            "encoding": {
                "x": {"field": "rating", "type": "quantitative"},
                "y": {"field": "Cumulative Count", "type": "quantitative"}
            }
        });
        let data = wide_layer()["data"].clone();
        let layered = json!({
            "data": data,
            "transform": [
                {"bin": true, "field": "rating", "as": "bin_rating"},
                {"aggregate": [{"op": "count", "as": "count"}], "groupby": ["bin_rating", "bin_rating_end"]},
                {"filter": "datum.bin_rating !== null"},
                {"sort": [{"field": "bin_rating"}], "window": [{"op": "sum", "field": "count", "as": "Cumulative Count"}], "frame": [null, 0]}
            ],
            "encoding": {
                "x": {"field": "bin_rating", "type": "quantitative", "bin": "binned", "scale": {"zero": false}},
                "x2": {"field": "bin_rating_end"}
            },
            "layer": [
                {"mark": "bar", "encoding": {"y": {"field": "Cumulative Count", "type": "quantitative"}}},
                {"mark": "bar", "encoding": {"y": {"field": "count", "type": "quantitative"}}}
            ]
        });
        for spec in [rect, area, layered] {
            let source = spec.to_string();
            assert!(
                try_parse(&source).is_some(),
                "static transform should select columns"
            );
            compare_paths(&source, false, &InputLimits::default());
            compare_paths(&source, true, &InputLimits::default());
        }
    }

    #[test]
    fn other_transform_shapes_use_the_normal_decoder() {
        let transforms = [
            json!([{"calculate": "datum.rating * 2", "as": "twice"}]),
            json!([{"filter": {"or": [{"field": "rating", "valid": true}]}}]),
            json!([{"aggregate": [{"op": "sum", "field": "rating", "as": "total"}], "groupby": ["genre"]}]),
            json!([{"bin": {"maxbins": 10}, "field": "rating", "as": "bin_rating"}]),
            json!([{"sort": [{"field": "rating"}], "window": [{"op": "rank", "as": "rank"}], "frame": [null, 0]}]),
        ];
        for transform in transforms {
            let mut spec = wide_layer();
            spec["transform"] = transform;
            assert!(try_parse(&spec.to_string()).is_none());
        }
        let mut child_transform = wide_layer();
        child_transform["layer"][0]["transform"] =
            json!([{"filter": {"and": [{"field": "rating", "valid": true}]}}]);
        assert!(try_parse(&child_transform.to_string()).is_none());
    }

    #[test]
    fn styled_layer_keeps_static_sort_and_detail_fields() {
        let mut spec = wide_layer();
        spec["config"] = json!({"mark": {"invalid": null}});
        spec["layer"][0]["mark"] = json!({"type": "bar", "color": "#ddd"});
        spec["layer"][1]["mark"] = json!({"type": "text", "align": "left", "x": 5});
        spec["layer"][0]["encoding"]["x"]["sort"] =
            json!({"field": "unused_one", "op": "sum", "order": "descending"});
        spec["layer"][0]["encoding"]["detail"] =
            json!([{"field": "unused_three", "type": "nominal"}]);
        let source = spec.to_string();
        let selected = try_parse(&source).unwrap();
        let row = selected["data"]["values"][0].as_object().unwrap();
        assert!(row.contains_key("unused_one"));
        assert!(row.contains_key("unused_three"));
        compare_paths(&source, false, &InputLimits::default());
    }

    #[test]
    fn collision_errors_and_input_limits_match_full_decoding() {
        let mut spec = json!({
            "mark": "bar",
            "data": wide_layer()["data"],
            "encoding": {
                "x": {"field": "rating", "bin": true},
                "y": {"aggregate": "count"}
            }
        });
        spec["data"]["values"][0]["rating (binned)"] = json!(9);
        let source = spec.to_string();
        let selected = try_parse(&source).unwrap();
        assert!(selected["data"]["values"][0]["rating (binned)"].is_number());
        compare_paths(&source, false, &InputLimits::default());

        let limits = InputLimits {
            max_total_data_points: 799,
            ..InputLimits::default()
        };
        compare_paths(&wide_layer().to_string(), false, &limits);

        let mut unknown = wide_layer();
        unknown["unknown"] = json!(true);
        compare_paths(&unknown.to_string(), true, &InputLimits::default());
        let malformed = format!("{}x", wide_layer());
        assert!(try_parse(&malformed).is_none());
        let expected = serde_json::from_str::<Value>(&malformed)
            .unwrap_err()
            .to_string();
        assert_eq!(
            super::super::parse(&malformed, false).unwrap_err(),
            expected
        );
    }
}
