//! Stack order of Vega-Lite stacked `bar` and `area` marks, and `encoding.order` on them.
//!
//! Vega-Lite stacks the series of a `color` field in descending color order on `y` (the
//! largest value at the baseline) and in ascending order on `x` (the smallest value at
//! the baseline). `encoding.order` on the color field sets the direction with
//! its `sort` (`"ascending"` by default). The stack is sorted by the color values
//! themselves (the dates behind time-unit labels, timestamps for temporal fields,
//! numbers numerically, other values as strings), independently of `color.sort` and of
//! the order the series were built in; the legend keeps the color domain order.
//!
//! An `order` on another field can order each stack differently, which is not supported
//! yet and is rejected.

use super::timeunit::ColorTimeKeys;
use crate::ir::{ChartKind, ChartSpec};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// `encoding.order` of a stacked bar or area: `Some(true)` for a descending sort.
#[derive(Debug, Default)]
pub(in crate::frontend) struct StackOrder {
    descending: Option<bool>,
    /// The color field is temporal: its series are named by their timestamps.
    temporal: bool,
    /// Series names whose color values are JSON numbers, which Vega compares
    /// numerically. `None` when the inline data could not be read; the names are
    /// then compared numerically whenever they parse as numbers.
    numeric: Option<HashSet<String>>,
    /// The place of each value in the domain that the color scale lists, and where the data
    /// has it first. Unlisted values have the place -1.
    listed: Option<HashMap<String, (i64, usize)>>,
    /// The date behind each label of a time-unit color field.
    time_keys: Option<super::timeunit::ColorTimeKey>,
}

fn takes_order(top: &Map<String, Value>) -> bool {
    matches!(super::read_mark_name(top), Some("bar" | "area"))
        && !super::is_ranged_area(top)
        && !super::is_ranged_bar_or_rect(top)
}

/// Let an `order` by the source of a time-unit color name the derived field, as the color does.
fn name_derived_field(top: &mut Map<String, Value>, keys: &ColorTimeKeys, leaf: &str) {
    let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) else {
        return;
    };
    let Some(field) = super::channel_field(encoding, "color") else {
        return;
    };
    let source = super::timeunit::color_time_key(keys, &field, leaf).map(|key| &key.source);
    if let Some(Value::Object(order)) = encoding.get_mut("order")
        && order.get("field").and_then(Value::as_str) == source.map(String::as_str)
        && source.is_some()
    {
        order.insert("field".to_owned(), field.into());
    }
}

