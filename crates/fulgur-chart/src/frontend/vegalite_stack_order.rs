//! Stack order of Vega-Lite stacked `bar` and `area` marks, and `encoding.order` on them.
//!
//! Vega-Lite stacks the series of a `color` field in descending color order on `y` (the
//! first legend entry ends up on top) and in ascending order on `x` (the first entry
//! starts at the baseline). `encoding.order` on the color field sets the direction with
//! its `sort` (`"ascending"` by default). The stack is sorted by the color values
//! themselves, independently of `color.sort`; the legend keeps the color domain order
//! either way.
//!
//! An `order` on another field can order each stack differently, which is not supported
//! yet and is rejected.

use super::timeunit::ColorTimeKeys;
use crate::ir::{ChartKind, ChartSpec};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use time::PrimitiveDateTime;

/// The color domain order relative to the ascending order of the color values.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum DomainOrder {
    /// The default (or `"ascending"`) sort: already Vega's ascending value order,
    /// including the chronological order of temporal fields.
    #[default]
    Ascending,
    /// `color.sort: "descending"`: the reverse of the ascending value order.
    Descending,
    /// Any other sort (an explicit list, `null`, a sort by another field): the
    /// series names are sorted by value.
    Other,
}

fn domain_order(color: Option<&Value>) -> DomainOrder {
    let Some(color) = color.and_then(Value::as_object) else {
        return DomainOrder::Ascending;
    };
    match color.get("sort") {
        None => DomainOrder::Ascending,
        Some(Value::String(sort)) if sort == "ascending" => DomainOrder::Ascending,
        Some(Value::String(sort)) if sort == "descending" => DomainOrder::Descending,
        Some(_) => DomainOrder::Other,
    }
}

/// `encoding.order` of a stacked bar or area: `Some(true)` for a descending sort.
#[derive(Debug, Default)]
pub(in crate::frontend) struct StackOrder {
    descending: Option<bool>,
    /// How the color domain (the order the series arrive in) relates to Vega's
    /// ascending order of the color values.
    domain: DomainOrder,
    /// The color field is temporal: its series are named by their timestamps.
    temporal: bool,
    /// Series names whose color values are JSON numbers, which Vega compares
    /// numerically. `None` when the inline data could not be read; the names are
    /// then compared numerically whenever they parse as numbers.
    numeric: Option<HashSet<String>>,
    /// The date behind each label of a time-unit color field.
    time_keys: Option<HashMap<String, PrimitiveDateTime>>,
}

fn takes_order(top: &Map<String, Value>) -> bool {
    matches!(super::read_mark_name(top), Some("bar" | "area"))
        && !super::is_ranged_area(top)
        && !super::is_ranged_bar_or_rect(top)
}

/// Take `encoding.order` out of a bar or area. It must name the color field.
pub(in crate::frontend) fn take_stack_order(
    value: &mut Value,
    strict: bool,
    color_time_keys: &ColorTimeKeys,
) -> Result<StackOrder, String> {
    let Some(top) = value.as_object_mut() else {
        return Ok(StackOrder::default());
    };
    if !takes_order(top) {
        return Ok(StackOrder::default());
    }
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return Ok(StackOrder::default());
    };
    let domain = domain_order(encoding.get("color"));
    let temporal = encoding
        .get("color")
        .and_then(|color| color.get("type"))
        .and_then(Value::as_str)
        == Some("temporal");
    let color_field = super::channel_field(encoding, "color");
    // A time-unit color stacks by its derived dates, whatever its sort.
    let time_keys = color_field
        .as_deref()
        .and_then(|field| color_time_keys.get(field))
        .cloned();
    let removed = encoding.remove("order");
    let numeric = color_field
        .as_deref()
        .and_then(|field| numeric_names(top, field));
    let Some(order) = removed else {
        return Ok(StackOrder {
            descending: None,
            domain,
            temporal,
            numeric,
            time_keys,
        });
    };
    let Value::Object(order) = order else {
        return Err("encoding.order must be an object".into());
    };
    if strict {
        super::check_object(&order, &["field", "type", "sort"], "encoding.order")?;
    }
    let Some(Value::String(field)) = order.get("field") else {
        return Err("encoding.order.field must be a string".into());
    };
    if color_field.as_deref() != Some(field.as_str()) {
        return Err(
            "encoding.order is only supported on the color field of stacked bars and areas \
             for now"
                .into(),
        );
    }
    let descending = match order.get("sort") {
        None => false,
        Some(Value::String(sort)) if sort == "ascending" => false,
        Some(Value::String(sort)) if sort == "descending" => true,
        Some(_) => {
            return Err("encoding.order.sort must be \"ascending\" or \"descending\"".into());
        }
    };
    Ok(StackOrder {
        descending: Some(descending),
        domain,
        temporal,
        numeric,
        time_keys,
    })
}

