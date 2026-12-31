//! Turns the data that a spec names or generates into inline records.
//!
//! Runs before everything else, so that all other passes find `data.values` with records:
//! - `data.name` takes the records of `datasets`,
//! - `data.sequence` counts them out,
//! - values that are not objects, such as `[1, 2]`, become records with the field `data`.

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use super::expr::Meter;
use super::transform::json_bytes;
use crate::guard::InputLimits;
use crate::temporal::bounded_error_fragment;

/// Deeper views are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;
const VIEW_LISTS: [&str; 4] = ["layer", "hconcat", "vconcat", "concat"];

/// Bytes of a record with one short field.
const RECORD_BYTES: usize = 480;

/// Takes `datasets` out of `spec` and gives every view its records.
pub(super) fn inline_sources(
    spec: &mut Value,
    strict: bool,
    limits: &InputLimits,
) -> Result<(), String> {
    let mut datasets = match spec
        .as_object_mut()
        .and_then(|spec| spec.shift_remove("datasets"))
    {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(datasets)) => datasets,
        Some(_) => return Err("datasets must be an object".into()),
    };
    let meter = Meter::new();
    for records in datasets.values_mut() {
        write_records(records, &meter).map_err(|_| "datasets: too much data".to_owned())?;
    }
    let mut sources = Sources {
        datasets,
        strict,
        limits,
        meter,
        counted: 0,
        parses: HashMap::new(),
    };
    sources.visit(spec, false, "", 0)
}

/// Drops the names of inline data, once the lookups no longer need them to tell equal
/// records apart.
pub(super) fn drop_names(view: &mut Value, depth: usize) {
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    if let Some(data) = view.get_mut("data").and_then(Value::as_object_mut)
        && data.contains_key("values")
        && data.get("name").is_some_and(Value::is_string)
    {
        data.shift_remove("name");
    }
    for key in VIEW_LISTS {
        let views = view.get_mut(key).and_then(Value::as_array_mut);
        for child in views.into_iter().flatten() {
            drop_names(child, depth + 1);
        }
    }
    if let Some(child) = view.get_mut("spec") {
        drop_names(child, depth + 1);
    }
}

/// Writes the values that are not objects as records.
fn write_records(values: &mut Value, meter: &Meter) -> Result<(), String> {
    for value in values.as_array_mut().into_iter().flatten() {
        if !value.is_object() && !value.is_array() {
            meter.allocate(RECORD_BYTES)?;
            *value = json!({"data": value.take()});
        }
    }
    Ok(())
}

struct Sources<'a> {
    datasets: Map<String, Value>,
    strict: bool,
    limits: &'a InputLimits,
    /// Every view takes a copy of its dataset.
    meter: Meter,
    /// The records of all sequences so far.
    counted: usize,
    /// How the first view with each dataset reads its fields.
    parses: HashMap<String, Option<Value>>,
}

