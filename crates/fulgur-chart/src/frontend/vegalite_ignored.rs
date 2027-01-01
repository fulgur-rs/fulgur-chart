//! Vega-Lite definitions that change the drawn data but that no parser reads.
//!
//! The default (non-strict) mode ignores unknown keys so that purely visual or
//! interactive options do not stop a chart from rendering. A `transform` or a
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
    visit(value, &mut Vec::new(), "", 0, check_unit)
}

/// The part of [`reject_ignored_data`] that strict mode needs as well: definitions made of
/// keys it knows, on lines, areas, trails and bars at dates that cannot draw them.
pub(super) fn reject_undrawn_paths(value: &Value) -> Result<(), String> {
    visit(value, &mut Vec::new(), "", 0, |object, mark, encoding| {
        if super::is_ranged_area(object) {
            return Ok(());
        }
        if super::time_bars::date_channel(object).is_some() {
            return check_unit(object, mark, encoding);
        }
        check_path(object, mark, encoding)
    })
}

/// Checks one view: its object, its mark and its encoding.
type UnitCheck = fn(&Map<String, Value>, &str, &Encoding<'_, '_>) -> Result<(), Ignored>;

fn visit<'a>(
    node: &'a Value,
    encodings: &mut Vec<&'a Map<String, Value>>,
    path: &str,
    depth: usize,
    check: UnitCheck,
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
    let result = visit_views(object, encodings, path, depth, check);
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
    check: UnitCheck,
) -> Result<(), String> {
    for operator in ["layer", "hconcat", "vconcat", "concat"] {
        if let Some(children) = object.get(operator).and_then(Value::as_array) {
            for (index, child) in children.iter().enumerate() {
                let child_path = format!("{}[{index}]", join_path(path, operator));
                visit(child, encodings, &child_path, depth + 1, check)?;
            }
        }
    }
    match super::read_mark_name(object) {
        Some(mark) => {
            let encoding = Encoding(encodings);
            check(object, mark, &encoding)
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

    /// A child field definition replaces the shared one here, while Vega-Lite merges the
    /// two property by property. Name the first property lost that way that changes the
    /// data; the look of the channel (`title`, `scale`, ...) is not checked.
    fn dropped_inheritance(&self, color_is_overridden: bool) -> Option<Ignored> {
        let (own, shared) = self.0.split_last()?;
        for (channel, definition) in *own {
            if color_is_overridden && channel == "color" {
                continue;
            }
            let Some(definition) = definition.as_object().filter(|own| {
                own.get("field").is_some_and(|field| !field.is_null())
                    || own.get("datum").is_some_and(|datum| !datum.is_null())
            }) else {
                continue;
            };
            let Some(parent) = shared
                .iter()
                .rev()
                .find_map(|encoding| encoding.get(channel))
                .and_then(Value::as_object)
            else {
                continue;
            };
            for key in [
                "aggregate",
                "bin",
                "timeUnit",
                "stack",
                "impute",
                "condition",
            ] {
                // A condition never moves the data; on these channels it is not even drawn.
                if key == "condition"
                    && (!has_data_condition(parent) || UNDRAWN_CHANNELS.contains(&channel.as_str()))
                {
                    continue;
                }
                if !definition.contains_key(key)
                    && parent
                        .get(key)
                        .is_some_and(|value| !says_nothing(key, value))
                {
                    return Some((
                        format!("encoding.{channel}"),
                        format!(
                            "does not inherit {key} from the shared encoding yet: \
                             repeat it in this view"
                        ),
                    ));
                }
            }
        }
        None
    }

    fn object(&self, channel: &str) -> Option<&'a Map<String, Value>> {
        self.channel(channel).and_then(Value::as_object)
    }
}

/// Channels a static image does not show. An aggregate or a bin on them still groups the
/// drawn records.
pub(super) const UNDRAWN_CHANNELS: [&str; 4] = ["tooltip", "href", "description", "key"];

/// Take [`UNDRAWN_CHANNELS`] out of a unit whose aggregates are resolved, since the parsers of
/// some marks accept only what they draw. On composite marks, a field that would split their
/// groups is an error.
pub(super) fn drop_undrawn_channels(top: &mut Map<String, Value>) -> Result<(), String> {
    let mark = super::read_mark_name(top).unwrap_or_default().to_owned();
    let is_composite = matches!(mark.as_str(), "boxplot" | "errorbar" | "errorband");
    let orient = top.get("mark").and_then(|mark| mark.get("orient"));
    let orient = orient.and_then(Value::as_str).map(str::to_owned);
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    let field_of = |definition: &Value| {
        let is_grouped = definition.get("aggregate").is_none_or(Value::is_null);
        let field = definition.get("field").filter(|_| is_grouped);
        field.and_then(Value::as_str).map(str::to_owned)
    };
    // The measured position does not group. Without a type a position is nominal.
    let kind = |channel: &str| {
        let definition = encoding.get(channel).filter(|value| !value.is_null())?;
        let is_number = ["aggregate", "bin"].iter().any(|key| {
            !matches!(
                definition.get(*key),
                None | Some(Value::Null | Value::Bool(false))
            )
        });
        let kind = definition.get("type").and_then(Value::as_str);
        Some(kind.unwrap_or(if is_number { "quantitative" } else { "nominal" }))
    };
    let is_continuous = |channel| matches!(kind(channel), Some("quantitative" | "temporal"));
    let measured = match (is_continuous("x"), is_continuous("y")) {
        (true, true) if orient.as_deref() == Some("horizontal") => "x",
        (_, true) => "y",
        _ => "x",
    };
    let groups = |channel: &str| match channel {
        "x" | "y" => channel != measured,
        _ => matches!(channel, "color" | "fill" | "stroke" | "detail"),
    };
    if is_composite {
        let grouped: Vec<String> = encoding
            .iter()
            .filter(|(channel, _)| groups(channel))
            .filter_map(|(_, definition)| field_of(definition))
            .collect();
        for channel in UNDRAWN_CHANNELS {
            // Vega-Lite draws box plots over all records whatever their tooltip says.
            if mark == "boxplot" && channel == "tooltip" {
                continue;
            }
            let splits = |definition: &Value| {
                field_of(definition).is_some_and(|field| !grouped.contains(&field))
            };
            if encoding
                .get(channel)
                .is_some_and(|definition| match definition {
                    Value::Array(all) => all.iter().any(splits),
                    one => splits(one),
                })
            {
                return Err(format!(
                    "encoding.{channel} with a field that splits the groups of {mark} marks is \
                     not supported yet"
                ));
            }
        }
    }
    encoding.retain(|channel, _| !UNDRAWN_CHANNELS.contains(&channel.as_str()));
    Ok(())
}

/// Whether `definition` takes `channel` of `mark` from the data in a way that is not drawn.
fn is_ignored(mark: &str, channel: &str, definition: &Value) -> bool {
    let Some(object) = definition.as_object() else {
        return is_data_driven(definition);
    };
    (has_field(object) && !super::channels::takes_field(mark, channel))
        || object.get("datum").is_some_and(|datum| !datum.is_null())
        || (has_data_condition(object) && !super::channels::takes_condition(mark, channel))
}

/// Whether `key` of a channel definition spells out its default.
fn says_nothing(key: &str, value: &Value) -> bool {
    match key {
        // Turns off the stack a bar or an area has by default.
        "stack" => false,
        "bin" => value.is_null() || value == &Value::Bool(false),
        _ => value.is_null(),
    }
}

/// Whether a constant fill or stroke replaces the color encoding of the view.
fn color_is_overridden(object: &Map<String, Value>, encoding: &Encoding<'_, '_>) -> bool {
    // The overlay of a line or an area is a layer of its own, which reads the color unless
    // a constant replaces it there as well.
    let overlay_reads_color =
        [("point", "fill"), ("line", "stroke")]
            .iter()
            .any(|(key, channel)| {
                object
                    .get("mark")
                    .and_then(|mark| mark.get(*key))
                    .is_some_and(|overlay| !overlay.is_null() && overlay != &Value::Bool(false))
                    && !encoding.object(channel).is_some_and(|definition| {
                        definition.len() == 1
                            && definition.get("value").is_some_and(|v| !v.is_null())
                    })
            });
    if overlay_reads_color {
        return false;
    }
    let channels = ["fill", "stroke", "color"]
        .into_iter()
        .filter_map(|channel| Some((channel.to_string(), encoding.channel(channel)?.clone())))
        .collect::<Map<_, _>>();
    super::mark::color_is_overridden(&serde_json::json!({
        "mark": object.get("mark"),
        "encoding": channels,
    }))
}

/// Where the ignored definition is, relative to the view, and what is wrong with it.
type Ignored = (String, String);

fn check_path(
    object: &Map<String, Value>,
    mark: &str,
    encoding: &Encoding<'_, '_>,
) -> Result<(), Ignored> {
    let says = |key: &str| encoding.object("x").and_then(|x| x.get(key));
    let y_type = encoding.object("y").and_then(|y| y.get("type"));
    // `vegalite_free_path.rs` draws these in any direction.
    let is_free = matches!(mark, "line" | "trail")
        && matches!(
            y_type.and_then(Value::as_str),
            Some("nominal" | "ordinal" | "temporal")
        );
    let is_path = matches!(mark, "line" | "area" | "trail") && !is_free;
    let orient = object.get("mark").and_then(|mark| mark.get("orient"));
    if is_path && orient.and_then(Value::as_str) == Some("horizontal") {
        return Err((
            "mark.orient".into(),
            format!("\"horizontal\" is not supported on {mark} marks yet"),
        ));
    }
    if is_path && says("type").and_then(Value::as_str) == Some("quantitative") {
        // Vega-Lite connects along the only binned position.
        let is_binned = |channel: &str| {
            encoding
                .object(channel)
                .and_then(|channel| channel.get("bin"))
                .is_some_and(|bin| !bin.is_null() && bin != &Value::Bool(false))
        };
        if is_binned("y") {
            return Err((
                "encoding.y.bin".into(),
                format!("with a quantitative x is not supported on {mark} marks yet"),
            ));
        }
        if says("timeUnit").is_some_and(|unit| !unit.is_null()) {
            return Err((
                "encoding.x.timeUnit".into(),
                format!("on a quantitative axis is not supported on {mark} marks yet"),
            ));
        }
        if says("sort")
            .is_some_and(|sort| !sort.is_null() && sort != "ascending" && sort != "descending")
        {
            return Err((
                "encoding.x.sort".into(),
                format!("on a quantitative axis is not supported on {mark} marks yet"),
            ));
        }
    }
    if matches!(mark, "line" | "trail")
        && encoding
            .channel("order")
            .is_some_and(|order| is_ignored(mark, "order", order) && !takes_order(encoding, order))
    {
        return Err((
            "encoding.order".into(),
            format!("from data is not supported on {mark} marks yet"),
        ));
    }
    Ok(())
}

/// Whether Vega-Lite draws one legend for the opacity and the color of a view: both read the
/// numbers of one field.
fn shares_number_legend(encoding: &Encoding<'_, '_>) -> bool {
    let read = |channel: &str| {
        let definition = encoding.object(channel)?;
        let field = definition.get("field").and_then(Value::as_str)?;
        let is_quantitative =
            definition.get("type").and_then(Value::as_str) == Some("quantitative");
        let has_scale = definition.get("scale") != Some(&Value::Null);
        let has_legend = definition.get("legend") != Some(&Value::Null);
        (is_quantitative && has_scale).then_some((field, has_legend))
    };
    match (read("opacity"), read("color")) {
        (Some((opacity, shows)), Some((color, colors))) => opacity == color && (shows || colors),
        _ => false,
    }
}

fn check_unit(
    object: &Map<String, Value>,
    mark: &str,
    encoding: &Encoding<'_, '_>,
) -> Result<(), Ignored> {
    let is_ranged =
        super::is_ranged_bar_or_rect(object) && super::time_bars::date_channel(object).is_none();
    if is_ranged && !color_is_overridden(object, encoding) && shares_number_legend(encoding) {
        return Err((
            "encoding.opacity".into(),
            format!(
                "with the quantitative field of the color is not supported on ranged {mark} marks yet"
            ),
        ));
    }
    if !LENIENT_MARKS.contains(&mark) || is_ranged || super::is_ranged_area(object) {
        return Ok(());
    }

    check_path(object, mark, encoding)?;

    let color_is_overridden = color_is_overridden(object, encoding);
    if let Some(ignored) = encoding.dropped_inheritance(color_is_overridden) {
        return Err(ignored);
    }
    for channel in dropped_channels(mark) {
        let Some(definition) = encoding.channel(channel) else {
            continue;
        };
        if is_ignored(mark, channel, definition)
            && !(channel == "order" && takes_order(encoding, definition))
            // Where bars have a rectangle for each record, which is not known here yet, they
            // take a field. The others name it later on.
            && !(mark == "bar"
                && matches!(channel, "opacity" | "fillOpacity")
                && ["field", "aggregate"]
                    .iter()
                    .any(|key| definition.get(key).is_some_and(|value| !value.is_null())))
        {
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
        if !channel_reaches_mark(mark, channel) || (color_is_overridden && channel == "color") {
            continue;
        }
        for (key, dropped) in [
            (
                "condition",
                has_data_condition(definition) && !super::channels::takes_condition(mark, channel),
            ),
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
    check_positions(mark, encoding, color_is_overridden)?;
    if mark == "rect" {
        check_rect(encoding)?;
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
        "circle" | "square" => &["strokeWidth", "strokeDash", "angle"],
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

/// Whether `vegalite_path.rs` reads this `order`. It sorts by fields of the data, but not by
/// ones derived for the channel alone.
fn takes_order(encoding: &Encoding<'_, '_>, order: &Value) -> bool {
    orders_by_position(encoding, order)
        || ["timeUnit", "bin", "aggregate", "condition"]
            .iter()
            .all(|key| order.get(*key).is_none_or(Value::is_null))
}

/// Whether a line's `order` only repeats the order it is drawn in anyway: ascending
/// along `x`.
fn orders_by_position(encoding: &Encoding<'_, '_>, order: &Value) -> bool {
    let (Some(order), Some(x)) = (order.as_object(), encoding.object("x")) else {
        return false;
    };
    order.keys().all(|key| {
        matches!(
            key.as_str(),
            "field" | "type" | "timeUnit" | "sort" | "title"
        )
    }) && order
        .get("sort")
        .is_none_or(|sort| sort.as_str() == Some("ascending"))
        && order.contains_key("field")
        && order.get("field") == x.get("field")
        && order.get("timeUnit") == x.get("timeUnit")
        && x.get("sort")
            .is_none_or(|sort| sort.as_str() == Some("ascending"))
        && ["bin", "aggregate"]
            .iter()
            .all(|key| x.get(*key).is_none_or(|value| says_nothing(key, value)))
}

/// Channels whose field splits a stack (Vega-Lite's non-position channels but `tooltip`).
const STACK_BY_CHANNELS: [&str; 18] = [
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
    "detail",
    "order",
    "key",
    "text",
    "href",
    "url",
    "description",
];

/// Whether stacking `channel` changes nothing: aggregated values with no field that
/// splits them have one mark per position.
fn has_nothing_to_stack(
    encoding: &Encoding<'_, '_>,
    channel: &str,
    color_is_overridden: bool,
) -> bool {
    let split_by = || {
        STACK_BY_CHANNELS
            .iter()
            .filter(|channel| !(color_is_overridden && **channel == "color"))
    };
    let aggregated = ["x", "y"].iter().chain(split_by()).any(|channel| {
        encoding
            .object(channel)
            .and_then(|definition| definition.get("aggregate"))
            .is_some_and(|aggregate| !aggregate.is_null())
    });
    let position = encoding
        .object(if channel == "x" { "y" } else { "x" })
        .and_then(|definition| definition.get("field"));
    let splits = |definition: &Value| {
        definition.as_object().is_some_and(|definition| {
            definition
                .get("field")
                .is_some_and(|field| !field.is_null() && Some(field) != position)
                && !definition.contains_key("aggregate")
        })
    };
    aggregated
        && !split_by().any(|channel| {
            encoding
                .channel(channel)
                .is_some_and(|definition| match definition {
                    Value::Array(definitions) => definitions.iter().any(splits),
                    definition => splits(definition),
                })
        })
}

/// `position` channels keep their field, but not everything done to its values.
fn check_positions(
    mark: &str,
    encoding: &Encoding<'_, '_>,
    color_is_overridden: bool,
) -> Result<(), Ignored> {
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
            "line" => !matches!(stack, Value::Null | Value::Bool(false)),
            // Areas pile up along y alone. A stack on a binned x means nothing.
            "area" => {
                channel == "x"
                    && !matches!(stack, Value::Null | Value::Bool(false))
                    && matches!(
                        definition.get("bin"),
                        None | Some(Value::Null | Value::Bool(false))
                    )
            }
            _ => false,
        };
        if ignored && !has_nothing_to_stack(encoding, channel, color_is_overridden) {
            return Err((
                format!("encoding.{channel}.stack"),
                format!("{stack} is not supported on {mark} marks yet"),
            ));
        }
    }
    Ok(())
}

/// A heatmap aggregates its color alone.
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
