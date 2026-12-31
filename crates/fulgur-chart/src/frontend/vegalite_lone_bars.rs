//! Bars with a value on one axis and nothing on the other.
//!
//! Vega-Lite gives them the band of a single category without a name: one step wide, or the
//! size of the view, with the usual padding. They get a constant on that axis here.

use serde_json::{Map, Value, json};

use super::fields;

const MAX_DEPTH: usize = 64;

/// The keys that hold views with axes of their own.
const VIEWS: [&str; 4] = ["hconcat", "vconcat", "concat", "spec"];

/// The encodings around a view.
struct Around<'a> {
    encoding: Option<&'a Value>,
    outer: Option<&'a Around<'a>>,
}

impl<'a> Around<'a> {
    fn member(&self, channel: &str, key: &str) -> Option<&'a Value> {
        self.encoding
            .and_then(|encoding| encoding.get(channel))
            .and_then(|definition| definition.get(key))
            .filter(|value| !value.is_null())
            .or_else(|| self.outer?.member(channel, key))
    }

    fn has(&self, channel: &str) -> bool {
        let own = self.encoding.and_then(|encoding| encoding.get(channel));
        own.is_some_and(|value| !value.is_null())
            || self.outer.is_some_and(|outer| outer.has(channel))
    }

    /// Whether the channel places a number that is no bin.
    fn is_measure(&self, channel: &str) -> bool {
        let is_quantitative = match self.member(channel, "type") {
            Some(kind) => kind == "quantitative",
            None => self.member(channel, "aggregate").is_some(),
        };
        let is_off = |key| {
            let value = self.member(channel, key);
            value.is_none_or(|value| value == &Value::Bool(false))
        };
        is_quantitative
            && is_off("bin")
            && is_off("timeUnit")
            && (self.member(channel, "field").is_some()
                || self.member(channel, "aggregate").is_some())
    }
}

/// Place the bars of all views that have only one axis.
pub(super) fn place_lone_bars(spec: &mut Value) {
    place(spec, None, 0);
}

fn place(view: &mut Value, outer: Option<&Around<'_>>, depth: usize) {
    let Some(view) = view.as_object_mut().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    if view.contains_key("mark") || view.contains_key("layer") {
        for (channel, across) in [("y", "x"), ("x", "y")] {
            let is_free = [
                channel.to_owned(),
                format!("{channel}2"),
                format!("{channel}Offset"),
            ]
            .iter()
            .all(|name| !outer.is_some_and(|outer| outer.has(name)) && !names(view, name, 0));
            if is_free {
                place_unit(view, channel, across, outer, depth);
            }
        }
        return;
    }
    let encoding = view.get("encoding").cloned();
    let around = Around {
        encoding: encoding.as_ref(),
        outer,
    };
    for key in VIEWS {
        match view.get_mut(key) {
            Some(Value::Array(children)) => children
                .iter_mut()
                .for_each(|child| place(child, Some(&around), depth + 1)),
            Some(child) => place(child, Some(&around), depth + 1),
            None => {}
        }
    }
}

/// Whether the view or one of its layers has the channel.
fn names(view: &Map<String, Value>, channel: &str, depth: usize) -> bool {
    let own = view.get("encoding").and_then(|own| own.get(channel));
    own.is_some_and(|definition| !definition.is_null())
        || depth <= MAX_DEPTH
            && view
                .get("layer")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
                .any(|layer| names(layer, channel, depth + 1))
}

fn place_unit(
    view: &mut Map<String, Value>,
    channel: &str,
    across: &str,
    outer: Option<&Around<'_>>,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let is_bar = super::read_mark_name(view) == Some("bar");
    if is_bar {
        let around = Around {
            encoding: view.get("encoding"),
            outer,
        };
        if around.is_measure(across) {
            let encoding = view.entry("encoding").or_insert_with(|| json!({}));
            if let Some(encoding) = encoding.as_object_mut() {
                encoding.insert(channel.into(), fields::nameless_category());
            }
        }
        return;
    }
    let encoding = view.get("encoding").cloned();
    let around = Around {
        encoding: encoding.as_ref(),
        outer,
    };
    let layers = view.get_mut("layer").and_then(Value::as_array_mut);
    for layer in layers
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        place_unit(layer, channel, across, Some(&around), depth + 1);
    }
}
