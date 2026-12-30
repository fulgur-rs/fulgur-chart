//! Vega-Lite `condition` in channel definitions, rewritten before anything else reads them.
//!
//! - A condition on a parameter has one outcome in a static image. A selection without a
//!   `value` selects nothing, which Vega-Lite treats as everything unless `empty` is
//!   `false`; one with a `value` becomes a predicate on the fields it projects; a variable
//!   parameter is as true as its value.
//! - A condition that reads a field (`{"condition": {"test": t, "field": f}, "value": v}`)
//!   becomes the field with the opposite condition on the value, since the field is what
//!   the scales, the legends and the grouping need.
//!
//! What is left are tests of the data that switch to a constant. `vegalite_channels.rs`
//! evaluates them on the drawn records.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::{Map, Value, json};

/// Deeper nodes are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;

/// Stands for "what the mark has without this channel" as the value of a condition.
pub(super) const MARK_DEFAULT: &str = "\u{0}mark default";

/// How many bytes of parameter values the conditions of a spec may repeat.
const MAX_REPEATED_BYTES: usize = 4 << 20;

/// The fields of a view's channels.
#[derive(Debug, Default)]
struct Scope {
    fields: BTreeMap<String, ScopeField>,
    /// The fields of the views below, for a parameter of a composition: it selects in the
    /// first of them that has the channel.
    below: BTreeMap<String, ScopeField>,
    parent: Option<Rc<Scope>>,
}

#[derive(Debug)]
struct ScopeField {
    name: String,
    /// An interval on it picks categories instead of a range.
    is_discrete: bool,
}

impl Scope {
    fn field(&self, channel: &str) -> Option<&ScopeField> {
        let inherited = std::iter::successors(Some(self), |scope| scope.parent.as_deref())
            .find_map(|scope| scope.fields.get(channel));
        inherited.or_else(|| self.below.get(channel))
    }
}

struct Param {
    definition: Value,
    scope: Rc<Scope>,
    /// About the bytes that a condition on it writes.
    weight: usize,
}

/// The parameters of a spec by name.
struct Params {
    named: BTreeMap<String, Param>,
    /// What is left of [`MAX_REPEATED_BYTES`].
    budget: Cell<usize>,
}

impl Params {
    /// `None` once the budget is spent.
    fn charge(&self, bytes: usize) -> Option<()> {
        let left = self.budget.get().checked_sub(bytes);
        self.budget.set(left.unwrap_or(0));
        left.map(drop)
    }
}

/// Resolve the parameters of every `condition` below `spec`, and turn the conditional
/// fields inside out.
pub(super) fn resolve_conditions(spec: &mut Value) -> Result<(), String> {
    if !any_condition(spec, 0) {
        return Ok(());
    }
    let mut params = Params {
        named: BTreeMap::new(),
        budget: Cell::new(MAX_REPEATED_BYTES),
    };
    collect_params(spec, None, &mut params, 0);
    rewrite(spec, &params, &mut Vec::new(), "", 0)
}

fn views(object: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    ["layer", "hconcat", "vconcat", "concat"]
        .into_iter()
        .filter_map(|key| object.get(key)?.as_array())
        .flatten()
        .chain(object.get("spec"))
}

fn any_condition(node: &Value, depth: usize) -> bool {
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    let own = object
        .get("encoding")
        .and_then(Value::as_object)
        .is_some_and(|encoding| {
            encoding
                .values()
                .any(|definition| definition.get("condition").is_some())
        });
    own || views(object).any(|view| any_condition(view, depth + 1))
}

fn collect_params(node: &Value, parent: Option<&Rc<Scope>>, params: &mut Params, depth: usize) {
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    let own = object.get("params").and_then(Value::as_array);
    let mut scope = Scope {
        parent: parent.cloned(),
        ..Default::default()
    };
    add_fields(object, &mut scope.fields);
    if own.is_some() {
        add_fields_below(object, &mut scope.below, depth);
    }
    let scope = Rc::new(scope);
    for param in own.into_iter().flatten() {
        if let Some(name) = param.get("name").and_then(Value::as_str) {
            params
                .named
                .entry(name.to_owned())
                .or_insert_with(|| Param {
                    definition: param.clone(),
                    scope: Rc::clone(&scope),
                    weight: param.to_string().len(),
                });
        }
    }
    for view in views(object) {
        collect_params(view, Some(&scope), params, depth + 1);
    }
}

