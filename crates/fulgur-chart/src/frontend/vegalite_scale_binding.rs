//! Vega-Lite interval selections that are bound to scales (`"bind": "scales"`), which make
//! a chart pan and zoom.
//!
//! A still image shows only how such a chart starts: its marks are clipped to the view,
//! which would hold them while the scales move, and a `value` of the selection is the first
//! domain of its scales.

use super::repeat::VIEW_LISTS;
use serde_json::{Map, Value};

/// Deeper views are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;
const CHANNELS: [&str; 2] = ["x", "y"];

/// Where a view is in the spec.
type Path = Vec<Step>;

#[derive(Clone, Debug)]
enum Step {
    Key(&'static str),
    Index(usize),
}

struct Unit {
    path: Path,
    /// For x and y: whether a selection moves the scale.
    bound: [bool; 2],
}

#[derive(Default)]
struct Bindings<'a> {
    units: Vec<Unit>,
    /// The parameters of all non-unit views so far. Vega-Lite hands them to every unit view
    /// that comes later.
    selections: Vec<&'a Value>,
    names: Vec<&'a str>,
    /// First domains: the view that defines a channel, the channel and its domain.
    domains: Vec<(Path, &'static str, Value)>,
}

/// The view that defines each position channel of a view, and the definition.
type Inherited<'a> = [Option<(Path, &'a Map<String, Value>)>; 2];

/// Write what a bound selection means for a still image into the marks and scales of `spec`.
pub(super) fn apply_scale_bindings(spec: &mut Value) {
    if !binds_scales(spec, 0) {
        return;
    }
    let mut bindings = Bindings::default();
    bindings.visit(spec, &mut Vec::new(), &Inherited::default());
    let Bindings { units, domains, .. } = bindings;
    for unit in units.iter().filter(|unit| unit.bound.contains(&true)) {
        if let Some(mark) = view_at(spec, &unit.path).and_then(|view| view.get_mut("mark")) {
            clip(mark);
        }
    }
    for (path, channel, domain) in domains {
        let definition = view_at(spec, &path)
            .and_then(|view| view.get_mut("encoding")?.get_mut(channel)?.as_object_mut());
        if let Some(definition) = definition {
            let scale = definition.entry("scale").or_insert(Value::Null);
            if !scale.is_object() {
                *scale = Value::Object(Map::new());
            }
            if let Some(scale) = scale.as_object_mut() {
                // The domain is used as it is.
                for key in ["domainMin", "domainMax", "padding"] {
                    scale.remove(key);
                }
                scale.insert("domain".to_owned(), domain);
                scale.insert("nice".to_owned(), false.into());
                scale.insert("zero".to_owned(), false.into());
            }
        }
    }
}

/// Remove the selections that a still image shows nothing of, once their conditions are
/// resolved. An interval selection that is not bound to scales has a brush at its `value`.
pub(super) fn drop_idle_selections(node: &mut Value) {
    drop_idle_below(node, 0);
}

fn drop_idle_below(node: &mut Value, depth: usize) {
    let Some(object) = node.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    if let Some(Value::Array(params)) = object.get_mut("params") {
        params.retain(|param| {
            let Some(select) = param.get("select") else {
                return true;
            };
            let interval = select.get("type").unwrap_or(select) == "interval";
            let has_value = param.get("value").is_some_and(|value| !value.is_null());
            interval && has_value && !is_scale_binding(param)
        });
        if params.is_empty() {
            object.remove("params");
        }
    }
    for key in VIEW_LISTS {
        if let Some(Value::Array(views)) = object.get_mut(key) {
            for view in views {
                drop_idle_below(view, depth + 1);
            }
        }
    }
    if let Some(view) = object.get_mut("spec") {
        drop_idle_below(view, depth + 1);
    }
}

/// Whether anything below `node` is bound to scales. Most charts have no parameters.
fn binds_scales(node: &Value, depth: usize) -> bool {
    let Some(object) = node.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    params(object).any(is_scale_binding)
        || child_views(object).any(|(_, _, child)| binds_scales(child, depth + 1))
}

