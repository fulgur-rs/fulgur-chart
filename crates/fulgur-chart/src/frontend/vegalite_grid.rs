//! `config.concat`: the defaults for the grid of concatenated and repeated Vega-Lite views.
//!
//! They are written to the members of every concatenation that leaves them out, so that
//! only the composition parser reads a grid.

use crate::guard::InputLimits;
use crate::temporal::bounded_error_fragment;
use serde_json::{Map, Value};

/// Take `config.concat` out of `spec` and apply it.
pub(super) fn apply_concat_config(
    spec: &mut Value,
    strict: bool,
    limits: &InputLimits,
) -> Result<(), String> {
    let Some(config) = spec.get_mut("config").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    let defaults = match config.remove("concat") {
        None | Some(Value::Null) => return Ok(()),
        Some(Value::Object(defaults)) => defaults,
        Some(_) => return Err("config.concat must be an object".into()),
    };
    if config.is_empty() {
        spec.as_object_mut().and_then(|top| top.remove("config"));
    }
    for (key, value) in &defaults {
        match key.as_str() {
            "spacing" if value.is_number() || value.is_null() => {}
            "columns" if value.as_u64().is_some() || value.is_null() => {}
            "spacing" => return Err("config.concat.spacing must be a number".into()),
            "columns" => return Err("config.concat.columns must be a whole number".into()),
            _ if strict => {
                return Err(format!(
                    "unknown key: config.concat.{}",
                    bounded_error_fragment(key)
                ));
            }
            _ => {}
        }
    }
    let default = |key: &str| defaults.get(key).filter(|value| !value.is_null());
    apply(
        spec,
        default("spacing"),
        default("columns"),
        // Deeper views are left to the composition guard, which rejects them.
        limits.max_vega_composition_depth,
    );
    Ok(())
}

fn apply(node: &mut Value, spacing: Option<&Value>, columns: Option<&Value>, levels: usize) {
    let Some(object) = node.as_object_mut() else {
        return;
    };
    let deeper = levels.checked_sub(1);
    let is_grid = object.contains_key("concat");
    if is_grid || object.contains_key("hconcat") || object.contains_key("vconcat") {
        if let Some(spacing) = spacing {
            match object.get_mut("spacing") {
                Some(Value::Object(sides)) => {
                    set_default(sides, "row", spacing);
                    set_default(sides, "column", spacing);
                }
                _ => set_default(object, "spacing", spacing),
            }
        }
        if let Some(columns) = columns.filter(|_| is_grid) {
            set_default(object, "columns", columns);
        }
    }
    let Some(levels) = deeper else {
        return;
    };
    for key in ["layer", "hconcat", "vconcat", "concat"] {
        let views = object.get_mut(key).and_then(Value::as_array_mut);
        for view in views.into_iter().flatten() {
            apply(view, spacing, columns, levels);
        }
    }
    if let Some(view) = object.get_mut("spec") {
        apply(view, spacing, columns, levels);
    }
}

fn set_default(object: &mut Map<String, Value>, key: &str, value: &Value) {
    if object.get(key).is_none_or(Value::is_null) {
        object.insert(key.to_owned(), value.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_config_reaches_every_depth_the_guard_allows() {
        const DEPTH: usize = 70;
        let mut spec = json!({"concat": []});
        for _ in 0..DEPTH {
            spec = json!({"vconcat": [spec]});
        }
        spec["config"] = json!({"concat": {"columns": 1}});
        let limits = InputLimits {
            max_vega_composition_depth: DEPTH,
            ..InputLimits::default()
        };
        apply_concat_config(&mut spec, true, &limits).unwrap();
        let grid = spec.pointer(&"/vconcat/0".repeat(DEPTH)).unwrap();
        assert_eq!(grid["columns"], 1);
    }
}
