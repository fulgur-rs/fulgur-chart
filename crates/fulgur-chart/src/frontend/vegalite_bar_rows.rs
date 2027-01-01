//! Bars over categories with several records of one category.
//!
//! Vega draws a bar for each record. The parser of bars adds the records of a category and a
//! color up, which looks the same as long as the bars stand on each other without anything
//! between them. Where one could see the difference, the category gets a mark here, which
//! sends the bar to the parser of ranged bars: each record has a rectangle of its own there
//! (vegalite_rule.rs).

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use super::timeunit::ColorTimeKeys;
use serde_json::{Map, Value};

const MAX_DEPTH: usize = 64;

/// The channels that give the records of a category bars of their own.
const DIVIDING_CHANNELS: [&str; 6] = [
    "detail",
    "order",
    "opacity",
    "fillOpacity",
    "xOffset",
    "yOffset",
];

/// Marks the channel of the categories in [`write_rows`].
pub(super) const ROWS_KEY: &str = "\u{0}rows";

/// Lists the fields that order the bars of a stack after their color, on one of the positions.
/// The parser has taken the opacity out before it stacks.
pub(super) const STACK_KEY: &str = "\u{0}stacked by";

/// Marks a look of a bar that is an aggregate, which takes no part in the stack.
pub(super) const MEASURE_KEY: &str = "\u{0}measure";

/// The channels of the looks of a bar that may be aggregates.
const LOOKS: [&str; 5] = ["color", "fill", "stroke", "opacity", "fillOpacity"];

/// The channel of the categories across which a bar with rows of its own stands.
pub(super) fn across(encoding: &Map<String, Value>) -> Option<&'static str> {
    ["x", "y"].into_iter().find(|channel| {
        let definition = encoding.get(*channel);
        definition.is_some_and(|definition| definition.get(ROWS_KEY).is_some())
    })
}

/// [`across`] of a view with a mark.
pub(super) fn channel_of(view: &Map<String, Value>) -> Option<&'static str> {
    if super::read_mark_name(view) != Some("bar") {
        return None;
    }
    across(view.get("encoding")?.as_object()?)
}

/// The fields that order the bars of a stack after their color, as Vega-Lite reads them from
/// the channels without a position.
pub(super) fn stacked_by(encoding: &Map<String, Value>) -> Vec<String> {
    let listed = ["x", "y"].into_iter().find_map(|channel| {
        let fields = encoding.get(channel)?.get(STACK_KEY)?.as_array()?;
        let fields = fields.iter().filter_map(Value::as_str);
        Some(fields.map(str::to_owned).collect())
    });
    listed.unwrap_or_else(|| {
        super::detail::fields(encoding.get("detail"), false)
            .map(|fields| fields.into_iter().map(str::to_owned).collect())
            .unwrap_or_default()
    })
}

/// Whether Vega keeps the places of the records that `channel`, a look, hides for want of a
/// number: in their stack, unless they are at its end, and among sorted categories.
pub(super) fn keeps_hidden_places(
    view: &Map<String, Value>,
    channel: &str,
) -> Result<bool, String> {
    let Some(encoding) = view.get("encoding").and_then(Value::as_object) else {
        return Ok(false);
    };
    let given = |channel: &str, key: &str| {
        let value = encoding.get(channel).and_then(|channel| channel.get(key));
        value.is_some_and(|value| !value.is_null())
    };
    let is_bar = super::read_mark_name(view) == Some("bar");
    let is_sorted = |channel: &&str| {
        given(channel, "sort") && super::channel_type(encoding, channel) != Some("quantitative")
    };
    if is_bar && given(channel, MEASURE_KEY) && ["x", "y"].iter().any(is_sorted) {
        return Ok(true);
    }
    let measure = super::rule::channel_along(view, encoding)
        .filter(|measure| is_bar && super::channel_type(encoding, measure) == Some("quantitative"));
    let Some(measure) = measure else {
        return Ok(false);
    };
    if across(encoding).is_some_and(|category| given(category, "sort")) {
        return Ok(true);
    }
    let names = |channel: &str| given(channel, "field") && !given(channel, MEASURE_KEY);
    Ok(match super::value_stack(encoding, measure)? {
        super::StackMode::Overlay => false,
        // An aggregate orders no stack, so what it hides can be anywhere.
        super::StackMode::Zero if given(channel, MEASURE_KEY) => {
            !stacked_by(encoding).is_empty() || names("color") || names("order")
        }
        // Missing values sort first, and the first is the last on y.
        super::StackMode::Zero => {
            measure == "x"
                || names("color")
                || given("order", "field")
                || channel == "fillOpacity" && given("opacity", "field")
        }
        _ => true,
    })
}

