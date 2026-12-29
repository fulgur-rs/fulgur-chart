//! Vega-Lite definitions that change the drawn data but that no parser reads.
//!
//! The default (non-strict) mode ignores unknown keys so that purely visual or
//! interactive options do not stop a chart from rendering. A `transform`, a facet or a
//! data-driven channel is different: dropping it draws a chart that looks right and
//! shows other data than the spec asks for. Those are rejected here, before any
//! rewrite, in the default mode as well. Constants (`{"value": ...}`) and channels
//! without a visual effect in a static image (`tooltip`, `href`, ...) stay ignored.

use serde_json::{Map, Value};

/// Deeper nodes are left to the composition guard, which rejects them.
const MAX_DEPTH: usize = 64;

/// Marks whose parsers skip unknown keys by default. The others reject them always.
const LENIENT_MARKS: [&str; 9] = [
    "bar", "line", "area", "trail", "point", "circle", "square", "rect", "arc",
];

/// Reject what `value` or any of its views would silently drop.
pub(super) fn reject_ignored_data(value: &Value) -> Result<(), String> {
    visit(value, &mut Vec::new(), "", 0)
}

fn visit<'a>(
    node: &'a Value,
    encodings: &mut Vec<&'a Map<String, Value>>,
    path: &str,
    depth: usize,
) -> Result<(), String> {
    let Some(object) = node.as_object() else {
        return Ok(());
    };
    if depth > MAX_DEPTH {
        return Ok(());
    }
    match object.get("transform") {
        None | Some(Value::Null) => {}
        Some(Value::Array(steps)) if steps.is_empty() => {}
        Some(_) => {
            return Err(format!(
                "{} is not supported yet",
                join_path(path, "transform")
            ));
        }
    }
    let own = object.get("encoding").and_then(Value::as_object);
    if let Some(own) = own {
        encodings.push(own);
    }
    let result = visit_views(object, encodings, path, depth);
    if own.is_some() {
        encodings.pop();
    }
    result
}

fn visit_views<'a>(
    object: &'a Map<String, Value>,
    encodings: &mut Vec<&'a Map<String, Value>>,
    path: &str,
    depth: usize,
) -> Result<(), String> {
    for operator in ["layer", "hconcat", "vconcat"] {
        if let Some(children) = object.get(operator).and_then(Value::as_array) {
            for (index, child) in children.iter().enumerate() {
                let child_path = format!("{}[{index}]", join_path(path, operator));
                visit(child, encodings, &child_path, depth + 1)?;
            }
        }
    }
    match super::read_mark_name(object) {
        Some(mark) => {
            let encoding = Encoding(encodings);
            check_unit(object, mark, &encoding)
                .map_err(|(place, why)| format!("{} {why}", join_path(path, &place)))
        }
        None => Ok(()),
    }
}

fn join_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// The encoding of one view: its own channels over those of the enclosing layers.
struct Encoding<'s, 'a>(&'s [&'a Map<String, Value>]);

impl<'a> Encoding<'_, 'a> {
    /// The definition in effect for `channel`; `null` removes an inherited one.
    fn channel(&self, channel: &str) -> Option<&'a Value> {
        self.0
            .iter()
            .rev()
            .find_map(|encoding| encoding.get(channel))
            .filter(|definition| !definition.is_null())
    }

    fn object(&self, channel: &str) -> Option<&'a Map<String, Value>> {
        self.channel(channel).and_then(Value::as_object)
    }
}

/// Where the ignored definition is, relative to the view, and what is wrong with it.
type Ignored = (String, String);

fn check_unit(
    object: &Map<String, Value>,
    mark: &str,
    encoding: &Encoding<'_, '_>,
) -> Result<(), Ignored> {
    for channel in ["row", "column", "facet"] {
        if encoding.channel(channel).is_some() {
            return Err((
                format!("encoding.{channel}"),
                "is not supported yet: the views would be drawn on top of each other".into(),
            ));
        }
    }
    if !LENIENT_MARKS.contains(&mark)
        || super::is_ranged_bar_or_rect(object)
        || super::is_ranged_area(object)
    {
        return Ok(());
    }

    for channel in dropped_channels(mark) {
        let Some(definition) = encoding.channel(channel) else {
            continue;
        };
        if is_data_driven(definition) {
            return Err((
                format!("encoding.{channel}"),
                format!("from data is not supported on {mark} marks yet"),
            ));
        }
    }
    // These channels read a field, but neither a datum nor a condition on the data.
    for channel in ["color", "size", "shape", "strokeDash", "strokeWidth"] {
        let Some(definition) = encoding.object(channel) else {
            continue;
        };
        if !channel_reaches_mark(mark, channel) {
            continue;
        }
        for (key, dropped) in [
            ("condition", has_data_condition(definition)),
            (
                "datum",
                definition.get("datum").is_some_and(|v| !v.is_null()),
            ),
        ] {
            if dropped {
                return Err((
                    format!("encoding.{channel}.{key}"),
                    format!("is not supported on {mark} marks yet"),
                ));
            }
        }
    }
    check_positions(mark, encoding)?;
    if mark == "rect" {
        check_rect(encoding)?;
    }
    if mark == "arc"
        && encoding
            .object("theta")
            .and_then(|theta| theta.get("scale"))
            .is_some_and(|scale| scale.as_object().is_none_or(|scale| !scale.is_empty()))
    {
        return Err((
            "encoding.theta.scale".into(),
            "is not supported on arc marks yet".into(),
        ));
    }
    Ok(())
}

