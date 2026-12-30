//! `stack` on the x or y of Vega-Lite `point`, `circle`, `square` and `text` marks.
//!
//! These marks only stack when asked to. Each one then stands at the end of its part of the
//! stack, or at `bandPosition` between the start (0) and the end (1) of it, so that a label
//! can sit in the middle of a segment of a stacked bar.

use super::stack_order::compare_values;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::HashMap;

/// The key that hands the range of all stacks on to the axis.
const RANGE_KEY: &str = "__fulgur_stack_range";

fn takes_stack(top: &Map<String, Value>) -> bool {
    matches!(
        super::read_mark_name(top),
        Some("point" | "circle" | "square" | "text")
    )
}

fn given<'a>(channel: &'a Value, key: &str) -> Option<&'a Value> {
    channel.get(key).filter(|value| !value.is_null())
}

/// Whether `channel` asks for a stack.
fn asks_for_stack(channel: &Value) -> bool {
    given(channel, "stack").is_some_and(|stack| *stack != Value::Bool(false))
}

/// The stacks that a point-like mark asks for.
pub(super) struct PointStack {
    channel: &'static str,
    normalize: bool,
    /// Where between the start (0) and the end (1) of its part a mark stands.
    position: f64,
    /// The fields that tell the stacks apart, and whether they hold dates.
    places: Vec<(String, bool)>,
    /// The fields that divide a stack, which also order it.
    parts: Vec<String>,
}

/// Take `stack` and its `bandPosition` out of a point-like mark, before its aggregates are
/// resolved: those do not divide a stack.
pub(super) fn take_stack(top: &mut Map<String, Value>) -> Result<Option<PointStack>, String> {
    if !takes_stack(top) {
        return Ok(None);
    }
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return Ok(None);
    };
    let stacked = ["x", "y"]
        .into_iter()
        .find(|channel| encoding.get(*channel).is_some_and(asks_for_stack));
    let stack = match stacked {
        Some(channel) => PointStack::parse(encoding, channel)?,
        None => None,
    };
    for channel in ["x", "y"] {
        if let Some(Value::Object(definition)) = encoding.get_mut(channel)
            && definition.remove("stack").is_some()
            && stacked == Some(channel)
        {
            definition.remove("bandPosition");
        }
    }
    Ok(stack)
}

impl PointStack {
    fn parse(encoding: &Map<String, Value>, channel: &'static str) -> Result<Option<Self>, String> {
        let definition = &encoding[channel];
        let path = format!("encoding.{channel}");
        let normalize = match given(definition, "stack") {
            Some(Value::Bool(true)) => false,
            Some(Value::String(mode)) if mode == "zero" => false,
            Some(Value::String(mode)) if mode == "normalize" => true,
            Some(Value::String(mode)) if mode == "center" => {
                return Err(format!(
                    "{path}.stack \"center\" is not supported on this mark yet"
                ));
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
        // Only numbers stack.
        let kind = super::channel_type(encoding, channel);
        let is_aggregated = given(definition, "aggregate").is_some();
        if kind.is_some_and(|kind| kind != "quantitative")
            || given(definition, "bin").is_some_and(|bin| *bin != Value::Bool(false))
        {
            return Ok(None);
        }
        if !is_aggregated && given(definition, "field").is_none() {
            return Ok(None);
        }
        let parts: Vec<String> = super::stack_by_fields(encoding, channel)
            .map(str::to_owned)
            .collect();
        // An aggregated view with one record for each place has nothing to stack.
        if parts.is_empty() && encoding.values().any(super::is_aggregate) {
            return Ok(None);
        }
        let across = if channel == "x" {
            ["y", "yOffset"]
        } else {
            ["x", "xOffset"]
        };
        let places = across
            .into_iter()
            .filter(|channel| {
                !encoding
                    .get(*channel)
                    .is_some_and(|channel| super::is_aggregate(channel))
            })
            .filter_map(|channel| {
                let is_date = super::channel_type(encoding, channel) == Some("temporal");
                Some((super::channel_field(encoding, channel)?, is_date))
            })
            .collect();
        Ok(Some(Self {
            channel,
            normalize,
            position,
            places,
            parts,
        }))
    }

    /// Move the records that the mark draws to their places in the stacks.
    pub(super) fn apply(self, top: &mut Map<String, Value>) {
        let Some(field) = top
            .get("encoding")
            .and_then(Value::as_object)
            .and_then(|encoding| super::channel_field(encoding, self.channel))
        else {
            return;
        };
        let Some(Value::Array(rows)) = top.get_mut("data").and_then(|data| data.get_mut("values"))
        else {
            return;
        };
        let mut stacks: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
        for (index, row) in rows.iter().enumerate() {
            if let Some(row) = row.as_object() {
                stacks.entry(self.place_of(row)).or_default().push(index);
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
                let order = self.compare(&rows[a], &rows[b]);
                // The first part is on top of a vertical stack and on the left of a
                // horizontal one.
                if self.channel == "y" {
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
            for &index in members.iter() {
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
                placed[index] = start * (1.0 - self.position) + *end * self.position;
                range = (range.0.min(*end), range.1.max(*end));
            }
        }
        if self.normalize {
            range = (0.0, 1.0);
        }
        let mut name = format!("__fulgur_{}_stack", self.channel);
        while rows.iter().any(|row| row.get(&name).is_some()) {
            name.push('_');
        }
        for (row, place) in rows.iter_mut().zip(placed) {
            if let Some(row) = row.as_object_mut() {
                row.insert(name.clone(), Value::from(place));
            }
        }
        if let Some(Value::Object(definition)) = top
            .get_mut("encoding")
            .and_then(|encoding| encoding.get_mut(self.channel))
        {
            definition.insert("field".into(), Value::from(name));
            definition.insert(RANGE_KEY.into(), Value::from(vec![range.0, range.1]));
        }
    }

    fn place_of(&self, row: &Map<String, Value>) -> Vec<String> {
        let place = |(field, is_date): &(String, bool)| {
            let date = row.get(field).filter(|_| *is_date);
            let date = date.and_then(|value| crate::temporal::vega_millis(field, value).ok());
            date.map_or_else(
                || super::field_category(row, Some(field)),
                |date| date.to_string(),
            )
        };
        self.places.iter().map(place).collect()
    }

    fn compare(&self, a: &Value, b: &Value) -> Ordering {
        let part = |row: &Value, field: &str| match row.get(field).filter(|v| !v.is_null()) {
            Some(value) => (true, value.is_number(), super::category_value(value)),
            None => (false, false, String::new()),
        };
        self.parts
            .iter()
            .map(|field| {
                let (a, b) = (part(a, field), part(b, field));
                match (a.0, b.0) {
                    (true, true) => compare_values(&a.2, a.1, &b.2, b.1),
                    (a, b) => a.cmp(&b),
                }
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

/// The range that [`PointStack::apply`] left on a channel.
pub(super) fn take_range(definition: &mut Map<String, Value>) -> Option<(f64, f64)> {
    match definition.remove(RANGE_KEY)?.as_array()?.as_slice() {
        [low, high] => Some((low.as_f64()?, high.as_f64()?)),
        _ => None,
    }
}
