//! Turns the data that a spec names or generates into inline records.
//!
//! Runs before everything else, so that all other passes find `data.values` with records:
//! - `data.name` takes the records of `datasets`,
//! - `data.sequence` counts them out,
//! - values that are not objects, such as `[1, 2]`, become records with the field `data`.

use serde_json::{Map, Value, json};

use super::expr::Meter;
use super::transform::json_bytes;
use crate::guard::InputLimits;
use crate::temporal::bounded_error_fragment;

/// Deeper views are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;
const VIEW_LISTS: [&str; 4] = ["layer", "hconcat", "vconcat", "concat"];

/// Takes `datasets` out of `spec` and gives every view its records.
pub(super) fn inline_sources(
    spec: &mut Value,
    strict: bool,
    limits: &InputLimits,
) -> Result<(), String> {
    let datasets = match spec
        .as_object_mut()
        .and_then(|spec| spec.shift_remove("datasets"))
    {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(datasets)) => datasets,
        Some(_) => return Err("datasets must be an object".into()),
    };
    let sources = Sources {
        datasets,
        strict,
        limits,
        meter: Meter::new(),
    };
    sources.visit(spec, "", 0)
}

struct Sources<'a> {
    datasets: Map<String, Value>,
    strict: bool,
    limits: &'a InputLimits,
    /// Every view takes a copy of its dataset.
    meter: Meter,
}

impl Sources<'_> {
    fn visit(&self, view: &mut Value, path: &str, depth: usize) -> Result<(), String> {
        let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
            return Ok(());
        };
        let place = |key: &str| match path {
            "" => key.to_owned(),
            path => format!("{path}.{key}"),
        };
        if let Some(data) = view.get_mut("data") {
            self.fill(data, &place("data"))?;
        }
        let steps = view.get_mut("transform").and_then(Value::as_array_mut);
        for (index, step) in steps.into_iter().flatten().enumerate() {
            if let Some(data) = step.get_mut("from").and_then(|from| from.get_mut("data")) {
                self.fill(data, &place(&format!("transform[{index}].from.data")))?;
            }
        }
        for key in VIEW_LISTS {
            let views = view.get_mut(key).and_then(Value::as_array_mut);
            for (index, child) in views.into_iter().flatten().enumerate() {
                self.visit(child, &place(&format!("{key}[{index}]")), depth + 1)?;
            }
        }
        match view.get_mut("spec") {
            Some(child) => self.visit(child, &place("spec"), depth + 1),
            None => Ok(()),
        }
    }

    fn fill(&self, data: &mut Value, path: &str) -> Result<(), String> {
        let Some(data) = data.as_object_mut() else {
            return Ok(());
        };
        let is_given = |key: &str| data.get(key).is_some_and(|value| !value.is_null());
        let has_records = is_given("values") || is_given("url");
        if !has_records && is_given("sequence") {
            let sequence = data.shift_remove("sequence").unwrap_or_default();
            let records = self.count_out(&sequence, &format!("{path}.sequence"))?;
            data.insert("values".into(), records);
        } else if !has_records && let Some(name) = data.get("name").and_then(Value::as_str) {
            let records = self.datasets.get(name).ok_or_else(|| {
                let name = bounded_error_fragment(name);
                format!("{path}.name: there is no {name:?} in datasets")
            })?;
            self.meter
                .allocate(json_bytes(records))
                .map_err(|_| format!("{path}.name: the views copy too much data"))?;
            let records = records.clone();
            data.insert("values".into(), records);
        }
        if data.get("values").is_some() && data.get("name").is_none_or(Value::is_string) {
            data.shift_remove("name");
        }
        let values = data.get_mut("values").and_then(Value::as_array_mut);
        for value in values.into_iter().flatten() {
            if !value.is_object() && !value.is_array() {
                *value = json!({"data": value.take()});
            }
        }
        Ok(())
    }

    fn count_out(&self, sequence: &Value, path: &str) -> Result<Value, String> {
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
                .ok_or_else(|| format!("{path}.as must be a string"))?,
        };
        let count = ((stop - start) / step).ceil().max(0.0);
        let max = self.limits.max_total_data_points;
        // Not a number, if the difference is out of range.
        if count.is_nan() || count > max as f64 {
            return Err(format!(
                "{path} gives more records than max_total_data_points ({max})"
            ));
        }
        self.meter
            .allocate((count as usize).saturating_mul(128 + field.len()))
            .map_err(|_| format!("{path}: the views generate too much data"))?;
        let records = (0..count as usize).map(|index| json!({field: start + index as f64 * step}));
        Ok(records.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(mut spec: Value) -> Result<Value, String> {
        inline_sources(&mut spec, true, &InputLimits::default()).map(|()| spec)
    }

    #[test]
    fn named_data_comes_from_the_datasets() {
        let spec = json!({
            "datasets": {"a": [{"v": 1}], "b": [2]},
            "data": {"name": "a"},
            "hconcat": [
                {"mark": "bar", "data": {"name": "b", "format": {"parse": {"data": "date"}}}},
                {"facet": {"field": "v"}, "spec": {"mark": "bar", "data": {"name": "a"}}},
                {"transform": [{"lookup": "v", "from": {"data": {"name": "b"}, "key": "data"}}]},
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
                            "from": {"data": {"values": [{"data": 2}]}, "key": "data"},
                        }],
                    },
                ],
            })
        );
        let error = inline(json!({"layer": [{"data": {"name": "c"}}]})).unwrap_err();
        assert_eq!(error, r#"layer[0].data.name: there is no "c" in datasets"#);
        // A name for data that is given is only a name.
        assert_eq!(
            inline(json!({"data": {"name": "c", "values": [{"v": 1}]}})).unwrap(),
            json!({"data": {"values": [{"v": 1}]}})
        );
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
    fn copies_of_a_dataset_are_limited() {
        let views: Vec<Value> = (0..2_000).map(|_| json!({"data": {"name": "a"}})).collect();
        let records: Vec<Value> = (0..20_000).map(|index| json!({"v": index})).collect();
        let error = inline(json!({"datasets": {"a": records}, "layer": views})).unwrap_err();
        assert!(error.ends_with("the views copy too much data"), "{error}");
    }
}
