//! Vega-Lite `encoding.<x|y>.axis` on position channels.
//!
//! Supported for unit bar, line, area, trail, point, circle and square marks:
//!
//! - `title` (a string, or `null` for no title), `titleColor`, `titleFontSize`;
//! - `grid` and `domain` (the axis line) on or off;
//! - `format` with `formatType: "number"` (the default) on a quantitative linear axis,
//!   as a d3-format specifier (see [`crate::d3format`]).
//!
//! The axis is taken out of the channel before the mark is parsed and applied to the
//! parsed chart. Other axis properties, `axis: null`, formats on discrete or temporal
//! axes, and axes in composed views are rejected rather than silently ignored.

use crate::d3format::NumberFormat;
use crate::ir::{AxisSpec, AxisTickFormat, AxisTitle, AxisTitleAlign, ChartKind, ChartSpec, Color};
use serde_json::{Map, Value};

/// Marks whose x / y axes this module handles. Other marks parse (or reject) their own
/// axes.
const AXIS_MARKS: &[&str] = &["bar", "line", "area", "trail", "point", "circle", "square"];

/// Axis properties accepted on a position channel.
const SUPPORTED_KEYS: &[&str] = &[
    "title",
    "titleColor",
    "titleFontSize",
    "grid",
    "domain",
    "format",
    "formatType",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PositionAxis {
    /// `Some(None)` removes the title.
    title: Option<Option<String>>,
    title_color: Option<Color>,
    title_font_size: Option<f64>,
    grid: Option<bool>,
    domain: Option<bool>,
    format: Option<NumberFormat>,
}

/// The x / y axes of a unit spec, removed from its channels.
#[derive(Debug, Default)]
pub(super) struct PositionAxes {
    x: Option<PositionAxis>,
    y: Option<PositionAxis>,
}

/// Take `encoding.x.axis` / `encoding.y.axis` out of a unit spec whose mark this module
/// handles. Specs with other marks, or ranged (x2 / y2) specs, are left alone.
pub(super) fn take_position_axes(value: &mut Value) -> Result<PositionAxes, String> {
    let mut axes = PositionAxes::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(axes);
    };
    if !super::read_mark_name(top).is_some_and(|mark| AXIS_MARKS.contains(&mark)) {
        return Ok(axes);
    }
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(axes);
    };
    // A null secondary channel means the same as an omitted one. Ranged and binned bars
    // (histograms) are drawn by the rule module, which has no axis options yet.
    if ["x2", "y2"]
        .iter()
        .any(|channel| encoding.get(*channel).is_some_and(|value| !value.is_null()))
    {
        for name in ["x", "y", "x2", "y2"] {
            if encoding
                .get(name)
                .is_some_and(|channel| channel.get("axis").is_some())
            {
                return Err(format!(
                    "encoding.{name}.axis is not supported on ranged or binned marks yet"
                ));
            }
        }
        return Ok(axes);
    }
    for (name, slot) in [("x", &mut axes.x), ("y", &mut axes.y)] {
        let Some(channel) = encoding.get_mut(name).and_then(Value::as_object_mut) else {
            continue;
        };
        if let Some(raw) = channel.remove("axis") {
            let axis = parse_position_axis(&raw, name)?;
            // The chart kind cannot tell a point's nominal or temporal channel from a
            // quantitative one, so check the declared type here.
            if axis.format.is_some()
                && let Some(kind) = channel.get("type").filter(|kind| !kind.is_null())
                && kind.as_str() != Some("quantitative")
            {
                return Err(format!(
                    "encoding.{name}.axis.format is only supported on quantitative linear axes yet"
                ));
            }
            *slot = Some(axis);
        }
    }
    Ok(axes)
}

