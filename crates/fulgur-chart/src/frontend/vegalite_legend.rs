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
//!   `symbolType`, `symbolSize` and the other `symbol*` properties change its symbols.
//! - `values` and `tickCount` choose its entries.
//!
//! The legend is taken out of the color channel before the mark is parsed and applied to
//! the parsed chart. The size legend takes the same properties, which
//! `super::guides::LegendContext` reads. Other legend properties are rejected rather than
//! silently ignored. `config.legend` sets the defaults of both ([`take_legend_config`]).
//! The legends of layered and concatenated views are merged in
//! vegalite_composed_legends.rs.

use super::guides::{EntryOptions, LegendValue, SymbolOverrides};
use crate::ir::{
    ChartJsTitleAlign, ChartSpec, LegendPos, VegaHeaderOrient, VegaLegendOrient, VegaLegendShape,
    VegaLegendStyle,
};
use serde_json::Value;

/// Legend properties accepted on the color and size channels.
const SUPPORTED_KEYS: &[&str] = &[
    "orient",
    "title",
    "titleColor",
    "titleFontSize",
    "titleLimit",
    "titlePadding",
    "titleOrient",
    "titleAnchor",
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
    "clipHeight",
    "symbolType",
    "symbolSize",
    "symbolStrokeWidth",
    "symbolLimit",
    "symbolFillColor",
    "symbolStrokeColor",
    "symbolOpacity",
    "gradientOpacity",
    "tickCount",
    "values",
    "format",
];

/// Properties that only a legend itself takes.
const CHANNEL_KEYS: &[&str] = &["direction", "values", "format"];

/// The largest length (or symbol area) a legend property takes.
const MAX_LENGTH: f64 = 10_000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frontend) struct LegendProperties {
    /// `legend: null` or `orient: "none"`.
    pub(super) hidden: bool,
    /// `legend: null`, which other views sharing the legend tell apart from
    /// `orient: "none"`.
    pub(super) is_null: bool,
    /// The `orient: "none"` of `config.legend`, whose `hidden` is `disable`. It holds for
    /// legends that set no side, even those of a legend object.
    pub(super) defaults_off_chart: bool,
    pub(super) orient: Option<VegaLegendOrient>,
    /// `Some(None)` removes the title. An empty one draws none either, but yields to the
    /// titles of other views.
    pub(super) title: Option<Option<String>>,
    pub(super) style: VegaLegendStyle,
    pub(super) symbols: SymbolOverrides,
    pub(super) entries: EntryOptions,
    /// The label limit and offset of a color bar, which takes neither from the config.
    pub(super) bar_labels: (Option<f64>, Option<f64>),
}

impl LegendProperties {
    /// Take the look and the side that are not set from `config.legend`. Its `disable` and
    /// title are up to the callers, since the config yields to a `legend: {}` and to the
    /// title of the field.
    pub(super) fn or_config(self, config: &Self) -> Self {
        Self {
            bar_labels: (self.style.label_limit, self.style.label_offset),
            hidden: self.hidden || (config.defaults_off_chart && self.orient.is_none()),
            is_null: self.is_null,
            defaults_off_chart: false,
            title: self.title,
            orient: self.orient.or(config.orient),
            style: self.style.or(config.style.clone()),
            symbols: self.symbols.or(config.symbols.clone()),
            entries: self.entries.or(config.entries.clone()),
        }
    }

    /// The style of a color bar: `config.legend.labelLimit` and `labelOffset` are only for
    /// legends of symbols.
    pub(super) fn bar_style(&self) -> VegaLegendStyle {
        let (label_limit, label_offset) = self.bar_labels;
        VegaLegendStyle {
            label_limit,
            label_offset,
            ..self.style.clone()
        }
    }

    /// Whether `config.legend.title` is `null`, which removes the titles that come from
    /// field names.
    pub(super) fn removes_titles(&self) -> bool {
        self.title == Some(None)
    }
}