/// Whether `channel` is an aggregate, which tells no records apart.
fn is_measure(encoding: &Map<String, Value>, channel: &str) -> bool {
    is_set(encoding.get(channel).and_then(|own| own.get("aggregate")))
}

/// The fields of the opacities and of the `detail`.
fn dividing_fields(encoding: &Map<String, Value>) -> Option<(bool, Vec<String>)> {
    let opacities = || ["opacity", "fillOpacity"].into_iter();
    let mut fields: Vec<String> = opacities()
        .filter(|channel| !is_measure(encoding, channel))
        .filter_map(|channel| super::channel_field(encoding, channel))
        .collect();
    let is_faded = !fields.is_empty() || opacities().any(|channel| is_measure(encoding, channel));
    let details = super::detail::fields(encoding.get("detail"), false).ok()?;
    fields.extend(details.into_iter().map(str::to_owned));
    let mut known = HashSet::new();
    fields.retain(|field| known.insert(field.clone()));
    Some((is_faded, fields))
}

/// The fields of the opacity of a bar that has no rows here: a histogram, or one over time.
fn faded(encoding: &Map<String, Value>) -> Option<Found> {
    let (true, stacked_by) = dividing_fields(encoding)? else {
        return None;
    };
    let (channel, definition) = ["x", "y"]
        .into_iter()
        .find_map(|channel| Some((channel, encoding.get(channel)?.as_object()?.clone())))?;
    Some(Found {
        path: Vec::new(),
        channel,
        definition,
        stacked_by,
        has_rows: false,
        is_empty: false,
    })
}

struct Found {
    path: Vec<String>,
    /// The channel of the category, or any position without rows.
    channel: &'static str,
    /// That channel with what it inherits.
    definition: Map<String, Value>,
    stacked_by: Vec<String>,
    has_rows: bool,
    /// Whether no record has a value.
    is_empty: bool,
}

/// Mark the categories of the bars whose records show.
pub(super) fn write_rows(spec: &mut Value, keys: &ColorTimeKeys) {
    let mut found = Vec::new();
    collect(spec, &View::default(), &mut Vec::new(), 0, keys, &mut found);
    for Found {
        path,
        channel,
        mut definition,
        stacked_by,
        has_rows,
        is_empty,
    } in found
    {
        let Some(view) = super::bin::object_at_path_mut(spec, &path) else {
            continue;
        };
        let encoding = view
            .entry("encoding")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(encoding) = encoding.as_object_mut() {
            definition.insert(STACK_KEY.to_owned(), Value::from(stacked_by));
            if has_rows {
                definition.insert(ROWS_KEY.to_owned(), Value::from(true));
            }
            if is_empty {
                // Nothing to divide. The parser of plain bars draws the axes.
                let nothing = DIVIDING_CHANNELS.map(|channel| (channel.to_owned(), Value::Null));
                encoding.extend(nothing);
                continue;
            }
            encoding.insert(channel.to_owned(), Value::Object(definition));
        }
        if !has_rows {
            continue;
        }
        let orient = if channel == "x" {
            "vertical"
        } else {
            "horizontal"
        };
        match view.get_mut("mark") {
            Some(Value::Object(mark)) => {
                mark.insert("orient".into(), orient.into());
            }
            Some(mark) => *mark = serde_json::json!({"type": "bar", "orient": orient}),
            None => {}
        }
    }
}

/// Take out the channels of a bar that hold a null, as [`write_rows`] leaves them where there is
/// nothing to divide. The parser of plain bars does not know them.
pub(super) fn drop_nothing(view: &mut Map<String, Value>) {
    if super::read_mark_name(view) != Some("bar") {
        return;
    }
    if let Some(encoding) = view.get_mut("encoding").and_then(Value::as_object_mut) {
        encoding.retain(|name, channel| {
            !channel.is_null() || !DIVIDING_CHANNELS.contains(&name.as_str())
        });
    }
}

