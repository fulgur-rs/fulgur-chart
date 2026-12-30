//! `stack` on the x or y of Vega-Lite `point`, `circle`, `square` and `text` marks.
//!
//! These marks only stack when asked to. Each one then stands at the end of its part of the
//! stack, or at `bandPosition` between the start (0) and the end (1) of it, so that a label
//! can sit in the middle of a segment of a stacked bar.

use super::stack_order::compare_values;
use super::timeunit::ColorTimeKeys;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Where the color channel keeps the values that its scale lists, for [`take_stack`].
pub(super) const LISTED_KEY: &str = "\u{0}listed";
/// The key that hands the range of all stacks on to the axis.
const RANGE_KEY: &str = "__fulgur_stack_range";

/// Whether the mark is drawn at a place, and stacks only when asked to.
pub(in crate::frontend) fn is_placed_mark(mark: &str) -> bool {
    matches!(mark, "point" | "circle" | "square" | "text")
}

fn given<'a>(channel: &'a Value, key: &str) -> Option<&'a Value> {
    channel.get(key).filter(|value| !value.is_null())
}

/// Whether `channel` asks for a stack.
fn asks_for_stack(channel: &Value) -> bool {
    given(channel, "stack").is_some_and(|stack| *stack != Value::Bool(false))
}

/// Whether the channel that asks for a stack has numbers to stack.
fn holds_numbers(encoding: &Map<String, Value>, channel: &str) -> Result<bool, String> {
    let definition = &encoding[channel];
    if given(definition, "bin").is_some_and(|bin| *bin != Value::Bool(false)) {
        return Ok(false);
    }
    let is_aggregated = given(definition, "aggregate").is_some();
    if !is_aggregated && given(definition, "field").is_none() {
        return Ok(false);
    }
    match super::channel_type(encoding, channel) {
        Some(kind) => Ok(kind == "quantitative"),
        None if is_aggregated => Ok(true),
        None if given(definition, "timeUnit").is_some() => Ok(false),
        // Vega-Lite would take the numbers as categories.
        None => Err(format!(
            "encoding.{channel}.stack needs \"type\": \"quantitative\""
        )),
    }
}

/// The place of each value of a listed color domain, as a sort key.
type Places = HashMap<String, (i64, usize)>;

/// The stacks that a point-like mark asks for.
pub(super) struct PointStack {
    channel: &'static str,
    normalize: bool,
    /// Where between the start (0) and the end (1) of its part a mark stands.
    position: f64,
    /// The channels whose fields tell the stacks apart, and whether they hold dates.
    places: Vec<(&'static str, bool)>,
    /// The fields that divide a stack, which also order it.
    parts: Vec<String>,
    /// Whether the first part is at the end of the stack.
    is_reversed: bool,
    /// The color field and the places of the values that its scale lists, which then order
    /// a stack instead.
    listed: Option<(String, Places)>,
}

/// Take `stack` and its `bandPosition` out of a point-like mark, before its aggregates are
/// resolved: those do not divide a stack.
pub(super) fn take_stack(top: &mut Map<String, Value>) -> Result<Option<PointStack>, String> {
    if !super::read_mark_name(top).is_some_and(is_placed_mark) {
        return Ok(None);
    }
    let is_text = super::read_mark_name(top) == Some("text");
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return Ok(None);
    };
    let listed = encoding
        .get_mut("color")
        .and_then(Value::as_object_mut)
        .and_then(|color| color.remove(LISTED_KEY));
    let mut stack = find_stack(encoding)?;
    if let Some(stack) = &mut stack
        && let Some(Value::Array(listed)) = listed
        && let Some(field) = super::channel_field(encoding, "color")
    {
        let values: Vec<String> = listed
            .iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect();
        // Only text has an orientation like that of bars.
        stack.is_reversed |= !is_text;
        stack.listed = Some((field, super::stack_order::listed_places(&values)));
    }
    if stack.is_some()
        && encoding.get("order").is_some_and(|order| {
            let orders = order
                .as_array()
                .map_or(std::slice::from_ref(order), |orders| orders);
            let is_given = |order| {
                ["field", "aggregate"]
                    .iter()
                    .any(|key| given(order, key).is_some())
            };
            orders.iter().any(is_given)
        })
    {
        return Err("encoding.order is not supported on stacks of this mark yet".into());
    }
    rank_by_records(encoding, stack.as_ref());
    for channel in ["x", "y"] {
        // Numbers are at one place: only the parts of a stack leave a choice.
        let is_number = super::channel_type(encoding, channel) == Some("quantitative")
            || encoding.get(channel).is_some_and(super::is_aggregate);
        if let Some(Value::Object(definition)) = encoding.get_mut(channel) {
            definition.remove("stack");
            let is_binned = definition
                .get("bin")
                .is_some_and(|bin| !matches!(bin, Value::Null | Value::Bool(false)));
            if stack.as_ref().is_none_or(|stack| stack.channel != channel)
                && definition.get("bandPosition").is_some_and(|v| !v.is_null())
                && (is_binned || !is_number)
            {
                return Err(format!(
                    "encoding.{channel}.bandPosition is only supported on numbers for now"
                ));
            }
            definition.remove("bandPosition");
        }
    }
    Ok(stack)
}

