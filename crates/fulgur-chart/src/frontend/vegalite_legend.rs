//! Vega-Lite `encoding.color.legend` and `encoding.size.legend` of unit specs.
//!
//! - A chart without a color field has no color legend (Vega-Lite draws none).
//! - `legend: null` hides the color legend.
//! - `orient` moves it to a side of the chart or to a corner of the plot area, or hides it
//!   (`"none"`).
//! - `title` (a string, or `null` for no title) and the `title*` and `label*` properties
//!   style its texts. Without them it stands right of the plot under the field's title
//!   (vegalite_guides.rs describes the entries).
//! - `direction`, `columns`, `offset`, `padding` and the other lengths arrange it, and
//!   `symbolType`, `symbolSize`, `symbolStrokeWidth` and `symbolLimit` change its symbols.
//!
//! The legend is taken out of the color channel before the mark is parsed and applied to
//! the parsed chart. The size legend takes the same properties, which
//! `super::guides::LegendContext` reads. Other legend properties are rejected rather than silently ignored.
//! The legends of layered and concatenated views are merged in
//! vegalite_composed_legends.rs.

use super::guides::SymbolOverrides;
use crate::ir::{ChartSpec, LegendPos, VegaLegendOrient, VegaLegendShape, VegaLegendStyle};
use serde_json::Value;

/// Legend properties accepted on the color and size channels.
const SUPPORTED_KEYS: &[&str] = &[
    "orient",
    "title",
    "titleColor",
    "titleFontSize",
    "titleLimit",
    "titlePadding",
    "labelColor",
    "labelFontSize",
    "labelLimit",
    "labelOffset",
    "direction",
    "columns",
    "rowPadding",
    "columnPadding",
    "offset",
    "padding",
    "gradientLength",
    "gradientThickness",
    "symbolType",
    "symbolSize",
    "symbolStrokeWidth",
    "symbolLimit",
];

/// The largest length (or symbol area) a legend property takes.
const MAX_LENGTH: f64 = 10_000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct LegendProperties {
    /// `legend: null` or `orient: "none"`.
    pub(super) hidden: bool,
    /// `legend: null`, which other views sharing the legend tell apart from
    /// `orient: "none"`.
    pub(super) is_null: bool,
    pub(super) orient: Option<VegaLegendOrient>,
    /// `Some(None)` removes the title.
    pub(super) title: Option<Option<String>>,
    pub(super) style: VegaLegendStyle,
    pub(super) symbols: SymbolOverrides,
}

impl LegendProperties {
    /// Whether `orient` is `"none"`.
    pub(super) fn is_off_chart(&self) -> bool {
        self.hidden && !self.is_null
    }
}

/// The color legend of a unit spec, removed from its color channel.
#[derive(Debug, Default, PartialEq)]
pub(in crate::frontend) struct ColorLegend {
    /// Whether this module handles the spec at all.
    handled: bool,
    /// Whether the color channel names a field (and so has a legend).
    has_color_field: bool,
    properties: Option<LegendProperties>,
}

/// Take the `legend` of the color and size channels out of a unit spec. The size legend is
/// only checked here, and left to the parser on marks that draw none.
pub(in crate::frontend) fn take_color_legend(value: &mut Value) -> Result<ColorLegend, String> {
    let mut legend = ColorLegend::default();
    let Some(top) = value.as_object_mut() else {
        return Ok(legend);
    };
    let mark = super::read_mark_name(top);
    // Images have no color or size channel.
    if mark == Some("image") {
        return Ok(legend);
    }
    legend.handled = true;
    let sized = matches!(mark, Some("point" | "circle" | "square" | "trail"));
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(legend);
    };
    if let Some(size) = encoding.get_mut("size").and_then(Value::as_object_mut)
        && sized
        && size.get("field").is_some_and(|field| !field.is_null())
        && let Some(raw) = size.remove("legend")
    {
        parse_legend(&raw, "encoding.size.legend")?;
    }
    let Some(color) = encoding.get_mut("color").and_then(Value::as_object_mut) else {
        return Ok(legend);
    };
    legend.has_color_field = color.get("field").is_some_and(|field| !field.is_null());
    if let Some(raw) = color.remove("legend") {
        legend.properties = Some(parse_legend(&raw, "encoding.color.legend")?);
    }
    Ok(legend)
}

/// What a spec sets explicitly about its color legend, which wins over the defaults of
/// other layers sharing the legend.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::frontend) struct ExplicitLegend {
    /// Whether `legend` is `null`; an object keeps the legend of other layers.
    pub(super) hidden: Option<bool>,
    /// `orient: "none"`.
    pub(super) off_chart: bool,
    pub(super) title: bool,
}

impl ExplicitLegend {
    pub(super) fn hidden(self) -> bool {
        self.hidden == Some(true) || self.off_chart
    }
}