/// Stack the series of a stacked bar or area in Vega-Lite's order: sorted by the
/// color values, bottom to top. The color domain already holds that order unless
/// `color.sort` is custom, in which case the series names are sorted by value
/// (numbers numerically, other values as strings). The legend keeps the domain order
/// the series arrived in.
pub(in crate::frontend) fn apply_stack_order(spec: &mut ChartSpec, order: StackOrder) {
    let on_y = match spec.kind {
        ChartKind::Bar {
            horizontal,
            placement_stacked: true,
            value_stacked: true,
        } => !horizontal,
        ChartKind::Line { stacked: true, .. } => true,
        _ => return,
    };
    let count = spec.series.len();
    if count < 2 {
        return;
    }
    let descending = order.descending.unwrap_or(on_y);
    // stack[position] = domain index of the series stacked at that position.
    let mut stack: Vec<usize> = (0..count).collect();
    if let Some(keys) = &order.time_keys {
        // Unknown labels (none expected) keep their domain order after the dated ones.
        stack.sort_by_key(|&index| {
            (
                keys.get(&spec.series[index].name).is_none(),
                keys.get(&spec.series[index].name).copied(),
            )
        });
    } else if let Some(times) = order
        .temporal
        .then(|| {
            spec.series
                .iter()
                .map(|series| crate::temporal::parse_rfc3339_millis("color", &series.name).ok())
                .collect::<Option<Vec<i64>>>()
        })
        .flatten()
    {
        // Temporal colors stack by their timestamps, whatever the color sort.
        stack.sort_by_key(|&index| times[index]);
    } else if order.domain == DomainOrder::Descending {
        stack.reverse();
    } else if order.domain == DomainOrder::Other {
        let numeric = |name: &str| match &order.numeric {
            Some(names) => names.contains(name),
            None => name.parse::<f64>().is_ok_and(f64::is_finite),
        };
        stack.sort_by(|&a, &b| {
            let (a, b) = (&spec.series[a].name, &spec.series[b].name);
            compare_values(a, numeric(a), b, numeric(b))
        });
    }
    if descending {
        stack.reverse();
    }
    if stack.iter().copied().eq(0..count) {
        return;
    }
    // legend[k] = stack position of the k-th domain value.
    let mut legend = vec![0; count];
    for (position, &domain) in stack.iter().enumerate() {
        legend[domain] = position;
    }
    let mut series: Vec<Option<_>> = std::mem::take(&mut spec.series)
        .into_iter()
        .map(Some)
        .collect();
    spec.series = stack
        .iter()
        .map(|&domain| series[domain].take().expect("stack is a permutation"))
        .collect();
    spec.legend_options.order = Some(legend);
}

/// Vega's ascending comparator for the color values: numbers numerically, otherwise
/// as strings. Ties keep the domain order (the sort is stable).
fn compare_values(a: &str, a_numeric: bool, b: &str, b_numeric: bool) -> std::cmp::Ordering {
    if a_numeric
        && b_numeric
        && let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>())
    {
        return a.total_cmp(&b);
    }
    a.cmp(b)
}

/// The series names (as the categorical frontend writes them) of the inline data
/// rows whose `field` value is a JSON number. `None` without inline `data.values`.
fn numeric_names(top: &Map<String, Value>, field: &str) -> Option<HashSet<String>> {
    let rows = top.get("data")?.get("values")?.as_array()?;
    let mut numeric = HashSet::new();
    let mut other = HashSet::new();
    for value in rows.iter().filter_map(|row| row.get(field)) {
        let name = super::category_value(value);
        match value.as_f64() {
            Some(number) if value.is_number() => {
                // Temporal series builders name numbers the JavaScript way.
                numeric.insert(super::canonical_number_name(number.to_bits()));
                numeric.insert(name);
            }
            _ => {
                other.insert(name);
            }
        }
    }
    // A name that also appears as a string compares as a string.
    numeric.retain(|name| !other.contains(name));
    Some(numeric)
}
