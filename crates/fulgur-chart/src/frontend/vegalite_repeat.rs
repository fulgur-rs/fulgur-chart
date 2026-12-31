//! Vega-Lite `repeat`: one view for each field of a list.
//!
//! As in Vega-Lite, the operator is only a short way to write a composition: `repeat`
//! becomes a `concat` and `repeat.layer` a `layer`, whose views have the names of the
//! fields in place of `{"repeat": ...}`. This runs before everything else, so that the
//! other parsers never see a `repeat`.

use crate::guard::InputLimits;
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value, json};

/// Deeper views are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;
/// JSON values that all copies of the repeated views hold together. The data of a repeated
/// view is not copied, only that of views within it.
const MAX_COPIED_VALUES: usize = 2_000_000;
pub(super) const VIEW_LISTS: [&str; 4] = ["layer", "hconcat", "vconcat", "concat"];

/// What `{"repeat": ...}` stands for in a view.
#[derive(Clone, Copy, Debug, Default)]
struct Repeater<'a> {
    repeat: Option<&'a Value>,
    row: Option<&'a Value>,
    column: Option<&'a Value>,
    layer: Option<&'a Value>,
}

impl<'a> Repeater<'a> {
    fn value(&self, name: &str) -> Option<&'a Value> {
        match name {
            "repeat" => self.repeat,
            "row" => self.row,
            "column" => self.column,
            "layer" => self.layer,
            _ => None,
        }
    }
}

/// Replace every `repeat` of `spec` by the views it stands for.
pub(super) fn expand_repeats(spec: &mut Value, limits: &InputLimits) -> Result<(), String> {
    if !has_repeat(spec, 0) {
        return Ok(());
    }
    let mut expansion = Expansion {
        max_views: limits.max_vega_composition_views,
        views: 0,
        repeated: false,
        copied: 0,
    };
    // The expansion copies the spec, but the data of the whole need not be: a null keeps its
    // place, unless the data of a repeated view replaces it.
    let data = spec.get_mut("data").map(Value::take);
    *spec = expansion.expand(spec, Repeater::default(), "", 0)?;
    if let (Some(slot @ Value::Null), Some(data)) = (spec.get_mut("data"), data) {
        *slot = data;
    }
    Ok(())
}

fn has_repeat(node: &Value, depth: usize) -> bool {
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    object.contains_key("repeat")
        || child_views(object).any(|(_, child)| has_repeat(child, depth + 1))
}

/// The views of a composition with their place in it.
fn child_views(object: &Map<String, Value>) -> impl Iterator<Item = (String, &Value)> {
    let listed = VIEW_LISTS.into_iter().flat_map(|key| {
        let views = object.get(key).and_then(Value::as_array);
        let numbered = views.into_iter().flatten().enumerate();
        numbered.map(move |(index, view)| (format!("{key}[{index}]"), view))
    });
    let spec = object.get("spec").map(|view| ("spec".to_owned(), view));
    listed.chain(spec)
}

fn join_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

struct Expansion {
    max_views: usize,
    views: usize,
    /// Whether the current view is copied for each of several fields.
    repeated: bool,
    copied: usize,
}

