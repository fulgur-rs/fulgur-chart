//! Vega-Lite interval selections that are bound to scales (`"bind": "scales"`), which make
//! a chart pan and zoom.
//!
//! A still image shows only how such a chart starts: its marks are clipped to the view,
//! which would hold them while the scales move, and a `value` of the selection is the first
//! domain of its scales.

use super::repeat::VIEW_LISTS;
use crate::guard::InputLimits;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Deeper views are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;
const CHANNELS: [&str; 2] = ["x", "y"];
/// How many selections above the unit views are read, and how many entries their `views` have
/// together: each unit view compares them.
const MAX_SELECTIONS: usize = 1024;
const MAX_VIEW_NAMES: usize = 4096;

/// Where a view is in the spec.
type Path = Vec<Step>;

#[derive(Clone, Debug)]
enum Step {
    Key(&'static str),
    Index(usize),
}

struct Unit<'a> {
    path: Path,
    /// For x and y.
    scales: [UnitScale<'a>; 2],
}

/// What a unit view says about the scale of a position channel.
struct UnitScale<'a> {
    /// The first of the unit views that share the scale.
    group: usize,
    channel: Option<(Path, &'a Map<String, Value>)>,
    /// The selection that moves the scale, with the domain it starts with.
    bound: Option<Option<&'a [Value; 2]>>,
}

/// A selection, read once for all the views it reaches.
#[derive(Clone)]
struct Selection<'a> {
    binds_scales: bool,
    /// The position channels it is about, as indices of `CHANNELS`, in their order.
    channels: Vec<usize>,
    value: Option<&'a Map<String, Value>>,
    /// The views that it is meant for, if it is above them.
    views: Option<&'a Vec<Value>>,
}

#[derive(Default)]
struct Bindings<'a> {
    max_units: usize,
    units: Vec<Unit<'a>>,
    /// The selections of all non-unit views so far. Vega-Lite hands them to every unit view
    /// that comes later.
    selections: Vec<Selection<'a>>,
    view_names: usize,
    names: Vec<&'a str>,
}

/// The view that defines a channel, the channel and its first domain.
type FirstDomain = (Path, &'static str, [Value; 2]);

/// The view that defines each position channel of a view, and the definition.
type Inherited<'a> = [Option<(Path, &'a Map<String, Value>)>; 2];