impl PointStack {
    fn parse(encoding: &Map<String, Value>, channel: &'static str) -> Result<Option<Self>, String> {
        let definition = &encoding[channel];
        let path = format!("encoding.{channel}");
        let mut is_centered = false;
        let normalize = match given(definition, "stack") {
            Some(Value::Bool(true)) => false,
            Some(Value::String(mode)) if mode == "zero" => false,
            Some(Value::String(mode)) if mode == "normalize" => true,
            Some(Value::String(mode)) if mode == "center" => {
                is_centered = true;
                false
            }
            _ => {
                return Err(format!(
                    "{path}.stack must be \"zero\", \"normalize\", a boolean or null"
                ));
            }
        };
        let position = match given(definition, "bandPosition") {
            None => 1.0,
            Some(position) => position
                .as_f64()
                .filter(|position| (0.0..=1.0).contains(position))
                .ok_or_else(|| format!("{path}.bandPosition must be a number from 0 to 1"))?,
        };
        let parts: Vec<String> = super::stack_by_fields(encoding, channel)
            .map(str::to_owned)
            .collect();
        // An aggregated view with one record for each place has nothing to stack.
        if parts.is_empty() && encoding.values().any(super::is_aggregate) {
            return Ok(None);
        }
        if is_centered {
            return Err(format!(
                "{path}.stack \"center\" is not supported on this mark yet"
            ));
        }
        let across = if channel == "x" {
            ["y", "yOffset"]
        } else {
            ["x", "xOffset"]
        };
        let places = across
            .into_iter()
            .filter(|channel| {
                // The same number on both channels does not tell stacks apart.
                encoding.get(*channel).is_some_and(|across| {
                    ["field", "aggregate"]
                        .iter()
                        .any(|key| given(across, key) != given(definition, key))
                })
            })
            .map(|channel| {
                let is_date = super::channel_type(encoding, channel) == Some("temporal");
                (channel, is_date)
            })
            .collect();
        Ok(Some(Self {
            channel,
            normalize,
            position,
            places,
            parts,
            is_reversed: channel == "y",
            listed: None,
        }))
    }

    /// Whether a sort by `field` ranks by its sum: it neither places nor divides the stacks.
    fn sums(&self, encoding: &Map<String, Value>, field: &str) -> bool {
        let places = |(channel, _): &(&'static str, bool)| {
            super::channel_field(encoding, channel).is_some_and(|place| place == field)
        };
        !self.parts.iter().any(|part| part == field) && !self.places.iter().any(places)
    }