impl Expansion {
    /// A copy of `node` without `repeat`.
    fn expand(
        &mut self,
        node: &Value,
        repeater: Repeater<'_>,
        path: &str,
        depth: usize,
    ) -> Result<Value, String> {
        let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
            return self.copy(node, path);
        };
        if let Some(repeat) = object.get("repeat") {
            return self.expand_repeat(object, repeat, repeater, path, depth);
        }
        let mut out = Map::new();
        for (key, value) in object {
            let value = match key.as_str() {
                "layer" | "hconcat" | "vconcat" | "concat" if value.is_array() => {
                    let mut views = Vec::new();
                    for (index, view) in value.as_array().into_iter().flatten().enumerate() {
                        let path = format!("{}[{index}]", join_path(path, key));
                        views.push(self.expand(view, repeater, &path, depth + 1)?);
                    }
                    Value::Array(views)
                }
                "spec" => self.expand(value, repeater, &join_path(path, key), depth + 1)?,
                "encoding" | "facet" => {
                    let mut value = self.copy(value, path)?;
                    // A facet is one field definition, or one for `row` and one for `column`.
                    if key == "facet" && value.get("field").is_some() {
                        let mut facet = Map::from_iter([("facet".to_owned(), value)]);
                        replace_in_channels(&mut facet, repeater, path)?;
                        value = facet.remove("facet").unwrap_or_default();
                    } else if let Some(channels) = value.as_object_mut() {
                        replace_in_channels(channels, repeater, &join_path(path, key))?;
                    }
                    value
                }
                _ => self.copy(value, path)?,
            };
            out.insert(key.clone(), value);
        }
        // A node without views counts too: repeats of it multiply all the same.
        if child_views(object).next().is_none() {
            self.views += 1;
            if self.views > self.max_views {
                return Err(format!(
                    "{}: composition exceeds max_vega_composition_views ({})",
                    if path.is_empty() { "root" } else { path },
                    self.max_views
                ));
            }
        }
        Ok(Value::Object(out))
    }

    fn expand_repeat(
        &mut self,
        object: &Map<String, Value>,
        repeat: &Value,
        repeater: Repeater<'_>,
        path: &str,
        depth: usize,
    ) -> Result<Value, String> {
        let place = join_path(path, "repeat");
        let spec_path = join_path(path, "spec");
        let spec = object
            .get("spec")
            .filter(|spec| spec.is_object())
            .ok_or_else(|| format!("{spec_path} must be a view to repeat"))?;
        if let Some(other) = ["mark", "layer", "hconcat", "vconcat", "concat", "facet"]
            .into_iter()
            .find(|key| object.contains_key(*key))
        {
            return Err(format!("{place} cannot be combined with {other}"));
        }
        let fields = |value: &Value, place: &str| match value.as_array() {
            Some(fields) if !fields.is_empty() && fields.iter().all(Value::is_string) => Ok(()),
            _ => Err(format!("{place} must be a non-empty array of field names")),
        };
        // What the members of a `repeat` object repeat over.
        let mut lists = [None; 3];
        let is_list = repeat.is_array();
        if is_list {
            fields(repeat, &place)?;
        } else {
            let members = repeat
                .as_object()
                .filter(|members| !members.is_empty())
                .ok_or_else(|| {
                    format!("{place} must be an array of field names or an object of them")
                })?;
            for (key, value) in members {
                let list = match key.as_str() {
                    "row" => &mut lists[0],
                    "column" => &mut lists[1],
                    "layer" => &mut lists[2],
                    _ => {
                        return Err(format!(
                            "unknown key: {place}.{}",
                            bounded_error_fragment(key)
                        ));
                    }
                };
                fields(value, &format!("{place}.{key}"))?;
                *list = value.as_array();
            }
        }
        let [rows, columns, layers] = lists;
        // What stands beside a `repeat` is there once, unless an outer one repeats it.
        let outer_repeated = self.repeated;

        let mut out = Map::new();
        for (key, value) in object {
            if !matches!(key.as_str(), "repeat" | "spec") {
                out.insert(key.clone(), self.copy(value, path)?);
            }
        }
        if let Some(layers) = layers {
            let mut views = Vec::with_capacity(layers.len());
            if rows.is_some() || columns.is_some() {
                // The layers go inside of the views of the grid.
                let mut grid = Map::new();
                for (key, list) in [("row", rows), ("column", columns)] {
                    if let Some(list) = list {
                        grid.insert(key.to_owned(), Value::Array(list.clone()));
                    }
                }
                let layered = json!({
                    "repeat": {"layer": layers},
                    "spec": self.copy(spec, path)?,
                });
                let mut object = out;
                object.insert("spec".to_owned(), layered);
                return self.expand_repeat(&object, &Value::Object(grid), repeater, path, depth);
            }
            self.repeated = true;
            for value in layers {
                let repeater = Repeater {
                    layer: Some(value),
                    ..repeater
                };
                views.push(self.expand(spec, repeater, &spec_path, depth + 1)?);
            }
            self.repeated = outer_repeated;
            // There is no grid that these could describe.
            for key in ["columns", "align", "center", "bounds", "spacing"] {
                out.remove(key);
            }
            out.insert("layer".to_owned(), Value::Array(views));
            return Ok(Value::Object(out));
        }

        let mut views = Vec::new();
        // The data of the view is moved up. It has precedence over that beside `repeat`.
        let mut bare = Map::new();
        for (key, value) in spec.as_object().into_iter().flatten() {
            let value = self.copy(value, path)?;
            if key != "data" {
                bare.insert(key.clone(), value);
            } else if !value.is_null() {
                out.insert(key.clone(), value);
            }
        }
        let bare = Value::Object(bare);
        self.repeated = true;
        if is_list {
            for value in repeat.as_array().into_iter().flatten() {
                let repeater = Repeater {
                    repeat: Some(value),
                    ..repeater
                };
                views.push(self.expand(&bare, repeater, &spec_path, depth + 1)?);
            }
        } else {
            let count = |list: Option<&Vec<Value>>| list.map_or(1, Vec::len);
            for row in 0..count(rows) {
                for column in 0..count(columns) {
                    let repeater = Repeater {
                        row: rows.map_or(repeater.row, |rows| rows.get(row)),
                        column: columns.map_or(repeater.column, |columns| columns.get(column)),
                        ..repeater
                    };
                    views.push(self.expand(&bare, repeater, &spec_path, depth + 1)?);
                }
            }
            // The fields decide the shape of the grid.
            out.insert("columns".to_owned(), json!(count(columns)));
        }
        self.repeated = outer_repeated;
        out.entry("align").or_insert_with(|| json!("all"));
        out.insert("concat".to_owned(), Value::Array(views));
        Ok(Value::Object(out))
    }

    fn copy(&mut self, value: &Value, path: &str) -> Result<Value, String> {
        fn count(value: &Value) -> usize {
            1 + match value {
                Value::Array(items) => items.iter().map(count).sum(),
                Value::Object(members) => members.values().map(count).sum(),
                _ => 0,
            }
        }
        if self.repeated {
            self.copied = self.copied.saturating_add(count(value));
        }
        if self.copied > MAX_COPIED_VALUES {
            return Err(format!(
                "{}: repeated views hold more than {MAX_COPIED_VALUES} values; put the data \
                 beside repeat instead of inside its views",
                if path.is_empty() { "root" } else { path }
            ));
        }
        Ok(value.clone())
    }
}