fn add_fields(object: &Map<String, Value>, fields: &mut BTreeMap<String, ScopeField>) {
    let encoding = object.get("encoding").and_then(Value::as_object);
    for (channel, definition) in encoding.into_iter().flatten() {
        if let Some(field) = definition.get("field").and_then(Value::as_str) {
            fields.entry(channel.clone()).or_insert_with(|| ScopeField {
                name: field.to_owned(),
                is_discrete: matches!(
                    definition.get("type").and_then(Value::as_str),
                    Some("nominal" | "ordinal")
                ) && ["bin", "timeUnit"]
                    .iter()
                    .all(|key| definition.get(*key).is_none_or(Value::is_null)),
            });
        }
    }
}

fn add_fields_below(
    object: &Map<String, Value>,
    fields: &mut BTreeMap<String, ScopeField>,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for view in views(object).filter_map(Value::as_object) {
        add_fields(view, fields);
        add_fields_below(view, fields, depth + 1);
    }
}

/// `shared` holds the encodings of the enclosing views.
fn rewrite(
    node: &mut Value,
    params: &Params,
    shared: &mut Vec<Map<String, Value>>,
    path: &str,
    depth: usize,
) -> Result<(), String> {
    let Some(object) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return Ok(());
    };
    let join = |key: &str| {
        if path.is_empty() {
            key.to_owned()
        } else {
            format!("{path}.{key}")
        }
    };
    let is_symbol = super::read_mark_name(object).is_some_and(super::channels::is_symbol);
    if let Some(encoding) = object.get_mut("encoding").and_then(Value::as_object_mut) {
        let mut emptied = Vec::new();
        for (channel, definition) in encoding.iter_mut() {
            // An interactive or accessible text shows nothing in an image.
            if super::ignored::UNDRAWN_CHANNELS.contains(&channel.as_str()) {
                continue;
            }
            let Some(definition) = definition
                .as_object_mut()
                .filter(|definition| definition.contains_key("condition"))
            else {
                continue;
            };
            let place = format!(
                "{}.{}.condition",
                join("encoding"),
                crate::temporal::bounded_error_fragment(channel)
            );
            let inherited = shared
                .iter()
                .rev()
                .find_map(|encoding| encoding.get(channel));
            rewrite_channel(
                definition,
                params,
                inherited.and_then(Value::as_object),
                &place,
            )?;
            // On a symbol, a condition that is never met still replaces the mark's default
            // size and width, and an outline or a fill still drops the color.
            if definition.is_empty()
                && is_symbol
                && matches!(channel.as_str(), "size" | "strokeWidth" | "fill" | "stroke")
            {
                let never = json!({"test": "false", "value": MARK_DEFAULT});
                definition.insert("condition".into(), json!([never]));
            }
            if definition.is_empty() {
                emptied.push(channel.clone());
            }
        }
        for channel in emptied {
            if depth == 0 {
                encoding.remove(&channel);
            } else {
                // `null` keeps the definition of an enclosing layer out.
                encoding.insert(channel, Value::Null);
            }
        }
    }
    let has_views = views(object).next().is_some();
    if has_views {
        let encoding = object.get("encoding").and_then(Value::as_object);
        shared.push(encoding.cloned().unwrap_or_default());
    }
    for operator in ["layer", "hconcat", "vconcat", "concat"] {
        let Some(children) = object.get_mut(operator).and_then(Value::as_array_mut) else {
            continue;
        };
        for (index, child) in children.iter_mut().enumerate() {
            let path = format!("{}[{index}]", join(operator));
            rewrite(child, params, shared, &path, depth + 1)?;
        }
    }
    let place = join("spec");
    if let Some(spec) = object.get_mut("spec") {
        rewrite(spec, params, shared, &place, depth + 1)?;
    }
    if has_views {
        shared.pop();
    }
    Ok(())
}