/// Report the looks of a bar that the parser of plain bars gets wrong: an opacity that nothing has
/// taken yet, which it would leave out, and a color that is an aggregate where the bars stand at
/// numbers, which it takes for categories.
pub(super) fn reject_unread_looks(view: &Map<String, Value>) -> Result<(), String> {
    if super::read_mark_name(view) != Some("bar") {
        return Ok(());
    }
    let Some(encoding) = view.get("encoding").and_then(Value::as_object) else {
        return Ok(());
    };
    let is_number = |channel| super::channel_type(encoding, channel) == Some("quantitative");
    let stands_at_numbers = is_number("x")
        && is_number("y")
        && ["x2", "y2"].iter().all(|end| !is_set(encoding.get(*end)));
    for channel in ["color", "fill"] {
        let measure = encoding.get(channel).and_then(|own| own.get(MEASURE_KEY));
        if stands_at_numbers && is_set(measure) {
            return Err(format!(
                "encoding.{channel}.aggregate is not supported yet on bars with a quantitative \
                 x and y"
            ));
        }
    }
    for channel in ["opacity", "fillOpacity"] {
        let field = encoding.get(channel).and_then(|own| own.get("field"));
        if is_set(field) {
            return Err(format!(
                "encoding.{channel} from data is not supported on these bars yet"
            ));
        }
    }
    Ok(())
}

/// What a view inherits.
#[derive(Clone, Default)]
struct View<'a> {
    encoding: Map<String, Value>,
    records: Option<&'a Vec<Value>>,
}

fn collect<'a>(
    view: &'a Value,
    outer: &View<'a>,
    path: &mut Vec<String>,
    depth: usize,
    keys: &ColorTimeKeys,
    found: &mut Vec<Found>,
) {
    let Some(object) = view.as_object().filter(|_| depth <= MAX_DEPTH) else {
        return;
    };
    let mut inner = outer.clone();
    if let Some(data) = object.get("data").filter(|data| !data.is_null()) {
        inner.records = data.get("values").and_then(Value::as_array);
    }
    for (channel, own) in object
        .get("encoding")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        match (inner.encoding.get_mut(channel), own) {
            (Some(Value::Object(inherited)), Value::Object(own)) => inherited.extend(own.clone()),
            _ => {
                inner.encoding.insert(channel.clone(), own.clone());
            }
        }
    }
    if super::read_mark_name(object) == Some("bar") {
        if let Some(records) = inner.records
            && let Some(mut row) = shown_rows(object, &inner.encoding, records, keys)
                .or_else(|| faded(&inner.encoding))
        {
            row.path.clone_from(path);
            found.push(row);
        }
        return;
    }
    for key in ["layer", "hconcat", "vconcat", "concat"] {
        let children = object.get(key).and_then(Value::as_array);
        for (index, child) in children.into_iter().flatten().enumerate() {
            path.extend([key.to_owned(), index.to_string()]);
            collect(child, &inner, path, depth + 1, keys, found);
            path.truncate(path.len() - 2);
        }
    }
    if let Some(child) = object.get("spec") {
        path.push("spec".to_owned());
        collect(child, &inner, path, depth + 1, keys, found);
        path.pop();
    }
}

fn is_set(value: Option<&Value>) -> bool {
    value.is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)))
}