/// Write what a bound selection means for a still image into the marks and scales of `spec`.
pub(super) fn apply_scale_bindings(spec: &mut Value, limits: &InputLimits) -> Result<(), String> {
    if !binds_scales(spec, 0) {
        return Ok(());
    }
    let mut bindings = Bindings {
        max_units: limits.max_vega_composition_views,
        ..Bindings::default()
    };
    bindings.visit(spec, &mut Vec::new(), &Inherited::default())?;
    if bindings.units.len() > bindings.max_units {
        // The guard of compositions reports it.
        return Ok(());
    }
    let (clipped, domains) = bindings.resolve();
    for path in clipped {
        let view = view_at(spec, &path).and_then(Value::as_object_mut);
        // Maps have no scales.
        let view = view.filter(|view| super::read_mark_name(view) != Some("geoshape"));
        if let Some(mark) = view.and_then(|view| view.get_mut("mark")) {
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
                scale.insert("domain".to_owned(), Value::from(domain.to_vec()));
                scale.insert("nice".to_owned(), false.into());
                scale.insert("zero".to_owned(), false.into());
            }
        }
    }
    Ok(())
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
pub(super) fn clip(mark: &mut Value) {
    if let Value::String(name) = mark {
        *mark = Value::Object(Map::from_iter([("type".to_owned(), name.as_str().into())]));
    }
    if let Some(mark) = mark.as_object_mut() {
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

impl<'a> Selection<'a> {
    fn read(param: &'a Value) -> Option<Self> {
        let select = param.get("select")?;
        let listed = |key: &str| select.get(key).and_then(Value::as_array);
        // Only the first value of a list is the interval.
        let values = match param.get("value") {
            Some(Value::Array(values)) => &values[..],
            Some(value) => std::slice::from_ref(value),
            None => &[],
        };
        let mut channels = Vec::new();
        let add = |name: &str| {
            if let Some(channel) = CHANNELS.iter().position(|channel| *channel == name)
                && !channels.contains(&channel)
            {
                channels.push(channel);
            }
        };
        if let Some(encodings) = listed("encodings") {
            encodings.iter().filter_map(Value::as_str).for_each(add);
        } else if listed("fields").is_none() {
            // The keys of the value name the channels.
            let mut keys = values
                .iter()
                .filter_map(Value::as_object)
                .flat_map(|value| value.keys().map(String::as_str))
                .peekable();
            if keys.peek().is_none() || keys.clone().any(|key| !is_channel(key)) {
                CHANNELS.into_iter().for_each(add);
            } else {
                keys.for_each(add);
            }
        }
        Some(Self {
            binds_scales: is_scale_binding(param),
            channels,
            value: values.first().and_then(Value::as_object),
            views: param
                .get("views")
                .and_then(Value::as_array)
                .filter(|views| !views.is_empty()),
        })
    }

    /// The first domain that the selection gives the scale of a channel.
    fn domain(
        &self,
        channel: &str,
        definition: &Map<String, Value>,
    ) -> Result<Option<&'a [Value; 2]>, String> {
        let Some(value) = self.value else {
            return Ok(None);
        };
        let field = definition.get("field").and_then(Value::as_str);
        let Some(domain) = value
            .get(channel)
            .or_else(|| value.get(field?))
            .filter(|domain| !domain.is_null())
        else {
            return Ok(None);
        };
        domain
            .as_array()
            .and_then(|ends| <&[Value; 2]>::try_from(&ends[..]).ok())
            .filter(|ends| ends.iter().all(is_end))
            .map(Some)
            .ok_or_else(|| {
                format!("params.value.{channel} of a selection must be two numbers or dates")
            })
    }
}

/// Whether a value can be the end of an interval. Every view gets a copy of it, so that it
/// must be short.
fn is_end(value: &Value) -> bool {
    const MAX_BYTES: usize = 128;
    const MAX_PARTS: usize = 16;
    match value {
        Value::Number(_) => true,
        Value::String(date) => date.len() <= MAX_BYTES,
        Value::Object(date) => {
            date.len() <= MAX_PARTS
                && date.iter().all(|(part, value)| {
                    part.len() <= MAX_BYTES
                        && match value {
                            Value::String(name) => name.len() <= MAX_BYTES,
                            Value::Number(_) | Value::Bool(_) => true,
                            _ => false,
                        }
                })
        }
        _ => false,
    }
}

/// Whether Vega-Lite takes a key of a selection's value for an encoding channel. It ignores
/// all keys if there is another one.
fn is_channel(key: &str) -> bool {
    matches!(
        key,
        "x" | "y"
            | "x2"
            | "y2"
            | "xOffset"
            | "yOffset"
            | "longitude"
            | "latitude"
            | "longitude2"
            | "latitude2"
            | "theta"
            | "theta2"
            | "radius"
            | "radius2"
            | "color"
            | "fill"
            | "stroke"
            | "opacity"
            | "fillOpacity"
            | "strokeOpacity"
            | "strokeWidth"
            | "strokeDash"
            | "size"
            | "angle"
            | "shape"
            | "time"
            | "text"
            | "href"
            | "url"
            | "description"
            | "key"
    )
}

/// The field that a selection can hold of a position channel with a continuous scale.
fn projected_field(definition: &Map<String, Value>) -> Option<(&str, Option<&Value>)> {
    let given = |key: &str| definition.get(key).filter(|value| !value.is_null());
    let field = definition.get("field")?.as_str()?;
    if given("aggregate").is_some() {
        return None;
    }
    let scale_type = given("scale").and_then(|scale| scale.get("type")?.as_str());
    if matches!(scale_type, Some("band" | "point")) {
        return None;
    }
    let continuous = match definition.get("type").and_then(Value::as_str) {
        Some(kind) => matches!(kind, "quantitative" | "temporal"),
        None => {
            given("timeUnit").is_some()
                || given("bin").is_some_and(|bin| *bin != Value::Bool(false))
        }
    };
    continuous.then_some((field, given("timeUnit")))
}

/// The ends of a selection in the direction of the scale's own domain. The selection has none.
fn directed(ends: &[Value; 2], descending: bool) -> [Value; 2] {
    let [first, last] = ends;
    let swapped = match (instant(first), instant(last)) {
        (Some(from), Some(to)) => {
            if descending {
                from < to
            } else {
                from > to
            }
        }
        _ => false,
    };
    if swapped {
        [last.clone(), first.clone()]
    } else {
        ends.clone()
    }
}

fn instant(end: &Value) -> Option<f64> {
    match end {
        Value::Number(number) => number.as_f64(),
        date => super::transform::temporal_value(date, "").ok(),
    }
}

/// The numbers of an explicit domain that runs downwards. Vega-Lite does not compare dates.
fn descends(domain: &Value) -> bool {
    match domain.as_array().map(Vec::as_slice) {
        Some([first, last]) => first
            .as_f64()
            .zip(last.as_f64())
            .is_some_and(|(first, last)| first > last),
        _ => false,
    }
}

/// Vega-Lite starts a chart with the value of a selection only in a single view and in
/// layers, there with a check that skips every other level.
fn starts_with_value(path: &[Step], object: &Map<String, Value>) -> bool {
    let layers = path
        .iter()
        .filter(|step| matches!(step, Step::Key(_)))
        .count();
    let only_layers = path
        .iter()
        .all(|step| matches!(step, Step::Key("layer") | Step::Index(_)));
    let encoding = object.get("encoding");
    let faceted = ["row", "column", "facet"].into_iter().any(|channel| {
        encoding
            .and_then(|encoding| encoding.get(channel))
            .is_some_and(|definition| !definition.is_null())
    });
    only_layers && !faceted && (layers == 0 || layers % 2 == 1)
}

impl<'a> Bindings<'a> {
    /// The marks to clip, and the first domains of the scales.
    fn resolve(self) -> (Vec<Path>, Vec<FirstDomain>) {
        let mut clipped = vec![false; self.units.len()];
        let mut domains = Vec::new();
        for (axis, channel) in CHANNELS.into_iter().enumerate() {
            let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (index, unit) in self.units.iter().enumerate() {
                groups
                    .entry(unit.scales[axis].group)
                    .or_default()
                    .push(index);
            }
            for group in groups.into_values() {
                let scales = || group.iter().map(|&unit| &self.units[unit].scales[axis]);
                // The last selection wins.
                let Some(domain) = scales().filter_map(|scale| scale.bound).next_back() else {
                    continue;
                };
                for &unit in &group {
                    clipped[unit] = true;
                }
                let Some(ends) = domain else {
                    continue;
                };
                let mut own = scales().filter_map(|scale| {
                    let domain = scale.channel.as_ref()?.1.get("scale")?.get("domain")?;
                    (!domain.is_null()).then_some(domain)
                });
                let descending = own
                    .next()
                    .is_some_and(|first| descends(first) && own.all(|other| other == first));
                let ends = directed(ends, descending);
                for (owner, _) in scales().filter_map(|scale| scale.channel.as_ref()) {
                    domains.push((owner.clone(), channel, ends.clone()));
                }
            }
        }
        let paths = self.units.into_iter().zip(clipped);
        let paths = paths.filter_map(|(unit, clipped)| clipped.then_some(unit.path));
        (paths.collect(), domains)
    }

    /// Add the unit views below `node`, and return for x and y those whose scale the parent
    /// of `node` may merge with that of other views.
    fn visit(
        &mut self,
        node: &'a Value,
        path: &mut Path,
        inherited: &Inherited<'a>,
    ) -> Result<[Vec<usize>; 2], String> {
        let Some(object) = node.as_object().filter(|_| {
            path.len() <= 2 * MAX_DEPTH
                && self.names.len() <= MAX_DEPTH
                && self.units.len() <= self.max_units
        }) else {
            return Ok(Default::default());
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
            self.add_unit(object, path, channels)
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
    ) -> Result<[Vec<usize>; 2], String> {
        for selection in params(object).filter_map(Selection::read) {
            self.view_names += selection.views.map_or(0, |views| {
                let names = |view: &Value| view.as_array().map_or(1, |steps| steps.len().max(1));
                views.iter().map(names).sum()
            });
            self.selections.push(selection);
            if self.selections.len() > MAX_SELECTIONS || self.view_names > MAX_VIEW_NAMES {
                return Err(format!(
                    "params: the views above the marks may have {MAX_SELECTIONS} selections with {MAX_VIEW_NAMES} names in their `views`"
                ));
            }
        }
        let nothing = Inherited::default();
        let mut open: [Vec<usize>; 2] = Default::default();
        for (key, index, view) in child_views(object) {
            let length = path.len();
            path.push(Step::Key(key));
            path.extend(index.map(Step::Index));
            // Only layers inherit an encoding.
            let inherited = if key == "layer" { channels } else { &nothing };
            let below = self.visit(view, path, inherited)?;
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
            } else if let Some(&first) = units.first() {
                for unit in units {
                    self.units[*unit].scales[axis].group = first;
                }
            }
        }
        Ok(open)
    }

    fn add_unit(
        &mut self,
        object: &'a Map<String, Value>,
        path: &Path,
        channels: Inherited<'a>,
    ) -> Result<[Vec<usize>; 2], String> {
        // Parameters from above take the place of the view's own.
        let mut selections: Vec<Selection<'a>> = self
            .selections
            .iter()
            .filter(|selection| self.reaches(selection))
            .cloned()
            .collect();
        if selections.is_empty() {
            selections.extend(params(object).filter_map(Selection::read));
        }
        // Vega-Lite drops the parameters of marks that consist of others.
        let mark = object.get("mark");
        let kind = mark.and_then(|mark| mark.get("type").unwrap_or(mark).as_str());
        if matches!(kind, Some("boxplot" | "errorbar" | "errorband")) {
            selections.clear();
        }
        let starts = starts_with_value(path, object);
        let mut bound = [None; 2];
        for selection in selections.iter().filter(|selection| selection.binds_scales) {
            let mut fields = Vec::new();
            for &axis in &selection.channels {
                let Some((_, definition)) = &channels[axis] else {
                    continue;
                };
                // A field on both channels moves only the first.
                let Some(field) =
                    projected_field(definition).filter(|field| !fields.contains(field))
                else {
                    continue;
                };
                fields.push(field);
                let domain = selection.domain(CHANNELS[axis], definition)?;
                bound[axis] = Some(domain.filter(|_| starts));
            }
        }
        let index = self.units.len();
        let [x, y] = channels;
        let scale = |channel, bound| UnitScale {
            group: index,
            channel,
            bound,
        };
        self.units.push(Unit {
            path: path.clone(),
            scales: [scale(x, bound[0]), scale(y, bound[1])],
        });
        Ok([vec![index], vec![index]])
    }

    /// Whether a selection of a view above is meant for the current unit view: `views` holds
    /// names on the way to it, or lists of them in their order.
    fn reaches(&self, selection: &Selection) -> bool {
        selection.views.is_none_or(|views| {
            views.iter().any(|view| match view {
                Value::String(name) => self.names.contains(&name.as_str()),
                Value::Array(steps) => {
                    let mut names = self.names.iter();
                    steps
                        .iter()
                        .all(|step| names.any(|name| Some(*name) == step.as_str()))
                }
                _ => false,
            })
        })
    }
}