/// Take `config.legend` out of a spec. Lenient parsing ignores what is not supported there,
/// as themes set many properties at once.
pub(in crate::frontend) fn take_legend_config(
    value: &mut Value,
    strict: bool,
) -> Result<LegendProperties, String> {
    let Some(Value::Object(config)) = value.get_mut("config") else {
        return Ok(LegendProperties::default());
    };
    let raw = config.remove("legend");
    if config.is_empty()
        && let Some(top) = value.as_object_mut()
    {
        top.remove("config");
    }
    let Some(raw) = raw else {
        return Ok(LegendProperties::default());
    };
    let mut legend = match raw {
        Value::Null => return Ok(LegendProperties::default()),
        Value::Object(legend) => legend,
        _ => return Err("config.legend must be an object".to_string()),
    };
    if !strict {
        let is_usable = |key: &str, value: &Value| {
            parse_legend(&serde_json::json!({ key: value }), "config.legend").is_ok()
        };
        legend.retain(|key, value| match key.as_str() {
            "title" => value.is_null(),
            "disable" => matches!(value, Value::Null | Value::Bool(_)),
            "gradientDirection" => is_usable("direction", value),
            key => {
                SUPPORTED_KEYS.contains(&key)
                    && !CHANNEL_KEYS.contains(&key)
                    && is_usable(key, value)
            }
        });
    }
    if let Some(key) = CHANNEL_KEYS.iter().find(|key| legend.contains_key(**key)) {
        return Err(format!("config.legend.{key} is not a config property"));
    }
    if legend.get("title").is_some_and(|title| !title.is_null()) {
        return Err("config.legend.title must be null".to_string());
    }
    let disabled = match legend.remove("disable") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(disabled)) => disabled,
        Some(_) => return Err("config.legend.disable must be a boolean".to_string()),
    };
    // Vega-Lite reads `gradientDirection` for legends of symbols too.
    if let Some(direction) = legend.remove("gradientDirection") {
        legend.insert("direction".to_string(), direction);
    }
    let mut parsed = parse_legend(&Value::Object(legend), "config.legend").map_err(|error| {
        error.replace("config.legend.direction", "config.legend.gradientDirection")
    })?;
    parsed.defaults_off_chart = parsed.is_off_chart();
    parsed.hidden = disabled;
    Ok(parsed)
}