fn parse_position_axis(raw: &Value, channel: &str) -> Result<PositionAxis, String> {
    let path = format!("encoding.{channel}.axis");
    let axis = match raw {
        Value::Null => return Err(format!("{path} null is not supported yet")),
        Value::Object(axis) => axis,
        _ => return Err(format!("{path} must be an object")),
    };
    for key in axis.keys() {
        if !SUPPORTED_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "{path}.{} is not supported yet",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
    }
    let mut parsed = PositionAxis::default();
    match axis.get("title") {
        None => {}
        Some(Value::Null) => parsed.title = Some(None),
        Some(Value::String(text)) => {
            parsed.title = Some((!text.is_empty()).then(|| text.clone()));
        }
        Some(_) => return Err(format!("{path}.title must be a string or null")),
    }
    match axis.get("titleColor") {
        None | Some(Value::Null) => {}
        Some(Value::String(color)) => {
            parsed.title_color = Some(crate::color::parse_color(color).ok_or_else(|| {
                format!(
                    "{path}.titleColor {} is not a color",
                    crate::temporal::bounded_error_fragment(color)
                )
            })?);
        }
        Some(_) => return Err(format!("{path}.titleColor must be a string")),
    }
    match axis.get("titleFontSize") {
        None | Some(Value::Null) => {}
        Some(value) => {
            parsed.title_font_size = Some(
                value
                    .as_f64()
                    .filter(|size| size.is_finite() && *size > 0.0)
                    .ok_or_else(|| format!("{path}.titleFontSize must be a positive number"))?,
            );
        }
    }
    for (key, slot) in [("grid", &mut parsed.grid), ("domain", &mut parsed.domain)] {
        match axis.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::Bool(on)) => *slot = Some(*on),
            Some(_) => return Err(format!("{path}.{key} must be a boolean")),
        }
    }
    match axis.get("formatType") {
        None | Some(Value::Null) => {}
        Some(Value::String(kind)) if kind == "number" => {}
        Some(Value::String(kind)) => {
            return Err(format!(
                "{path}.formatType {} is not supported yet",
                crate::temporal::bounded_error_fragment(kind)
            ));
        }
        Some(_) => return Err(format!("{path}.formatType must be a string")),
    }
    match axis.get("format") {
        None | Some(Value::Null) => {}
        Some(Value::String(specifier)) => {
            parsed.format = Some(
                NumberFormat::parse(specifier)
                    .map_err(|error| format!("{path}.format: {error}"))?,
            );
        }
        Some(_) => return Err(format!("{path}.format must be a string")),
    }
    Ok(parsed)
}

/// Apply the axes taken by [`take_position_axes`] to the parsed chart.
pub(super) fn apply_position_axes(spec: &mut ChartSpec, axes: PositionAxes) -> Result<(), String> {
    if axes.x.is_none() && axes.y.is_none() {
        return Ok(());
    }
    // Lines the layouts cannot draw yet: the y axis line of vertical bar / line / area /
    // trail charts, and grid lines on the categorical y axis of horizontal bars. Turning
    // them off is what is drawn already; turning them on is rejected.
    let vertical = matches!(
        &spec.kind,
        ChartKind::Bar {
            horizontal: false,
            ..
        } | ChartKind::Line { .. }
            | ChartKind::Trail
    );
    let categorical_horizontal_y = matches!(
        &spec.kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    ) && matches!(spec.y_positions, crate::ir::XPositions::Category);
    if let Some(y) = &axes.y {
        if vertical && y.domain == Some(true) {
            return Err(
                "encoding.y.axis.domain true is not supported on vertical charts yet".to_string(),
            );
        }
        if categorical_horizontal_y && y.grid == Some(true) {
            return Err(
                "encoding.y.axis.grid true is not supported on the band axis of horizontal bars yet"
                    .to_string(),
            );
        }
    }
    // Which axes are quantitative for each chart kind.
    let (x_numeric, y_numeric) = match &spec.kind {
        ChartKind::Bar { horizontal, .. } => (*horizontal, !*horizontal),
        ChartKind::Line { .. } | ChartKind::Trail => (false, true),
        ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => (true, true),
        _ => (false, false),
    };
    for (channel, axis_options, numeric, axis) in [
        ("x", axes.x, x_numeric, &mut spec.x_axis),
        ("y", axes.y, y_numeric, &mut spec.y_axis),
    ] {
        let Some(options) = axis_options else {
            continue;
        };
        // This chart has no default title on the axis yet (Vega-Lite would show the field
        // name), so styling alone would be dropped.
        if options.title.is_none()
            && axis.title.is_none()
            && (options.title_color.is_some() || options.title_font_size.is_some())
        {
            return Err(format!(
                "encoding.{channel}.axis.titleColor / titleFontSize need an axis.title on this chart yet"
            ));
        }
        if options.format.is_some()
            && (!numeric || axis.time.is_some() || axis.scale_kind != crate::ir::ScaleKind::Linear)
        {
            return Err(format!(
                "encoding.{channel}.axis.format is only supported on quantitative linear axes yet"
            ));
        }
        apply_to_axis(axis, options);
    }
    Ok(())
}