impl Sources<'_> {
    /// `is_parsed` tells whether the data of a view above has a `format.parse`.
    fn visit(
        &mut self,
        view: &mut Value,
        mut is_parsed: bool,
        path: &str,
        depth: usize,
    ) -> Result<(), String> {
        let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(());
        };
        let place = |key: &str| match path {
            "" => key.to_owned(),
            path => format!("{path}.{key}"),
        };
        if let Some(data) = view.get_mut("data").filter(|data| !data.is_null()) {
            self.fill(data, is_parsed, &place("data"))?;
            is_parsed = parse_of(data).is_some();
        }
        let steps = view.get_mut("transform").and_then(Value::as_array_mut);
        for (index, step) in steps.into_iter().flatten().enumerate() {
            let data = step.get_mut("from").and_then(|from| from.get_mut("data"));
            if let Some(data) = data {
                let path = place(&format!("transform[{index}].from.data"));
                if data.get("sequence").is_some_and(|given| !given.is_null()) {
                    return Err(format!("{path}.sequence is not supported"));
                }
                self.fill(data, false, &path)?;
            }
        }
        for key in VIEW_LISTS {
            let views = view.get_mut(key).and_then(Value::as_array_mut);
            for (index, child) in views.into_iter().flatten().enumerate() {
                let path = place(&format!("{key}[{index}]"));
                self.visit(child, is_parsed, &path, depth + 1)?;
            }
        }
        match view.get_mut("spec") {
            Some(child) => self.visit(child, is_parsed, &place("spec"), depth + 1),
            None => Ok(()),
        }
    }

    fn fill(&mut self, data: &mut Value, is_parsed: bool, path: &str) -> Result<(), String> {
        let parse = parse_of(data).cloned();
        let Some(data) = data.as_object_mut() else {
            return Ok(());
        };
        let is_given = |key: &str| data.get(key).is_some_and(|value| !value.is_null());
        let name = data.get("name").and_then(Value::as_str);
        let name = name.filter(|name| !name.is_empty()).map(str::to_owned);
        let dataset = name.as_ref().and_then(|name| self.datasets.get(name));
        if let (Some(name), Some(records)) = (&name, dataset) {
            // GeoJSON is an object.
            if !records.is_array() && !records.is_object() {
                let name = bounded_error_fragment(name);
                return Err(format!("datasets.{name} must be an array of records"));
            }
            // Vega fills all data of a name with its dataset.
            for key in ["url", "sequence"] {
                if is_given(key) {
                    let name = bounded_error_fragment(name);
                    return Err(format!(
                        "{path}.{key} cannot have the name of datasets.{name}"
                    ));
                }
            }
            // Vega-Lite reads each dataset once, so that its views share the conversions.
            let first = self
                .parses
                .entry(name.clone())
                .or_insert_with(|| parse.clone());
            if *first != parse || is_parsed {
                return Err(format!(
                    "{path}.name: views that read one of the datasets with another format.parse, \
                     or below data with one, are not supported yet"
                ));
            }
            self.meter
                .allocate(json_bytes(records))
                .map_err(|_| format!("{path}.name: the views copy too much data"))?;
            let records = records.clone();
            data.insert("values".into(), records);
        } else if !is_given("values") && !is_given("url") {
            if is_given("sequence") {
                let sequence = data.shift_remove("sequence").unwrap_or_default();
                let records = self.count_out(&sequence, &format!("{path}.sequence"))?;
                data.insert("values".into(), records);
                // Vega-Lite reads generated numbers as they are.
                data.shift_remove("format");
            } else if let Some(name) = name {
                let name = bounded_error_fragment(&name);
                return Err(format!("{path}.name: there is no {name:?} in datasets"));
            }
        }
        data.get_mut("values").map_or(Ok(()), |values| {
            write_records(values, &self.meter).map_err(|_| format!("{path}.values: too much data"))
        })
    }

    fn count_out(&mut self, sequence: &Value, path: &str) -> Result<Value, String> {
        let object = sequence
            .as_object()
            .ok_or_else(|| format!("{path} must be an object"))?;
        if self.strict {
            super::check_object(object, &["start", "stop", "step", "as"], path)?;
        }
        let number = |key: &str| match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_f64()
                .map(Some)
                .ok_or_else(|| format!("{path}.{key} must be a number")),
        };
        let required =
            |key: &str| number(key)?.ok_or_else(|| format!("{path}.{key} must be a number"));
        let (start, stop) = (required("start")?, required("stop")?);
        // Vega takes 0 for no step given.
        let step = number("step")?.filter(|step| *step != 0.0).unwrap_or(1.0);
        let field = match object.get("as") {
            None | Some(Value::Null) => "data",
            Some(name) => name
                .as_str()
                .map(|name| if name.is_empty() { "data" } else { name })
                .ok_or_else(|| format!("{path}.as must be a string"))?,
        };
        let count = ((stop - start) / step).ceil().max(0.0);
        let max = self.limits.max_total_data_points;
        // Not a number, if the difference is out of range.
        if count.is_nan() || count > max.saturating_sub(self.counted) as f64 {
            return Err(format!(
                "{path} gives more records than are left of max_total_data_points ({max})"
            ));
        }
        self.counted += count as usize;
        self.meter
            .allocate((count as usize).saturating_mul(RECORD_BYTES + field.len()))
            .map_err(|_| format!("{path}: the views generate too much data"))?;
        let records = (0..count as usize).map(|index| json!({field: start + index as f64 * step}));
        Ok(records.collect())
    }
}

