//! Vega-Lite mark style properties on `bar`, `area`, `line`, `trail`, `point`, `circle` and
//! `square` marks.
//!
//! - `color` colors the mark (fill for filled marks, stroke for lines), and `fill` /
//!   `stroke` set one side. A `color` field in `encoding` wins over `color` and `fill`, as in
//!   Vega-Lite.
//! - `opacity`, `fillOpacity` and `strokeOpacity` (0 to 1) scale the alpha.
//! - `strokeWidth` sets the line or symbol outline width.
//! - `filled: false` draws `point`, `circle` and `square` symbols as outlines.
//! - `tooltip` is interactive and ignored.
//!
//! The properties are taken out of the mark before it is parsed and applied to the parsed
//! chart. Ranged (`x2` / `y2`) specs keep their own mark handling.

use crate::color::parse_color;
use crate::ir::{ChartSpec, Color};
use serde_json::{Map, Value};

/// Style keys each mark takes.
fn supported_keys(mark: &str) -> Option<&'static [&'static str]> {
    Some(match mark {
        "bar" | "area" | "trail" => &["color", "fill", "opacity", "fillOpacity"],
        "line" => &["color", "stroke", "opacity", "strokeOpacity", "strokeWidth"],
        "point" | "circle" | "square" => &[
            "color",
            "fill",
            "stroke",
            "opacity",
            "fillOpacity",
            "strokeOpacity",
            "strokeWidth",
            "filled",
        ],
        _ => return None,
    })
}

/// Mark style properties removed from a unit spec.
#[derive(Debug, Default)]
pub(in crate::frontend) struct MarkStyle {
    mark: &'static str,
    has_color_field: bool,
    color: Option<Color>,
    fill: Option<Color>,
    stroke: Option<Color>,
    opacity: Option<f64>,
    fill_opacity: Option<f64>,
    stroke_opacity: Option<f64>,
    stroke_width: Option<f64>,
    filled: Option<bool>,
}

/// Take the style properties out of the mark object of a unit spec.
pub(in crate::frontend) fn take_mark_style(value: &mut Value) -> Result<MarkStyle, String> {
    let mut style = MarkStyle::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(style);
    };
    let Some(Value::Object(mark)) = top.get("mark") else {
        return Ok(style);
    };
    let Some(name) = mark.get("type").and_then(Value::as_str) else {
        return Ok(style);
    };
    let Some(keys) = supported_keys(name) else {
        return Ok(style);
    };
    if let Some(Value::Object(encoding)) = top.get("encoding")
        && ["x2", "y2"]
            .iter()
            .any(|channel| encoding.get(*channel).is_some_and(|value| !value.is_null()))
    {
        return Ok(style);
    }
    style.mark = match name {
        "bar" => "bar",
        "area" => "area",
        "trail" => "trail",
        "line" => "line",
        "point" => "point",
        "circle" => "circle",
        _ => "square",
    };
    style.has_color_field = top
        .get("encoding")
        .and_then(|encoding| encoding.get("color"))
        .and_then(|color| color.get("field"))
        .is_some_and(|field| !field.is_null());
    let Some(Value::Object(mark)) = top.get_mut("mark") else {
        unreachable!("checked above");
    };
    // Interactive; out of scope.
    mark.remove("tooltip");
    let taken: Map<String, Value> = keys
        .iter()
        .filter_map(|key| mark.remove(*key).map(|value| ((*key).to_string(), value)))
        .collect();
    style.color = color(&taken, "color")?;
    style.fill = color(&taken, "fill")?;
    style.stroke = color(&taken, "stroke")?;
    style.opacity = unit_interval(&taken, "opacity")?;
    style.fill_opacity = unit_interval(&taken, "fillOpacity")?;
    style.stroke_opacity = unit_interval(&taken, "strokeOpacity")?;
    style.stroke_width = match taken.get("strokeWidth") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_f64()
                .filter(|width| width.is_finite() && (0.0..=100.0).contains(width))
                .ok_or_else(|| "mark.strokeWidth must be a number from 0 to 100".to_string())?,
        ),
    };
    style.filled = match taken.get("filled") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(filled)) => Some(*filled),
        Some(_) => return Err("mark.filled must be a boolean".to_string()),
    };
    Ok(style)
}

/// Apply the style taken by [`take_mark_style`] to the parsed chart.
pub(in crate::frontend) fn apply_mark_style(spec: &mut ChartSpec, style: MarkStyle) {
    if style.mark.is_empty() {
        return;
    }
    let line = style.mark == "line";
    let symbol = matches!(style.mark, "point" | "circle" | "square");
    // A color field picks the colors; `color` / `fill` only color a single-color mark.
    let base = (!style.has_color_field).then_some(style.color).flatten();
    let fill = if style.has_color_field {
        None
    } else {
        style.fill.or(base)
    };
    let stroke = style.stroke.or(if line || symbol { base } else { None });
    let fill_alpha = style.opacity.unwrap_or(1.0) * style.fill_opacity.unwrap_or(1.0);
    let stroke_alpha = style.opacity.unwrap_or(1.0) * style.stroke_opacity.unwrap_or(1.0);
    for series in &mut spec.series {
        if let Some(fill) = fill {
            series.fill = vec![fill];
            if !line && !symbol {
                // Filled marks draw their edge in the fill color.
                series.stroke = vec![fill];
            }
        }
        if line && let Some(stroke) = stroke.or(base) {
            // Line point markers follow the line color.
            series.fill = vec![stroke];
        }
        if let Some(stroke) = stroke {
            series.stroke = vec![stroke];
        }
        if style.filled == Some(false) {
            for color in &mut series.fill {
                color.a = 0.0;
            }
        }
        if let Some(width) = style.stroke_width {
            series.stroke_width = width;
        }
        scale_alpha(
            &mut series.fill,
            if line { stroke_alpha } else { fill_alpha },
        );
        scale_alpha(&mut series.stroke, stroke_alpha);
    }
}

fn scale_alpha(colors: &mut [Color], alpha: f64) {
    if alpha < 1.0 {
        for color in colors {
            color.a *= alpha as f32;
        }
    }
}

fn color(taken: &Map<String, Value>, key: &str) -> Result<Option<Color>, String> {
    match taken.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .and_then(parse_color)
            .map(Some)
            .ok_or_else(|| format!("mark.{key} must be a valid color")),
    }
}

fn unit_interval(taken: &Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    match taken.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| (0.0..=1.0).contains(value))
            .map(Some)
            .ok_or_else(|| format!("mark.{key} must be a number from 0 to 1")),
    }
}
