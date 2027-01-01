//! Chart.js `parsing` keys and object data for bar and line datasets.
//!
//! Chart.js reads an object datum through the dataset's `parsing` keys (`xAxisKey`,
//! `yAxisKey`, dot-separated paths into nested objects). This module rewrites such data
//! into plain `{x, y}` points before the typed parse, so the rest of the frontend sees one
//! shape, and keeps each original datum's chartjs-plugin-datalabels text.

use serde_json::{Map, Value};

/// The label texts of the datasets whose data were rewritten, by dataset index.
pub(super) type RewrittenTexts = Vec<Option<Vec<Option<String>>>>;

/// Chart.js `_parsing` of one dataset: `false` turns parsing off, otherwise the keys.
enum Parsing<'a> {
    Disabled,
    Keys { x: &'a str, y: &'a str },
}

/// The dataset's parsing as Chart.js resolves its options: the dataset's own `parsing`,
/// then `options.parsing`, key by key when both are objects.
fn resolve_parsing<'a>(dataset: Option<&'a Value>, chart: Option<&'a Value>) -> Parsing<'a> {
    let present = |value: Option<&'a Value>| value.filter(|value| !value.is_null());
    let (dataset, chart) = (present(dataset), present(chart));
    let own = dataset.or(chart);
    if matches!(own, Some(Value::Bool(false))) {
        return Parsing::Disabled;
    }
    let key = |name: &str| {
        let lookup = |scope: Option<&'a Value>| {
            scope
                .and_then(Value::as_object)
                .and_then(|object| object.get(name))
                .and_then(Value::as_str)
        };
        // A dataset object falls back to the chart's keys; a non-object dataset value is
        // the resolved option itself, so the chart's keys do not apply.
        match dataset {
            Some(Value::Object(_)) => lookup(dataset).or_else(|| lookup(chart)),
            Some(_) => None,
            None => lookup(chart),
        }
    };
    Parsing::Keys {
        x: key("xAxisKey").unwrap_or("x"),
        y: key("yAxisKey").unwrap_or("y"),
    }
}

/// Whether the dataset's resolved parsing reads the default `x` / `y` keys (or is off).
pub(super) fn reads_default_keys(dataset: Option<&Value>, chart: Option<&Value>) -> bool {
    match resolve_parsing(dataset, chart) {
        Parsing::Disabled => true,
        Parsing::Keys { x, y } => x == "x" && y == "y",
    }
}

/// Chart.js `_splitKey`: a dot separates keys, a backslash before it escapes it.
fn split_key(key: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut pending = String::new();
    for part in key.split('.') {
        pending.push_str(part);
        if pending.ends_with('\\') {
            pending.pop();
            pending.push('.');
        } else {
            keys.push(std::mem::take(&mut pending));
        }
    }
    keys
}

/// Whether JavaScript treats the value as true.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `value[key]` for a JSON value; `None` is `undefined`.
fn property(value: &Value, key: &str) -> Option<Value> {
    match value {
        Value::Object(object) => object.get(key).cloned(),
        Value::Array(items) if key == "length" => Some(Value::from(items.len())),
        Value::Array(items) => array_index(key).and_then(|i| items.get(i).cloned()),
        Value::String(text) if key == "length" => Some(Value::from(text.encode_utf16().count())),
        // A string's indices are UTF-16 code units.
        Value::String(text) => array_index(key).and_then(|i| {
            let unit = text.encode_utf16().nth(i)?;
            Some(Value::String(String::from_utf16_lossy(&[unit])))
        }),
        _ => None,
    }
}

/// A canonical array index property name (`"1"`, not `"01"`).
fn array_index(key: &str) -> Option<usize> {
    key.parse::<usize>().ok().filter(|i| i.to_string() == key)
}