impl ColorLegend {
    pub(in crate::frontend) fn explicit(
        &self,
        context: &super::guides::LegendContext,
    ) -> ExplicitLegend {
        let Some(properties) = &self.properties else {
            return ExplicitLegend {
                hidden: context.hides_color().then_some(true),
                ..ExplicitLegend::default()
            };
        };
        ExplicitLegend {
            hidden: Some(properties.is_null),
            off_chart: properties.is_off_chart(),
            title: properties.title.is_some(),
        }
    }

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

/// The `legend` of a channel that has a legend of its own.
pub(super) fn parse_field_legend(
    raw: Option<&Value>,
    path: &str,
) -> Result<LegendProperties, String> {
    raw.map_or_else(
        || Ok(LegendProperties::default()),
        |raw| parse_legend(raw, path),
    )
}

pub(super) fn parse_legend(raw: &Value, path: &str) -> Result<LegendProperties, String> {
    let legend = match raw {
        Value::Null => {
            return Ok(LegendProperties {
                hidden: true,
                is_null: true,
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
            parsed.orient = match orient.as_str() {
                "top" => Some(VegaLegendOrient::Top),
                "bottom" => Some(VegaLegendOrient::Bottom),
                "left" => Some(VegaLegendOrient::Left),
                "right" => Some(VegaLegendOrient::Right),
                "top-left" => Some(VegaLegendOrient::TopLeft),
                "top-right" => Some(VegaLegendOrient::TopRight),
                "bottom-left" => Some(VegaLegendOrient::BottomLeft),
                "bottom-right" => Some(VegaLegendOrient::BottomRight),
                "none" => {
                    parsed.hidden = true;
                    None
                }
                other => {
                    return Err(format!(
                        "{path}.orient {} is not supported yet",
                        crate::temporal::bounded_error_fragment(other)
                    ));
                }
            };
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
    let style = &mut parsed.style;
    for (key, slot) in [
        ("titleColor", &mut style.title_color),
        ("labelColor", &mut style.label_color),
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
        ("titleFontSize", &mut style.title_font_size),
        ("labelFontSize", &mut style.label_font_size),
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
    let number = |key: &str| legend.get(key).filter(|value| !value.is_null());
    let symbols = &mut parsed.symbols;
    for (key, slot) in [
        ("titleLimit", &mut style.title_limit),
        ("titlePadding", &mut style.title_padding),
        ("labelLimit", &mut style.label_limit),
        ("labelOffset", &mut style.label_offset),
        ("rowPadding", &mut style.row_padding),
        ("columnPadding", &mut style.column_padding),
        ("offset", &mut style.offset),
        ("padding", &mut style.padding),
        ("gradientLength", &mut style.gradient_length),
        ("gradientThickness", &mut style.gradient_thickness),
        ("symbolSize", &mut symbols.size),
        ("symbolStrokeWidth", &mut symbols.stroke_width),
    ] {
        if let Some(value) = number(key) {
            let length = value.as_f64().filter(|v| (0.0..=MAX_LENGTH).contains(v));
            *slot = Some(length.ok_or_else(|| {
                format!("{path}.{key} must be a number between 0 and {MAX_LENGTH}")
            })?);
        }
    }
    for (key, slot) in [
        ("columns", &mut style.columns),
        ("symbolLimit", &mut symbols.limit),
    ] {
        if let Some(value) = number(key) {
            let count = value.as_f64().filter(|v| v.fract() == 0.0);
            let count = count.filter(|v| (0.0..=MAX_LENGTH).contains(v));
            *slot = Some(count.ok_or_else(|| {
                format!("{path}.{key} must be an integer between 0 and {MAX_LENGTH}")
            })? as usize);
        }
    }
    match legend.get("direction") {
        None | Some(Value::Null) => {}
        Some(Value::String(direction)) if direction == "horizontal" => {
            style.horizontal = Some(true);
        }
        Some(Value::String(direction)) if direction == "vertical" => {
            style.horizontal = Some(false);
        }
        Some(_) => {
            return Err(format!(
                "{path}.direction must be \"horizontal\" or \"vertical\""
            ));
        }
    }
    match legend.get("symbolType") {
        None | Some(Value::Null) => {}
        Some(Value::String(shape)) if shape == "stroke" => {
            symbols.shape = Some(VegaLegendShape::Stroke);
        }
        Some(shape) => {
            let shape = super::shape::symbol(shape, &format!("{path}.symbolType"))?;
            symbols.shape = Some(VegaLegendShape::Point(shape));
        }
    }
    Ok(parsed)
}

/// Apply the legend taken by [`take_color_legend`] to the parsed chart, and return the
/// properties it is drawn with. `context` holds Vega-Lite's default title of the field the
/// legend shows.
pub(in crate::frontend) fn apply_color_legend(
    spec: &mut ChartSpec,
    legend: ColorLegend,
    context: &super::guides::LegendContext,
) -> Result<LegendProperties, String> {
    let default_title = context.title();
    if !legend.handled {
        // Other marks draw a legend whenever they have a color field and do not hide it.
        if context.hides_color() {
            spec.legend = LegendPos::None;
            set_title(spec, None);
        } else if spec.legend != LegendPos::None
            || !spec.legend_options.vega_color_domain.is_empty()
        {
            spec.legend = LegendPos::Right;
            set_title(spec, default_title.map(str::to_owned));
        }
        return Ok(LegendProperties::default());
    }
    if !legend.has_color_field {
        // Without a color field, Vega-Lite draws no color legend.
        spec.legend = LegendPos::None;
        set_title(spec, None);
        if legend.properties.is_some() {
            return Err("encoding.color.legend needs a color field".to_string());
        }
        return Ok(LegendProperties::default());
    }
    let properties = legend.properties.unwrap_or_default();
    // `config.legend.orient` is "right".
    spec.legend = match properties.orient.unwrap_or_default() {
        _ if properties.hidden => LegendPos::None,
        VegaLegendOrient::Top => LegendPos::Top,
        VegaLegendOrient::Bottom => LegendPos::Bottom,
        VegaLegendOrient::Left | VegaLegendOrient::TopLeft | VegaLegendOrient::BottomLeft => {
            LegendPos::Left
        }
        VegaLegendOrient::Right | VegaLegendOrient::TopRight | VegaLegendOrient::BottomRight => {
            LegendPos::Right
        }
    };
    let title = properties.title.clone();
    let title = title.unwrap_or_else(|| default_title.map(str::to_owned));
    set_title(spec, title.filter(|_| !properties.hidden));
    Ok(properties)
}

fn set_title(spec: &mut ChartSpec, title: Option<String>) {
    spec.legend_options.title_display = title.is_some();
    spec.legend_title = title;
}