    /// Move the records that the mark draws to their places in the stacks.
    pub(super) fn apply(
        self,
        top: &mut Map<String, Value>,
        time_keys: &ColorTimeKeys,
    ) -> Result<(), String> {
        let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
            return Ok(());
        };
        let Some(field) = super::channel_field(encoding, self.channel) else {
            return Ok(());
        };
        // An aggregate has its result in a field of its own by now.
        let places: Vec<(String, bool)> = self
            .places
            .iter()
            .filter_map(|(channel, is_date)| {
                Some((super::channel_field(encoding, channel)?, *is_date))
            })
            .collect();
        let Some(Value::Array(rows)) = top.get_mut("data").and_then(|data| data.get_mut("values"))
        else {
            return Ok(());
        };
        // Null counts as nothing in a stack.
        if rows.iter().any(|row| {
            row.get(&field)
                .is_some_and(|value| !value.is_null() && !value.is_number())
        }) {
            return Err(format!("フィールド {field} は数値である必要があります"));
        }
        let mut stacks: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
        for (index, row) in rows.iter().enumerate() {
            if let Some(row) = row.as_object() {
                stacks
                    .entry(place_of(&places, row))
                    .or_default()
                    .push(index);
            }
        }
        let value = |rows: &[Value], index: usize| {
            let value = rows[index].get(&field).and_then(Value::as_f64);
            value.filter(|value| value.is_finite()).unwrap_or(0.0)
        };
        let mut placed = vec![0.0; rows.len()];
        let mut range = (0.0_f64, 0.0_f64);
        for members in stacks.values_mut() {
            members.sort_by(|&a, &b| {
                let order = self.compare(&rows[a], &rows[b], time_keys);
                if self.is_reversed {
                    order.reverse()
                } else {
                    order
                }
            });
            let largest = members.iter().fold(0.0, |largest: f64, &index| {
                largest.max(value(rows, index).abs())
            });
            // In units of the largest value, which no sum of them overflows.
            let total: f64 = members
                .iter()
                .map(|&index| value(rows, index).abs() / largest)
                .sum();
            let (mut above, mut below) = (0.0, 0.0);
            for (part, &index) in members.iter().enumerate() {
                let value = value(rows, index);
                let (length, end) = if !self.normalize {
                    (value, if value < 0.0 { &mut below } else { &mut above })
                } else if largest > 0.0 {
                    (value.abs() / largest / total, &mut above)
                } else {
                    (0.0, &mut above)
                };
                let start = *end;
                *end += length;
                if self.normalize {
                    // Rounded shares stay on the scale.
                    *end = end.min(1.0);
                }
                placed[index] = if self.normalize
                    && largest == 0.0
                    && self.channel == "y"
                    && (part > 0 || self.position > 0.0)
                {
                    // Without shares, Vega draws on the first pixel of the view.
                    1.0
                } else {
                    start * (1.0 - self.position) + *end * self.position
                };
                range = (range.0.min(*end), range.1.max(*end));
            }
        }
        if placed.iter().any(|place| !place.is_finite()) {
            return Err("the values are too large to stack".into());
        }
        if self.normalize {
            range = (0.0, 1.0);
        }
        let mut name = format!("__fulgur_{}_stack", self.channel);
        let taken: HashSet<String> = rows
            .iter()
            .filter_map(Value::as_object)
            .flat_map(|row| row.keys().filter(|key| key.starts_with(&name)).cloned())
            .collect();
        while taken.contains(&name) {
            name.push('_');
        }
        for (row, place) in rows.iter_mut().zip(placed) {
            if let Some(row) = row.as_object_mut() {
                row.insert(name.clone(), Value::from(place));
            }
        }
        let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
            return Ok(());
        };
        if let Some(Value::Object(definition)) = encoding.get_mut(self.channel) {
            definition.insert("field".into(), Value::from(name));
            definition.insert(RANGE_KEY.into(), Value::from(vec![range.0, range.1]));
        }
        Ok(())
    }

    /// The order of two records in a stack: by the values of the parts, or by the dates
    /// behind the labels of a time unit.
    fn compare(&self, a: &Value, b: &Value, time_keys: &ColorTimeKeys) -> Ordering {
        let part = |row: &Value, field: &str| match row.get(field).filter(|v| !v.is_null()) {
            Some(value) => (true, value.is_number(), super::category_value(value)),
            None => (false, false, String::new()),
        };
        if let Some((field, places)) = &self.listed {
            let place = |row: &Value| {
                let label = row.get(field).map(super::category_value);
                label
                    .and_then(|label| places.get(&label))
                    .map_or(-1, |place| place.0)
            };
            return place(a).cmp(&place(b));
        }
        self.parts
            .iter()
            .map(|field| {
                let (a, b) = (part(a, field), part(b, field));
                match (a.0, b.0) {
                    (true, true) => {
                        let date = |label: &str| time_keys.color_date(field, label);
                        match date(&a.2).zip(date(&b.2)) {
                            Some((a, b)) => a.cmp(&b),
                            None => compare_values(&a.2, a.1, &b.2, b.1),
                        }
                    }
                    (a, b) => a.cmp(&b),
                }
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

/// Write the sorts by another channel as sorts by its field, which rank by the records:
/// neither the places of the marks in stacks nor the groups of an aggregate count. A stacked
/// field ranks by its sum.
fn rank_by_records(encoding: &mut Map<String, Value>, stack: Option<&PointStack>) {
    let total = |field: &str| {
        let sums = stack.is_some_and(|stack| stack.sums(encoding, field));
        sums.then_some("sum")
    };
    let mut sorts = Vec::new();
    for (name, definition) in encoding.iter() {
        let Some(sort) = given(definition, "sort") else {
            continue;
        };
        let (by, descending) = match sort {
            Value::String(by) => (
                by.strip_prefix('-').unwrap_or(by).to_owned(),
                by.starts_with('-'),
            ),
            Value::Object(by) => {
                if let Some(field) = by.get("field").and_then(Value::as_str) {
                    if let Some(op) = total(field).filter(|_| given(sort, "op").is_none()) {
                        let mut sort = by.clone();
                        sort.insert("op".into(), op.into());
                        sorts.push((name.clone(), Value::Object(sort)));
                    }
                    continue;
                }
                let Some(channel) = by.get("encoding").and_then(Value::as_str) else {
                    continue;
                };
                let order = by.get("order").and_then(Value::as_str);
                (channel.to_owned(), order == Some("descending"))
            }
            _ => continue,
        };
        let is_stacked = stack.is_some_and(|stack| stack.channel == by);
        let Some(by) = encoding.get(&by) else {
            continue;
        };
        let field = given(by, "field").and_then(Value::as_str);
        let op = match given(by, "aggregate") {
            Some(aggregate) => match aggregate.as_str() {
                Some(op) if super::sort::ranks_by(op) => op,
                _ => continue,
            },
            None => match field.and_then(total) {
                Some(op) => op,
                None if is_stacked => "min",
                None => continue,
            },
        };
        let mut sort = Map::new();
        if let Some(field) = field.filter(|_| op != "count") {
            sort.insert("field".into(), field.into());
        }
        sort.insert("op".into(), op.into());
        let order = if descending {
            "descending"
        } else {
            "ascending"
        };
        sort.insert("order".into(), order.into());
        sorts.push((name.clone(), Value::Object(sort)));
    }
    for (name, sort) in sorts {
        encoding[&name]["sort"] = sort;
    }
}

/// The channel that a point-like mark with this encoding stacks, unless the sort of the
/// categories on `sorted` ranks by a field that the stack does not sum.
pub(in crate::frontend) fn stacked_channel(
    encoding: &Map<String, Value>,
    sorted: &str,
) -> Option<&'static str> {
    let stack = find_stack(encoding).ok()??;
    let ranks_by = |sort: &Value| {
        let channel = match sort {
            Value::String(by) => by.strip_prefix('-').unwrap_or(by),
            sort => match sort.get("field").and_then(Value::as_str) {
                Some(field) => return Some(field.to_owned()),
                None => sort.get("encoding")?.as_str()?,
            },
        };
        super::channel_field(encoding, channel)
    };
    let sort = encoding
        .get(sorted)
        .and_then(|channel| given(channel, "sort"));
    sort.and_then(ranks_by)
        .is_none_or(|field| stack.sums(encoding, &field))
        .then_some(stack.channel)
}

/// Whether the unit is a point-like mark with a stack to apply.
pub(in crate::frontend) fn has_stack(top: &Map<String, Value>) -> bool {
    super::read_mark_name(top).is_some_and(is_placed_mark)
        && top
            .get("encoding")
            .and_then(Value::as_object)
            .is_some_and(|encoding| matches!(find_stack(encoding), Ok(Some(_))))
}

/// The stack that a point-like mark with this encoding asks for. Only numbers stack: `stack`
/// on another channel has no effect.
fn find_stack(encoding: &Map<String, Value>) -> Result<Option<PointStack>, String> {
    for channel in ["x", "y"] {
        if encoding.get(channel).is_some_and(asks_for_stack) && holds_numbers(encoding, channel)? {
            return PointStack::parse(encoding, channel);
        }
    }
    Ok(None)
}

/// What the record of a mark has in the fields that tell the stacks apart.
fn place_of(places: &[(String, bool)], row: &Map<String, Value>) -> Vec<String> {
    let place = |(field, is_date): &(String, bool)| {
        let date = row.get(field).filter(|_| *is_date);
        let date = date.and_then(|value| crate::temporal::vega_millis(field, value).ok());
        date.map_or_else(
            || super::field_category(row, Some(field)),
            |date| date.to_string(),
        )
    };
    places.iter().map(place).collect()
}

/// The range that [`PointStack::apply`] left on a channel.
pub(super) fn take_range(definition: &mut Map<String, Value>) -> Option<(f64, f64)> {
    match definition.remove(RANGE_KEY)?.as_array()?.as_slice() {
        [low, high] => Some((low.as_f64()?, high.as_f64()?)),
        _ => None,
    }
}