/// Take `encoding.order` out of a bar or area. It must name the color field.
pub(in crate::frontend) fn take_stack_order(
    value: &mut Value,
    strict: bool,
    color_time_keys: &ColorTimeKeys,
    leaf: &str,
    listed: Option<&[String]>,
) -> Result<StackOrder, String> {
    let Some(top) = value.as_object_mut() else {
        return Ok(StackOrder::default());
    };
    super::bar_rows::drop_nothing(top);
    if !takes_order(top) {
        // The rule parser reads the order of bars over time.
        if super::time_bars::across(top).is_some() {
            name_derived_field(top, color_time_keys, leaf);
        }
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
    // A time-unit color stacks by its derived dates, whatever its sort.
    let time_keys = color_field
        .as_deref()
        .and_then(|field| super::timeunit::color_time_key(color_time_keys, field, leaf));
    let time_source = time_keys.map(|keys| keys.source.clone());
    let time_keys = time_keys.filter(|keys| keys.has_dates()).cloned();
    let removed = encoding.remove("order").filter(|order| !order.is_null());
    let numeric = color_field
        .as_deref()
        .and_then(|field| numeric_names(top, field));
    let Some(order) = removed else {
        let places = listed.zip(color_field.as_deref());
        return Ok(StackOrder {
            descending: None,
            listed: places.map(|(listed, field)| places_of(top, field, listed)),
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
    // A time-unit color has been renamed to its derived field; `order` may still
    // name the field as written.
    if color_field.as_deref() != Some(field.as_str())
        && time_source.as_deref() != Some(field.as_str())
    {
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
        listed: None,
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
///
/// Bars that lie over each other instead are painted by their `order`.
pub(in crate::frontend) fn apply_stack_order(spec: &mut ChartSpec, order: StackOrder) {
    let overlaid = !spec.vega_bar_rows.is_empty() && order.descending.is_some();
    let on_y = match spec.kind {
        _ if overlaid => true,
        ChartKind::Bar {
            horizontal,
            placement_stacked: true,
            value_stacked: true,
            ..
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
    if descending {
        // Reversed again below, which keeps the ties in domain order.
        stack.reverse();
    }
    let numeric = |name: &str| match &order.numeric {
        Some(names) => names.contains(name),
        None => name.parse::<f64>().is_ok_and(f64::is_finite),
    };
    if let Some(places) = &order.listed {
        let place = |index: usize| {
            let known = places.get(&spec.series[index].name).copied();
            known.unwrap_or((-1, usize::MAX))
        };
        stack.sort_by(|&a, &b| {
            let ((a, a_seen), (b, b_seen)) = (place(a), place(b));
            // Reversed below.
            let seen = a_seen.cmp(&b_seen);
            a.cmp(&b)
                .then(if descending { seen.reverse() } else { seen })
        });
    } else if let Some(keys) = &order.time_keys {
        // A missing date has no key, and `None` sorts before the dates.
        stack.sort_by_key(|&index| keys.date(&spec.series[index].name));
    } else if let Some(times) = order
        .temporal
        .then(|| {
            // Temporal values are dates, or numbers read as epoch milliseconds.
            spec.series
                .iter()
                .map(|series| {
                    // `2001` is a millisecond count as a number and a year as a string.
                    if numeric(&series.name) {
                        let millis = series.name.parse::<f64>().ok();
                        millis.filter(|millis| millis.is_finite())
                    } else {
                        crate::temporal::vega_date_millis("color", &series.name)
                            .ok()
                            .map(|millis| millis as f64)
                    }
                })
                .collect::<Option<Vec<f64>>>()
        })
        .flatten()
    {
        // Temporal colors stack by their timestamps, whatever the color sort.
        stack.sort_by(|&a, &b| times[a].total_cmp(&times[b]));
    } else {
        stack.sort_by(|&a, &b| {
            let (a, b) = (&spec.series[a].name, &spec.series[b].name);
            compare_values(a, numeric(a), b, numeric(b))
        });
    }
    if descending {
        stack.reverse();
    }
    if overlaid {
        for (position, &domain) in stack.iter().enumerate() {
            if let Some(rows) = spec.vega_bar_rows.get_mut(domain) {
                rows.fill(position);
            }
        }
        return;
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

/// A total ascending order over the color values: missing values first, then numbers numerically before
/// strings, strings lexically. (Comparing mixed pairs another way would not be
/// transitive.) Ties keep the domain order (the sort is stable).
pub(super) fn compare_values(
    a: &str,
    a_numeric: bool,
    b: &str,
    b_numeric: bool,
) -> std::cmp::Ordering {
    let number = |name: &str, numeric: bool| {
        numeric
            .then(|| name.parse::<f64>().ok())
            .flatten()
            .filter(|number| number.is_finite())
    };
    let present = |name: &str| !super::missing::is_missing_label(name);
    match (number(a, a_numeric), number(b, b_numeric)) {
        _ if !present(a) || !present(b) => present(a).cmp(&present(b)),
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

/// The place of each value of `field` among the `listed` ones and in the inline data.
fn places_of(
    top: &Map<String, Value>,
    field: &str,
    listed: &[String],
) -> HashMap<String, (i64, usize)> {
    let mut places = listed_places(listed);
    let rows = top.get("data").and_then(|data| data.get("values"));
    let rows = rows.and_then(Value::as_array).into_iter().flatten();
    for (seen, value) in rows.filter_map(|row| row.get(field)).enumerate() {
        places
            .entry(super::category_value(value))
            .or_insert((-1, seen));
    }
    places
}

/// The place of each of the `listed` values of a color scale.
pub(super) fn listed_places(listed: &[String]) -> HashMap<String, (i64, usize)> {
    let mut places = HashMap::with_capacity(listed.len());
    for (place, value) in listed.iter().enumerate() {
        places.entry(value.clone()).or_insert((place as i64, 0));
    }
    places
}

/// The series names (as the categorical frontend writes them) of the inline data
/// rows whose `field` value is a JSON number. `None` without inline `data.values`.
fn numeric_names(top: &Map<String, Value>, field: &str) -> Option<HashSet<String>> {
    let rows = top.get("data")?.get("values")?.as_array()?;
    let mut numeric = HashSet::new();
    for value in rows.iter().filter_map(|row| row.get(field)) {
        if let Some(number) = value.as_f64().filter(|_| value.is_number()) {
            // Temporal series builders name numbers the JavaScript way.
            numeric.insert(super::canonical_number_name(number.to_bits()));
            numeric.insert(super::category_value(value));
        }
    }
    // A name written by a number compares numerically even if a string spells it the
    // same way: Vega groups `2` and `"2"` together (its group keys are strings), and
    // series that share a name cannot be told apart here anyway.
    Some(numeric)
}
