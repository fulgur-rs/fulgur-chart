//! What Vega-Lite does to the records of a view before a scale of quantiles counts them. Views
//! that share such a scale count their numbers once if they do the same, and once each if not,
//! even where the records come out equal.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::mark_config::{MAX_DEPTH, VIEWS};
use crate::frontend::vegalite_composition::merge_encoding;

/// The channels with scales that can drop records without a number.
const SCALED: [&str; 18] = [
    "x",
    "y",
    "xOffset",
    "yOffset",
    "theta",
    "radius",
    "color",
    "fill",
    "stroke",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "strokeWidth",
    "strokeDash",
    "size",
    "angle",
    "shape",
    "time",
];

/// The steps of each unit view, by its path. Views with equal steps read one source.
pub(super) type QuantileSources = HashMap<String, Value>;

/// Read the steps of the views of `spec`, before its transforms are applied. Empty for a spec
/// without quantiles.
pub(super) fn quantile_sources(spec: &Value) -> QuantileSources {
    let mut sources = HashMap::new();
    if has_quantiles(spec, 0) {
        visit(spec, "", None, &[], 0, &mut sources);
    }
    sources
}

fn children(view: &Value) -> impl Iterator<Item = (String, &Value)> {
    VIEWS.iter().flat_map(move |key| -> Vec<(String, &Value)> {
        match view.get(*key) {
            Some(Value::Array(views)) => views
                .iter()
                .enumerate()
                .map(|(index, view)| (format!("{key}[{index}]"), view))
                .collect(),
            Some(view @ Value::Object(_)) => vec![((*key).to_string(), view)],
            _ => Vec::new(),
        }
    })
}

fn has_quantiles(view: &Value, depth: usize) -> bool {
    let encoding = view.get("encoding").and_then(Value::as_object);
    let is_quantile = |definition: &Value| {
        let kind = definition.get("scale").and_then(|scale| scale.get("type"));
        kind.is_some_and(|kind| kind == "quantile")
    };
    depth <= MAX_DEPTH
        && (encoding.is_some_and(|encoding| encoding.values().any(is_quantile))
            || children(view).any(|(_, child)| has_quantiles(child, depth + 1)))
}

fn visit(
    view: &Value,
    path: &str,
    inherited: Option<&Value>,
    transforms: &[&Value],
    depth: usize,
    sources: &mut QuantileSources,
) {
    let Some(object) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    // The composition reports an encoding that cannot be merged.
    let encoding = merge_encoding(inherited, object.get("encoding"), path)
        .ok()
        .flatten();
    let mut steps = if object.contains_key("data") {
        Vec::new()
    } else {
        transforms.to_vec()
    };
    let own = object.get("transform").and_then(Value::as_array);
    steps.extend(own.into_iter().flatten());
    if object.contains_key("mark") {
        let mut unit = object.clone();
        unit.shift_remove("data");
        if let Some(encoding) = encoding {
            unit.insert("encoding".into(), encoding);
        }
        let steps = serde_json::json!([steps, dropped(&unit), stack(&unit), sorts(&unit)]);
        sources.insert(path.to_owned(), steps);
        return;
    }
    for (key, child) in children(view) {
        let path = match path {
            "" => key,
            path => format!("{path}.{key}"),
        };
        visit(child, &path, encoding.as_ref(), &steps, depth + 1, sources);
    }
}

fn definitions(unit: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value)> {
    let encoding = unit.get("encoding").and_then(Value::as_object);
    encoding.into_iter().flatten()
}

fn is_set(definition: &Value, key: &str) -> bool {
    definition
        .get(key)
        .is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
}

/// The fields whose invalid values drop a record. Vega-Lite tells two such filters apart by
/// the whole definitions, titles and axes included, and keeps the last one of each field.
fn dropped(unit: &Map<String, Value>) -> Value {
    let mark = unit.get("mark");
    let name = mark.map(|mark| mark.get("type").unwrap_or(mark));
    let is_path = matches!(
        name.and_then(Value::as_str),
        Some("line" | "area" | "trail")
    );
    // `config` is part of the mark by now.
    let mode = match mark.and_then(|mark| mark.get("invalid")) {
        Some(Value::Null) => return Value::Null,
        Some(mode) if mode == "show" => return Value::Null,
        Some(mode) => mode.as_str(),
        None => None,
    };
    // Paths show the gaps of records that their scales leave out.
    let shows_gaps = is_path && mode != Some("filter");
    let mut fields = Map::new();
    for (channel, definition) in definitions(unit) {
        let Some(field) = definition.get("field").and_then(Value::as_str) else {
            continue;
        };
        let kind = definition.get("type").and_then(Value::as_str);
        let scale = definition.get("scale");
        let scale_type = scale.and_then(|scale| scale.get("type"));
        let is_discrete = matches!(
            scale_type.and_then(Value::as_str),
            Some("ordinal" | "bin-ordinal" | "point" | "band")
        );
        let is_class = is_set(definition, "bin") && !matches!(channel.as_str(), "x" | "y");
        let counts = definition.get("aggregate").is_some_and(|name| {
            matches!(
                name.as_str(),
                Some("count" | "distinct" | "valid" | "missing")
            )
        });
        if SCALED.contains(&channel.as_str())
            && matches!(kind, Some("quantitative" | "temporal"))
            && !scale.is_some_and(Value::is_null)
            && !(is_discrete || is_class || counts)
        {
            fields.insert(field.to_owned(), definition.clone());
        }
    }
    serde_json::json!([shows_gaps, fields])
}

/// How the marks of a view are stacked, if they are.
fn stack(unit: &Map<String, Value>) -> Value {
    let asks = |channel: &&str| {
        let definition = unit.get("encoding").and_then(|all| all.get(*channel));
        definition.is_some_and(|definition| is_set(definition, "stack"))
    };
    let measure = super::scale::stacked_from_zero(unit)
        .or_else(|| ["x", "y", "theta", "radius"].into_iter().find(asks));
    let Some(measure) = measure else {
        return Value::Null;
    };
    let mut parts = vec![Value::from(measure)];
    for (channel, definition) in definitions(unit) {
        parts.push(match channel.as_str() {
            "x" | "y" | "xOffset" | "yOffset" | "order" => definition.clone(),
            "tooltip" | "x2" | "y2" => continue,
            _ if is_set(definition, "aggregate") => continue,
            _ => definition.get("field").cloned().unwrap_or_default(),
        });
    }
    Value::Array(parts)
}

/// Channels that write columns of their own: listed orders and imputed values.
fn sorts(unit: &Map<String, Value>) -> Value {
    let writes = |definition: &&Value| {
        is_set(definition, "impute") || definition.get("sort").is_some_and(Value::is_array)
    };
    definitions(unit)
        .map(|(_, definition)| definition)
        .filter(writes)
        .cloned()
        .collect()
}