/// The categories of a bar of which one can see the records. The path is left empty.
fn shown_rows(
    view: &Map<String, Value>,
    encoding: &Map<String, Value>,
    records: &[Value],
    keys: &ColorTimeKeys,
) -> Option<Found> {
    let given = |channel: &str| encoding.get(channel).filter(|value| !value.is_null());
    if ["x2", "y2"].iter().any(|end| given(end).is_some()) {
        return None;
    }
    let kind = |channel: &str| super::channel_type(encoding, channel);
    let mark = view.get("mark");
    let rows = || records.iter().filter_map(Value::as_object);
    let horizontal = super::bar_is_horizontal(mark, encoding, rows()).ok()?;
    let (category, measure, offset) = if horizontal {
        ("y", "x", "yOffset")
    } else {
        ("x", "y", "xOffset")
    };
    let aggregates = is_set(given(measure)?.get("aggregate"));
    // The parser of plain bars finds out what a category without a type is, but it knows none of
    // these looks.
    let has_look = || {
        let fades = |look: &&str| super::channel_field(encoding, look).is_some();
        LOOKS.iter().any(|look| is_measure(encoding, look))
            || ["opacity", "fillOpacity"].iter().any(fades)
    };
    let names_categories = match kind(category) {
        Some(kind) => matches!(kind, "nominal" | "ordinal"),
        None => has_look(),
    };
    if !names_categories
        || !matches!(kind(measure), None | Some("quantitative"))
        || is_set(given(measure)?.get("bin"))
        || encoding.iter().any(|(name, _)| {
            name != measure && is_measure(encoding, name) && !LOOKS.contains(&name.as_str())
        })
    {
        return None;
    }
    let field_of = |channel: &str| super::channel_field(encoding, channel);
    let field = field_of(category)?;
    let beside = field_of(offset);
    if beside.is_none() && given(offset).is_some() {
        return None;
    }
    let colors = ["color", "fill"].into_iter();
    let color = colors
        .filter(|channel| !is_measure(encoding, channel))
        .find_map(field_of);
    let (is_faded, mut stacked_by) = dividing_fields(encoding)?;
    stacked_by.retain(|name| *name != field && Some(name) != beside.as_ref());
    // The order may name a time unit of the color by the field that it reads.
    let time_unit = keys
        .colors
        .iter()
        .find(|key| Some(&key.field) == color.as_ref());
    let ordered = field_of("order").is_some_and(|order| {
        Some(&order) != color.as_ref() && time_unit.is_none_or(|key| key.source != order)
    });
    // A bar of its own for each color beside each other needs no rows.
    let has_measure = ["color", "fill"]
        .iter()
        .any(|channel| is_measure(encoding, channel));
    let is_split = beside
        .as_ref()
        .is_some_and(|beside| has_measure || color.as_ref().is_some_and(|color| color != beside));
    // Each value has a bar with the looks of its records.
    let is_overlaid = !aggregates && LOOKS.iter().any(|look| is_measure(encoding, look));
    let shows = is_faded || ordered || is_split || is_overlaid || given("detail").is_some();
    let value = field_of(measure);
    let has_value = |record: &Map<String, Value>| {
        let value = value.as_ref().and_then(|value| record.get(value.as_str()));
        value.is_some_and(|value| !value.is_null())
    };
    let aggregate = given(measure)?.get("aggregate").and_then(Value::as_str);
    let counts = matches!(aggregate, Some("count" | "valid" | "missing" | "distinct"));
    let is_empty = records.is_empty() || !counts && !rows().any(has_value);
    let mut definition = given(category)?.as_object()?.clone();
    if kind(category).is_none() {
        definition.insert("type".to_owned(), "nominal".into());
    }
    let found = Found {
        path: Vec::new(),
        channel: category,
        definition,
        stacked_by,
        has_rows: !is_empty,
        is_empty,
    };
    if shows {
        return Some(found);
    }
    if aggregates {
        return None;
    }
    let value = value.as_ref()?;
    let mode = super::value_stack(encoding, measure).ok()?;
    let own = |key: &str| {
        let channel = given(key).and_then(|channel| channel.get("value"));
        channel.or_else(|| mark?.get(key))
    };
    let is_hollow = mark.and_then(|mark| mark.get("filled")) == Some(&Value::Bool(false));
    let outlined = (is_hollow || is_set(own("stroke")))
        && own("strokeWidth").and_then(Value::as_f64) != Some(0.0);
    let overlaid = mode == super::StackMode::Overlay;
    let names = [Some(&field), color.as_ref(), beside.as_ref()];
    // Whether each bar starts below zero, if it has a value.
    let mut seen: HashMap<Vec<String>, Option<bool>> = HashMap::with_capacity(records.len());
    // Records without a value have no bar, whose chart keeps its axes if all are like that.
    for record in rows().filter(|record| has_value(record)) {
        let key: Vec<String> = names
            .iter()
            .flatten()
            .map(|name| {
                record
                    .get(name.as_str())
                    .map_or_else(String::new, Value::to_string)
            })
            .collect();
        let negative = record.get(value).and_then(Value::as_f64);
        let negative = negative.map(|number| number < 0.0);
        match seen.entry(key) {
            Entry::Occupied(_) if overlaid || outlined => return Some(found),
            Entry::Occupied(mut first) => match (first.get(), negative) {
                (Some(first), Some(negative)) if *first != negative => return Some(found),
                (None, Some(_)) => {
                    first.insert(negative);
                }
                _ => {}
            },
            Entry::Vacant(first) => {
                first.insert(negative);
            }
        }
    }
    None
}