/// Chart.js `resolveObjectKey` for a key other than the default `x` / `y`: each step reads
/// `obj && obj[k]`, so a falsy value stops the walk and is the result.
fn resolve_key(item: &Value, key: &str) -> Option<Value> {
    // `keyResolvers` reads `x` / `y` directly (`o => o.x`), without the falsy stop.
    if matches!(key, "x" | "y") {
        return property(item, key);
    }
    let mut current = Some(item.clone());
    for part in split_key(key) {
        if part.is_empty() {
            break;
        }
        current = match current {
            Some(value) if truthy(&value) => property(&value, &part),
            other => other,
        };
    }
    current
}

/// JavaScript's `'' + value` for a JSON value.
pub(super) fn js_text(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => super::chartjs::js_number_text(number.as_f64().unwrap_or(0.0)),
        Value::String(text) => text.clone(),
        // Array.prototype.join writes null and undefined as empty strings.
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_text(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// chartjs-plugin-datalabels' default formatter: an object datum reads its `label`, then
/// its `r`, else lists its `key: value` pairs; `null` shows no label.
pub(super) fn datum_label_text(datum: &Value) -> Option<String> {
    match datum {
        Value::Null => None,
        Value::Object(object) => {
            let present = |key: &str| object.get(key).filter(|value| !value.is_null());
            Some(match present("label").or_else(|| present("r")) {
                Some(value) => js_text(value),
                None => object
                    .iter()
                    .map(|(key, value)| format!("{key}: {}", js_text(value)))
                    .collect::<Vec<_>>()
                    .join(", "),
            })
        }
        other => Some(js_text(other)),
    }
}

/// JavaScript `Object.keys` order: array-index keys ascending, then the rest as written.
pub(super) fn js_object_keys_order(map: Map<String, Value>) -> Vec<(String, Value)> {
    let array_index = |key: &str| {
        key.parse::<u32>()
            .ok()
            .filter(|index| *index != u32::MAX && index.to_string() == key)
    };
    let (mut indices, rest): (Vec<_>, Vec<_>) = map
        .into_iter()
        .partition(|(key, _)| array_index(key).is_some());
    indices.sort_by_key(|(key, _)| array_index(key));
    indices.extend(rest);
    indices
}

/// Chart.js `convertObjectDataToArray`: each key of an object `data` becomes a datum whose
/// index-axis coordinate is the key and whose value-axis coordinate is the entry.
pub(super) fn object_data_to_array(data: Map<String, Value>, horizontal: bool) -> Vec<Value> {
    let (index_key, value_key) = if horizontal { ("y", "x") } else { ("x", "y") };
    js_object_keys_order(data)
        .into_iter()
        .map(|(key, value)| {
            let mut datum = Map::with_capacity(2);
            datum.insert(index_key.to_owned(), Value::String(key));
            datum.insert(value_key.to_owned(), value);
            Value::Object(datum)
        })
        .collect()
}

/// Rewrites the bar and line datasets of a `bar` / `line` chart whose `parsing` names keys
/// other than `x` / `y` into `{x, y}` points, as Chart.js `parseObjectData` reads them.
///
/// Returns each rewritten dataset's label texts, taken from the original data.
/// `parsing: false` (pre-parsed internal data) is not supported: strict mode rejects it and
/// lenient mode parses the data as usual.
pub(super) fn apply_parsing_keys(spec: &mut Value, strict: bool) -> Result<RewrittenTexts, String> {
    let Some(root) = spec.as_object_mut() else {
        return Ok(Vec::new());
    };
    let root_type = root.get("type").and_then(Value::as_str).map(str::to_owned);
    if !matches!(root_type.as_deref(), Some("bar" | "line")) {
        return Ok(Vec::new());
    }
    let options = root.get("options").filter(|options| options.is_object());
    let horizontal = options
        .and_then(|options| options.get("indexAxis"))
        .and_then(Value::as_str)
        == Some("y");
    let chart_parsing = options.and_then(|options| options.get("parsing")).cloned();
    let chart_labels = options
        .and_then(|options| options.get("plugins"))
        .and_then(|plugins| plugins.get("datalabels"))
        .is_some_and(|labels| !labels.is_null() && labels != &Value::Bool(false));
    let Some(datasets) = root
        .get_mut("data")
        .and_then(|data| data.get_mut("datasets"))
        .and_then(Value::as_array_mut)
    else {
        return Ok(Vec::new());
    };
    let mut texts = Vec::with_capacity(datasets.len());
    for (index, dataset) in datasets.iter_mut().enumerate() {
        texts.push(None);
        let Some(dataset) = dataset.as_object_mut() else {
            continue;
        };
        let dataset_type = dataset
            .get("type")
            .and_then(Value::as_str)
            .or(root_type.as_deref());
        if !matches!(dataset_type, Some("bar" | "line")) {
            continue;
        }
        let (x_key, y_key) = match resolve_parsing(dataset.get("parsing"), chart_parsing.as_ref()) {
            Parsing::Disabled if strict => {
                return Err(format!(
                    "data.datasets[{index}]: `parsing: false` (pre-parsed data) is not supported yet"
                ));
            }
            // Lenient mode reads pre-parsed data as points under the default keys.
            Parsing::Disabled => ("x".to_owned(), "y".to_owned()),
            Parsing::Keys { x, y } => (x.to_owned(), y.to_owned()),
        };
        // Labelled data are rewritten even under the default keys, so the label texts
        // keep every field of the original datum, in order.
        let labelled = match dataset.get("datalabels") {
            Some(Value::Bool(false)) => false,
            Some(Value::Null) | None => chart_labels,
            Some(_) => true,
        };
        let explicit = dataset.get("parsing").is_some_and(Value::is_object)
            || chart_parsing.as_ref().is_some_and(Value::is_object);
        if x_key == "x" && y_key == "y" && !explicit && !labelled {
            continue;
        }
        let Some(data) = dataset.get_mut("data") else {
            continue;
        };
        // The plugin reads `dataset.data[index]` from an object `data` by key.
        let mut map_texts = None;
        if let Value::Object(map) = data {
            map_texts = Some(
                (0..map.len())
                    .map(|index| map.get(&index.to_string()).and_then(datum_label_text))
                    .collect::<Vec<_>>(),
            );
            *data = Value::Array(object_data_to_array(std::mem::take(map), horizontal));
        }
        let Value::Array(items) = data else {
            continue;
        };
        // Chart.js picks object parsing from the first datum.
        if !items.first().is_some_and(Value::is_object) {
            continue;
        }
        let mut labels = Vec::with_capacity(items.len());
        for (position, item) in items.iter_mut().enumerate() {
            labels.push(datum_label_text(item));
            // The default `x` / `y` resolvers read the property of a null datum and throw.
            if item.is_null() && (x_key == "x" || y_key == "y") {
                return Err(format!(
                    "data.datasets[{index}].data[{position}]: 点オブジェクトの data に null は含められません"
                ));
            }
            let mut point = Map::with_capacity(2);
            if let Some(x) = resolve_key(item, &x_key) {
                point.insert("x".to_owned(), x);
            }
            if let Some(y) = resolve_key(item, &y_key) {
                point.insert("y".to_owned(), y);
            }
            *item = Value::Object(point);
        }
        texts[index] = Some(map_texts.unwrap_or(labels));
    }
    Ok(texts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_follow_dot_paths_escapes_and_falsy_stops() {
        let item = json!({"a": {"b.c": 3, "d": {"e": 4}}, "z": 0, "s": "abc"});
        assert_eq!(resolve_key(&item, "a.d.e"), Some(json!(4)));
        assert_eq!(resolve_key(&item, "a.b\\.c"), Some(json!(3)));
        assert_eq!(resolve_key(&item, "z.q"), Some(json!(0)));
        assert_eq!(resolve_key(&item, "missing.q"), None);
        assert_eq!(resolve_key(&item, "s.length"), Some(json!(3)));
        assert_eq!(resolve_key(&item, ""), Some(item.clone()));
    }

    #[test]
    fn dataset_keys_fall_back_to_chart_keys() {
        let dataset = json!({"yAxisKey": "v"});
        let chart = json!({"xAxisKey": "id", "yAxisKey": "w"});
        let Parsing::Keys { x, y } = resolve_parsing(Some(&dataset), Some(&chart)) else {
            panic!("keys")
        };
        assert_eq!((x, y), ("id", "v"));
        assert!(matches!(
            resolve_parsing(None, Some(&json!(false))),
            Parsing::Disabled
        ));
        let Parsing::Keys { x, y } = resolve_parsing(Some(&json!(true)), Some(&chart)) else {
            panic!("keys")
        };
        assert_eq!((x, y), ("x", "y"));
    }

    #[test]
    fn rewrites_custom_keys_and_keeps_label_texts() {
        let mut spec = json!({
            "type": "bar",
            "data": {"datasets": [
                {"data": [{"id": "Sales", "nested": {"value": 1500}}, 7],
                 "parsing": {"xAxisKey": "id", "yAxisKey": "nested.value"}},
                {"type": "scatter", "data": [{"id": "a"}]}
            ]}
        });
        let texts = apply_parsing_keys(&mut spec, true).unwrap();
        assert_eq!(
            spec["data"]["datasets"][0]["data"],
            json!([{"x": "Sales", "y": 1500}, {}])
        );
        assert_eq!(
            texts[0],
            Some(vec![
                Some("id: Sales, nested: [object Object]".to_owned()),
                Some("7".to_owned())
            ])
        );
        assert_eq!(texts[1], None);
    }

    #[test]
    fn parsing_false_is_rejected_in_strict_mode_only() {
        let spec = json!({"type": "line", "options": {"parsing": false},
            "data": {"datasets": [{"data": [1, 2]}]}});
        assert!(apply_parsing_keys(&mut spec.clone(), true).is_err());
        assert!(apply_parsing_keys(&mut spec.clone(), false).is_ok());
    }

    #[test]
    fn default_key_reads_of_a_null_datum_throw() {
        let mut spec = json!({"type": "bar", "data": {"datasets": [
            {"data": [{"v": 1}, null], "parsing": {"yAxisKey": "v"}}
        ]}});
        assert!(apply_parsing_keys(&mut spec, false).is_err());
        let mut spec = json!({"type": "bar", "data": {"datasets": [
            {"data": [{"k": "a", "v": 1}, null], "parsing": {"xAxisKey": "k", "yAxisKey": "v"}}
        ]}});
        apply_parsing_keys(&mut spec, false).unwrap();
        assert_eq!(
            spec["data"]["datasets"][0]["data"][1],
            json!({"x": null, "y": null})
        );
    }

    #[test]
    fn keyed_data_follows_javascript_key_order_and_reads_labels_by_index() {
        let mut spec = json!({"type": "bar", "data": {"datasets": [
            {"data": {"2": {"n": 5}, "b": {"n": 3}, "1": {"n": 4}}, "parsing": {"yAxisKey": "y.n"}}
        ]}});
        let texts = apply_parsing_keys(&mut spec, true).unwrap();
        assert_eq!(
            spec["data"]["datasets"][0]["data"],
            json!([{"x": "1", "y": 4}, {"x": "2", "y": 5}, {"x": "b", "y": 3}])
        );
        assert_eq!(
            texts[0],
            Some(vec![None, Some("n: 4".to_owned()), Some("n: 5".to_owned())])
        );
    }

    #[test]
    fn label_text_matches_the_plugin_formatter() {
        assert_eq!(
            datum_label_text(&json!({"label": "L", "y": 1})).as_deref(),
            Some("L")
        );
        assert_eq!(datum_label_text(&json!({"r": 2.5})).as_deref(), Some("2.5"));
        assert_eq!(
            datum_label_text(&json!({"x": "a", "y": [1, null, true]})).as_deref(),
            Some("x: a, y: 1,,true")
        );
        assert_eq!(datum_label_text(&json!(null)), None);
    }
}
