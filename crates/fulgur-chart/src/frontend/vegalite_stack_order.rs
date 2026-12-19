//! Stack order of Vega-Lite stacked `bar` and `area` marks, and `encoding.order` on them.
//!
//! Vega-Lite stacks the series of a `color` field in descending color order on `y` (the
//! first legend entry ends up on top) and in ascending order on `x` (the first entry
//! starts at the baseline). `encoding.order` on the color field sets the direction with
//! its `sort` (`"ascending"` by default). The legend keeps the color domain order either
//! way.
//!
//! An `order` on another field can order each stack differently, which is not supported
//! yet and is rejected.

use crate::ir::{ChartKind, ChartSpec};
use serde_json::{Map, Value};

/// `encoding.order` of a stacked bar or area: `Some(true)` for a descending sort.
#[derive(Debug, Default)]
pub(in crate::frontend) struct StackOrder {
    descending: Option<bool>,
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
    let Some(order) = encoding.remove("order") else {
        return Ok(StackOrder::default());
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
    })
}

/// Stack the series of a stacked bar or area in Vega-Lite's order. The series are
/// reversed for a descending order; the legend is reversed back to the domain order.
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
    if spec.series.len() < 2 {
        return;
    }
    if order.descending.unwrap_or(on_y) {
        spec.series.reverse();
        spec.legend_options.reverse = !spec.legend_options.reverse;
    }
}
