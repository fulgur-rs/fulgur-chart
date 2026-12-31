//! Points and lines over a path with looks of their own: `"line": {"color": "red"}` on an area
//! or `"point": {"size": 80}` on a line. As in Vega-Lite's normalization, the path and what
//! lies over it become layers. The parsers of the paths draw plain overlays (`true`) themselves.

use serde_json::{Map, Value};

use super::mark_config::{MAX_DEPTH, VIEWS};

/// Vega-Lite's opacity of an area below a line or points.
const AREA_OPACITY: f64 = 0.7;

/// Fields on these channels divide an area into stacked ones.
const STACK_BY: [&str; 9] = [
    "color",
    "fill",
    "stroke",
    "opacity",
    "fillOpacity",
    "strokeOpacity",
    "strokeWidth",
    "strokeDash",
    "detail",
];

/// Turn the paths of `spec` whose overlays have looks into layers.
pub(super) fn expand_overlays(spec: &mut Value) {
    let config = match spec.get("config") {
        Some(Value::Object(config)) => {
            let has_overlay = |name: &str| {
                let own = config.get(name).and_then(Value::as_object);
                own.is_some_and(|own| own.contains_key("point") || own.contains_key("line"))
            };
            // Only what decides about overlays is needed.
            let decides = ["line", "area"].into_iter().any(has_overlay);
            if decides || has_look(spec, 0) {
                config.clone()
            } else {
                return;
            }
        }
        _ => Map::new(),
    };
    expand(spec, &config, 0);
}

/// Whether some path below `view` has an overlay with a look.
fn has_look(view: &Value, depth: usize) -> bool {
    let Some(view) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    let mark = view.get("mark").and_then(Value::as_object);
    mark.is_some_and(|mark| {
        ["point", "line"]
            .iter()
            .any(|key| mark.get(*key).is_some_and(is_look))
    }) || VIEWS.iter().any(|key| match view.get(*key) {
        Some(Value::Array(children)) => children.iter().any(|child| has_look(child, depth + 1)),
        Some(child) => has_look(child, depth + 1),
        None => false,
    })
}

fn is_look(overlay: &Value) -> bool {
    overlay.is_object() || overlay == "transparent"
}

fn expand(view: &mut Value, config: &Map<String, Value>, depth: usize) {
    let Some(object) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    for key in VIEWS {
        match object.get_mut(key) {
            Some(Value::Array(children)) => {
                for child in children.iter_mut() {
                    expand(child, config, depth + 1);
                }
            }
            Some(child) => expand(child, config, depth + 1),
            None => {}
        }
    }
    if let Some(layers) = overlaid(object, config) {
        object.shift_remove("mark");
        object.shift_remove("encoding");
        object.insert("layer".into(), Value::Array(layers));
    }
}

/// The layers of a path with an overlay that has a look.
fn overlaid(view: &Map<String, Value>, config: &Map<String, Value>) -> Option<Vec<Value>> {
    let name = view
        .get("mark")
        .map(|mark| mark.get("type").unwrap_or(mark));
    let name = name
        .and_then(Value::as_str)
        .filter(|name| matches!(*name, "line" | "area"))?;
    let empty = Map::new();
    let mark = view.get("mark").and_then(Value::as_object);
    let mark = mark.unwrap_or(&empty);
    let defaults = config.get(name).and_then(Value::as_object);
    let defaults = defaults.unwrap_or(&empty);
    let overlay = |key: &str| mark.get(key).or_else(|| defaults.get(key));
    let line = overlay("line").filter(|_| name == "area");
    let point = overlay("point");
    if ![line, point].into_iter().flatten().any(is_look) {
        return None;
    }
    let encoding = view.get("encoding").and_then(Value::as_object);
    let encoding = encoding.unwrap_or(&empty);

    let mut base = mark.clone();
    base.insert("type".into(), name.into());
    // Nor the overlays of the configuration.
    base.insert("point".into(), false.into());
    if name == "area" {
        base.insert("line".into(), false.into());
        let is_set = |key: &str| {
            let levels = [
                Some(mark),
                Some(defaults),
                config.get("mark").and_then(Value::as_object),
            ];
            levels
                .into_iter()
                .flatten()
                .any(|level| level.contains_key(key))
        };
        if !is_set("opacity") && !is_set("fillOpacity") {
            base.insert("opacity".into(), AREA_OPACITY.into());
        }
    }
    let mut below = encoding.clone();
    below.shift_remove("shape");
    let mut layers = vec![layer(base, below)];

    let mut above = encoding.clone();
    above.shift_remove("x2");
    above.shift_remove("y2");
    if name == "area" {
        write_stack(&mut above, mark);
    }
    let shared = |keys: &[&str]| {
        keys.iter()
            .filter_map(|key| Some(((*key).to_string(), mark.get(*key)?.clone())))
            .collect::<Map<_, _>>()
    };
    let look = |overlay: Option<&Value>| match overlay {
        Some(Value::Object(look)) => Some(look.clone()),
        Some(Value::Bool(true)) => Some(Map::new()),
        Some(Value::String(name)) if name == "transparent" => {
            Some(Map::from_iter([("opacity".to_string(), 0.into())]))
        }
        _ => None,
    };
    if let Some(look) = look(line) {
        let mut mark = Map::from_iter([("type".to_string(), "line".into())]);
        mark.extend(shared(&["clip", "interpolate", "tension"]));
        mark.extend(look);
        layers.push(layer(mark, above.clone()));
    }
    if let Some(look) = look(point) {
        let mut mark = Map::from_iter([
            ("type".to_string(), "point".into()),
            ("opacity".to_string(), 1.into()),
            ("filled".to_string(), true.into()),
        ]);
        mark.extend(shared(&["clip"]));
        mark.extend(look);
        layers.push(layer(mark, above));
    }
    Some(layers)
}

fn layer(mark: Map<String, Value>, encoding: Map<String, Value>) -> Value {
    Value::Object(Map::from_iter([
        ("mark".to_string(), Value::Object(mark)),
        ("encoding".to_string(), Value::Object(encoding)),
    ]))
}

/// What lies over stacked areas stacks as they do, which lines and points do not by default.
fn write_stack(encoding: &mut Map<String, Value>, mark: &Map<String, Value>) {
    for channel in ["x", "y"] {
        if let Some(Value::Object(definition)) = encoding.get_mut(channel)
            && matches!(
                definition.get("stack"),
                Some(Value::Null | Value::Bool(false))
            )
        {
            definition.shift_remove("stack");
            return;
        }
    }
    let is_divided = STACK_BY.iter().any(|channel| {
        let definitions = match encoding.get(*channel) {
            Some(Value::Array(definitions)) => definitions.as_slice(),
            Some(definition) => std::slice::from_ref(definition),
            None => &[],
        };
        definitions.iter().any(|definition| {
            definition
                .get("field")
                .is_some_and(|field| !field.is_null())
        })
    });
    if !is_divided {
        return;
    }
    let is_measured = |channel: &str| {
        encoding.get(channel).is_some_and(|definition| {
            definition.get("type").and_then(Value::as_str) == Some("quantitative")
                || definition
                    .get("aggregate")
                    .is_some_and(|value| !value.is_null())
        })
    };
    let across = is_measured("x")
        && (!is_measured("y") || mark.get("orient").and_then(Value::as_str) == Some("horizontal"));
    let channel = if across { "x" } else { "y" };
    if let Some(Value::Object(definition)) = encoding.get_mut(channel)
        && matches!(definition.get("stack"), None | Some(Value::Bool(true)))
    {
        definition.insert("stack".into(), "zero".into());
    }
}
