//! Vega-Lite `encoding.color.legend` on unit bar, line, area, trail, point, circle and
//! square marks.
//!
//! - A chart without a color field has no color legend (Vega-Lite draws none).
//! - `legend: null` hides the color legend.
//! - `orient` (`"top"`, `"bottom"`, `"left"`, `"right"` or `"none"`) moves it.
//! - `title` (a string, or `null` for no title), `titleColor`, `titleFontSize`,
//!   `labelColor` and `labelFontSize` style it.
//!
//! The legend is taken out of the color channel before the mark is parsed and applied to
//! the parsed chart. Other legend properties and color legends in composed views are
//! rejected rather than silently ignored.

use crate::ir::{ChartSpec, Color, LegendPos};
use serde_json::Value;

/// Marks whose color legend this module handles. Other marks parse (or reject) their
/// own legends.
const LEGEND_MARKS: &[&str] = &[
    "bar", "line", "area", "trail", "point", "circle", "square", "arc",
];

/// Legend properties accepted on the color channel.
const SUPPORTED_KEYS: &[&str] = &[
    "orient",
    "title",
    "titleColor",
    "titleFontSize",
    "labelColor",
    "labelFontSize",
];

#[derive(Clone, Debug, Default, PartialEq)]
struct LegendProperties {
    /// `Some(LegendPos::None)` hides the legend (`legend: null` or `orient: "none"`).
    orient: Option<LegendPos>,
    /// `Some(None)` removes the title.
    title: Option<Option<String>>,
    title_color: Option<Color>,
    title_font_size: Option<f64>,
    label_color: Option<Color>,
    label_font_size: Option<f64>,
}

/// The color legend of a unit spec, removed from its color channel.
#[derive(Debug, Default)]
pub(super) struct ColorLegend {
    /// Whether this module handles the spec at all.
    handled: bool,
    /// Whether the color channel names a field (and so has a legend).
    has_color_field: bool,
    properties: Option<LegendProperties>,
}

/// Take `encoding.color.legend` out of a unit spec whose mark this module handles.
/// Specs with other marks, or ranged (x2 / y2) specs, are left alone.
pub(super) fn take_color_legend(value: &mut Value) -> Result<ColorLegend, String> {
    let mut legend = ColorLegend::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(legend);
    };
    if !super::read_mark_name(top).is_some_and(|mark| LEGEND_MARKS.contains(&mark)) {
        return Ok(legend);
    }
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        legend.handled = true;
        return Ok(legend);
    };
    // A null secondary channel means the same as an omitted one.
    if ["x2", "y2"]
        .iter()
        .any(|channel| encoding.get(*channel).is_some_and(|value| !value.is_null()))
    {
        return Ok(legend);
    }
    legend.handled = true;
    let Some(color) = encoding.get_mut("color").and_then(Value::as_object_mut) else {
        return Ok(legend);
    };
    legend.has_color_field = color.get("field").is_some_and(|field| !field.is_null());
    if let Some(raw) = color.remove("legend") {
        // Vega-Lite draws a gradient legend for a quantitative color field; that is not
        // drawn yet, so only hiding it is taken.
        if !raw.is_null() && color.get("type").and_then(Value::as_str) == Some("quantitative") {
            return Err(
                "encoding.color.legend on a quantitative color field (a gradient legend) is not supported yet"
                    .to_string(),
            );
        }
        legend.properties = Some(parse_legend(&raw, "encoding.color.legend")?);
    }
    Ok(legend)
}

impl ColorLegend {
    /// A channel moved into a synthesized color split (`strokeDash` without a color
    /// field) owns the color legend: take its `legend` as the color legend's.
    pub(super) fn adopt_field_legend(
        &mut self,
        raw: Option<&Value>,
        path: &str,
    ) -> Result<(), String> {
        if !self.handled {
            return Ok(());
        }
        self.has_color_field = true;
        self.properties = raw.map(|raw| parse_legend(raw, path)).transpose()?;
        Ok(())
    }
}

impl ColorLegend {
    /// A channel on the color field shares the color legend: take its `legend` when the
    /// color channel has none. Both at once is rejected rather than merged property by
    /// property.
    pub(super) fn merge_field_legend(&mut self, raw: &Value, path: &str) -> Result<(), String> {
        if !self.handled {
            return Ok(());
        }
        if self.properties.is_some() {
            return Err(format!(
                "{path} together with encoding.color.legend on the same field is not supported yet"
            ));
        }
        self.properties = Some(parse_legend(raw, path)?);
        Ok(())
    }
}