fn params(object: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    let params = object.get("params").and_then(Value::as_array);
    params.into_iter().flatten()
}

fn child_views(
    object: &Map<String, Value>,
) -> impl Iterator<Item = (&'static str, Option<usize>, &Value)> {
    let listed = VIEW_LISTS.into_iter().flat_map(|key| {
        let views = object.get(key).and_then(Value::as_array);
        let numbered = views.into_iter().flatten().enumerate();
        numbered.map(move |(index, view)| (key, Some(index), view))
    });
    listed.chain(object.get("spec").map(|view| ("spec", None, view)))
}

fn view_at<'a>(spec: &'a mut Value, path: &[Step]) -> Option<&'a mut Value> {
    path.iter().try_fold(spec, |node, step| match step {
        Step::Key(key) => node.get_mut(*key),
        Step::Index(index) => node.get_mut(*index),
    })
}

/// A mark that says nothing about `clip` is clipped.
fn clip(mark: &mut Value) {
    if let Value::String(name) = mark {
        *mark = Value::Object(Map::from_iter([("type".to_owned(), name.as_str().into())]));
    }
    if let Some(mark) = mark.as_object_mut()
        && mark.get("type").and_then(Value::as_str) != Some("geoshape")
    {
        mark.entry("clip").or_insert(Value::Bool(true));
    }
}

/// An interval selection for all views together that is bound to scales.
fn is_scale_binding(param: &Value) -> bool {
    let select = param.get("select");
    let (kind, resolve) = match select {
        Some(Value::Object(select)) => (
            select.get("type").and_then(Value::as_str),
            select.get("resolve").and_then(Value::as_str),
        ),
        _ => (select.and_then(Value::as_str), None),
    };
    kind == Some("interval")
        && resolve.is_none_or(|resolve| resolve == "global")
        && param.get("bind").and_then(Value::as_str) == Some("scales")
}

/// Whether a selection moves the scale of `channel`.
fn selects(param: &Value, channel: &str) -> bool {
    param
        .get("select")
        .and_then(|select| select.get("encodings")?.as_array())
        .is_none_or(|encodings| encodings.iter().any(|name| name == channel))
}

/// Whether a position channel has a continuous scale.
fn is_continuous(definition: &Map<String, Value>) -> bool {
    let set = |key: &str| definition.get(key).is_some_and(|value| !value.is_null());
    let scale_type = definition
        .get("scale")
        .and_then(|scale| scale.get("type")?.as_str());
    if matches!(scale_type, Some("band" | "point")) {
        return false;
    }
    match definition.get("type").and_then(Value::as_str) {
        Some(kind) => matches!(kind, "quantitative" | "temporal"),
        None => {
            set("aggregate")
                || set("timeUnit")
                || definition
                    .get("bin")
                    .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)))
                || definition.get("datum").is_some_and(Value::is_number)
        }
    }
}

/// The ends of a selection, which has no direction.
fn ascending(domain: &Value) -> Option<Value> {
    let mut ends = domain.as_array()?.clone();
    if let [first, last] = &mut ends[..]
        && first.as_f64() > last.as_f64()
    {
        std::mem::swap(first, last);
    }
    Some(Value::Array(ends))
}

impl<'a> Bindings<'a> {
    /// Add the unit views below `node`, and return for x and y those whose scale the parent
    /// of `node` may merge with that of other views.
    fn visit(
        &mut self,
        node: &'a Value,
        path: &mut Path,
        inherited: &Inherited<'a>,
    ) -> [Vec<usize>; 2] {
        let Some(object) = node
            .as_object()
            .filter(|_| path.len() <= 2 * MAX_DEPTH && self.names.len() <= MAX_DEPTH)
        else {
            return Default::default();
        };
        let encoding = object.get("encoding").and_then(Value::as_object);
        let mut channels = inherited.clone();
        for (slot, channel) in channels.iter_mut().zip(CHANNELS) {
            match encoding.and_then(|encoding| encoding.get(channel)) {
                Some(Value::Object(definition)) => *slot = Some((path.clone(), definition)),
                Some(Value::Null) => *slot = None,
                _ => {}
            }
        }
        let name = object.get("name").and_then(Value::as_str);
        self.names.extend(name);
        let open = if object.contains_key("mark") {
            self.add_unit(object, path, &channels)
        } else {
            self.visit_views(object, path, &channels)
        };
        if name.is_some() {
            self.names.pop();
        }
        open
    }