/// Whether a definition takes its value from the data.
fn reads_data(definition: &Map<String, Value>) -> bool {
    ["field", "aggregate", "datum"]
        .iter()
        .any(|key| definition.get(*key).is_some_and(|value| !value.is_null()))
}

fn rewrite_channel(
    definition: &mut Map<String, Value>,
    params: &Params,
    inherited: Option<&Map<String, Value>>,
    path: &str,
) -> Result<(), String> {
    let conditions = match definition.remove("condition") {
        None | Some(Value::Null) => return Ok(()),
        Some(Value::Array(conditions)) => conditions,
        Some(condition) => vec![condition],
    };
    // The tests with what they switch to, as far as the data decides.
    let mut open: Vec<(Value, Map<String, Value>)> = Vec::new();
    let mut settled = false;
    for condition in conditions {
        let Value::Object(mut branch) = condition else {
            return Err(format!("{path} must be an object or an array of objects"));
        };
        let test = match (branch.remove("test"), branch.contains_key("param")) {
            (Some(test), _) => resolve_test(&test, params, path, 0)?,
            (None, true) => {
                let test =
                    json!({"param": branch.remove("param"), "empty": branch.remove("empty")});
                resolve_test(&test, params, path, 0)?
            }
            (None, false) => return Err(format!("{path} needs a test or a param")),
        };
        branch.remove("empty");
        match test {
            Test::Always(false) => {}
            Test::Always(true) => {
                *definition = branch;
                settled = true;
            }
            Test::Data(test) => open.push((test, branch)),
        }
        if settled {
            break;
        }
    }
    // A conditional field takes what it leaves out from the channel of the enclosing layer.
    if let Some(inherited) = inherited {
        let branches = open.iter_mut().map(|(_, branch)| branch);
        let settled = settled.then_some(&mut *definition);
        for branch in branches.chain(settled).filter(|branch| reads_data(branch)) {
            for (key, value) in inherited {
                if branch.contains_key(key) || matches!(key.as_str(), "condition" | "value") {
                    continue;
                }
                params
                    .charge(key.len() + value.to_string().len())
                    .ok_or_else(|| format!("{path}: the conditions repeat too much"))?;
                branch.insert(key.clone(), value.clone());
            }
        }
    }
    if open.iter().any(|(_, branch)| reads_data(branch)) {
        if open.len() > 1 {
            return Err(format!("{path}: a field needs to be the only condition"));
        }
        let (test, field) = open.remove(0);
        let otherwise = std::mem::replace(definition, field);
        if reads_data(&otherwise) {
            return Err(format!(
                "{path}: only one of the definitions can have a field"
            ));
        }
        open.push((json!({ "not": test }), otherwise));
    }
    let open: Vec<Value> = open
        .into_iter()
        .map(|(test, mut branch)| {
            let value = branch.remove("value");
            if let Some(key) = branch.keys().next() {
                return Err(format!(
                    "{path}.{} is not supported",
                    crate::temporal::bounded_error_fragment(key)
                ));
            }
            // An empty outer definition leaves the mark as it is.
            Ok(json!({"test": test, "value": value.unwrap_or_else(|| MARK_DEFAULT.into())}))
        })
        .collect::<Result<_, _>>()?;
    if !open.is_empty() {
        if reads_data(definition) && definition.contains_key("value") {
            return Err(format!(
                "{path}: the channel cannot have both a field and a value"
            ));
        }
        definition.insert("condition".into(), Value::Array(open));
    }
    Ok(())
}

enum Test {
    Always(bool),
    Data(Value),
}

