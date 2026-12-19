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

use crate::ir::{ChartKind, ChartSpec};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// `encoding.order` of a stacked bar or area: `Some(true)` for a descending sort.
#[derive(Debug, Default)]
pub(in crate::frontend) struct StackOrder {
    descending: Option<bool>,
    /// The color field is temporal: its series names are formatted dates, so the
    /// stack keeps the (time-sorted) domain order instead of sorting the names.
    temporal: bool,
    /// Series names whose color values are JSON numbers, which Vega compares
    /// numerically. `None` when the inline data could not be read; the names are
    /// then compared numerically whenever they parse as numbers.
    numeric: Option<HashSet<String>>,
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
    let temporal = encoding
        .get("color")
        .and_then(|color| color.get("type"))
        .and_then(Value::as_str)
        == Some("temporal");
    let color_field = super::channel_field(encoding, "color");
    let removed = encoding.remove("order");
    let numeric = color_field
        .as_deref()
        .and_then(|field| numeric_names(top, field));
    let Some(order) = removed else {
        return Ok(StackOrder {
            descending: None,
            temporal,
            numeric,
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
        temporal,
        numeric,
    })
}

/// Stack the series of a stacked bar or area in Vega-Lite's order: sorted by the
/// color values (numbers numerically, other values as strings), bottom to top. The
/// legend keeps the domain order the series arrived in.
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
    if !order.temporal {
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
    if a_numeric && b_numeric {
        if let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) {
            return a.total_cmp(&b);
        }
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
        if value.is_number() {
            numeric.insert(name);
        } else {
            other.insert(name);
        }
    }
    // A name that also appears as a string compares as a string.
    numeric.retain(|name| !other.contains(name));
    Some(numeric)
}