fn parse_legend(raw: &Value, path: &str) -> Result<LegendProperties, String> {
    let legend = match raw {
        Value::Null => {
            return Ok(LegendProperties {
                orient: Some(LegendPos::None),
                ..LegendProperties::default()
            });
        }
        Value::Object(legend) => legend,
        _ => return Err(format!("{path} must be an object or null")),
    };
    for key in legend.keys() {
        if !SUPPORTED_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "{path}.{} is not supported yet",
                crate::temporal::bounded_error_fragment(key)
            ));
        }
    }
    let mut parsed = LegendProperties::default();
    match legend.get("orient") {
        None | Some(Value::Null) => {}
        Some(Value::String(orient)) => {
            parsed.orient = Some(match orient.as_str() {
                "top" => LegendPos::Top,
                "bottom" => LegendPos::Bottom,
                "left" => LegendPos::Left,
                "right" => LegendPos::Right,
                "none" => LegendPos::None,
                other => {
                    return Err(format!(
                        "{path}.orient {} is not supported yet",
                        crate::temporal::bounded_error_fragment(other)
                    ));
                }
            });
        }
        Some(_) => return Err(format!("{path}.orient must be a string")),
    }
    match legend.get("title") {
        None => {}
        Some(Value::Null) => parsed.title = Some(None),
        Some(Value::String(text)) => {
            parsed.title = Some((!text.is_empty()).then(|| text.clone()));
        }
        Some(_) => return Err(format!("{path}.title must be a string or null")),
    }
    for (key, slot) in [
        ("titleColor", &mut parsed.title_color),
        ("labelColor", &mut parsed.label_color),
    ] {
        match legend.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::String(color)) => {
                *slot = Some(crate::color::parse_color(color).ok_or_else(|| {
                    format!(
                        "{path}.{key} {} is not a color",
                        crate::temporal::bounded_error_fragment(color)
                    )
                })?);
            }
            Some(_) => return Err(format!("{path}.{key} must be a string")),
        }
    }
    for (key, slot) in [
        ("titleFontSize", &mut parsed.title_font_size),
        ("labelFontSize", &mut parsed.label_font_size),
    ] {
        match legend.get(key) {
            None | Some(Value::Null) => {}
            Some(value) => {
                *slot = Some(
                    value
                        .as_f64()
                        .filter(|size| size.is_finite() && *size > 0.0)
                        .ok_or_else(|| format!("{path}.{key} must be a positive number"))?,
                );
            }
        }
    }
    Ok(parsed)
}

/// Apply the legend taken by [`take_color_legend`] to the parsed chart.
pub(super) fn apply_color_legend(spec: &mut ChartSpec, legend: ColorLegend) -> Result<(), String> {
    if !legend.handled {
        return Ok(());
    }
    let size_legend = spec.vega_size_legend.is_some();
    if !legend.has_color_field {
        // Without a color field, Vega-Lite draws no color legend. A size legend shares
        // the legend band, so keep its position and drop the series names instead.
        if size_legend {
            for series in &mut spec.series {
                series.name.clear();
            }
        } else {
            spec.legend = LegendPos::None;
        }
        spec.legend_title = None;
        spec.legend_options.title_display = false;
        if legend.properties.is_some() {
            return Err("encoding.color.legend needs a color field".to_string());
        }
        return Ok(());
    }
    let Some(properties) = legend.properties else {
        return Ok(());
    };
    if properties.orient == Some(LegendPos::None) && size_legend {
        // Hide only the color entries; the size legend keeps its band.
        for series in &mut spec.series {
            series.name.clear();
        }
        spec.legend_title = None;
        spec.legend_options.title_display = false;
        return Ok(());
    }
    if let Some(orient) = properties.orient {
        // The size legend is only drawn above or below the plot, next to the color
        // legend; it cannot follow the color legend elsewhere yet.
        if size_legend && !matches!(orient, LegendPos::Top | LegendPos::Bottom) {
            return Err(
                "encoding.color.legend can only be placed at the top or bottom alongside a size legend yet"
                    .to_string(),
            );
        }
        spec.legend = orient;
    }
    match properties.title {
        Some(None) => {
            spec.legend_title = None;
            spec.legend_options.title_display = false;
        }
        Some(Some(text)) => {
            spec.legend_title = Some(text);
            spec.legend_options.title_display = true;
        }
        None => {
            // Keep a title the mark already shows (temporal lines) wherever the legend
            // moves.
            if spec.legend_title.is_some() {
                spec.legend_options.title_display = true;
            }
        }
    }
    let options = &mut spec.legend_options;
    if properties.title_color.is_some() {
        options.title_color = properties.title_color;
    }
    if properties.title_font_size.is_some() {
        options.title_font_size = properties.title_font_size;
    }
    if properties.label_color.is_some() {
        options.labels_color = properties.label_color;
    }
    if properties.label_font_size.is_some() {
        options.labels_font_size = properties.label_font_size;
    }
    Ok(())
}

/// Composed views do not apply color legends yet: `expand_node` (vegalite_composition.rs)
/// calls this on every leaf after the parent encodings are inherited, so an inherited
/// fill / stroke value can drop the color (and its legend) before the check.
///
/// Reject `encoding.color.legend` on one unit of a layered or concatenated view, unless an
/// explicit fill / stroke value drops that color encoding (vegalite_mark.rs).
pub(in crate::frontend) fn reject_leaf_color_legend(value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let Some(mark) = super::read_mark_name(object) else {
        return Ok(());
    };
    if LEGEND_MARKS.contains(&mark)
        && !super::mark::color_is_overridden(value)
        && let Some(Value::Object(encoding)) = object.get("encoding")
        && encoding
            .get("color")
            .is_some_and(|color| color.get("legend").is_some())
    {
        return Err(
            "encoding.color.legend is not supported in layered or concatenated views yet"
                .to_string(),
        );
    }
    Ok(())
}