/// Replace the parameters in a predicate.
fn resolve_test(test: &Value, params: &Params, path: &str, depth: usize) -> Result<Test, String> {
    if depth > MAX_DEPTH {
        return Err(format!("{path} is nested too deeply"));
    }
    let Some(object) = test.as_object() else {
        return Ok(Test::Data(test.clone()));
    };
    if let Some(inner) = object.get("not") {
        return Ok(match resolve_test(inner, params, path, depth + 1)? {
            Test::Always(holds) => Test::Always(!holds),
            Test::Data(inner) => Test::Data(json!({ "not": inner })),
        });
    }
    for (key, neutral) in [("and", true), ("or", false)] {
        let Some(items) = object.get(key).and_then(Value::as_array) else {
            continue;
        };
        let mut open = Vec::new();
        for item in items {
            match resolve_test(item, params, path, depth + 1)? {
                Test::Always(holds) if holds == neutral => {}
                Test::Always(holds) => return Ok(Test::Always(holds)),
                Test::Data(item) => open.push(item),
            }
        }
        return Ok(match open.len() {
            // An empty list is an error the predicate itself reports.
            0 if items.is_empty() => Test::Data(test.clone()),
            0 => Test::Always(neutral),
            _ => Test::Data(json!({ key: open })),
        });
    }
    let Some(name) = object.get("param").filter(|name| !name.is_null()) else {
        return Ok(Test::Data(test.clone()));
    };
    let name = name
        .as_str()
        .ok_or_else(|| format!("{path}.param must be a string"))?;
    let shown = crate::temporal::bounded_error_fragment(name);
    let Param {
        definition: param,
        scope,
        weight,
    } = params
        .named
        .get(name)
        .ok_or_else(|| format!("{path}: there is no parameter {shown}"))?;
    let is_empty = |value: &Value| value.is_null() || value.as_array().is_some_and(Vec::is_empty);
    let value = param.get("value").filter(|value| !value.is_null());
    let Some(select) = param.get("select").filter(|select| !select.is_null()) else {
        // A variable: JavaScript's idea of true.
        return match value {
            None if param.get("expr").is_some() => Err(format!(
                "{path}: the expression of parameter {shown} is not supported"
            )),
            None => Ok(Test::Always(false)),
            Some(value) => Ok(Test::Always(match value {
                Value::Bool(value) => *value,
                Value::Number(value) => value.as_f64() != Some(0.0),
                Value::String(value) => !value.is_empty(),
                _ => true,
            })),
        };
    };
    let Some(value) = value.filter(|value| !is_empty(value)) else {
        return Ok(Test::Always(
            object.get("empty") != Some(&Value::Bool(false)),
        ));
    };
    let predicate = params
        .charge(*weight)
        .and_then(|()| selected(select, value, scope, params));
    predicate.map(Test::Data).ok_or_else(|| {
        if params.budget.get() == 0 {
            format!("{path}: the conditions repeat the values of parameters too often")
        } else {
            format!("{path}: the value of parameter {shown} is not supported")
        }
    })
}