fn apply_to_axis(axis: &mut AxisSpec, options: PositionAxis) {
    match options.title {
        Some(None) => axis.title = None,
        Some(Some(text)) => match axis.title.as_mut() {
            Some(title) => title.text = text,
            None => {
                axis.title = Some(AxisTitle {
                    text,
                    color: None,
                    font_size: None,
                    align: AxisTitleAlign::Center,
                    ..Default::default()
                });
            }
        },
        None => {}
    }
    if let Some(title) = axis.title.as_mut() {
        if options.title_color.is_some() {
            title.color = options.title_color;
        }
        if options.title_font_size.is_some() {
            title.font_size = options.title_font_size;
        }
    }
    if let Some(grid) = options.grid {
        axis.grid.display = grid;
    }
    if let Some(domain) = options.domain {
        axis.border.display = domain;
    }
    if let Some(format) = options.format {
        axis.ticks.format = Some(AxisTickFormat {
            d3: Some(format),
            ..AxisTickFormat::default()
        });
    }
}

/// Composed views do not apply position axes yet: reject them instead of drawing the
/// default axis. Only marks this module handles (and layer-level encodings, which those
/// marks inherit) are checked; other marks keep their own handling.
pub(super) fn reject_composed_position_axes(value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let handled = match super::read_mark_name(object) {
        Some(mark) => AXIS_MARKS.contains(&mark),
        None => true,
    };
    if handled && let Some(Value::Object(encoding)) = object.get("encoding") {
        reject_axes_in(encoding)?;
    }
    for key in ["layer", "hconcat", "vconcat", "concat"] {
        if let Some(Value::Array(children)) = object.get(key) {
            for child in children {
                reject_composed_position_axes(child)?;
            }
        }
    }
    if let Some(child) = object.get("spec") {
        reject_composed_position_axes(child)?;
    }
    Ok(())
}

fn reject_axes_in(encoding: &Map<String, Value>) -> Result<(), String> {
    for channel in ["x", "y"] {
        if encoding
            .get(channel)
            .is_some_and(|channel| channel.get("axis").is_some())
        {
            return Err(format!(
                "encoding.{channel}.axis is not supported in layered or concatenated views yet"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(axis: Value) -> Result<PositionAxis, String> {
        parse_position_axis(&axis, "y")
    }

    #[test]
    fn parses_supported_properties() {
        let axis = parse(json!({
            "title": "Price", "titleColor": "#336699", "titleFontSize": 14,
            "grid": false, "domain": false, "format": "$,.2f", "formatType": "number"
        }))
        .unwrap();
        assert_eq!(axis.title, Some(Some("Price".to_owned())));
        assert_eq!(axis.title_font_size, Some(14.0));
        assert_eq!(axis.grid, Some(false));
        assert_eq!(axis.domain, Some(false));
        assert_eq!(axis.format.unwrap().format(1234.5), "$1,234.50");
        assert_eq!(parse(json!({"title": null})).unwrap().title, Some(None));
        assert_eq!(parse(json!({"title": ""})).unwrap().title, Some(None));
    }

    #[test]
    fn rejects_unsupported_or_invalid_axes() {
        for axis in [
            Value::Null,
            json!(true),
            json!({"labelAngle": 45}),
            json!({"orient": "right"}),
            json!({"title": 3}),
            json!({"titleColor": "not a color"}),
            json!({"titleFontSize": -1}),
            json!({"titleFontSize": 0}),
            json!({"grid": "yes"}),
            json!({"format": ".2.f"}),
            json!({"format": 2}),
            json!({"formatType": "time"}),
        ] {
            assert!(parse(axis.clone()).is_err(), "{axis}");
        }
    }
}