/// Put the repeated fields in the place of `{"repeat": ...}`. A channel whose reference
/// means nothing here is an error: Vega-Lite drops it with a warning.
fn replace_in_channels(
    channels: &mut Map<String, Value>,
    repeater: Repeater<'_>,
    path: &str,
) -> Result<(), String> {
    for (channel, definition) in channels.iter_mut() {
        let place = join_path(path, channel);
        match definition {
            Value::Array(definitions) => {
                for definition in definitions {
                    replace_in_definition(definition, repeater, &place)?;
                }
            }
            definition => replace_in_definition(definition, repeater, &place)?,
        }
    }
    Ok(())
}

fn replace_in_definition(
    definition: &mut Value,
    repeater: Repeater<'_>,
    path: &str,
) -> Result<(), String> {
    let Some(object) = definition.as_object_mut() else {
        return Ok(());
    };
    replace(object, "field", repeater, path)?;
    if replace(object, "datum", repeater, path)? {
        // A name is a category, whatever the data holds.
        object.entry("type").or_insert_with(|| json!("nominal"));
    }
    if let Some(sort) = object.get_mut("sort").and_then(Value::as_object_mut) {
        replace(sort, "field", repeater, &format!("{path}.sort"))?;
    }
    match object.get_mut("condition") {
        Some(Value::Array(conditions)) => {
            for condition in conditions {
                replace_in_definition(condition, repeater, &format!("{path}.condition"))?;
            }
        }
        Some(condition) => {
            replace_in_definition(condition, repeater, &format!("{path}.condition"))?
        }
        None => {}
    }
    Ok(())
}

/// Replace the reference in `object[key]`, if it is one.
fn replace(
    object: &mut Map<String, Value>,
    key: &str,
    repeater: Repeater<'_>,
    path: &str,
) -> Result<bool, String> {
    let Some(name) = object.get(key).and_then(|value| value.get("repeat")) else {
        return Ok(false);
    };
    let value = name
        .as_str()
        .and_then(|name| repeater.value(name))
        .cloned()
        .ok_or_else(|| {
            format!(
                "{path}.{key}.repeat names nothing that is repeated: {}",
                bounded_error_fragment(&name.to_string())
            )
        })?;
    object.insert(key.to_owned(), value);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expanded(mut spec: Value) -> Value {
        expand_repeats(&mut spec, &InputLimits::default()).unwrap();
        spec
    }

    #[test]
    fn data_keeps_its_place_beside_a_repeat() {
        let data = json!({"values": [{"a": 1, "b": 2}]});
        let view = json!({"mark": "bar", "encoding": {"x": {"field": {"repeat": "repeat"}}}});
        let spec = json!({"title": "t", "data": data, "repeat": ["a", "b"], "spec": view});
        let spec = expanded(spec);
        assert_eq!(spec["data"], data);
        let keys: Vec<_> = spec.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["title", "data", "align", "concat"]);
        assert_eq!(spec["concat"][1]["encoding"]["x"]["field"], "b");
    }

    #[test]
    fn data_of_the_repeated_view_replaces_that_beside_the_repeat() {
        let outer = json!({"values": [{"a": 1}]});
        let inner = json!({"values": [{"a": 2}]});
        for (own, expected) in [(&inner, &inner), (&Value::Null, &outer)] {
            let spec =
                json!({"data": outer, "repeat": ["a"], "spec": {"mark": "bar", "data": own}});
            assert_eq!(expanded(spec)["data"], *expected);
        }
        // Without data beside the repeat, that of the view is all there is.
        let spec = json!({"repeat": ["a"], "spec": {"mark": "bar", "data": inner}});
        assert_eq!(expanded(spec)["data"], inner);
        let spec = json!({"repeat": ["a"], "spec": {"mark": "bar"}});
        assert_eq!(expanded(spec).get("data"), None);
    }
}