/// The predicate for the records that a selection starts with.
fn selected(select: &Value, value: &Value, scope: &Scope, params: &Params) -> Option<Value> {
    let kind = select.as_str().or_else(|| select.get("type")?.as_str())?;
    let field_of = |key: &str| {
        let field = scope.field(key).map_or(key, |field| field.name.as_str());
        params.charge(field.len()).map(|()| field.to_owned())
    };
    // A date given by its parts, or anything else that is not a plain value.
    let plain = |value: &Value| !(value.is_object() || value.is_array());
    match kind {
        "interval" => {
            let ranges = value
                .as_object()?
                .iter()
                .map(|(key, range)| {
                    let ends = range.as_array()?;
                    if scope.field(key).is_some_and(|field| field.is_discrete) {
                        return ends
                            .iter()
                            .all(plain)
                            .then_some(json!({"field": field_of(key)?, "oneOf": ends}));
                    }
                    if ends.len() != 2 || !ends.iter().all(plain) {
                        return None;
                    }
                    Some(json!({"field": field_of(key)?, "range": range}))
                })
                .collect::<Option<Vec<_>>>()?;
            (!ranges.is_empty()).then(|| json!({ "and": ranges }))
        }
        "point" => {
            let projected = |key: &str| select.get(key).and_then(Value::as_array);
            let single = match (projected("fields"), projected("encodings")) {
                (Some(fields), None) if fields.len() == 1 => Some(fields[0].as_str()?.to_owned()),
                (None, Some(channels)) if channels.len() == 1 => {
                    Some(field_of(channels[0].as_str()?)?)
                }
                _ => None,
            };
            let values = match value {
                Value::Array(values) => values.as_slice(),
                value => std::slice::from_ref(value),
            };
            let picks = values
                .iter()
                .map(|value| match value {
                    Value::Object(fields) if !fields.is_empty() => {
                        let tests = fields
                            .iter()
                            .map(|(key, value)| {
                                if !plain(value) {
                                    return None;
                                }
                                let field = if projected("fields").is_some() {
                                    params.charge(key.len())?;
                                    key.clone()
                                } else {
                                    field_of(key)?
                                };
                                Some(json!({"field": field, "equal": value}))
                            })
                            .collect::<Option<Vec<_>>>()?;
                        Some(json!({ "and": tests }))
                    }
                    value if plain(value) => {
                        let field = single.as_ref()?;
                        params.charge(field.len())?;
                        Some(json!({"field": field, "equal": value}))
                    }
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            (!picks.is_empty()).then(|| json!({ "or": picks }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(channel: Value, params: Value) -> Value {
        let mut spec = json!({
            "mark": "point",
            "params": params,
            "encoding": {"x": {"field": "a"}, "color": channel},
        });
        resolve_conditions(&mut spec).unwrap();
        spec["encoding"]["color"].take()
    }

    #[test]
    fn a_selection_without_a_value_holds_unless_empty_is_false() {
        let brush = json!([{"name": "brush", "select": "interval"}]);
        let channel = |empty: Value| json!({"condition": {"param": "brush", "empty": empty, "field": "c"}, "value": "grey"});
        assert_eq!(
            resolved(channel(json!(null)), brush.clone()),
            json!({"field": "c"})
        );
        assert_eq!(
            resolved(channel(json!(false)), brush.clone()),
            json!({"value": "grey"})
        );
        let nested = json!({
            "condition": {"test": {"and": [{"param": "brush"}, "datum.a > 1"]}, "value": "red"}
        });
        assert_eq!(
            resolved(nested, brush),
            json!({"condition": [{"test": {"and": ["datum.a > 1"]}, "value": "red"}]})
        );
    }

    #[test]
    fn a_conditional_field_becomes_the_channel() {
        assert_eq!(
            resolved(
                json!({"condition": {"test": "datum.a", "field": "c", "type": "nominal"}, "value": "grey"}),
                json!([])
            ),
            json!({"field": "c", "type": "nominal",
                   "condition": [{"test": {"not": "datum.a"}, "value": "grey"}]})
        );
    }

    #[test]
    fn a_selection_with_a_value_tests_its_fields() {
        let test = |param: Value| {
            let channel = json!({"condition": {"param": "p", "value": "red"}});
            resolved(channel, json!([param]))["condition"][0]["test"].take()
        };
        assert_eq!(
            test(json!({"name": "p", "select": "interval", "value": {"x": [1, 2]}})),
            json!({"and": [{"field": "a", "range": [1, 2]}]})
        );
        assert_eq!(
            test(json!({"name": "p", "select": {"type": "point", "fields": ["c"]}, "value": 4})),
            json!({"or": [{"field": "c", "equal": 4}]})
        );
    }

    #[test]
    fn repeated_selections_are_bounded() {
        let values: Vec<Value> = (0..20_000).map(|id| json!({ "id": id })).collect();
        let view = json!({"mark": "point", "encoding": {
            "color": {"condition": {"param": "p", "value": "red"}, "value": "blue"}
        }});
        let mut spec = json!({
            "params": [{"name": "p", "select": "point", "value": values}],
            "hconcat": vec![view; 100]
        });
        let error = resolve_conditions(&mut spec).unwrap_err();
        assert!(error.contains("too often"), "{error}");
    }
}
