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

/// The data and the steps of each unit view, by its path. Views with equal ones read one source.
pub(super) type QuantileSources = HashMap<String, Value>;

/// Read the steps of the views of `spec`, before its transforms are applied. Empty for a spec
/// without quantiles. `config` is that of the spec before it became part of the marks.
pub(super) fn quantile_sources(spec: &Value, config: Option<&Value>) -> QuantileSources {
    let mut sources = HashMap::new();
    if has_quantiles(spec, 0) {
        let read = Read {
            config,
            ..Read::default()
        };
        visit(spec, "", &read, 0, &mut Vec::new(), &mut sources);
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

/// A channel by its name.
type Channel<'a> = (&'a String, &'a Value);

/// What a view takes from those around it.
#[derive(Clone, Default)]
struct Read<'a> {
    encoding: Option<Value>,
    /// The place of the data among the different ones of the spec.
    data: Option<usize>,
    transforms: Vec<&'a Value>,
    /// The channels of the facet, whose fields divide the stacks.
    facet: Vec<Channel<'a>>,
    config: Option<&'a Value>,
}

fn visit<'a>(
    view: &'a Value,
    path: &str,
    around: &Read<'a>,
    depth: usize,
    tables: &mut Vec<&'a Value>,
    sources: &mut QuantileSources,
) {
    let Some(object) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    // The composition reports an encoding that cannot be merged.
    let encoding = merge_encoding(around.encoding.as_ref(), object.get("encoding"), path);
    let mut read = Read {
        encoding: encoding.ok().flatten(),
        ..around.clone()
    };
    if let Some(data) = object.get("data") {
        let table = data.get("values").unwrap_or(data);
        let known = tables.iter().position(|known| *known == table);
        read.data = Some(known.unwrap_or(tables.len()));
        if known.is_none() {
            tables.push(table);
        }
        read.transforms.clear();
    }
    let own = object.get("transform").and_then(Value::as_array);
    read.transforms.extend(own.into_iter().flatten());
    let channels = object.get("facet").and_then(|facet| facet.get("channels"));
    let channels = channels.and_then(Value::as_object);
    read.facet.extend(channels.into_iter().flatten());
    if object.contains_key("mark") {
        let mut unit = object.clone();
        unit.shift_remove("data");
        if let Some(encoding) = read.encoding {
            unit.insert("encoding".into(), encoding);
        }
        // The last time units are gathered with those of the channels.
        let is_unit = |step: &&Value| is_set(step, "timeUnit");
        let mut has_unit = false;
        while read.transforms.pop_if(|step| is_unit(step)).is_some() {
            has_unit = true;
        }
        let steps = serde_json::json!([
            read.data,
            read.transforms,
            dropped(&unit, read.config),
            stack(&unit, &read.facet),
            columns(&unit, &read.facet, has_unit)
        ]);
        sources.insert(path.to_owned(), steps);
        return;
    }
    for (key, child) in children(view) {
        let path = match path {
            "" => key,
            path => format!("{path}.{key}"),
        };
        visit(child, &path, &read, depth + 1, tables, sources);
    }
}

/// The channels in Vega-Lite's order, however the spec lists them.
fn definitions(unit: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value)> {
    let encoding = unit.get("encoding").and_then(Value::as_object);
    let mut channels: Vec<_> = encoding.into_iter().flatten().collect();
    channels.sort_by_key(|(channel, _)| {
        let place = SCALED.iter().position(|name| name == channel);
        (place.unwrap_or(SCALED.len()), *channel)
    });
    channels.into_iter()
}

fn is_set(definition: &Value, key: &str) -> bool {
    definition
        .get(key)
        .is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
}

/// The fields whose invalid values drop a record. Vega-Lite tells two such filters apart by
/// the whole definitions, titles and axes included, and keeps the last one of each field.
/// Null when the scales read the records before the filter.
fn dropped(unit: &Map<String, Value>, config: Option<&Value>) -> Value {
    let mark = unit.get("mark");
    let name = mark.map(|mark| mark.get("type").unwrap_or(mark));
    let is_path = matches!(
        name.and_then(Value::as_str),
        Some("line" | "area" | "trail")
    );
    // `config` is part of the mark by now.
    let keeps_records = match mark.and_then(|mark| mark.get("invalid")) {
        Some(Value::Null) => true,
        Some(mode) => match mode.as_str() {
            Some("show") => true,
            // Vega-Lite asks only the configuration which records the scales read.
            Some("break-paths-show-domains") => is_path || shows_domains(unit, config),
            Some("filter" | "break-paths-filter-domains") => false,
            _ => is_path,
        },
        None => is_path,
    };
    if keeps_records {
        return Value::Null;
    }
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
    Value::Object(fields)
}

/// Whether the configuration, by the name of the mark or for all marks, has the domains show records that it does not draw.
fn shows_domains(unit: &Map<String, Value>, config: Option<&Value>) -> bool {
    let mark = unit.get("mark");
    let name = mark.map(|mark| mark.get("type").unwrap_or(mark));
    let Some(config) = config else {
        return false;
    };
    let of = |key: &str| config.get(key)?.get("invalid");
    name.and_then(Value::as_str)
        .and_then(of)
        .or_else(|| of("mark"))
        .is_some_and(|mode| mode == "break-paths-show-domains")
}

/// How the marks of a view are stacked, if they are.
fn stack(unit: &Map<String, Value>, facet: &[Channel]) -> Value {
    let asks = |channel: &&str| {
        let definition = unit.get("encoding").and_then(|all| all.get(*channel));
        definition.is_some_and(|definition| is_set(definition, "stack"))
    };
    let measure = super::scale::stacked_from_zero(unit, None)
        .or_else(|| ["x", "y", "theta", "radius"].into_iter().find(asks));
    let Some(measure) = measure else {
        return Value::Null;
    };
    let facet: Vec<_> = facet
        .iter()
        .map(|(_, channel)| channel.get("field"))
        .collect();
    let mut parts = vec![Value::from(measure), serde_json::json!(facet)];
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

/// The columns that channels write: listed orders and imputed values, each in a step of its
/// own, and time units and bins, which Vega-Lite gathers in one step however they differ.
fn columns(unit: &Map<String, Value>, facet: &[Channel], has_unit: bool) -> Value {
    let channels = || definitions(unit).chain(facet.iter().copied());
    let writes = |(_, definition): &Channel| {
        is_set(definition, "impute") || definition.get("sort").is_some_and(Value::is_array)
    };
    let has = |key: &str| channels().any(|(_, definition)| is_set(definition, key));
    let own: Vec<_> = channels().filter(writes).collect();
    serde_json::json!([own, has_unit || has("timeUnit"), has("bin")])
}