/// Channels that Vega-Lite draws on `mark` and its parser here does not read.
fn dropped_channels(mark: &str) -> impl Iterator<Item = &'static str> {
    let own: &[&str] = match mark {
        "bar" => &["size", "strokeWidth", "strokeDash"],
        // `order` is the order in which the path connects its points.
        "line" => &["size", "order"],
        "trail" => &["strokeWidth", "order"],
        "area" | "rect" | "arc" => &["strokeWidth"],
        "point" => &["strokeWidth", "strokeDash", "angle"],
        "circle" => &["size", "strokeWidth", "strokeDash"],
        "square" => &["strokeWidth", "strokeDash", "angle"],
        _ => &[],
    };
    ["fill", "stroke", "opacity", "fillOpacity", "strokeOpacity"]
        .into_iter()
        .chain(own.iter().copied())
}

/// Whether Vega-Lite applies `channel` to `mark` at all.
fn channel_reaches_mark(mark: &str, channel: &str) -> bool {
    match channel {
        "size" => !matches!(mark, "area" | "rect" | "arc"),
        "shape" => mark == "point",
        "strokeDash" => !matches!(mark, "area" | "trail" | "rect" | "arc"),
        _ => true,
    }
}

/// `position` channels keep their field, but not everything done to its values.
fn check_positions(mark: &str, encoding: &Encoding<'_, '_>) -> Result<(), Ignored> {
    for channel in ["x", "y"] {
        let Some(definition) = encoding.object(channel) else {
            continue;
        };
        if definition.get("impute").is_some_and(|v| !v.is_null()) {
            return Err((
                format!("encoding.{channel}.impute"),
                "is not supported yet".into(),
            ));
        }
        let measure = definition.get("type").and_then(Value::as_str) == Some("quantitative")
            || definition.contains_key("aggregate");
        let Some(stack) = definition.get("stack").filter(|_| measure) else {
            continue;
        };
        let ignored = match mark {
            "line" | "point" | "circle" | "square" => {
                !matches!(stack, Value::Null | Value::Bool(false))
            }
            "area" => {
                !matches!(stack, Value::Null | Value::Bool(true)) && stack.as_str() != Some("zero")
            }
            _ => false,
        };
        if ignored {
            return Err((
                format!("encoding.{channel}.stack"),
                format!("{stack} is not supported on {mark} marks yet"),
            ));
        }
    }
    Ok(())
}

/// A heatmap reads one color per cell and only knows a few aggregates.
fn check_rect(encoding: &Encoding<'_, '_>) -> Result<(), Ignored> {
    for channel in ["x", "y"] {
        if encoding
            .object(channel)
            .is_some_and(|definition| definition.get("aggregate").is_some_and(|v| !v.is_null()))
        {
            return Err((
                format!("encoding.{channel}.aggregate"),
                "is not supported on rect marks yet".into(),
            ));
        }
    }
    let Some(aggregate) = encoding
        .object("color")
        .and_then(|color| color.get("aggregate"))
        .filter(|aggregate| !aggregate.is_null())
    else {
        return Ok(());
    };
    if !aggregate
        .as_str()
        .is_some_and(|name| super::RECT_AGGREGATES.contains(&name))
    {
        return Err((
            "encoding.color.aggregate".into(),
            "must be mean, sum, min or max on rect marks for now".into(),
        ));
    }
    if encoding.channel("detail").is_some_and(is_data_driven) {
        return Err((
            "encoding.detail".into(),
            "cannot be combined with aggregate on rect marks yet".into(),
        ));
    }
    Ok(())
}

/// Whether a channel definition (or a list of them) takes its value from the data.
fn is_data_driven(definition: &Value) -> bool {
    match definition {
        Value::Object(definition) => {
            has_field(definition)
                || definition.get("datum").is_some_and(|v| !v.is_null())
                || has_data_condition(definition)
        }
        Value::Array(definitions) => definitions.iter().any(is_data_driven),
        _ => false,
    }
}

fn has_field(definition: &Map<String, Value>) -> bool {
    ["field", "aggregate"]
        .iter()
        .any(|key| definition.get(*key).is_some_and(|value| !value.is_null()))
}

/// Whether a `condition` tests the data or reads a field. One that only switches
/// constants on an interactive parameter has no meaning in a static image.
fn has_data_condition(definition: &Map<String, Value>) -> bool {
    let tests_data = |condition: &Value| {
        condition
            .as_object()
            .is_some_and(|condition| condition.contains_key("test") || has_field(condition))
    };
    match definition.get("condition") {
        Some(Value::Array(conditions)) => conditions.iter().any(tests_data),
        Some(condition) => tests_data(condition),
        None => false,
    }
}
