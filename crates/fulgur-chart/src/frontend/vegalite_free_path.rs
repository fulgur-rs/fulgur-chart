//! Vega-Lite `line` marks whose y is not a measure: ranks, names or dates.
//!
//! The line layout draws a value per category of x. These lines connect places on two
//! scales of any kind instead, so they are parsed and drawn as points (`layout/scatter.rs`),
//! with a path through those of each color.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::ir::{ChartSpec, VegaPathOrder};

/// How the points of a line connect, to finish on the parsed chart.
pub(super) struct FreePath {
    /// Of each point, by the name of its series.
    places: HashMap<String, Vec<Place>>,
    order: VegaPathOrder,
    /// The line runs from left to right, so zero does not belong to the domain of x.
    vertical: bool,
    /// Points are drawn over the line.
    points: bool,
}

struct Place {
    /// The path of the point, and where it comes in it.
    path: (usize, usize),
    /// Its x is missing.
    is_gap: bool,
}

/// Whether `encoding` puts a line on a y that is not a measure.
pub(super) fn is_free(encoding: &Map<String, Value>) -> bool {
    matches!(
        super::channel_type(encoding, "y"),
        Some("nominal" | "ordinal" | "temporal")
    ) && ["x", "y"]
        .iter()
        .all(|channel| super::channel_field(encoding, channel).is_some())
}

/// Turn such a line into points. Its records are aggregated and its channels read.
pub(super) fn take_free_path(
    value: &mut Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<Option<FreePath>, String> {
    let Some(top) = value.as_object() else {
        return Ok(None);
    };
    let Some(encoding) = top.get("encoding").and_then(Value::as_object) else {
        return Ok(None);
    };
    if super::read_mark_name(top) != Some("line") || !is_free(encoding) {
        return Ok(None);
    }
    if strict {
        super::check_unknown_value(value)?;
    }
    super::validate_line_channel_types(encoding, true)?;
    let along_y = match top.get("mark").and_then(|mark| mark.get("orient")) {
        None | Some(Value::Null) => {
            let kind = |channel| super::channel_type(encoding, channel);
            kind("x") == Some("quantitative")
                || kind("y") == Some("temporal") && kind("x") != Some("temporal")
        }
        Some(Value::String(orient)) if orient == "horizontal" => true,
        Some(Value::String(orient)) if orient == "vertical" => false,
        Some(_) => return Err("mark.orient must be \"horizontal\" or \"vertical\"".into()),
    };
    let points = super::line_point_enabled(top)?;
    let records = super::parse_data_values(top.get("data"))?;
    let plan = super::path::PathPlan::of(encoding, &records, strict, limits)?;
    let order = match (plan.is_ordered(), along_y) {
        (true, _) => VegaPathOrder::Listed,
        (false, false) => VegaPathOrder::AlongX,
        (false, true) => VegaPathOrder::AlongY,
    };
    // Records without a number or a date, where the line breaks.
    let gaps = ["x", "y"].map(|channel| {
        let field = super::channel_field(encoding, channel)?;
        let is_gap = |record: &Map<String, Value>| record.get(&field).is_none_or(Value::is_null);
        let gaps: Vec<bool> = records.iter().map(is_gap).collect();
        gaps.contains(&true).then_some((field, gaps))
    });
    if gaps[1].is_some() || gaps[0].is_some() && order == VegaPathOrder::AlongX {
        let channel = if gaps[1].is_some() { "y" } else { "x" };
        return Err(format!(
            "encoding.{channel}: missing values along a line are not supported yet"
        ));
    }
    let [gaps, _] = gaps;
    let color = super::channel_field(encoding, "color");
    let mut places = HashMap::<String, Vec<_>>::new();
    for (index, record) in records.iter().enumerate() {
        let name = super::field_category(record, color.as_deref());
        places.entry(name).or_default().push(Place {
            path: plan.place(index),
            is_gap: gaps.as_ref().is_some_and(|(_, gaps)| gaps[index]),
        });
    }
    let top = value.as_object_mut().expect("read as an object above");
    top.insert("mark".into(), "point".into());
    if let Some((field, _)) = &gaps
        && let Some(rows) = top
            .get_mut("data")
            .and_then(|data| data.get_mut("values"))
            .and_then(Value::as_array_mut)
    {
        // The parser of points wants a number; `apply` takes it back.
        for row in rows.iter_mut().filter_map(Value::as_object_mut) {
            if row.get(field).is_none_or(Value::is_null) {
                row.insert(field.clone(), 0.into());
            }
        }
    }
    if let Some(encoding) = top.get_mut("encoding").and_then(Value::as_object_mut) {
        encoding.remove("order");
        encoding.remove("detail");
    }
    Ok(Some(FreePath {
        places,
        order,
        vertical: !along_y,
        points,
    }))
}

impl FreePath {
    /// Connect the points of the parsed chart.
    pub(super) fn apply(&mut self, spec: &mut ChartSpec) -> Result<(), String> {
        for series in &mut spec.series {
            let places = self.places.remove(&series.name).unwrap_or_default();
            if places.len() != series.points.len() {
                return Err("the records of a line do not match its points".into());
            }
            // Paths are drawn in the order of their first records.
            let mut known = HashMap::new();
            let mut points: Vec<_> = places
                .into_iter()
                .zip(std::mem::take(&mut series.points))
                .map(|(place, mut point)| {
                    if place.is_gap {
                        point.x = f64::NAN;
                    }
                    let (group, rank) = place.path;
                    let next = known.len();
                    ((*known.entry(group).or_insert(next), rank), point)
                })
                .collect();
            // Stable: records of one rank keep the data order.
            points.sort_by_key(|(place, _)| *place);
            let groups = points.iter().map(|((group, _), _)| *group).collect();
            series.points = points.into_iter().map(|(_, point)| point).collect();
            series.stroke_width = 2.0;
            series.point_radius = Some(if self.points {
                super::VEGA_POINT_RADIUS
            } else {
                0.0
            });
            let style = crate::layout::common::line_style(series);
            style.show_line = true;
            style.vega_path = Some(self.order);
            style.path_groups = groups;
            // The points have no outline.
            style.points.border_width = vec![0.0];
        }
        Ok(())
    }

    /// Correct the default scale of x.
    pub(super) fn finish(&self, spec: &mut ChartSpec) {
        if self.vertical {
            spec.x_axis.begin_at_zero = false;
        }
    }
}