/// Reject `legend.values` that cannot name values of their scale (the labels of dates and
/// bins, and texts among numbers) and a `legend.format` of dates and bins.
pub(in crate::frontend) fn check_legend_values(value: &Value) -> Result<(), String> {
    // The composition parser reports views nested deeper than it allows.
    const MAX_DEPTH: usize = 64;
    let mut views = vec![(value, 0)];
    while let Some((view, depth)) = views.pop() {
        let channels = view.get("encoding").and_then(Value::as_object);
        for (name, channel) in channels.into_iter().flatten() {
            let Some(legend) = channel.get("legend") else {
                continue;
            };
            let values = legend.get("values").and_then(Value::as_array);
            let member = match values {
                Some(_) => "values",
                None if legend.get("format").is_some_and(Value::is_string) => "format",
                None => continue,
            };
            let on = |key: &str| {
                channel
                    .get(key)
                    .is_some_and(|part| !matches!(part, Value::Null | Value::Bool(false)))
            };
            let kind = channel.get("type").and_then(Value::as_str);
            if on("timeUnit") || on("bin") || kind == Some("temporal") {
                return Err(format!(
                    "encoding.{}.legend.{member} is not supported yet on dates and bins",
                    crate::temporal::bounded_error_fragment(name)
                ));
            }
            if (name == "size" || kind == Some("quantitative"))
                && values.into_iter().flatten().any(|value| !value.is_number())
            {
                return Err(format!(
                    "encoding.{}.legend.values must be numbers",
                    crate::temporal::bounded_error_fragment(name)
                ));
            }
        }
        if depth < MAX_DEPTH {
            views.extend(
                ["layer", "hconcat", "vconcat", "concat"]
                    .into_iter()
                    .filter_map(|key| view.get(key)?.as_array())
                    .flatten()
                    .map(|child| (child, depth + 1)),
            );
        }
    }
    Ok(())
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
    let symbols = matches!(mark, Some("point" | "circle" | "square"));
    let sized = symbols || mark == Some("trail");
    let Some(Value::Object(encoding)) = top.get_mut("encoding") else {
        return Ok(legend);
    };
    for (channel, path) in [
        ("size", "encoding.size.legend"),
        ("strokeWidth", "encoding.strokeWidth.legend"),
        ("opacity", "encoding.opacity.legend"),
    ] {
        if let Some(definition) = encoding.get_mut(channel).and_then(Value::as_object_mut)
            && (symbols || (channel == "size" && sized))
            && ["field", "aggregate"]
                .iter()
                .any(|key| definition.get(*key).is_some_and(|field| !field.is_null()))
            && let Some(raw) = definition.remove("legend")
        {
            parse_legend(&raw, path)?;
        }
    }
    let Some(color) = encoding.get_mut("color").and_then(Value::as_object_mut) else {
        return Ok(legend);
    };
    legend.has_color_field = color.get("field").is_some_and(|field| !field.is_null())
        // A count needs no field.
        || color.get("aggregate").is_some_and(|op| op == "count");
    // `LegendContext` has read it.
    if let Some(title) = color.remove("title")
        && !matches!(title, Value::Null | Value::String(_))
    {
        return Err(format!(
            "encoding.color.title must be a string, got {}",
            super::json_value_type(&title)
        ));
    }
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
    config: &LegendProperties,
) -> Result<LegendProperties, String> {
    raw.map_or_else(
        || {
            Ok(LegendProperties {
                hidden: config.hidden,
                ..LegendProperties::default()
            })
        },
        |raw| parse_legend(raw, path),
    )
    .map(|legend| legend.or_config(config))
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
            parsed.title = Some(Some(text.clone()));
        }
        Some(_) => return Err(format!("{path}.title must be a string or null")),
    }
    let style = &mut parsed.style;
    let symbols = &mut parsed.symbols;
    let entries = &mut parsed.entries;
    for (key, slot) in [
        ("titleColor", &mut style.title_color),
        ("labelColor", &mut style.label_color),
        ("symbolFillColor", &mut symbols.fill_color),
        ("symbolStrokeColor", &mut symbols.stroke_color),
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
    for (key, slot) in [
        ("symbolOpacity", &mut symbols.opacity),
        ("gradientOpacity", &mut entries.gradient_opacity),
    ] {
        if let Some(value) = number(key) {
            let opacity = value.as_f64().filter(|v| (0.0..=1.0).contains(v));
            *slot = Some(opacity.ok_or_else(|| format!("{path}.{key} must be between 0 and 1"))?);
        }
    }
    for (key, slot) in [
        ("tickCount", &mut entries.tick_count),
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
        ("clipHeight", &mut style.clip_height),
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
    match legend.get("values") {
        None | Some(Value::Null) => {}
        Some(Value::Array(values)) => {
            let value = |value: &Value| match value {
                Value::Number(number) => number.as_f64().map(|value| LegendValue::Number {
                    number: value,
                    category: super::number_category(number),
                }),
                Value::String(text) => Some(LegendValue::Text(text.clone())),
                Value::Bool(flag) => Some(LegendValue::Text(flag.to_string())),
                _ => None,
            };
            let values: Option<Vec<_>> = values.iter().map(value).collect();
            entries.values =
                Some(values.ok_or_else(|| {
                    format!("{path}.values must hold strings, numbers or booleans")
                })?);
        }
        Some(_) => return Err(format!("{path}.values must be an array")),
    }
    match number("format") {
        None => {}
        Some(Value::String(format)) => {
            let format = crate::d3format::NumberFormat::parse(format)
                .map_err(|error| format!("{path}.format: {error}"))?;
            entries.format = Some(format);
        }
        Some(_) => return Err(format!("{path}.format must be a string")),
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
    match number("titleOrient") {
        None => {}
        Some(orient) => {
            style.title_orient = Some(match orient.as_str() {
                Some("top") => VegaHeaderOrient::Top,
                Some("bottom") => VegaHeaderOrient::Bottom,
                Some("left") => VegaHeaderOrient::Left,
                Some("right") => VegaHeaderOrient::Right,
                _ => {
                    return Err(format!(
                        "{path}.titleOrient must be top, bottom, left or right"
                    ));
                }
            });
        }
    }
    match number("titleAnchor") {
        None => {}
        Some(anchor) => {
            style.title_anchor = Some(match anchor.as_str() {
                Some("start") => ChartJsTitleAlign::Start,
                Some("middle") => ChartJsTitleAlign::Center,
                Some("end") => ChartJsTitleAlign::End,
                _ => return Err(format!("{path}.titleAnchor must be start, middle or end")),
            });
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
    if context.color_range().is_unscaled() {
        // There is no scale to describe, but other views may share what the legend sets.
        spec.legend = LegendPos::None;
        set_title(spec, None);
        return Ok(legend.properties.unwrap_or_default());
    }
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
    // An explicit legend shows even when the config disables legends.
    let config = context.config();
    let mut properties = legend.properties.unwrap_or_else(|| LegendProperties {
        hidden: config.hidden,
        ..LegendProperties::default()
    });
    // `check_legend_values` does not know the types that are inferred from the data.
    if spec.legend_options.vega_color_ramp.is_some() && properties.entries.has_text() {
        return Err("encoding.color.legend.values must be numbers".to_string());
    }
    properties = properties.or_config(config);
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
    let title = title.filter(|title| !title.is_empty());
    spec.legend_options.title_display = title.is_some();
    spec.legend_title = title;
}