    fn visit_views(
        &mut self,
        object: &'a Map<String, Value>,
        path: &mut Path,
        channels: &Inherited<'a>,
    ) -> [Vec<usize>; 2] {
        self.selections
            .extend(params(object).filter(|param| param.get("select").is_some()));
        let nothing = Inherited::default();
        let mut open: [Vec<usize>; 2] = Default::default();
        for (key, index, view) in child_views(object) {
            let length = path.len();
            path.push(Step::Key(key));
            path.extend(index.map(Step::Index));
            // Only layers inherit an encoding.
            let inherited = if key == "layer" { channels } else { &nothing };
            let below = self.visit(view, path, inherited);
            path.truncate(length);
            for (open, below) in open.iter_mut().zip(below) {
                open.extend(below);
            }
        }
        let shares = object.contains_key("layer") || object.contains_key("spec");
        for (axis, units) in open.iter_mut().enumerate() {
            let resolve = object
                .get("resolve")
                .and_then(|resolve| resolve.get("scale")?.get(CHANNELS[axis])?.as_str());
            if !resolve.map_or(shares, |resolve| resolve == "shared") {
                units.clear();
            } else if units.iter().any(|unit| self.units[*unit].bound[axis]) {
                for unit in units {
                    self.units[*unit].bound[axis] = true;
                }
            }
        }
        open
    }

    fn add_unit(
        &mut self,
        object: &'a Map<String, Value>,
        path: &Path,
        channels: &Inherited<'a>,
    ) -> [Vec<usize>; 2] {
        // Parameters from above take the place of the view's own.
        let mut params: Vec<&Value> = self
            .selections
            .iter()
            .copied()
            .filter(|param| self.reaches(param))
            .collect();
        if params.is_empty() {
            params.extend(self::params(object));
        }
        params.retain(|param| is_scale_binding(param));
        // Vega-Lite drops the parameters of marks that consist of others.
        let mark = object.get("mark");
        let kind = mark.and_then(|mark| mark.get("type").unwrap_or(mark).as_str());
        if matches!(kind, Some("boxplot" | "errorbar" | "errorband")) {
            params.clear();
        }
        let mut bound = [false; 2];
        for (axis, channel) in CHANNELS.into_iter().enumerate() {
            let Some((owner, definition)) = &channels[axis] else {
                continue;
            };
            if !is_continuous(definition) {
                continue;
            }
            for param in params.iter().filter(|param| selects(param, channel)) {
                bound[axis] = true;
                let first = param.get("value").and_then(|value| value.get(channel));
                if let Some(domain) = first.and_then(ascending) {
                    self.domains.push((owner.clone(), channel, domain));
                }
            }
        }
        let index = self.units.len();
        self.units.push(Unit {
            path: path.clone(),
            bound,
        });
        [vec![index], vec![index]]
    }

    /// Whether a parameter of a view above is meant for the current unit view: `views` holds
    /// names on the way to it, or lists of them in their order.
    fn reaches(&self, param: &Value) -> bool {
        let Some(views) = param.get("views").and_then(Value::as_array) else {
            return true;
        };
        views.is_empty()
            || views.iter().any(|view| match view {
                Value::String(name) => self.names.contains(&name.as_str()),
                Value::Array(steps) => {
                    let mut names = self.names.iter();
                    steps
                        .iter()
                        .all(|step| names.any(|name| Some(*name) == step.as_str()))
                }
                _ => false,
            })
    }
}