/// How `data` reads its fields, if it says so.
fn parse_of(data: &Value) -> Option<&Value> {
    data.get("format")?.get("parse")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(mut spec: Value) -> Result<Value, String> {
        inline_sources(&mut spec, true, &InputLimits::default())?;
        drop_names(&mut spec, 0);
        Ok(spec)
    }

    #[test]
    fn named_data_comes_from_the_datasets() {
        let spec = json!({
            "datasets": {"a": [{"v": 1}], "b": [2], "c": [3]},
            "data": {"name": "a"},
            "hconcat": [
                {"mark": "bar", "data": {"name": "b", "format": {"parse": {"data": "date"}}}},
                {"facet": {"field": "v"}, "spec": {"mark": "bar", "data": {"name": "a"}}},
                {"transform": [{"lookup": "v", "from": {"data": {"name": "c"}, "key": "data"}}]},
            ],
        });
        assert_eq!(
            inline(spec).unwrap(),
            json!({
                "data": {"values": [{"v": 1}]},
                "hconcat": [
                    {
                        "mark": "bar",
                        "data": {"values": [{"data": 2}], "format": {"parse": {"data": "date"}}},
                    },
                    {
                        "facet": {"field": "v"},
                        "spec": {"mark": "bar", "data": {"values": [{"v": 1}]}},
                    },
                    {
                        "transform": [{
                            "lookup": "v",
                            "from": {"data": {"name": "c", "values": [{"data": 3}]}, "key": "data"},
                        }],
                    },
                ],
            })
        );
        let error = inline(json!({"layer": [{"data": {"name": "c"}}]})).unwrap_err();
        assert_eq!(error, r#"layer[0].data.name: there is no "c" in datasets"#);
        // A name that no dataset has is only a name.
        assert_eq!(
            inline(json!({"data": {"name": "c", "values": [{"v": 1}]}})).unwrap(),
            json!({"data": {"values": [{"v": 1}]}})
        );
    }

    #[test]
    fn views_of_a_dataset_read_it_alike() {
        let view = |parse: Value| json!({"data": {"name": "a", "format": {"parse": parse}}});
        let date = json!({"d": "date"});
        let concat = |views: Value| inline(json!({"datasets": {"a": [1]}, "hconcat": views}));
        assert!(concat(json!([view(date.clone()), view(date.clone())])).is_ok());
        for views in [
            json!([view(date.clone()), {"data": {"name": "a"}}]),
            json!([view(date.clone()), view(json!({"d": "utc:%Y"}))]),
            json!([{"data": {"values": [], "format": {"parse": date}}, "layer": [
                {"data": {"name": "a"}},
            ]}]),
        ] {
            let error = concat(views).unwrap_err();
            assert!(error.contains("another format.parse"), "{error}");
        }
    }

    #[test]
    fn plain_values_become_records() {
        assert_eq!(
            inline(json!({"data": {"values": [1, "a", null, true, {"b": 2}, [3]]}})).unwrap(),
            json!({"data": {"values": [
                {"data": 1}, {"data": "a"}, {"data": null}, {"data": true}, {"b": 2}, [3],
            ]}})
        );
    }

    #[test]
    fn sequences_are_counted_out() {
        let values = |sequence: Value| {
            inline(json!({"data": {"sequence": sequence}})).map(|spec| spec["data"].clone())
        };
        for (sequence, expected) in [
            (
                json!({"start": 0, "stop": 1, "step": 0.4, "as": "x"}),
                json!([{"x": 0.0}, {"x": 0.4}, {"x": 0.8}]),
            ),
            (
                json!({"start": 2, "stop": 0, "step": -1}),
                json!([{"data": 2.0}, {"data": 1.0}]),
            ),
            (
                json!({"start": 0, "stop": 2, "step": 0}),
                json!([{"data": 0.0}, {"data": 1.0}]),
            ),
            (json!({"start": 2, "stop": 0}), json!([])),
        ] {
            assert_eq!(values(sequence).unwrap(), json!({"values": expected}));
        }
        for sequence in [
            json!({"start": 0, "stop": 1e300}),
            json!({"start": 0, "stop": 1, "step": 1e-9}),
            json!({"start": -1.7e308, "stop": 1.7e308}),
            json!({"start": 0}),
            json!({"start": "0", "stop": 1}),
            json!({"start": 0, "stop": 1, "by": 1}),
            json!(3),
        ] {
            assert!(values(sequence.clone()).is_err(), "{sequence}");
        }
    }

    #[test]
    fn sequences_are_limited_together() {
        let view = json!({"data": {"sequence": {"start": 0, "stop": 60_000}}});
        let error = inline(json!({"layer": vec![view; 20]})).unwrap_err();
        assert!(error.contains("].data.sequence"), "{error}");
    }

    #[test]
    fn copies_of_a_dataset_are_limited() {
        let views: Vec<Value> = (0..2_000).map(|_| json!({"data": {"name": "a"}})).collect();
        let records: Vec<Value> = (0..20_000).map(|index| json!({"v": index})).collect();
        let error = inline(json!({"datasets": {"a": records}, "layer": views})).unwrap_err();
        assert!(error.ends_with("the views copy too much data"), "{error}");
    }
}
