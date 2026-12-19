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

/// `encoding.order` of a stacked bar or area: `Some(true)` for a descending sort.
#[derive(Debug, Default)]
pub(in crate::frontend) struct StackOrder {
    descending: Option<bool>,
    /// The color field is temporal: its series names are formatted dates, so the
    /// stack keeps the (time-sorted) domain order instead of sorting the names.
    temporal: bool,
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
    let Some(order) = encoding.remove("order") else {
        return Ok(StackOrder {
            descending: None,
            temporal,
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
    if super::channel_field(encoding, "color").as_deref() != Some(field.as_str()) {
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
        stack.sort_by(|&a, &b| compare_values(&spec.series[a].name, &spec.series[b].name));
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
fn compare_values(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) if a.is_finite() && b.is_finite() => a.total_cmp(&b),
        _ => a.cmp(b),
    }
}
