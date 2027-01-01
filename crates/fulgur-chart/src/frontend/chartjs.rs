//! chart.js v4 spec のデータ専用・静的サブセットを IR へ変換する。

use super::chartjs_elements;
use super::chartjs_matrix;
use super::chartjs_parsing;
#[path = "chartjs_annotation.rs"]
mod annotation;
#[path = "chartjs_financial.rs"]
mod financial;
use crate::color::parse_color;
use crate::ir::*;
use crate::schema::chartjs::{
    BarThickness as SchemaBarThickness, BorderRadius as SchemaBorderRadius,
    BorderSkipped as SchemaBorderSkipped, BorderSkippedEdge, CubicMode,
    DatasetPointStyle as SchemaPointStyle, RadialAngleLinesOptions, RadialGridOptions,
    RadialPointLabelsOptions, RadialTicksOptions, SankeyParsing as SchemaSankeyParsing,
    SankeyParsingSpec as SchemaSankeyParsingSpec, SchemaArcBorderRadius,
};
use crate::schema::common::{
    AxisBorderOptions, AxisGraceOption, AxisOptions, AxisTitleAlign as SchemaAxisTitleAlign,
    AxisTitleOptions, GridLineOptions, IsoWeekday, LegendPointStyle as SchemaLegendPointStyle,
    NumberFormatNotation, NumberFormatOptions, ScaleBound, ScaleTicksOptions, TickAlignSpec,
    TickCrossAlignSpec, TimeDisplayFormats, TimeTickSourceSpec, TimeUnitOption as SchemaTimeUnit,
};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// top-level `width`/`height` 省略時の既定キャンバスサイズ(px)。
/// wordCloud のみ専用既定(500x300)を使うため、ここには含めない。
const DEFAULT_CHART_WIDTH: f64 = 800.0;
const DEFAULT_CHART_HEIGHT: f64 = 450.0;

/// Deserialize a field that may be explicitly `null`, treating `null` (and a missing
/// field via `#[serde(default)]`) as `T::default()`. Keeps parser tolerance aligned with
/// schemas that render optional fields as nullable.
fn null_or_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Deserialize)]
struct RawSpec {
    #[serde(rename = "type")]
    chart_type: String,
    data: RawData,
    #[serde(default)]
    options: RawOptions,
    // fulgur 拡張: トップレベル width/height(px)。省略時は既定 800x450。
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
}

#[derive(Deserialize, Default)]
struct RawOptions {
    #[serde(rename = "indexAxis")]
    index_axis: Option<String>,
    /// Pie-only; retain raw JSON until the chart type is known so other kinds stay tolerant.
    #[serde(default)]
    cutout: Option<serde_json::Value>,
    /// Pie-only degrees; retain raw JSON until the chart type is known so other kinds stay tolerant.
    #[serde(default)]
    rotation: Option<serde_json::Value>,
    /// Pie-only degrees; retain raw JSON until the chart type is known so other kinds stay tolerant.
    #[serde(default)]
    circumference: Option<serde_json::Value>,
    // Accept an explicit `options.plugins: null` as the default (schemas render it nullable).
    #[serde(default, deserialize_with = "null_or_default")]
    plugins: RawPlugins,
    #[serde(default)]
    theme: Option<RawTheme>,
    /// Chart.js `options.color`: the legend labels and legend title fall back to it.
    /// A value other than a string draws nothing and is ignored.
    #[serde(default)]
    color: Option<serde_json::Value>,
    /// Chart.js `options.layout`, read with Chart.js's loose number rules.
    #[serde(default)]
    layout: Option<serde_json::Value>,
    /// Chart.js `options.elements`, kept raw: the annotation plugin reads
    /// `elements.<type>Annotation` between an annotation's own options and its defaults.
    #[serde(default)]
    elements: Option<serde_json::Value>,
    // scales.<index 軸>.stacked → placement_stacked(配置)、<値軸>.stacked → value_stacked(値域・累積)。
    // 型付きにすることで、schema 側 `AxisOptions` / `AxisTitleOptions` /
    // `GridLineOptions` / `AxisBorderOptions` の `deny_unknown_fields` が sub-object
    // レベルのタイポ(例: `title.txt` / `border.colorr`)を deserialize 段で拒否する。
    #[serde(default)]
    scales: Option<RawScales>,
}

/// `options.parsing` is Sankey-only in this static subset, so keep it out of shared `RawOptions`.
#[derive(Deserialize, Default)]
struct RawSankeyOptions {
    #[serde(default)]
    parsing: Option<SchemaSankeyParsingSpec>,
    // `options.plugins: null` is accepted as the default, as in other chart options.
    #[serde(default, deserialize_with = "null_or_default")]
    plugins: RawPlugins,
    #[serde(default)]
    theme: Option<RawTheme>,
}

/// `options.scales` の受け皿。x/y の直交 2 軸と r の動径軸を typed に扱う。
/// `deny_unknown_fields` は付けない: 非 strict モードでは `scales.x1`/`y1`(multi-axis)
/// を silently 無視する必要がある(Chart.js 互換)。
/// strict モードでの未知キー拒否は上流の `check_unknown_keys` が担当する。
#[derive(Default)]
struct RawScales {
    x: Option<AxisOptions>,
    y: Option<AxisOptions>,
    /// Every scale id in the order the spec declares them. Chart.js places the axes of one
    /// side in this order, from the plot outwards.
    order: Vec<String>,
    /// Scales other than `x`, `y` and `r` (such as a second value axis `y1`), kept as JSON
    /// until the chart kind and dataset references say which axis each one is.
    others: HashMap<String, serde_json::Value>,
    /// radar / polarArea の動径軸。
    ///
    /// ここで `RawRadialAxis` に型付けしてしまうと、chart kind が確定する前に検証が走る。
    /// その結果、非 radial チャートに紛れ込んだ無関係な `scales.r` (例 bar + `"r": 5`) が
    /// 非 strict モードでも deserialize エラーになってしまう —— main では未知キーとして
    /// silently 無視されていた挙動の後退。kind が分かるまで生の JSON 値のまま保持する。
    r: Option<serde_json::Value>,
}

impl<'de> Deserialize<'de> for RawScales {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        use serde::de::Error as _;
        // `serde_json` keeps object keys in input order (`preserve_order`).
        let map = serde_json::Map::<String, serde_json::Value>::deserialize(deserializer)?;
        let mut scales = RawScales::default();
        for (id, value) in map {
            // A null scale is the same as an absent one, so it takes no place in the order.
            if !value.is_null() {
                scales.order.push(id.clone());
            }
            match id.as_str() {
                "x" => {
                    scales.x =
                        Option::<AxisOptions>::deserialize(value).map_err(D::Error::custom)?
                }
                "y" => {
                    scales.y =
                        Option::<AxisOptions>::deserialize(value).map_err(D::Error::custom)?
                }
                "r" => scales.r = (!value.is_null()).then_some(value),
                _ => {
                    scales.others.insert(id, value);
                }
            }
        }
        Ok(scales)
    }
}

/// `options.scales.r`(radar / polarArea の動径軸)のドメイン指定。
/// `deny_unknown_fields` は付けない: 非 strict では未知キーを silently 無視する(Chart.js
/// 互換)。読めない値はキー単位で捨てる(`lenient_radial_axis`)。strict は `check_unknown_keys`
/// が担当。
/// 全フィールドが `Option` なので、どのキーも明示されなかった場合を呼び出し側で判別できる。
#[derive(Deserialize, Default)]
struct RawRadialAxis {
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    max: Option<f64>,
    #[serde(rename = "suggestedMin", default)]
    suggested_min: Option<f64>,
    #[serde(rename = "suggestedMax", default)]
    suggested_max: Option<f64>,
    #[serde(rename = "beginAtZero", default)]
    begin_at_zero: Option<bool>,
    /// A `grace` of the wrong type is dropped alone (strict mode reports it from the raw
    /// JSON), so the axis keeps its other keys.
    #[serde(
        default,
        deserialize_with = "crate::schema::common::deserialize_lenient_grace"
    )]
    grace: Option<AxisGraceOption>,
    #[serde(default)]
    display: Option<bool>,
    #[serde(default)]
    reverse: Option<bool>,
    #[serde(rename = "startAngle", default)]
    start_angle: Option<f64>,
    #[serde(rename = "angleLines", default)]
    angle_lines: Option<RadialAngleLinesOptions>,
    #[serde(default)]
    grid: Option<RadialGridOptions>,
    #[serde(rename = "pointLabels", default)]
    point_labels: Option<RadialPointLabelsOptions>,
    #[serde(default)]
    ticks: Option<RadialTicksOptions>,
}

/// `options.theme`: 視覚トークンの上書き。各フィールドは任意。
#[derive(Deserialize)]
struct RawTheme {
    #[serde(default)]
    palette: Option<Vec<String>>,
    #[serde(rename = "gridColor", default)]
    grid_color: Option<String>,
    #[serde(rename = "textColor", default)]
    text_color: Option<String>,
    #[serde(rename = "backgroundColor", default)]
    background_color: Option<String>,
    #[serde(rename = "fontSize", default)]
    font_size: Option<f64>,
}

/// `options.plugins`. Chart.js reads `false` for a plugin as "off" and `true` as its
/// default options (`getOpts`), so those read here as the equivalent objects.
#[derive(Deserialize, Default)]
struct RawPlugins {
    #[serde(default, deserialize_with = "plugin_switch")]
    title: Option<RawTitle>,
    #[serde(default, deserialize_with = "plugin_switch")]
    subtitle: Option<RawTitle>,
    #[serde(default, deserialize_with = "plugin_switch")]
    legend: Option<RawLegend>,
    datalabels: Option<serde_json::Value>,
    outlabels: Option<RawOutlabels>,
    #[serde(default, deserialize_with = "plugin_switch")]
    decimation: Option<RawDecimation>,
    annotation: Option<serde_json::Value>,
}

/// The options a plugin set to `false` stands for.
trait PluginOff {
    fn off() -> serde_json::Value;
}

impl PluginOff for RawTitle {
    fn off() -> serde_json::Value {
        serde_json::json!({ "display": false })
    }
}

impl PluginOff for RawLegend {
    fn off() -> serde_json::Value {
        serde_json::json!({ "display": false })
    }
}

impl PluginOff for RawDecimation {
    fn off() -> serde_json::Value {
        serde_json::json!({ "enabled": false })
    }
}

/// Reads a plugin's options, where `false` turns the plugin off and `true` keeps its
/// defaults.
fn plugin_switch<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: de::DeserializeOwned + PluginOff,
{
    use serde::de::Error;
    let value = match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Null => return Ok(None),
        serde_json::Value::Bool(false) => T::off(),
        serde_json::Value::Bool(true) => serde_json::Value::Object(serde_json::Map::new()),
        value => value,
    };
    serde_json::from_value(value)
        .map(Some)
        .map_err(D::Error::custom)
}

#[derive(Deserialize)]
struct RawDecimation {
    enabled: Option<bool>,
    algorithm: Option<String>,
    samples: Option<f64>,
    threshold: Option<f64>,
}

#[derive(Deserialize)]
struct RawOutlabels {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(rename = "backgroundColor", default)]
    background_color: Option<String>,
    #[serde(default)]
    stretch: Option<f64>,
}

#[derive(Deserialize, Default)]
struct RawTitle {
    #[serde(default)]
    display: bool,
    #[serde(default)]
    text: Option<serde_json::Value>,
    #[serde(default)]
    align: Option<String>,
    #[serde(default)]
    position: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    font: Option<RawTitleFont>,
    #[serde(default)]
    padding: Option<serde_json::Value>,
    #[serde(rename = "fullSize", default)]
    full_size: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawTitleFont {
    size: Option<f64>,
    family: Option<String>,
    weight: Option<serde_json::Value>,
    style: Option<String>,
    line_height: Option<serde_json::Value>,
}

fn resolve_chartjs_title(
    raw: Option<&RawTitle>,
    is_subtitle: bool,
    theme: &Theme,
) -> Result<Option<ChartJsTitle>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };

    let plugin_name = if is_subtitle { "subtitle" } else { "title" };
    let text = match raw.text.as_ref() {
        Some(serde_json::Value::String(text)) => vec![text.clone()],
        Some(serde_json::Value::Array(lines)) => lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                line.as_str().map(str::to_owned).ok_or_else(|| {
                    format!("options.plugins.{plugin_name}.text[{index}] must be a string")
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => {
            return Err(format!(
                "options.plugins.{plugin_name}.text must be a string or an array of strings"
            ));
        }
        None if raw.display => vec![String::new()],
        None => Vec::new(),
    };

    let align = match raw.align.as_deref() {
        None | Some("center") => ChartJsTitleAlign::Center,
        Some("start") => ChartJsTitleAlign::Start,
        Some("end") => ChartJsTitleAlign::End,
        Some(_) => {
            return Err(format!(
                "options.plugins.{plugin_name}.align must be start, center, or end"
            ));
        }
    };
    let position = match raw.position.as_deref() {
        None | Some("top") => ChartJsTitlePosition::Top,
        Some("left") => ChartJsTitlePosition::Left,
        Some("bottom") => ChartJsTitlePosition::Bottom,
        Some("right") => ChartJsTitlePosition::Right,
        Some(_) => {
            return Err(format!(
                "options.plugins.{plugin_name}.position must be top, left, bottom, or right"
            ));
        }
    };

    let max_metric = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let configured_size = raw.font.as_ref().and_then(|font| font.size);
    let font_size = configured_size.unwrap_or(theme.font_size);
    if !font_size.is_finite() || font_size <= 0.0 {
        return Err(format!(
            "options.plugins.{plugin_name}.font.size must be finite and positive"
        ));
    }
    let font_size = font_size.min(max_metric);

    let line_height = resolve_title_line_height(
        raw.font.as_ref().and_then(|font| font.line_height.as_ref()),
        font_size,
    );
    let padding = resolve_title_padding(raw.padding.as_ref(), is_subtitle, plugin_name)?;
    let font_weight = raw
        .font
        .as_ref()
        .and_then(|font| font.weight.as_ref())
        .map(|weight| match weight {
            serde_json::Value::String(weight) => Ok(weight.clone()),
            serde_json::Value::Number(weight) => Ok(weight.to_string()),
            serde_json::Value::Null => Ok(if is_subtitle { "normal" } else { "bold" }.into()),
            _ => Err(format!(
                "options.plugins.{plugin_name}.font.weight must be a string or number"
            )),
        })
        .transpose()?
        .unwrap_or_else(|| if is_subtitle { "normal" } else { "bold" }.into());

    Ok(Some(ChartJsTitle {
        display: raw.display,
        text,
        align,
        position,
        color: raw
            .color
            .as_deref()
            .and_then(parse_color)
            .unwrap_or(theme.text_color),
        font_size,
        font_family: raw.font.as_ref().and_then(|font| font.family.clone()),
        font_weight: Some(font_weight),
        font_style: Some(
            raw.font
                .as_ref()
                .and_then(|font| font.style.as_deref())
                .unwrap_or("normal")
                .to_owned(),
        ),
        line_height,
        padding,
        full_size: raw.full_size.unwrap_or(true),
        along_view: true,
    }))
}

fn resolve_title_line_height(raw: Option<&serde_json::Value>, font_size: f64) -> f64 {
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let fallback = (font_size * 1.2).min(maximum);
    let resolved = raw.and_then(|value| match value {
        serde_json::Value::Number(value) => value.as_f64().map(|multiplier| multiplier * font_size),
        serde_json::Value::String(value) => {
            let value = value.trim();
            if value == "normal" {
                Some(font_size * 1.2)
            } else if let Some(px) = value.strip_suffix("px") {
                px.trim().parse::<f64>().ok()
            } else if let Some(em) = value.strip_suffix("em") {
                em.trim()
                    .parse::<f64>()
                    .ok()
                    .map(|multiplier| multiplier * font_size)
            } else if let Some(percent) = value.strip_suffix('%') {
                percent
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .map(|percent| percent / 100.0 * font_size)
            } else {
                value
                    .parse::<f64>()
                    .ok()
                    .map(|multiplier| multiplier * font_size)
            }
        }
        _ => None,
    });

    resolved
        .filter(|height| height.is_finite() && *height > 0.0)
        .unwrap_or(fallback)
        .min(maximum)
}

fn resolve_title_padding(
    raw: Option<&serde_json::Value>,
    is_subtitle: bool,
    plugin_name: &str,
) -> Result<ChartJsTitlePadding, String> {
    let default = if is_subtitle { 0.0 } else { 10.0 };
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let Some(raw) = raw else {
        return Ok(ChartJsTitlePadding {
            top: default,
            bottom: default,
        });
    };

    let nonnegative = |value: &serde_json::Value, path: &str| -> Result<f64, String> {
        let value = value.as_f64().ok_or_else(|| {
            format!("options.plugins.{plugin_name}.{path} must be a non-negative finite number")
        })?;
        if !value.is_finite() || value < 0.0 {
            return Err(format!(
                "options.plugins.{plugin_name}.{path} must be a non-negative finite number"
            ));
        }
        Ok(value.min(maximum))
    };

    match raw {
        serde_json::Value::Number(_) => {
            let value = nonnegative(raw, "padding")?;
            Ok(ChartJsTitlePadding {
                top: value,
                bottom: value,
            })
        }
        serde_json::Value::Object(sides) => Ok(ChartJsTitlePadding {
            top: sides
                .get("top")
                .map(|value| nonnegative(value, "padding.top"))
                .transpose()?
                .unwrap_or(0.0),
            bottom: sides
                .get("bottom")
                .map(|value| nonnegative(value, "padding.bottom"))
                .transpose()?
                .unwrap_or(0.0),
        }),
        _ => Err(format!(
            "options.plugins.{plugin_name}.padding must be a non-negative number or an object"
        )),
    }
}

fn raw_plugins_from_value(value: Option<&serde_json::Value>) -> Result<RawPlugins, String> {
    let Some(value) = value.and_then(serde_json::Value::as_object) else {
        return Ok(RawPlugins::default());
    };
    let pick = |name: &str| -> Result<Option<RawTitle>, String> {
        value
            .get(name)
            .map_or(Ok(None), |plugin| plugin_switch(plugin.clone()))
            .map_err(|error| format!("options.plugins.{name}: {error}"))
    };
    Ok(RawPlugins {
        title: pick("title")?,
        subtitle: pick("subtitle")?,
        ..RawPlugins::default()
    })
}

#[derive(Deserialize)]
struct RawLegend {
    #[serde(default = "default_true")]
    display: bool,
    position: Option<String>,
    align: Option<String>,
    reverse: Option<bool>,
    labels: Option<RawLegendLabels>,
    title: Option<RawLegendTitle>,
    #[serde(rename = "maxWidth")]
    max_width: Option<f64>,
    #[serde(rename = "maxHeight")]
    max_height: Option<f64>,
    #[serde(rename = "fullSize")]
    full_size: Option<bool>,
    rtl: Option<bool>,
    /// Accepted: it reorders only mixed-direction text, which fulgur does not do.
    #[serde(rename = "textDirection")]
    #[allow(dead_code)]
    text_direction: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawLegendLabels {
    color: Option<String>,
    font: Option<RawLegendFont>,
    padding: Option<f64>,
    #[serde(rename = "boxWidth")]
    box_width: Option<f64>,
    #[serde(rename = "boxHeight")]
    box_height: Option<f64>,
    #[serde(rename = "usePointStyle")]
    use_point_style: Option<bool>,
    #[serde(rename = "pointStyle")]
    point_style: Option<String>,
    #[serde(rename = "textAlign")]
    text_align: Option<String>,
    #[serde(rename = "pointStyleWidth")]
    point_style_width: Option<f64>,
}

#[derive(Deserialize, Default)]
struct RawLegendTitle {
    display: Option<bool>,
    text: Option<String>,
    color: Option<String>,
    font: Option<RawLegendFont>,
    padding: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct RawLegendFont {
    size: Option<f64>,
    family: Option<String>,
    weight: Option<serde_json::Value>,
    style: Option<String>,
}

fn default_true() -> bool {
    true
}

fn parse_pie_cutout(value: &serde_json::Value) -> Result<PieCutout, String> {
    match value {
        serde_json::Value::Number(number) => number
            .as_f64()
            .filter(|number| number.is_finite())
            .map(PieCutout::Pixels)
            .ok_or_else(|| "options.cutout must be a finite number or a percentage string".into()),
        serde_json::Value::String(value) => value
            .strip_suffix('%')
            .and_then(|number| number.parse::<f64>().ok())
            .filter(|percent| percent.is_finite())
            .map(PieCutout::Percent)
            .ok_or_else(|| {
                "options.cutout must be a finite number or a percentage string ending in '%'".into()
            }),
        _ => Err("options.cutout must be a finite number or a percentage string".into()),
    }
}

fn parse_pie_angle(value: &serde_json::Value, path: &str) -> Result<f64, String> {
    let degrees = value
        .as_f64()
        .filter(|degrees| degrees.is_finite())
        .ok_or_else(|| format!("{path} must be a finite number"))?;
    Ok(degrees.to_radians())
}

fn parse_pie_dataset_options(datasets: &[RawDataset]) -> Result<Vec<PieGeometryOptions>, String> {
    // オプション未指定は layout 側でも既定値になるため、配列を確保しない。
    if datasets.iter().all(|dataset| {
        dataset.spacing.is_none() && dataset.offset.is_none() && dataset.border_radius.is_none()
    }) {
        return Ok(Vec::new());
    }

    datasets
        .iter()
        .enumerate()
        .map(|(index, dataset)| {
            let prefix = format!("data.datasets[{index}]");
            let spacing = dataset
                .spacing
                .as_deref()
                .map(|value| finite_json_number(value, &format!("{prefix}.spacing")))
                .transpose()?
                .unwrap_or(0.0);
            let offsets = dataset
                .offset
                .as_deref()
                .map(|value| pie_number_values(value, &format!("{prefix}.offset")))
                .transpose()?
                .unwrap_or_default();
            let border_radii = dataset
                .border_radius
                .as_ref()
                .map(|value| {
                    serde_json::from_value::<ScalarOrArray<SchemaArcBorderRadius>>(value.clone())
                        .map_err(|error| format!("{prefix}.borderRadius: {error}"))
                        .map(|radii| {
                            radii
                                .into_vec()
                                .into_iter()
                                .map(|radius| match radius {
                                    SchemaArcBorderRadius::Pixels(value) => {
                                        ArcBorderRadius::Uniform(value)
                                    }
                                    SchemaArcBorderRadius::Corners(corners) => {
                                        ArcBorderRadius::Corners {
                                            outer_start: corners.outer_start.unwrap_or(0.0),
                                            outer_end: corners.outer_end.unwrap_or(0.0),
                                            inner_start: corners.inner_start.unwrap_or(0.0),
                                            inner_end: corners.inner_end.unwrap_or(0.0),
                                        }
                                    }
                                })
                                .collect()
                        })
                })
                .transpose()?
                .unwrap_or_default();

            Ok(PieGeometryOptions {
                spacing,
                offsets,
                border_radii,
            })
        })
        .collect()
}

fn finite_json_number(value: &serde_json::Value, path: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("{path} must be a finite number"))
}

fn pie_number_values(value: &serde_json::Value, path: &str) -> Result<Vec<f64>, String> {
    match value {
        serde_json::Value::Number(_) => Ok(vec![finite_json_number(value, path)?]),
        serde_json::Value::Array(values) => values
            .iter()
            .enumerate()
            .map(|(index, number)| finite_json_number(number, &format!("{path}[{index}]")))
            .collect(),
        _ => Err(format!("{path} must be a number or an array of numbers")),
    }
}

#[derive(Deserialize)]
struct RawData {
    #[serde(default)]
    labels: Vec<RawChartValue>,
    /// Labels of a horizontal category scale, ahead of `labels` (Chart.js `getLabels`).
    #[serde(rename = "xLabels", default)]
    x_labels: Option<Vec<RawChartValue>>,
    /// Labels of a vertical category scale, ahead of `labels` (Chart.js `getLabels`).
    #[serde(rename = "yLabels", default)]
    y_labels: Option<Vec<RawChartValue>>,
    datasets: Vec<RawDataset>,
}

#[derive(Deserialize)]
struct RawDataset {
    #[serde(default)]
    label: String,
    /// Chart.js `hidden`: the dataset is left out of the chart (any truthy value hides it).
    #[serde(default)]
    hidden: Option<serde_json::Value>,
    #[serde(default)]
    order: Option<f64>,
    /// dataset 別の描画種別("bar"/"line")。混合チャートで使う。未指定なら chart 基本型に従う。
    #[serde(rename = "type", default)]
    dataset_type: Option<String>,
    #[serde(default)]
    stack: Option<String>,
    /// Chart.js value scale id; omitted means the first y scale.
    #[serde(rename = "yAxisID", default)]
    y_axis_id: Option<String>,
    /// Chart.js index scale id. Only the single x scale is supported.
    #[serde(rename = "xAxisID", default)]
    x_axis_id: Option<String>,
    /// Chart.js dataset `indexAxis`; read only to resolve which scale a point chart's
    /// leading line dataset makes a category scale.
    #[serde(rename = "indexAxis", default)]
    index_axis: Option<serde_json::Value>,
    #[serde(rename = "categoryPercentage", default)]
    category_percentage: Option<f64>,
    #[serde(rename = "barPercentage", default)]
    bar_percentage: Option<f64>,
    #[serde(rename = "barThickness", default)]
    bar_thickness: Option<SchemaBarThickness>,
    #[serde(rename = "maxBarThickness", default)]
    max_bar_thickness: Option<f64>,
    #[serde(rename = "minBarLength", default)]
    min_bar_length: Option<f64>,
    // RawDataset は全 chart type で共有するため、pie 専用の生 JSON は Box 化して
    // Vec<RawDataset> の要素サイズ増加を抑える。
    #[serde(default)]
    spacing: Option<Box<serde_json::Value>>,
    #[serde(default)]
    offset: Option<Box<serde_json::Value>>,
    #[serde(rename = "borderRadius", default)]
    border_radius: Option<serde_json::Value>,
    #[serde(default)]
    base: Option<f64>,
    #[serde(rename = "borderSkipped", default)]
    border_skipped: Option<SchemaBorderSkipped>,
    #[serde(default)]
    grouped: Option<bool>,
    #[serde(rename = "skipNull", default)]
    skip_null: Option<bool>,
    data: DataField,
    #[serde(rename = "backgroundColor")]
    background_color: Option<ScalarOrArray<String>>,
    #[serde(rename = "borderColor")]
    border_color: Option<ScalarOrArray<String>>,
    /// Indexable on arcs only (pie, doughnut, polarArea); read the scalar through
    /// [`scalar_border_width`]. An explicit `null` is 0 ([`deserialize_null_width`]).
    #[serde(
        rename = "borderWidth",
        default,
        deserialize_with = "deserialize_null_width"
    )]
    border_width: Option<ScalarOrArray<f64>>,
    #[serde(default)]
    fill: RawFillSpec,
    #[serde(default)]
    tension: f64,
    #[serde(
        rename = "cubicInterpolationMode",
        default,
        deserialize_with = "deserialize_cubic_interpolation_mode"
    )]
    cubic_interpolation_mode: RawCubicMode,
    #[serde(rename = "spanGaps", default)]
    span_gaps: Option<serde_json::Value>,
    #[serde(default)]
    stepped: Option<serde_json::Value>,
    // scatter のマーカー半径。Series.point_radius へマップする。
    /// Kept raw so an explicit `null` (no marker) stays apart from an absent radius.
    #[serde(
        rename = "pointRadius",
        default,
        deserialize_with = "deserialize_present_box"
    )]
    point_radius: Option<Box<serde_json::Value>>,
    #[serde(rename = "pointStyle", default)]
    point_style: Option<Box<serde_json::Value>>,
    #[serde(rename = "pointRotation", default)]
    point_rotation: Option<Box<serde_json::Value>>,
    #[serde(rename = "borderCapStyle", default)]
    border_cap_style: Option<Box<serde_json::Value>>,
    #[serde(rename = "borderJoinStyle", default)]
    border_join_style: Option<Box<serde_json::Value>>,
    /// Chart.js dataset `clip`: kept raw so `null` (clip at the chart area) stays apart
    /// from an absent option (the default clip).
    #[serde(default, deserialize_with = "deserialize_present")]
    clip: Option<serde_json::Value>,
    #[serde(rename = "pointBackgroundColor", default)]
    point_background_color: Option<Box<serde_json::Value>>,
    #[serde(rename = "pointBorderColor", default)]
    point_border_color: Option<Box<serde_json::Value>>,
    /// Kept raw so an explicit `null` (no outline) stays apart from an absent width.
    #[serde(
        rename = "pointBorderWidth",
        default,
        deserialize_with = "deserialize_present_box"
    )]
    point_border_width: Option<Box<serde_json::Value>>,
    #[serde(rename = "showLine", default)]
    show_line: Option<Box<serde_json::Value>>,
    #[serde(rename = "borderDash", default)]
    border_dash: Option<Box<serde_json::Value>>,
    #[serde(rename = "borderDashOffset", default)]
    border_dash_offset: Option<Box<serde_json::Value>>,
    /// chartjs-plugin-datalabels options for this dataset (`false` hides its labels).
    #[serde(default)]
    datalabels: Option<Box<serde_json::Value>>,
}

/// Private parser counterpart of the public schema's `Stepped` contract.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawStepped {
    Bool(bool),
    Mode(RawSteppedMode),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawSteppedMode {
    Before,
    After,
    Middle,
}

#[derive(Clone, Copy, Debug, Default)]
enum RawCubicMode {
    #[default]
    Unspecified,
    Default,
    Monotone,
    Null,
    Invalid,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawCubicModeValue {
    Mode(CubicMode),
    Null(()),
    Invalid(serde::de::IgnoredAny),
}

fn deserialize_cubic_interpolation_mode<'de, D>(deserializer: D) -> Result<RawCubicMode, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match RawCubicModeValue::deserialize(deserializer)? {
        RawCubicModeValue::Mode(CubicMode::Default) => RawCubicMode::Default,
        RawCubicModeValue::Mode(CubicMode::Monotone) => RawCubicMode::Monotone,
        RawCubicModeValue::Null(()) => RawCubicMode::Null,
        RawCubicModeValue::Invalid(_) => RawCubicMode::Invalid,
    })
}

impl RawStepped {
    fn into_step_mode(self) -> Option<StepMode> {
        match self {
            Self::Bool(false) => None,
            Self::Bool(true) | Self::Mode(RawSteppedMode::Before) => Some(StepMode::Before),
            Self::Mode(RawSteppedMode::After) => Some(StepMode::After),
            Self::Mode(RawSteppedMode::Middle) => Some(StepMode::Middle),
        }
    }
}

/// `spanGaps` and `stepped` stay as raw JSON on the shared dataset so non-line roots
/// retain their historical "ignore in non-strict mode" behavior; validate them for line roots.
fn parse_line_dataset_options(ds: &RawDataset) -> Result<(bool, Option<StepMode>), String> {
    let span_gaps = ds
        .span_gaps
        .as_ref()
        .map(|value| serde_json::from_value::<bool>(value.clone()))
        .transpose()
        .map_err(|e| format!("spanGaps の型が不正です: {e}"))?
        .unwrap_or(false);
    let step_mode = ds
        .stepped
        .as_ref()
        .map(|value| serde_json::from_value::<RawStepped>(value.clone()))
        .transpose()
        .map_err(|e| format!("stepped の値が不正です: {e}"))?
        .and_then(RawStepped::into_step_mode);
    Ok((span_gaps, step_mode))
}

/// A dataset's Chart.js `pointStyle`: one style (`point_style`) or an indexed array of
/// styles (`points.style`).
type ParsedPointStyles = (Option<DatasetPointStyle>, Vec<DatasetPointStyle>);

fn parse_dataset_point_style(
    ds: &RawDataset,
    dataset_index: usize,
) -> Result<ParsedPointStyles, String> {
    let prefix = format!("data.datasets[{dataset_index}]");
    let one = |value: &serde_json::Value| {
        serde_json::from_value::<SchemaPointStyle>(value.clone())
            .map_err(|_| {
                format!("{prefix}.pointStyle must be a supported style, false, or an array of them")
            })
            .map(|style| match style {
                SchemaPointStyle::Disabled(_) => DatasetPointStyle::Hidden,
                SchemaPointStyle::Named(style) => match style {
                    SchemaLegendPointStyle::Circle => DatasetPointStyle::Circle,
                    SchemaLegendPointStyle::Cross => DatasetPointStyle::Cross,
                    SchemaLegendPointStyle::CrossRot => DatasetPointStyle::CrossRot,
                    SchemaLegendPointStyle::Dash => DatasetPointStyle::Dash,
                    SchemaLegendPointStyle::Line => DatasetPointStyle::Line,
                    SchemaLegendPointStyle::Rect => DatasetPointStyle::Rect,
                    SchemaLegendPointStyle::RectRounded => DatasetPointStyle::RectRounded,
                    SchemaLegendPointStyle::RectRot => DatasetPointStyle::RectRot,
                    SchemaLegendPointStyle::Star => DatasetPointStyle::Star,
                    SchemaLegendPointStyle::Triangle => DatasetPointStyle::Triangle,
                },
            })
    };
    match ds.point_style.as_deref() {
        None | Some(serde_json::Value::Null) => Ok((None, Vec::new())),
        Some(serde_json::Value::Array(items)) => {
            Ok((None, items.iter().map(one).collect::<Result<_, _>>()?))
        }
        Some(value) => Ok((Some(one(value)?), Vec::new())),
    }
}

/// A dataset's Chart.js `pointRadius`: one radius (`Series::point_radius`) or an indexed
/// array of radii (`points.radius`).
fn parse_point_radius(
    value: Option<&serde_json::Value>,
    dataset_index: usize,
) -> Result<(Option<f64>, Vec<f64>), String> {
    let error = || {
        format!(
            "data.datasets[{dataset_index}].pointRadius must be a number or an array of numbers"
        )
    };
    match value {
        None => Ok((None, Vec::new())),
        // Chart.js resolution stops at `null`, and a point under 0.1 px is not drawn.
        Some(serde_json::Value::Null) => Ok((Some(0.0), Vec::new())),
        Some(serde_json::Value::Array(items)) => Ok((
            None,
            items
                .iter()
                .map(|item| item.as_f64().ok_or_else(error))
                .collect::<Result<_, _>>()?,
        )),
        Some(value) => Ok((Some(value.as_f64().ok_or_else(error)?), Vec::new())),
    }
}

/// A Chart.js indexable option: one value or an array of values (read `array[index % len]`).
/// `null` leaves it unset; an empty array is unset as well.
fn indexable_option<T>(
    value: Option<&serde_json::Value>,
    parse: impl Fn(&serde_json::Value) -> Option<T>,
) -> Result<Vec<T>, ()> {
    match value {
        None | Some(serde_json::Value::Null) => Some(Vec::new()),
        Some(serde_json::Value::Array(items)) => items.iter().map(&parse).collect(),
        Some(item) => parse(item).map(|value| vec![value]),
    }
    .ok_or(())
}

/// The point element colors and outline widths of a line, scatter or bubble dataset
/// (`pointBackgroundColor`, `pointBorderColor`, `pointBorderWidth`). Outside strict mode an
/// invalid option is ignored, so the point keeps the dataset's color or width.
fn parse_point_markers(
    ds: &RawDataset,
    dataset_index: usize,
    strict: bool,
) -> Result<PointMarkerOptions, String> {
    let prefix = format!("data.datasets[{dataset_index}]");
    fn checked<T>(
        values: Result<Vec<T>, ()>,
        strict: bool,
        message: String,
    ) -> Result<Vec<T>, String> {
        match values {
            Ok(values) => Ok(values),
            Err(()) if strict => Err(message),
            Err(()) => Ok(Vec::new()),
        }
    }
    let color = |value: &serde_json::Value| value.as_str().and_then(parse_color);
    let width = |value: &serde_json::Value| {
        value
            .as_f64()
            .filter(|width| width.is_finite() && *width >= 0.0)
    };
    Ok(PointMarkerOptions {
        fill: checked(
            indexable_option(ds.point_background_color.as_deref(), color),
            strict,
            format!("{prefix}.pointBackgroundColor must be a color or an array of colors"),
        )?,
        stroke: checked(
            indexable_option(ds.point_border_color.as_deref(), color),
            strict,
            format!("{prefix}.pointBorderColor must be a color or an array of colors"),
        )?,
        border_width: match ds.point_border_width.as_deref() {
            // Chart.js resolution stops at `null`, and a falsy width draws no outline.
            Some(serde_json::Value::Null) => vec![0.0],
            value => checked(
                indexable_option(value, width),
                strict,
                format!(
                    "{prefix}.pointBorderWidth must be a non-negative number or an array of them"
                ),
            )?,
        },
        radius: parse_point_radius(ds.point_radius.as_deref(), dataset_index)?.1,
        style: Vec::new(),
        rotation: checked(
            indexable_option(ds.point_rotation.as_deref(), |value| {
                value.as_f64().filter(|rotation| rotation.is_finite())
            }),
            strict,
            format!("{prefix}.pointRotation must be a number or an array of numbers"),
        )?,
    })
}

fn parse_dataset_line_style(
    ds: &RawDataset,
    dataset_index: usize,
    default_show_line: bool,
    line_width: Option<f64>,
    strict: bool,
) -> Result<DatasetLineStyle, String> {
    let prefix = format!("data.datasets[{dataset_index}]");
    let mut points = parse_point_markers(ds, dataset_index, strict)?;
    if points.border_width.is_empty() {
        // Chart.js outlines points with `elements.point.borderWidth` (1) unless the dataset
        // sets `borderWidth`, which then outlines the points as well as drawing the line.
        points.border_width = vec![scalar_border_width(&ds.border_width).unwrap_or(1.0)];
    }
    let (point_style, styles) = parse_dataset_point_style(ds, dataset_index)?;
    points.style = styles;
    let show_line = ds
        .show_line
        .as_deref()
        .filter(|value| !value.is_null())
        .map(|value| {
            serde_json::from_value::<bool>(value.clone())
                .map_err(|_| format!("{prefix}.showLine must be a boolean"))
        })
        .transpose()?
        .unwrap_or(default_show_line);
    let border_dash = ds
        .border_dash
        .as_deref()
        .filter(|value| !value.is_null())
        .map(|value| {
            // 数値ベクトルへの変換・Value の複製より前に長さを確認する。
            if value
                .as_array()
                .is_some_and(|values| values.len() > crate::guard::MAX_BORDER_DASH_ELEMENTS)
            {
                return Err(format!(
                    "{prefix}.borderDash must contain at most {} numbers",
                    crate::guard::MAX_BORDER_DASH_ELEMENTS
                ));
            }
            let values = serde_json::from_value::<Vec<f64>>(value.clone()).map_err(|_| {
                format!("{prefix}.borderDash must be an array of finite non-negative numbers")
            })?;
            if values
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
            {
                return Err(format!(
                    "{prefix}.borderDash must be an array of finite non-negative numbers"
                ));
            }
            Ok(values)
        })
        .transpose()?
        .unwrap_or_default();
    let border_dash_offset = ds
        .border_dash_offset
        .as_deref()
        .filter(|value| !value.is_null())
        .map(|value| {
            let offset = serde_json::from_value::<f64>(value.clone())
                .map_err(|_| format!("{prefix}.borderDashOffset must be a finite number"))?;
            if !offset.is_finite() {
                return Err(format!("{prefix}.borderDashOffset must be a finite number"));
            }
            Ok(offset)
        })
        .transpose()?
        .unwrap_or(0.0);

    Ok(DatasetLineStyle {
        show_line,
        point_style,
        border_dash,
        border_dash_offset,
        chartjs: true,
        line_width,
        absent_categories: Vec::new(),
        row_categories: Vec::new(),
        ordered: false,
        path_groups: Vec::new(),
        vega_path: None,
        points,
        cap: parse_border_cap_style(ds, &prefix, strict)?,
        join: parse_border_join_style(ds, &prefix, strict)?,
        clip: None,
        window_context: None,
        fill: None,
        offset: (0.0, 0.0),
        gradient: None,
    })
}

/// Which datasets Chart.js leaves out (`hidden`, read as `!!dataset.hidden`). Only the
/// cartesian and pie-like charts drop them; strict mode rejects `hidden` elsewhere and any
/// non-boolean value.
fn dataset_hidden_flags(
    datasets: &[RawDataset],
    kind: &ChartKind,
    strict: bool,
) -> Result<Vec<bool>, String> {
    let supported = matches!(
        kind,
        ChartKind::Bar { .. }
            | ChartKind::Line { .. }
            | ChartKind::Mixed { .. }
            | ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Pie { .. }
    );
    datasets
        .iter()
        .enumerate()
        .map(|(index, dataset)| {
            let Some(value) = dataset.hidden.as_ref() else {
                return Ok(false);
            };
            if strict {
                if !value.is_boolean() && !value.is_null() {
                    return Err(format!("data.datasets[{index}].hidden must be a boolean"));
                }
                if !supported && value.as_bool() == Some(true) {
                    return Err(format!(
                        "data.datasets[{index}].hidden is not supported for this chart type"
                    ));
                }
            }
            Ok(supported && json_truthy(value))
        })
        .collect()
}

/// JavaScript truthiness of a JSON value.
pub(super) fn json_truthy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(flag) => *flag,
        serde_json::Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        serde_json::Value::String(text) => !text.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

/// Removes hidden datasets. They keep the colors they were given by position, so only the
/// fill targets need remapping: a fill aimed at a hidden dataset follows that dataset's own
/// fill (Chart.js filler `_resolveTarget` with `propagate: true`), and gives no fill when
/// the chain ends in a loop or at no fill.
fn drop_hidden_datasets(
    series: Vec<Series>,
    hidden: &[bool],
) -> (Vec<Series>, Vec<(usize, Series)>) {
    if !hidden.iter().any(|hidden| *hidden) {
        return (series, Vec::new());
    }
    let targets: Vec<Option<AreaFillTarget>> = series
        .iter()
        .map(|s| s.area_fill.as_ref().map(|fill| fill.target))
        .collect();
    let mut new_index = Vec::with_capacity(series.len());
    let mut next = 0;
    for &is_hidden in hidden {
        new_index.push((!is_hidden).then_some(next));
        next += usize::from(!is_hidden);
    }
    let ends = hidden_fill_ends(&targets, hidden);
    let (hidden_series, shown): (Vec<_>, Vec<_>) = series
        .into_iter()
        .enumerate()
        .partition(|(index, _)| hidden[*index]);
    let shown = shown
        .into_iter()
        .map(|(index, mut series)| {
            if let Some(fill) = series.area_fill.as_mut()
                && let AreaFillTarget::Dataset(first) = fill.target
            {
                let end = if hidden[first] {
                    ends[first]
                } else {
                    Some(AreaFillTarget::Dataset(first))
                };
                let target = match end {
                    // The chain came back to this dataset.
                    Some(AreaFillTarget::Dataset(dataset)) if dataset == index => None,
                    Some(AreaFillTarget::Dataset(dataset)) => {
                        new_index[dataset].map(AreaFillTarget::Dataset)
                    }
                    end => end,
                };
                match target {
                    Some(target) => fill.target = target,
                    None => {
                        series.area_fill = None;
                        series.area = false;
                    }
                }
            }
            series
        })
        .collect();
    (shown, hidden_series)
}

/// For each hidden dataset, where its chain of fills through hidden datasets ends: a shown
/// dataset (by its original index) or another kind of target. `None` when it ends in a loop
/// or at no fill, and for shown datasets. `decode_fill_index` keeps every target in range.
fn hidden_fill_ends(
    targets: &[Option<AreaFillTarget>],
    hidden: &[bool],
) -> Vec<Option<AreaFillTarget>> {
    let mut ends = vec![None; targets.len()];
    let mut visited = vec![false; targets.len()];
    let mut path = Vec::new();
    for start in 0..targets.len() {
        let mut target = Some(AreaFillTarget::Dataset(start));
        while let Some(AreaFillTarget::Dataset(dataset)) = target {
            if !hidden[dataset] {
                break;
            }
            if visited[dataset] {
                // Already resolved, or on this path and so a loop, for which `ends` is `None`.
                target = ends[dataset];
                break;
            }
            visited[dataset] = true;
            path.push(dataset);
            target = targets[dataset];
        }
        for dataset in path.drain(..) {
            ends[dataset] = target;
        }
    }
    ends
}

/// Struck-through legend entries for hidden datasets, colored like the shown entries
/// (`legend_entry_color`: point datasets and point-style legends take datum 0's point fill).
fn hidden_legend_entries(
    hidden: Vec<(usize, Series)>,
    use_point_style: bool,
) -> Vec<HiddenLegendEntry> {
    hidden
        .into_iter()
        .map(|(position, series)| {
            let point_controller =
                matches!(series.series_type, SeriesType::Scatter | SeriesType::Bubble);
            let color = if point_controller || use_point_style {
                series.legend_marker_fill()
            } else {
                series.fill_at(0)
            };
            HiddenLegendEntry {
                position,
                point_style: series.legend_marker_style(),
                rotation: series.legend_marker_rotation(),
                stroke: series.legend_stroke,
                name: series.name,
                color,
            }
        })
        .collect()
}

/// Reads a present key as `Some`, `null` included (`#[serde(default)]` leaves a missing key
/// `None`).
fn deserialize_present<'de, D>(deserializer: D) -> Result<Option<serde_json::Value>, D::Error>
where
    D: Deserializer<'de>,
{
    serde_json::Value::deserialize(deserializer).map(Some)
}

/// [`deserialize_present`] for a boxed value.
fn deserialize_present_box<'de, D>(
    deserializer: D,
) -> Result<Option<Box<serde_json::Value>>, D::Error>
where
    D: Deserializer<'de>,
{
    serde_json::Value::deserialize(deserializer).map(|value| Some(Box::new(value)))
}

/// A dataset `borderWidth`. Chart.js option resolution stops at an explicit `null` (only
/// `undefined` falls through to the element defaults), and an element skips a falsy border
/// width, so `null` draws like 0.
fn deserialize_null_width<'de, D>(deserializer: D) -> Result<Option<ScalarOrArray<f64>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<ScalarOrArray<f64>>::deserialize(deserializer)
        .map(|width| Some(width.unwrap_or(ScalarOrArray::One(0.0))))
}

/// A line dataset's Chart.js clip: `toClip(valueOrDefault(options.clip, defaultClip(...)))`.
/// Without `clip`, a side whose scale sets no `min`/`max` lets the dataset overflow by
/// `getMaxOverflow()` and a bounded side clips at the chart area. `null` clips every side at
/// the chart area, `false` turns clipping off and `true` clips at the area. A side Chart.js
/// cannot read as a number or boolean (a string, a side missing from an object) gives a NaN
/// clip rectangle, which hides the dataset; strict mode rejects it instead.
fn resolve_dataset_clip(
    value: Option<&serde_json::Value>,
    dataset_index: usize,
    x: Option<&AxisOptions>,
    y: Option<&AxisOptions>,
    strict: bool,
) -> Result<DatasetClip, String> {
    let prefix = format!("data.datasets[{dataset_index}].clip");
    let side = |value: Option<&serde_json::Value>, name: &str| -> Result<ClipSide, String> {
        match value {
            Some(serde_json::Value::Bool(false)) => Ok(ClipSide::Off),
            Some(serde_json::Value::Bool(true)) | Some(serde_json::Value::Null) => {
                Ok(ClipSide::Pixels(0.0))
            }
            Some(serde_json::Value::Number(number)) => {
                Ok(ClipSide::Pixels(number.as_f64().unwrap_or(f64::NAN)))
            }
            _ if strict => Err(format!("{prefix}{name} must be a number or a boolean")),
            _ => Ok(ClipSide::Pixels(f64::NAN)),
        }
    };
    let Some(value) = value else {
        // Chart.js `scaleClip`: start/end swap on a reversed scale.
        let scale = |options: Option<&AxisOptions>| {
            let bound = |set: bool| {
                if set {
                    ClipSide::Pixels(0.0)
                } else {
                    ClipSide::Overflow
                }
            };
            let min = bound(options.is_some_and(|options| options.min.is_some()));
            let max = bound(options.is_some_and(|options| options.max.is_some()));
            if options.and_then(|options| options.reverse) == Some(true) {
                (max, min)
            } else {
                (min, max)
            }
        };
        let (left, right) = scale(x);
        let (bottom, top) = scale(y);
        return Ok(DatasetClip {
            left,
            top,
            right,
            bottom,
            explicit: false,
        });
    };
    let clip = if let Some(object) = value.as_object() {
        DatasetClip {
            left: side(object.get("left"), ".left")?,
            top: side(object.get("top"), ".top")?,
            right: side(object.get("right"), ".right")?,
            bottom: side(object.get("bottom"), ".bottom")?,
            explicit: true,
        }
    } else {
        let all = side(Some(value), "")?;
        DatasetClip {
            left: all,
            top: all,
            right: all,
            bottom: all,
            explicit: true,
        }
    };
    Ok(clip)
}

/// A dataset's Chart.js `borderCapStyle`. The canvas ignores an unknown `lineCap`, so outside
/// strict mode an invalid value keeps the default butt cap.
fn parse_border_cap_style(ds: &RawDataset, prefix: &str, strict: bool) -> Result<LineCap, String> {
    let Some(value) = ds.border_cap_style.as_deref() else {
        return Ok(LineCap::Butt);
    };
    match value.as_str() {
        Some("butt") => Ok(LineCap::Butt),
        Some("round") => Ok(LineCap::Round),
        Some("square") => Ok(LineCap::Square),
        _ if strict => Err(format!(
            "{prefix}.borderCapStyle must be \"butt\", \"round\", or \"square\""
        )),
        _ => Ok(LineCap::Butt),
    }
}

/// A dataset's Chart.js `borderJoinStyle`. The canvas ignores an unknown `lineJoin`, so outside
/// strict mode an invalid value keeps the default miter join.
fn parse_border_join_style(
    ds: &RawDataset,
    prefix: &str,
    strict: bool,
) -> Result<LineJoin, String> {
    let Some(value) = ds.border_join_style.as_deref() else {
        return Ok(LineJoin::Miter);
    };
    match value.as_str() {
        Some("miter") => Ok(LineJoin::Miter),
        Some("round") => Ok(LineJoin::Round),
        Some("bevel") => Ok(LineJoin::Bevel),
        _ if strict => Err(format!(
            "{prefix}.borderJoinStyle must be \"miter\", \"round\", or \"bevel\""
        )),
        _ => Ok(LineJoin::Miter),
    }
}

/// Point element colors and widths, which Chart.js ignores on bar datasets.
fn has_point_marker_options(ds: &RawDataset) -> bool {
    ds.point_background_color.is_some()
        || ds.point_border_color.is_some()
        || ds
            .point_border_width
            .as_deref()
            .is_some_and(|width| !width.is_null())
        || ds.point_rotation.is_some()
        || ds.border_cap_style.is_some()
        || ds.border_join_style.is_some()
}

fn has_dataset_line_style_options(ds: &RawDataset) -> bool {
    ds.point_style.is_some()
        || ds.show_line.is_some()
        || ds.border_dash.is_some()
        || ds.border_dash_offset.is_some()
}

fn parse_cubic_interpolation_mode(ds: &RawDataset) -> Result<Option<CubicMode>, String> {
    match ds.cubic_interpolation_mode {
        RawCubicMode::Unspecified => Ok(None),
        RawCubicMode::Default => Ok(Some(CubicMode::Default)),
        RawCubicMode::Monotone => Ok(Some(CubicMode::Monotone)),
        RawCubicMode::Null | RawCubicMode::Invalid => Err(
            "cubicInterpolationMode の値が不正です: expected \"default\" or \"monotone\""
                .to_string(),
        ),
    }
}

/// Dataset data is a flat numeric list, nested box/violin samples, or point objects.
/// The untagged variant order preserves existing boxplot and point parsing.
#[derive(Deserialize)]
#[serde(untagged)]
enum DataField {
    Nums(Vec<Option<RawChartValue>>),
    Boxes(Vec<Option<Vec<f64>>>),
    Samples(Vec<Option<Vec<Option<f64>>>>),
    Points(Vec<RawPoint>),
    /// Point objects mixed with numbers or nulls. Chart.js picks its parser from the first
    /// item: object parsing when it is a point (a number then has no position and a null
    /// throws), primitive parsing otherwise (a point object then has no value).
    Mixed(Vec<Option<RawDatum>>),
    /// An object `data` keyed by index-scale value (Chart.js `convertObjectDataToArray`).
    Map(serde_json::Map<String, serde_json::Value>),
    /// Any other array, such as objects without a numeric `y` that bar and line datasets
    /// read with Chart.js object parsing.
    Raw(Vec<serde_json::Value>),
    /// A bar dataset's primitive data with `[start, end]` ranges (floating bars), built
    /// from the shapes above by [`floating_bar_data`].
    #[serde(skip_deserializing)]
    Floats(Vec<FloatDatum>),
}

/// One primitive datum of a bar dataset as Chart.js `parseValue` reads it: an array is a
/// floating bar (`parseFloatBar`), anything else a single value.
enum FloatDatum {
    /// null / undefined.
    Missing,
    Value(RawChartValue),
    /// `[start, end]` as the value scale parses each end (`None`: null / undefined), and
    /// the datum's text for the data labels.
    Range {
        start: Option<RawChartValue>,
        end: Option<RawChartValue>,
        text: String,
    },
}

/// Chart.js `setInflateAmount` for `inflateAmount: "auto"`: 0.33 when `_getRuler`'s
/// `ratio` is 1, which it is for any truthy `barThickness` (a non-zero pixel value or
/// `"flex"`), else `categoryPercentage * barPercentage` (defaults 0.8 and 0.9).
fn chartjs_bar_inflate_amount(
    thickness: Option<&SchemaBarThickness>,
    category_percentage: Option<f64>,
    bar_percentage: Option<f64>,
) -> f64 {
    let ratio = match thickness {
        Some(SchemaBarThickness::Pixels(value)) if *value != 0.0 && !value.is_nan() => 1.0,
        Some(SchemaBarThickness::Mode(_)) => 1.0,
        _ => category_percentage.unwrap_or(0.8) * bar_percentage.unwrap_or(0.9),
    };
    if ratio == 1.0 { 0.33 } else { 0.0 }
}

/// A linear value scale's `parse` of a raw JSON value (`+raw`); `None` is null.
/// Maps Chart.js `borderSkipped` to the IR.
fn bar_border_skipped(value: SchemaBorderSkipped) -> crate::ir::BarBorderSkipped {
    use crate::ir::BarBorderSkipped as Skip;
    match value {
        SchemaBorderSkipped::Flag(false) => Skip::None,
        SchemaBorderSkipped::Flag(true) => Skip::All,
        SchemaBorderSkipped::Edge(edge) => match edge {
            BorderSkippedEdge::Start => Skip::Start,
            BorderSkippedEdge::End => Skip::End,
            BorderSkippedEdge::Middle => Skip::Middle,
            BorderSkippedEdge::Bottom => Skip::Bottom,
            BorderSkippedEdge::Left => Skip::Left,
            BorderSkippedEdge::Top => Skip::Top,
            BorderSkippedEdge::Right => Skip::Right,
        },
    }
}

fn linear_raw_value(value: &serde_json::Value) -> Option<RawChartValue> {
    use serde_json::Value;
    match value {
        Value::Null => None,
        Value::Number(number) => Some(RawChartValue::Number(number.as_f64().unwrap_or(f64::NAN))),
        Value::String(text) => Some(RawChartValue::String(text.clone())),
        Value::Bool(flag) => Some(RawChartValue::Number(f64::from(u8::from(*flag)))),
        array @ Value::Array(_) => Some(RawChartValue::String(chartjs_parsing::js_text(array))),
        Value::Object(_) => Some(RawChartValue::Number(f64::NAN)),
    }
}

/// The two ends of a floating bar datum (`entry[0]`, `entry[1]`).
fn float_range(items: &[serde_json::Value]) -> FloatDatum {
    FloatDatum::Range {
        start: items.first().and_then(linear_raw_value),
        end: items.get(1).and_then(linear_raw_value),
        text: chartjs_parsing::js_text(&serde_json::Value::Array(items.to_vec())),
    }
}

/// Rewrites a bar dataset's primitive data that holds arrays into [`DataField::Floats`];
/// other data is left as it is. Chart.js reads the data as primitives unless its first
/// item is an object, and a bar reads each array item as a floating bar.
fn floating_bar_data(data: &mut DataField) {
    let number = |value: f64| serde_json::Value::from(value);
    let point_range = |point: &RawPoint| FloatDatum::Range {
        start: Some(point.x.clone()),
        end: Some(point.y.clone()),
        text: point.array_text(),
    };
    let floats = match &*data {
        DataField::Boxes(rows) => rows
            .iter()
            .map(|row| match row {
                None => FloatDatum::Missing,
                Some(items) => float_range(&items.iter().copied().map(number).collect::<Vec<_>>()),
            })
            .collect(),
        DataField::Samples(rows) => rows
            .iter()
            .map(|row| match row {
                None => FloatDatum::Missing,
                Some(items) => float_range(
                    &items
                        .iter()
                        .map(|item| item.map_or(serde_json::Value::Null, number))
                        .collect::<Vec<_>>(),
                ),
            })
            .collect(),
        DataField::Points(points) if points.first().is_some_and(|point| point.from_array) => points
            .iter()
            .map(|point| {
                if point.from_array {
                    point_range(point)
                } else {
                    // An object read as a primitive is no number.
                    FloatDatum::Value(RawChartValue::Number(f64::NAN))
                }
            })
            .collect(),
        DataField::Mixed(items)
            if !matches!(items.first(), Some(Some(RawDatum::Point(point))) if !point.from_array)
                && items.iter().any(
                    |item| matches!(item, Some(RawDatum::Point(point)) if point.from_array),
                ) =>
        {
            items
                .iter()
                .map(|item| match item {
                    None => FloatDatum::Missing,
                    Some(RawDatum::Value(value)) => FloatDatum::Value(value.clone()),
                    Some(RawDatum::Point(point)) if point.from_array => point_range(point),
                    // An object read as a primitive is no number.
                    Some(RawDatum::Point(_)) => FloatDatum::Value(RawChartValue::Number(f64::NAN)),
                })
                .collect()
        }
        DataField::Raw(items)
            if !items.first().is_some_and(serde_json::Value::is_object)
                && items.iter().any(serde_json::Value::is_array) =>
        {
            items
                .iter()
                .map(|item| match item {
                    serde_json::Value::Array(range) => float_range(range),
                    serde_json::Value::Null => FloatDatum::Missing,
                    other => linear_raw_value(other).map_or(FloatDatum::Missing, FloatDatum::Value),
                })
                .collect()
        }
        _ => return,
    };
    *data = DataField::Floats(floats);
}

/// One end of a floating bar as a number: `Math.min` / `Math.max` read null as 0, and a
/// linear scale reads a string with `+raw`.
fn float_end_number(
    end: Option<RawChartValue>,
    temporal: Option<(&str, &TimeOptions)>,
    field: impl FnOnce() -> String,
) -> Result<f64, String> {
    match end {
        None => Ok(0.0),
        Some(RawChartValue::Number(value)) if !value.is_finite() => Ok(f64::NAN),
        Some(RawChartValue::String(text)) if temporal.is_none() => Ok(js_string_to_number(&text)),
        Some(value) => raw_chart_value_to_number(value, temporal, field),
    }
}

/// Chart.js `parseFloatBar`: `(barStart, barEnd)`, where the bar ends at the end farther
/// from zero. NaN when either end is not a number.
fn float_bar_ends(start: f64, end: f64) -> (f64, f64) {
    if start.is_nan() || end.is_nan() {
        return (f64::NAN, f64::NAN);
    }
    let (min, max) = (start.min(end), start.max(end));
    if min.abs() > max.abs() {
        (max, min)
    } else {
        (min, max)
    }
}

#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum RawDatum {
    Point(RawPoint),
    Value(RawChartValue),
}

/// Whether Chart.js parses mixed data as objects: its first item is a point object.
fn mixed_parses_objects(data: &[Option<RawDatum>]) -> bool {
    matches!(data.first(), Some(Some(RawDatum::Point(_))))
}

/// One datum of a bar / line dataset that Chart.js reads with object parsing
/// (`parseObjectData`), or from an object `data`.
struct ObjectDatum {
    /// The index-scale coordinate: a label, a number (the data index on a category scale,
    /// as [`category_point_position`] reads it; its value on a linear or time scale), or NaN
    /// for null / undefined.
    index: RawChartValue,
    /// The value-scale coordinate; `None` is null, undefined or not a number.
    value: Option<RawChartValue>,
    /// A bar's `[start, end]` value coordinate (a floating bar), each end as the value
    /// scale parses it; `value` is then unused.
    range: Option<(Option<RawChartValue>, Option<RawChartValue>)>,
    /// chartjs-plugin-datalabels' default text for this datum.
    text: Option<String>,
}

/// A bar's array value coordinate read as a floating bar's two ends.
fn object_value_range(
    value: Option<&serde_json::Value>,
    line: bool,
) -> Option<(Option<RawChartValue>, Option<RawChartValue>)> {
    match value? {
        serde_json::Value::Array(items) if !line => Some((
            items.first().and_then(linear_raw_value),
            items.get(1).and_then(linear_raw_value),
        )),
        _ => None,
    }
}

/// An index coordinate as Chart.js scales parse it: a string names a label (category), null
/// / undefined is no position, and anything else is a number (the data index on a category
/// scale, the value on a linear or time scale).
fn object_index_coordinate(value: Option<&serde_json::Value>) -> RawChartValue {
    use serde_json::Value;
    let no_position = RawChartValue::Number(f64::NAN);
    match value {
        // `addIfString` leaves anything `isNaN` rejects unpositioned: objects, and arrays
        // whose text (`Number([...])` reads `String([...])`) is not a number.
        None | Some(Value::Null | Value::Object(_)) => no_position,
        Some(array @ Value::Array(_))
            if js_string_to_number(&chartjs_parsing::js_text(array)).is_nan() =>
        {
            no_position
        }
        Some(Value::String(label)) => RawChartValue::String(label.clone()),
        // A category scale places any number at the data index; linear and time scales
        // read its value (`+raw`).
        Some(Value::Number(number)) => RawChartValue::Number(number.as_f64().unwrap_or(0.0)),
        Some(Value::Bool(flag)) => RawChartValue::Number(f64::from(u8::from(*flag))),
        Some(array) => RawChartValue::Number(js_string_to_number(&chartjs_parsing::js_text(array))),
    }
}

/// A linear scale's reading of a value coordinate (`+raw`); `None` is no value.
///
/// A line reads an array through its text (`+[12]` is 12, `+[]` is 0); a bar reads an
/// array as a floating bar, which is not supported yet.
fn object_value_coordinate(value: Option<&serde_json::Value>, line: bool) -> Option<RawChartValue> {
    match value? {
        serde_json::Value::Number(number) => number.as_f64().map(RawChartValue::Number),
        serde_json::Value::String(text) => Some(RawChartValue::String(text.clone())),
        serde_json::Value::Bool(flag) => Some(RawChartValue::Number(f64::from(u8::from(*flag)))),
        array @ serde_json::Value::Array(_) if line => {
            Some(RawChartValue::String(chartjs_parsing::js_text(array)))
        }
        _ => None,
    }
}

/// The data of a bar / line dataset as Chart.js object parsing reads it, or `None` when
/// Chart.js parses it as primitives (or the shape is not supported).
///
/// `horizontal` reads the index coordinate from `y` (`indexAxis: "y"`). `rewritten`
/// holds the label texts of data whose `parsing` keys were rewritten into points.
fn object_data(
    data: &mut DataField,
    horizontal: bool,
    rewritten: Option<Vec<Option<String>>>,
    dataset_index: usize,
    line: bool,
) -> Result<Option<Vec<ObjectDatum>>, String> {
    let null_error = |position: usize| {
        format!(
            "data.datasets[{dataset_index}].data[{position}]: 点オブジェクトの data に null は含められません"
        )
    };
    let point_datum = |point: RawPoint| {
        let text = Some(match point.r {
            _ if point.label.as_deref().is_some_and(|label| !label.is_null()) => {
                chartjs_parsing::js_text(point.label.as_deref().expect("checked above"))
            }
            Some(r) => js_number_text(r),
            None if horizontal => format!(
                "y: {}, x: {}",
                raw_value_text(&point.y),
                raw_value_text(&point.x)
            ),
            None => format!(
                "x: {}, y: {}",
                raw_value_text(&point.x),
                raw_value_text(&point.y)
            ),
        });
        let (index, value) = if horizontal {
            (point.y, point.x)
        } else {
            (point.x, point.y)
        };
        ObjectDatum {
            index,
            value: Some(value),
            range: None,
            text,
        }
    };
    let (index_key, value_key) = if horizontal { ("y", "x") } else { ("x", "y") };
    let parses_objects = match &*data {
        // A bar reads an array datum as a floating bar ([`floating_bar_data`]).
        DataField::Points(points) => points
            .first()
            .is_some_and(|point| line || !point.from_array),
        DataField::Mixed(items) => {
            mixed_parses_objects(items)
                && (line
                    || !matches!(items.first(), Some(Some(RawDatum::Point(point))) if point.from_array))
        }
        DataField::Raw(items) => items.first().is_some_and(serde_json::Value::is_object),
        DataField::Map(_) => true,
        DataField::Nums(_) | DataField::Boxes(_) | DataField::Samples(_) | DataField::Floats(_) => {
            false
        }
    };
    if !parses_objects {
        return Ok(None);
    }
    let mut items = match std::mem::replace(data, DataField::Nums(Vec::new())) {
        DataField::Points(points) => points.into_iter().map(point_datum).collect::<Vec<_>>(),
        DataField::Mixed(items) => items
            .into_iter()
            .enumerate()
            .map(|(position, item)| match item {
                Some(RawDatum::Point(point)) => Ok(point_datum(point)),
                // A number read as an object has no coordinates.
                Some(RawDatum::Value(value)) => Ok(ObjectDatum {
                    index: RawChartValue::Number(f64::NAN),
                    value: None,
                    range: None,
                    text: Some(raw_value_text(&value)),
                }),
                None => Err(null_error(position)),
            })
            .collect::<Result<_, _>>()?,
        DataField::Raw(items) => items
            .into_iter()
            .enumerate()
            .map(|(position, item)| {
                if item.is_null() {
                    return Err(null_error(position));
                }
                let object = item.as_object();
                Ok(ObjectDatum {
                    index: object.map_or(RawChartValue::Number(f64::NAN), |object| {
                        object_index_coordinate(object.get(index_key))
                    }),
                    value: object
                        .and_then(|object| object_value_coordinate(object.get(value_key), line)),
                    range: object
                        .and_then(|object| object_value_range(object.get(value_key), line)),
                    text: chartjs_parsing::datum_label_text(&item),
                })
            })
            .collect::<Result<_, _>>()?,
        DataField::Map(map) => {
            // The plugin reads `dataset.data[index]` from the object itself.
            let texts: Vec<Option<String>> = (0..map.len())
                .map(|index| {
                    map.get(&index.to_string())
                        .and_then(chartjs_parsing::datum_label_text)
                })
                .collect();
            chartjs_parsing::js_object_keys_order(map)
                .into_iter()
                .zip(texts)
                .map(|((key, value), text)| ObjectDatum {
                    index: RawChartValue::String(key),
                    value: object_value_coordinate(Some(&value), line),
                    range: object_value_range(Some(&value), line),
                    text,
                })
                .collect()
        }
        DataField::Nums(_) | DataField::Boxes(_) | DataField::Samples(_) | DataField::Floats(_) => {
            unreachable!()
        }
    };
    if let Some(texts) = rewritten {
        for (datum, text) in items.iter_mut().zip(texts) {
            datum.text = text;
        }
    }
    Ok(Some(items))
}

#[derive(Clone)]
enum RawChartValue {
    Number(f64),
    String(String),
}

impl<'de> Deserialize<'de> for RawChartValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RawChartValueVisitor;

        impl<'de> Visitor<'de> for RawChartValueVisitor {
            type Value = RawChartValue;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a number or string")
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawChartValue::Number(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawChartValue::Number(value as f64))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawChartValue::Number(value as f64))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawChartValue::String(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawChartValue::String(value))
            }
        }

        deserializer.deserialize_any(RawChartValueVisitor)
    }
}

#[derive(Clone)]
struct RawPoint {
    x: RawChartValue,
    y: RawChartValue,
    r: Option<f64>,
    /// chartjs-plugin-datalabels shows a datum's `label` ahead of its coordinates.
    label: Option<Box<serde_json::Value>>,
    /// Read from an array `[x, y, r?, label?]` rather than an object. Chart.js line and
    /// scatter controllers read such an array as a point (`parseArrayData`), but a bar
    /// reads it as a floating bar's `[start, end]` (`parseArrayOrPrimitive`).
    from_array: bool,
    /// The array's length (2 to 4) when `from_array`: a null third or fourth item still
    /// prints as an empty item.
    array_len: u8,
}

impl RawPoint {
    /// JavaScript `'' + array` for a point read from an array.
    fn array_text(&self) -> String {
        let mut parts = vec![raw_value_text(&self.x), raw_value_text(&self.y)];
        if self.array_len >= 3 {
            parts.push(self.r.map(js_number_text).unwrap_or_default());
        }
        if self.array_len >= 4 {
            parts.push(
                self.label
                    .as_deref()
                    .map(chartjs_parsing::js_text)
                    .unwrap_or_default(),
            );
        }
        parts.join(",")
    }
}

/// A point object's fields; [`RawPoint`] also reads them from an array.
#[derive(Deserialize)]
struct RawPointFields {
    x: RawChartValue,
    y: RawChartValue,
    #[serde(default)]
    r: Option<f64>,
    #[serde(default)]
    label: Option<Box<serde_json::Value>>,
}

impl<'de> Deserialize<'de> for RawPoint {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RawPointVisitor;

        impl<'de> Visitor<'de> for RawPointVisitor {
            type Value = RawPoint;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a point object or array")
            }

            fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
            where
                A: de::MapAccess<'de>,
            {
                let fields =
                    RawPointFields::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(RawPoint {
                    x: fields.x,
                    y: fields.y,
                    r: fields.r,
                    label: fields.label,
                    from_array: false,
                    array_len: 0,
                })
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                let x = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let y = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                let r = seq.next_element::<Option<f64>>()?;
                let label = match r {
                    Some(_) => seq.next_element::<Option<Box<serde_json::Value>>>()?,
                    None => None,
                };
                let array_len = 2 + u8::from(r.is_some()) + u8::from(label.is_some());
                Ok(RawPoint {
                    x,
                    y,
                    r: r.flatten(),
                    label: label.flatten(),
                    from_array: true,
                    array_len,
                })
            }
        }

        deserializer.deserialize_any(RawPointVisitor)
    }
}

/// JavaScript `+text` for a value, NaN when it is not a finite number.
pub(super) fn js_string_to_number(text: &str) -> f64 {
    // ECMAScript's StrWhiteSpaceChar: Rust's `trim` set without U+0085, plus U+FEFF.
    let text = text.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
    if text.is_empty() {
        return 0.0;
    }
    let radix = [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ]
    .into_iter()
    .find_map(|(prefix, radix)| text.strip_prefix(prefix).map(|digits| (digits, radix)));
    let number = match radix {
        Some((digits, radix)) if !digits.is_empty() && !digits.starts_with(['+', '-']) => {
            u128::from_str_radix(digits, radix).map_or(f64::NAN, |n| n as f64)
        }
        Some(_) => f64::NAN,
        // Rust also reads `inf` / `nan`, which JavaScript does not.
        None if text
            .bytes()
            .all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) =>
        {
            text.parse::<f64>().unwrap_or(f64::NAN)
        }
        None => f64::NAN,
    };
    if number.is_finite() { number } else { f64::NAN }
}

/// A bar / line dataset's object data laid out by category: Chart.js draws each datum at
/// the category its index coordinate names.
struct CategoryObjects {
    /// Each category's value (NaN: none). A later datum naming the same category wins.
    values: Vec<f64>,
    /// The datum drawn at each category, by data index.
    item_at: Vec<Option<usize>>,
    /// Each category's label text.
    texts: Vec<Option<String>>,
    /// Categories no datum names: a line passes over them.
    absent: Vec<bool>,
    /// Each category's floating bar start (NaN: not a range), when any datum is a range.
    starts: Option<Vec<f64>>,
    /// Every datum in data order, when the data visit the categories out of order or more
    /// than once (no ranges): Chart.js joins a line's points in data order.
    path: Option<Vec<PathVertex>>,
}

/// One datum of a line drawn in data order ([`CategoryObjects::path`]).
struct PathVertex {
    /// Its category; `None` has no position and breaks the line.
    category: Option<usize>,
    value: f64,
    text: Option<String>,
}

impl CategoryObjects {
    fn new(
        objects: Vec<ObjectDatum>,
        positions: &[f64],
        categories: usize,
        temporal: Option<(&str, &TimeOptions)>,
        value_key: &str,
        dataset_index: usize,
    ) -> Result<Self, String> {
        let mut layout = Self {
            values: vec![f64::NAN; categories],
            item_at: vec![None; categories],
            texts: vec![None; categories],
            absent: vec![true; categories],
            starts: None,
            path: None,
        };
        let mut path = Vec::with_capacity(objects.len());
        let mut in_order = true;
        let mut previous: Option<usize> = None;
        for (index, (datum, position)) in objects.into_iter().zip(positions).enumerate() {
            // A datum without a position (null `x`) is not drawn.
            if !position.is_finite() || *position as usize >= categories {
                path.push(PathVertex {
                    category: None,
                    value: f64::NAN,
                    text: datum.text,
                });
                continue;
            }
            let category = *position as usize;
            in_order &= previous.is_none_or(|previous| category > previous);
            previous = Some(category);
            if let Some((start, end)) = datum.range {
                let field = |end: &str| {
                    format!("data.datasets[{dataset_index}].data[{index}].{value_key}{end}")
                };
                let (bar_start, bar_end) = float_bar_ends(
                    float_end_number(start, temporal, || field("[0]"))?,
                    float_end_number(end, temporal, || field("[1]"))?,
                );
                layout
                    .starts
                    .get_or_insert_with(|| vec![f64::NAN; categories])[category] = bar_start;
                layout.values[category] = bar_end;
                layout.item_at[category] = Some(index);
                layout.texts[category] = datum.text;
                layout.absent[category] = false;
                continue;
            }
            if let Some(starts) = layout.starts.as_mut() {
                starts[category] = f64::NAN;
            }
            let value = match datum.value {
                // A linear scale reads a string with `+raw`.
                Some(RawChartValue::String(text)) if temporal.is_none() => {
                    js_string_to_number(&text)
                }
                Some(value) => raw_chart_value_to_number(value, temporal, || {
                    format!("data.datasets[{dataset_index}].data[{index}].{value_key}")
                })?,
                None => f64::NAN,
            };
            path.push(PathVertex {
                category: Some(category),
                value,
                text: datum.text.clone(),
            });
            layout.values[category] = value;
            layout.item_at[category] = Some(index);
            layout.texts[category] = datum.text;
            layout.absent[category] = false;
        }
        if !in_order && layout.starts.is_none() {
            layout.path = Some(path);
        }
        Ok(layout)
    }

    /// Per category, the `"flex"` group of the bar there (Chart.js
    /// `computeFlexCategoryTraits`): it reaches halfway to the pixels of the data before
    /// and after its datum in data order. `positions` are the data's category positions
    /// and `direction` is -1 on a reversed index scale.
    fn flex_spans(&self, positions: &[f64], direction: f64) -> Vec<Option<crate::ir::FlexSpan>> {
        use crate::ir::FlexSpan;
        self.item_at
            .iter()
            .map(|item| {
                let index = (*item)?;
                let at = positions.get(index).copied()?;
                let offset = |neighbour: Option<usize>| {
                    let position = positions.get(neighbour?).copied()?;
                    // A datum without a position has no pixel to measure from. Chart.js
                    // gets NaN there and draws its neighbours nowhere; they are kept and
                    // measured from their other side instead.
                    position.is_finite().then_some((position - at) * direction)
                };
                let previous = offset(index.checked_sub(1));
                let next = offset(index.checked_add(1));
                Some(match (previous, next) {
                    (Some(previous), Some(next)) => FlexSpan::Between {
                        start: previous.min(next) / 2.0,
                        size: (next - previous).abs() / 2.0,
                    },
                    // A missing neighbour mirrors the other one.
                    (Some(one), None) | (None, Some(one)) => FlexSpan::Between {
                        start: -one.abs() / 2.0,
                        size: one.abs(),
                    },
                    (None, None) => FlexSpan::Whole,
                })
            })
            .collect()
    }

    /// The data label texts: per datum in data order, or per category.
    fn label_texts(&self) -> Vec<Option<String>> {
        match &self.path {
            Some(path) => path.iter().map(|vertex| vertex.text.clone()).collect(),
            None => self.texts.clone(),
        }
    }

    /// Per-datum colors (`backgroundColor: [...]`) moved to the categories their data
    /// name, after the dataset-level color at index 0 (read with
    /// `Series::color_index_offset` 1); a single color stays as it is.
    fn by_category<T: Clone>(&self, colors: Vec<T>) -> Vec<T> {
        if colors.len() <= 1 {
            return colors;
        }
        // In data order each vertex is its datum, so the colors keep their indices.
        if let Some(path) = &self.path {
            return std::iter::once(colors[0].clone())
                .chain((0..path.len()).map(|index| colors[index % colors.len()].clone()))
                .collect();
        }
        std::iter::once(colors[0].clone())
            .chain(
                self.item_at
                    .iter()
                    .map(|item| colors[item.unwrap_or(0) % colors.len()].clone()),
            )
            .collect()
    }
}

impl DataField {
    /// 数値配列を IR へ変換する。時間軸なら string/number を epoch milliseconds として解釈する。
    fn into_values(
        self,
        temporal: Option<(&str, &TimeOptions)>,
        dataset_index: usize,
    ) -> Result<Vec<f64>, String> {
        match self {
            DataField::Nums(values) => values
                .into_iter()
                .enumerate()
                .map(|(index, value)| {
                    let Some(value) = value else {
                        return Ok(f64::NAN);
                    };
                    raw_chart_value_to_number(value, temporal, || {
                        format!("data.datasets[{dataset_index}].data[{index}]")
                    })
                })
                .collect(),
            DataField::Floats(_) => Ok(self.into_values_with_starts(temporal, dataset_index)?.0),
            _ => Ok(vec![]),
        }
    }

    /// [`Self::into_values`] that also returns the start of each floating bar (NaN where
    /// the datum is not a range), or `None` when the data has no floating bar.
    fn into_values_with_starts(
        self,
        temporal: Option<(&str, &TimeOptions)>,
        dataset_index: usize,
    ) -> Result<(Vec<f64>, Option<Vec<f64>>), String> {
        let DataField::Floats(items) = self else {
            return Ok((self.into_values(temporal, dataset_index)?, None));
        };
        let mut values = Vec::with_capacity(items.len());
        let mut starts = Vec::with_capacity(items.len());
        for (index, item) in items.into_iter().enumerate() {
            let field = |end: &str| format!("data.datasets[{dataset_index}].data[{index}]{end}");
            let (value, start) = match item {
                FloatDatum::Missing => (f64::NAN, f64::NAN),
                FloatDatum::Value(value) => (
                    float_end_number(Some(value), temporal, || field(""))?,
                    f64::NAN,
                ),
                FloatDatum::Range { start, end, .. } => {
                    let (bar_start, bar_end) = float_bar_ends(
                        float_end_number(start, temporal, || field("[0]"))?,
                        float_end_number(end, temporal, || field("[1]"))?,
                    );
                    (bar_end, bar_start)
                }
            };
            values.push(value);
            starts.push(start);
        }
        Ok((values, Some(starts)))
    }

    /// 点配列なら IR の `Point` へ、数値配列なら空。scatter/bubble の `points` 用。
    fn into_points(
        self,
        x_time: Option<&TimeOptions>,
        y_time: Option<&TimeOptions>,
        dataset_index: usize,
    ) -> Result<Vec<Point>, String> {
        match self {
            DataField::Points(ps) => ps
                .into_iter()
                .enumerate()
                .map(|(index, p)| {
                    Ok(Point {
                        x: raw_chart_value_to_number(
                            p.x,
                            x_time.map(|time| ("options.scales.x", time)),
                            || format!("data.datasets[{dataset_index}].data[{index}].x"),
                        )?,
                        y: raw_chart_value_to_number(
                            p.y,
                            y_time.map(|time| ("options.scales.y", time)),
                            || format!("data.datasets[{dataset_index}].data[{index}].y"),
                        )?,
                        r: p.r,
                    })
                })
                .collect(),
            _ => Ok(vec![]),
        }
    }

    /// Scatter / bubble data on a category index scale: each point's `x` is the category
    /// position `xs[i]` resolved by [`category_point_positions`] (NaN skips the point).
    fn into_category_points(self, xs: &[f64], dataset_index: usize) -> Result<Vec<Point>, String> {
        match self {
            DataField::Points(ps) => ps
                .into_iter()
                .enumerate()
                .map(|(index, p)| {
                    Ok(Point {
                        x: xs.get(index).copied().unwrap_or(f64::NAN),
                        y: raw_chart_value_to_number(p.y, None, || {
                            format!("data.datasets[{dataset_index}].data[{index}].y")
                        })?,
                        r: p.r,
                    })
                })
                .collect(),
            DataField::Nums(values) => values
                .into_iter()
                .enumerate()
                .map(|(index, value)| {
                    let y = match value {
                        Some(value) => raw_chart_value_to_number(value, None, || {
                            format!("data.datasets[{dataset_index}].data[{index}]")
                        })?,
                        None => f64::NAN,
                    };
                    Ok(Point {
                        x: xs.get(index).copied().unwrap_or(f64::NAN),
                        y,
                        r: None,
                    })
                })
                .collect(),
            DataField::Mixed(data) => {
                let objects = mixed_parses_objects(&data);
                data.into_iter()
                    .enumerate()
                    .map(|(index, datum)| {
                        let (y, r) = match datum {
                            Some(RawDatum::Point(point)) if objects => (
                                raw_chart_value_to_number(point.y, None, || {
                                    format!("data.datasets[{dataset_index}].data[{index}].y")
                                })?,
                                point.r,
                            ),
                            Some(RawDatum::Value(value)) if !objects => (
                                raw_chart_value_to_number(value, None, || {
                                    format!("data.datasets[{dataset_index}].data[{index}]")
                                })?,
                                None,
                            ),
                            _ => (f64::NAN, None),
                        };
                        Ok(Point {
                            x: xs.get(index).copied().unwrap_or(f64::NAN),
                            y,
                            r,
                        })
                    })
                    .collect()
            }
            _ => Ok(vec![]),
        }
    }

    /// Boxplot data: each row is an array of samples whose statistics chartjs-chart-boxplot
    /// computes (`asBoxPlotStats`); a null row is a missing box. An all-null flat array
    /// (`data: [null, null]`) arrives as `Nums` because the untagged enum tries it first.
    fn into_box_points(self) -> Vec<crate::ir::BoxPoint> {
        use super::chartjs_boxplot::box_point_from_samples;
        match self {
            DataField::Boxes(rows) => rows
                .into_iter()
                .map(|row| match row {
                    None => crate::ir::BoxPoint::missing(0),
                    Some(values) => {
                        box_point_from_samples(&values.into_iter().map(Some).collect::<Vec<_>>())
                    }
                })
                .collect(),
            DataField::Samples(rows) => rows
                .into_iter()
                .map(|row| match row {
                    None => crate::ir::BoxPoint::missing(0),
                    Some(values) => box_point_from_samples(&values),
                })
                .collect(),
            DataField::Nums(v) if v.iter().all(Option::is_none) => {
                vec![crate::ir::BoxPoint::missing(0); v.len()]
            }
            _ => vec![],
        }
    }

    /// Convert nested groups or an all-null flat array to category sample groups.
    fn into_violin_samples(self) -> Vec<Vec<Option<f64>>> {
        match self {
            DataField::Boxes(groups) => groups
                .into_iter()
                .map(|group| {
                    group
                        .map(|values| values.into_iter().map(Some).collect())
                        .unwrap_or_default()
                })
                .collect(),
            DataField::Samples(groups) => {
                groups.into_iter().map(Option::unwrap_or_default).collect()
            }
            DataField::Nums(groups) if groups.iter().all(Option::is_none) => {
                vec![Vec::new(); groups.len()]
            }
            _ => Vec::new(),
        }
    }
}

fn raw_chart_value_to_number(
    value: RawChartValue,
    temporal: Option<(&str, &TimeOptions)>,
    field: impl FnOnce() -> String,
) -> Result<f64, String> {
    match (value, temporal) {
        (RawChartValue::Number(value), None) if value.is_finite() => Ok(value),
        (RawChartValue::Number(_), None) => Err(format!("{} must be a finite number", field())),
        (RawChartValue::Number(value), Some((_, options))) => {
            parse_epoch_millis(field, value, options).map(|millis| millis as f64)
        }
        (RawChartValue::String(value), Some((_, options))) => {
            let field = field();
            parse_temporal_string(&field, &value, options).map(|millis| millis as f64)
        }
        // A linear scale reads a string with `+raw`: one that is not a number has no value.
        (RawChartValue::String(value), None) => Ok(js_string_to_number(&value)),
    }
}

fn parse_epoch_millis(
    field: impl FnOnce() -> String,
    value: f64,
    options: &TimeOptions,
) -> Result<i64, String> {
    const JS_DATE_LIMIT_MILLIS: f64 = 8.64e15;
    if !value.is_finite() || value.abs() > JS_DATE_LIMIT_MILLIS {
        let shown_field = crate::temporal::bounded_error_fragment(&field());
        let shown_value = crate::temporal::bounded_error_fragment(&value.to_string());
        return Err(format!(
            "field {shown_field} epoch milliseconds are outside the supported date range: {shown_value}"
        ));
    }
    let millis = value.trunc() as i64;
    Ok(round_time(millis, options))
}

fn parse_temporal_string(axis: &str, value: &str, options: &TimeOptions) -> Result<i64, String> {
    let millis = if let Some(format) = options.parser.as_deref() {
        crate::temporal::parse_custom_format_millis(axis, value, format)?
    } else {
        crate::temporal::parse_rfc3339_millis(axis, value)?
    };
    Ok(round_time(millis, options))
}

/// `TimeScale.parse` rounding by `time.round`: weeks start on `isoWeekday` when it is set.
fn round_time(millis: i64, options: &TimeOptions) -> i64 {
    match (options.round, options.week_start) {
        (Some(TimeUnit::Week), Some(day)) => crate::temporal::date_fns::start_of_week(millis, day),
        (Some(unit), _) => crate::temporal::round_timestamp(millis, unit),
        (None, _) => millis,
    }
}

/// A scale's `min` / `max`. A time scale parses it like its data (`TimeScale.parse`):
/// epoch milliseconds or a date string read by the adapter (`parser`, else ISO 8601), then
/// rounded by `time.round`. A bound the adapter cannot read is `null` and leaves the scale
/// unbounded; strict mode rejects it. Other scales read it with `+raw`.
fn scale_bound(
    bound: Option<&ScaleBound>,
    time: Option<&TimeOptions>,
    field: &str,
    strict: bool,
) -> Result<Option<f64>, String> {
    let Some(bound) = bound else {
        return Ok(None);
    };
    let Some(time) = time else {
        return Ok(bound.number());
    };
    let millis = match bound {
        // `TimeScale.parse` keeps a finite number as it is: without `time.round` its
        // fraction stays (`x < max` then still keeps a point a fraction past the bound).
        ScaleBound::Number(value) if time.round.is_none() => {
            parse_epoch_millis(|| field.to_string(), *value, time).map(|_| *value)
        }
        ScaleBound::Number(value) => {
            parse_epoch_millis(|| field.to_string(), *value, time).map(|millis| millis as f64)
        }
        ScaleBound::Label(text) => {
            parse_temporal_string(field, text, time).map(|millis| millis as f64)
        }
    };
    match millis {
        Ok(millis) => Ok(Some(millis)),
        Err(error) if strict => Err(error),
        Err(_) => Ok(None),
    }
}

/// `min` / `max` of a time scale given as raw options, read like [`scale_bound`].
/// Options that do not deserialize leave both unset; the chart parser reports them.
pub(super) fn time_scale_bounds(
    scale: &serde_json::Map<String, serde_json::Value>,
    path: &str,
    strict: bool,
) -> Result<(Option<f64>, Option<f64>), String> {
    let Ok(options) =
        serde_json::from_value::<AxisOptions>(serde_json::Value::Object(scale.clone()))
    else {
        return Ok((None, None));
    };
    let time = axis_time_options(Some(&options));
    Ok((
        scale_bound(
            options.min.as_ref(),
            time.as_ref(),
            &format!("{path}.min"),
            strict,
        )?,
        scale_bound(
            options.max.as_ref(),
            time.as_ref(),
            &format!("{path}.max"),
            strict,
        )?,
    ))
}

/// The time scale's `suggestedMin` / `suggestedMax` in epoch milliseconds, parsed as its
/// `min` / `max` are ([`time_scale_bounds`]).
pub(super) fn time_scale_suggested_bounds(
    scale: &serde_json::Map<String, serde_json::Value>,
    path: &str,
    strict: bool,
) -> Result<(Option<f64>, Option<f64>), String> {
    let Ok(options) =
        serde_json::from_value::<AxisOptions>(serde_json::Value::Object(scale.clone()))
    else {
        return Ok((None, None));
    };
    let time = axis_time_options(Some(&options));
    Ok((
        scale_bound(
            options.suggested_min.as_ref(),
            time.as_ref(),
            &format!("{path}.suggestedMin"),
            strict,
        )?,
        scale_bound(
            options.suggested_max.as_ref(),
            time.as_ref(),
            &format!("{path}.suggestedMax"),
            strict,
        )?,
    ))
}

/// Each label's only index, or `None` when the label is duplicated.
type CategoryLabelLookup = std::collections::HashMap<String, Option<usize>>;

fn category_label_lookup(labels: &[String]) -> CategoryLabelLookup {
    let mut lookup = CategoryLabelLookup::with_capacity(labels.len());
    for (index, label) in labels.iter().enumerate() {
        lookup
            .entry(label.clone())
            .and_modify(|first| *first = None)
            .or_insert(Some(index));
    }
    lookup
}

/// Category positions of a scatter / bubble dataset's points, as Chart.js
/// `CategoryScale.parse` resolves them: a string `x` names its label (an unknown one is
/// appended to `labels`, a duplicated one falls back to the data index), a number `x`
/// takes the data index, and the position is clamped to the labels. Primitive data sit at
/// their data index while it has a label. NaN marks a point that is not drawn.
fn category_point_positions(
    labels: &mut Vec<String>,
    lookup: &mut CategoryLabelLookup,
    data: &DataField,
) -> Vec<f64> {
    match data {
        DataField::Points(points) => points
            .iter()
            .enumerate()
            .map(|(index, point)| category_point_position(labels, lookup, index, &point.x))
            .collect(),
        DataField::Mixed(data) if mixed_parses_objects(data) => data
            .iter()
            .enumerate()
            .map(|(index, datum)| match datum {
                Some(RawDatum::Point(point)) => {
                    category_point_position(labels, lookup, index, &point.x)
                }
                _ => f64::NAN,
            })
            .collect(),
        DataField::Mixed(data) => data
            .iter()
            .enumerate()
            .map(|(index, datum)| match datum {
                Some(RawDatum::Value(_)) if index < labels.len() => index as f64,
                _ => f64::NAN,
            })
            .collect(),
        DataField::Nums(values) => (0..values.len())
            .map(|index| {
                if index < labels.len() {
                    index as f64
                } else {
                    f64::NAN
                }
            })
            .collect(),
        _ => vec![],
    }
}

/// The category position of one point object, as [`category_point_positions`] describes.
fn category_point_position(
    labels: &mut Vec<String>,
    lookup: &mut CategoryLabelLookup,
    index: usize,
    x: &RawChartValue,
) -> f64 {
    let position = match x {
        RawChartValue::String(label) if labels.get(index) == Some(label) => index,
        RawChartValue::String(label) => match lookup.get(label) {
            None => {
                labels.push(label.clone());
                lookup.insert(label.clone(), Some(labels.len() - 1));
                labels.len() - 1
            }
            Some(Some(first)) => *first,
            // A duplicated label is ambiguous: Chart.js keeps the data index.
            Some(None) => index,
        },
        RawChartValue::Number(value) if value.is_nan() => return f64::NAN,
        RawChartValue::Number(_) => index,
    };
    position.min(labels.len().saturating_sub(1)) as f64
}

fn labels_to_categories(
    labels: Vec<RawChartValue>,
    temporal_index: bool,
) -> Result<Vec<String>, String> {
    labels
        .into_iter()
        .enumerate()
        .map(|(index, value)| match value {
            RawChartValue::String(value) => Ok(value),
            RawChartValue::Number(value) if temporal_index && value.is_finite() => {
                Ok(crate::num::fmt_num(value))
            }
            RawChartValue::Number(_) => Err(format!(
                "data.labels[{index}] must be a string unless its index axis is temporal"
            )),
        })
        .collect()
}

/// Options of the index scale `axis` (`"x"` or `"y"`).
fn index_scale_options<'a>(scales: Option<&'a RawScales>, axis: &str) -> Option<&'a AxisOptions> {
    scales.and_then(|scales| match axis {
        "x" => scales.x.as_ref(),
        _ => scales.y.as_ref(),
    })
}

/// Chart.js `CategoryScale.parse` for a `min` / `max` option: a label names its index (an
/// unknown label is appended to the labels, as `findOrAddLabel` does, and a repeated one
/// leaves the bound unset) and a number is a label index, rounded and clamped to the
/// labels.
fn category_bound(bound: &ScaleBound, categories: &mut Vec<String>) -> Option<usize> {
    let index = match bound {
        ScaleBound::Number(value) if value.is_finite() => (value + 0.5).floor(),
        ScaleBound::Number(_) => return None,
        ScaleBound::Label(label) => {
            let mut matches = categories
                .iter()
                .enumerate()
                .filter(|(_, c)| *c == label)
                .map(|(index, _)| index);
            match (matches.next(), matches.next()) {
                (Some(index), None) => index as f64,
                // `findOrAddLabel` cannot tell which of repeated labels is meant and returns
                // the raw string, which `validIndex` reads as a number: a numeric label is
                // an index, any other leaves the bound unset.
                (Some(_), Some(_)) => (bound.number()? + 0.5).floor(),
                (None, _) => {
                    categories.push(label.clone());
                    (categories.len() - 1) as f64
                }
            }
        }
    };
    let last = categories.len().checked_sub(1)?;
    Some(index.clamp(0.0, last as f64) as usize)
}

/// Keeps only the categories from the index scale's `min` to its `max`, as Chart.js does:
/// the ticks run over that range, values outside it fall outside the chart area (where
/// they are clipped away), and the value scales are fitted to the values inside it.
/// Returns the index of the first category kept (0 when nothing is cut).
fn apply_category_window(
    categories: &mut Vec<String>,
    series: &mut [Series],
    min: Option<&ScaleBound>,
    max: Option<&ScaleBound>,
) -> usize {
    if min.is_none() && max.is_none() {
        return 0;
    }
    let lo = min.and_then(|bound| category_bound(bound, categories));
    let hi = max.and_then(|bound| category_bound(bound, categories));
    let Some(last) = categories.len().checked_sub(1) else {
        return 0;
    };
    let (lo, hi) = (lo.unwrap_or(0), hi.unwrap_or(last));
    if lo > hi {
        // Chart.js builds no ticks and shows no data for an empty range.
        categories.clear();
        for s in series.iter_mut() {
            s.values.clear();
            s.past_label_values.clear();
            s.flex_spans = None;
            s.bar_starts = None;
            s.points.clear();
            s.violin_samples.clear();
            s.box_points.clear();
            if let Some(label) = s.data_label.as_mut() {
                label.texts.clear();
            }
            if let Some(style) = s.line_style.as_mut() {
                style.absent_categories.clear();
            }
        }
        return 0;
    }
    if lo == 0 && hi == last {
        return 0;
    }
    let labelled = categories.len();
    categories.truncate(hi + 1);
    categories.drain(..lo);
    for s in series.iter_mut() {
        // A line keeps the values past the window: Chart.js draws it on from the last point
        // before `min` and shapes its curve with the neighbors past both ends. Values past
        // the labels have no index (`parse` gives null) and take no part.
        if s.points.is_empty()
            && let Some(style) = s.line_style.as_mut()
        {
            let end = s.values.len().min(labelled);
            let absent = |range: std::ops::Range<usize>| -> Vec<bool> {
                if style.absent_categories.is_empty() {
                    return Vec::new();
                }
                range
                    .map(|i| style.absent_categories.get(i).copied().unwrap_or(false))
                    .collect()
            };
            let before_absent = absent(0..lo.min(end));
            let after_absent = absent((hi + 1).min(end)..end);
            style.window_context = Some(Box::new(crate::ir::CategoryWindowContext {
                before: s.values[..lo.min(end)].to_vec(),
                after: s.values.get(hi + 1..end).unwrap_or_default().to_vec(),
                before_absent,
                after_absent,
            }));
        }
        s.values = window(&s.values, lo, hi);
        // A value past the labels has index `null`, which `getMinMax` skips below a
        // user `min` above the first label (`otherMin > null`).
        if lo > 0 {
            s.past_label_values.clear();
        }
        if let Some(starts) = s.bar_starts.as_mut() {
            **starts = window(starts, lo, hi);
        }
        if let Some(spans) = s.flex_spans.as_mut() {
            **spans = window(spans, lo, hi);
        }
        s.violin_samples = window(&s.violin_samples, lo, hi);
        s.box_points = window(&s.box_points, lo, hi);
        if let Some(label) = s.data_label.as_mut() {
            label.texts = window(&label.texts, lo, hi);
        }
        if let Some(style) = s.line_style.as_mut()
            && !style.absent_categories.is_empty()
        {
            style.absent_categories = window(&style.absent_categories, lo, hi);
        }
        // Point colors stay at their data index; dataset-level colors stay index 0.
        if s.points.is_empty() {
            s.color_index_offset += lo;
            continue;
        }
        // Category scatter / bubble points are kept by position, so their colors are
        // gathered after the dataset-level color at index 0.
        let kept: Vec<usize> = s
            .points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.x >= lo as f64 && p.x <= hi as f64)
            .map(|(index, _)| index + s.color_index_offset)
            .collect();
        fn gather<T: Clone>(values: &mut Vec<T>, kept: &[usize]) {
            if values.len() > 1 {
                *values = std::iter::once(values[0].clone())
                    .chain(
                        kept.iter()
                            .map(|&index| values[index % values.len()].clone()),
                    )
                    .collect();
            }
        }
        gather(&mut s.fill, &kept);
        gather(&mut s.stroke, &kept);
        if let Some(style) = s.line_style.as_mut() {
            gather(&mut style.points.fill, &kept);
            gather(&mut style.points.stroke, &kept);
            gather(&mut style.points.border_width, &kept);
            gather(&mut style.points.radius, &kept);
            gather(&mut style.points.rotation, &kept);
            gather(&mut style.points.style, &kept);
        }
        s.color_index_offset = 1;
        s.points.retain(|p| p.x >= lo as f64 && p.x <= hi as f64);
        for p in &mut s.points {
            p.x -= lo as f64;
        }
    }
    lo
}

/// The entries `lo..=hi` of per-category data, as far as it reaches.
fn window<T: Clone>(items: &[T], lo: usize, hi: usize) -> Vec<T> {
    let end = (hi + 1).min(items.len());
    items.get(lo..end).map(<[T]>::to_vec).unwrap_or_default()
}

/// chart.js の「スカラ or 配列」を許容する untagged ヘルパ。
#[derive(Deserialize)]
#[serde(untagged)]
enum ScalarOrArray<T> {
    One(T),
    Many(Vec<T>),
}

impl<T: Clone> ScalarOrArray<T> {
    fn into_vec(self) -> Vec<T> {
        match self {
            ScalarOrArray::One(v) => vec![v],
            ScalarOrArray::Many(v) => v,
        }
    }
}

// ---------------------------------------------------------------------------
// schema → IR ヘルパ
//
// `options.scales.<axis>` の typed オプション(schema::common)を、IR の
// `AxisTitle` / `AxisGrid` / `AxisBorder` へ変換する純関数群。
// `ChartSpec` 構築時に `axis_from` 経路で呼び出される。
// ---------------------------------------------------------------------------

/// `axis.type == "logarithmic"` かどうかを判定する。それ以外の値
/// (`"category"`/`"time"`/`"linear"` やタイポ、未指定)は false 扱い。
fn is_logarithmic(opts: Option<&AxisOptions>) -> bool {
    opts.and_then(|a| a.r#type.as_deref()) == Some("logarithmic")
}

fn axis_scale_kind(opts: Option<&AxisOptions>) -> ScaleKind {
    match opts.and_then(|axis| axis.r#type.as_deref()) {
        Some("logarithmic") => ScaleKind::Logarithmic,
        Some("time") => ScaleKind::Time,
        Some("timeseries") => ScaleKind::Timeseries,
        _ => ScaleKind::Linear,
    }
}

fn axis_is_temporal(opts: Option<&AxisOptions>) -> bool {
    matches!(
        opts.and_then(|axis| axis.r#type.as_deref()),
        Some("time" | "timeseries")
    )
}

fn time_unit_from_schema(unit: SchemaTimeUnit) -> TimeUnit {
    match unit {
        SchemaTimeUnit::Millisecond => TimeUnit::Millisecond,
        SchemaTimeUnit::Second => TimeUnit::Second,
        SchemaTimeUnit::Minute => TimeUnit::Minute,
        SchemaTimeUnit::Hour => TimeUnit::Hour,
        SchemaTimeUnit::Day => TimeUnit::Day,
        SchemaTimeUnit::Week => TimeUnit::Week,
        SchemaTimeUnit::Month => TimeUnit::Month,
        SchemaTimeUnit::Quarter => TimeUnit::Quarter,
        SchemaTimeUnit::Year => TimeUnit::Year,
    }
}

fn time_options_from(opts: Option<&AxisOptions>) -> Option<TimeOptions> {
    let raw = opts?.time.as_ref()?;
    let display_formats = raw
        .display_formats
        .as_ref()
        .map(|formats: &TimeDisplayFormats| {
            [
                (SchemaTimeUnit::Millisecond, formats.millisecond.as_ref()),
                (SchemaTimeUnit::Second, formats.second.as_ref()),
                (SchemaTimeUnit::Minute, formats.minute.as_ref()),
                (SchemaTimeUnit::Hour, formats.hour.as_ref()),
                (SchemaTimeUnit::Day, formats.day.as_ref()),
                (SchemaTimeUnit::Week, formats.week.as_ref()),
                (SchemaTimeUnit::Month, formats.month.as_ref()),
                (SchemaTimeUnit::Quarter, formats.quarter.as_ref()),
                (SchemaTimeUnit::Year, formats.year.as_ref()),
            ]
            .into_iter()
            .filter_map(|(unit, format)| {
                format.map(|format| (time_unit_from_schema(unit), format.clone()))
            })
            .collect()
        })
        .unwrap_or_default();
    Some(TimeOptions {
        unit: raw.unit.map(time_unit_from_schema),
        min_unit: raw.min_unit.map(time_unit_from_schema),
        parser: raw.parser.clone(),
        round: raw.round.map(time_unit_from_schema),
        display_formats,
        week_start: raw.iso_weekday.and_then(IsoWeekday::week_start),
    })
}

fn axis_time_options(opts: Option<&AxisOptions>) -> Option<TimeOptions> {
    if !axis_is_temporal(opts) {
        return None;
    }
    Some(time_options_from(opts).unwrap_or_default())
}

fn parse_temporal_labels(
    labels: &[RawChartValue],
    axis: &str,
    options: &TimeOptions,
) -> Result<Vec<i64>, String> {
    labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let field = format!("{axis}.data.labels[{index}]");
            match label {
                RawChartValue::Number(value) => {
                    parse_epoch_millis(|| field.clone(), *value, options)
                }
                RawChartValue::String(value) => parse_temporal_string(&field, value, options),
            }
        })
        .collect()
}

/// `axis.title` を IR の [`AxisTitle`] に変換する。
///
/// 以下のいずれかで [`None`] を返す:
/// - `opts` 自体が [`None`]
/// - `display` が `Some(true)` でない (Chart.js の既定は非表示)
/// - `text` が [`None`] または空文字 (描画すべき文字列がない)
///
/// `align` は schema の [`SchemaAxisTitleAlign`] を IR の
/// [`crate::ir::AxisTitleAlign`] にマップする。指定なしは `Center`。
///
/// The title box follows Chart.js: the font defaults to the chart font (`theme`), the
/// line height to 1.2 em (`font.lineHeight`) and the padding to 4px above and below.
fn axis_title_from(opts: Option<&AxisTitleOptions>, theme: &Theme) -> Option<AxisTitle> {
    let o = opts?;
    // Chart.js scale titles default to `display: false`: a title needs `display: true`.
    if o.display != Some(true) {
        return None;
    }
    let lines: Vec<&str> = match o.text.as_ref()? {
        crate::schema::common::ScalarOrArray::One(text) => vec![text.as_str()],
        crate::schema::common::ScalarOrArray::Many(lines) => {
            lines.iter().map(String::as_str).collect()
        }
    };
    if lines.is_empty() || lines == [""] {
        return None;
    }
    // `fillText` draws a newline inside an entry as a space, so only the entries split
    // the title into lines.
    let text = if lines.len() > 1 {
        lines
            .iter()
            .map(|line| line.replace(['\n', '\r'], " "))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        lines[0].to_string()
    };
    let align = match o.align {
        Some(SchemaAxisTitleAlign::Start) => AxisTitleAlign::Start,
        Some(SchemaAxisTitleAlign::End) => AxisTitleAlign::End,
        _ => AxisTitleAlign::Center,
    };
    let font_size = o.font.as_ref().and_then(|f| f.size);
    // The size the title is drawn at (see `layout::common::axis_title_font`).
    let resolved_size = font_size
        .filter(|size| size.is_finite() && *size > 0.0)
        .unwrap_or(theme.font_size);
    let (padding_top, padding_bottom) = axis_title_padding(o.padding.as_ref());
    Some(AxisTitle {
        text: text.to_string(),
        color: o.color.as_deref().and_then(parse_color),
        font_size,
        align,
        font_family: o.font.as_ref().and_then(|font| font.family.clone()),
        font_weight: o.font.as_ref().and_then(|font| font_weight(&font.weight)),
        font_style: o.font.as_ref().and_then(|font| font.style.clone()),
        chartjs: Some(ChartJsAxisTitleMetrics {
            line_height: resolve_title_line_height(
                o.font.as_ref().and_then(|font| font.line_height.as_ref()),
                resolved_size,
            ),
            padding_top,
            padding_bottom,
            lines: lines.len(),
        }),
    })
}

/// Chart.js scale `title.padding` (top, bottom). A number pads both sides; an object
/// sets `top` / `bottom`, and a side it leaves out (or sets to something that is not a
/// non-negative number) keeps the 4px default, since Chart.js merges it over the
/// default `{top: 4, bottom: 4}`.
fn axis_title_padding(raw: Option<&serde_json::Value>) -> (f64, f64) {
    const DEFAULT: f64 = 4.0;
    let valid = |value: Option<&serde_json::Value>| {
        value
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(|value| value.min(crate::guard::DEFAULT_MAX_DIMENSION_PX))
    };
    match raw {
        Some(value @ serde_json::Value::Number(_)) => {
            let padding = valid(Some(value)).unwrap_or(DEFAULT);
            (padding, padding)
        }
        Some(serde_json::Value::Object(sides)) => (
            valid(sides.get("top")).unwrap_or(DEFAULT),
            valid(sides.get("bottom")).unwrap_or(DEFAULT),
        ),
        _ => (DEFAULT, DEFAULT),
    }
}

/// `axis.grid` を IR の [`AxisGrid`] に変換する。
///
/// - `opts` が [`None`] のときは [`AxisGrid::default()`] (display=true, width=1.0)
/// - v1 仕様: `drawOnChartArea=false` は `display=false` と同義として扱う
///   (chart area 外だけに grid を残す挙動は v1 で未サポート)
/// - `color` / `line_width` の [`ScalarOrArray`] は先頭要素だけを見る
///   (per-tick 配列は v1 未描画; 受理のみ)
/// - `tickColor` / `tickWidth` も scalar/array を受け付け、配列は先頭値だけ使う
/// - tick 色/幅の未指定値は grid の色/幅を描画時に継承する
///
/// `default_offset` is Chart.js's `grid.offset` default for the scale: on for the index
/// scale of a bar chart or of bar datasets.
fn axis_grid_from(opts: Option<&GridLineOptions>, default_offset: bool) -> AxisGrid {
    use crate::schema::common::ScalarOrArray;
    // Chart.js draws tick marks (`grid.drawTicks`, default true) unless the grid is off.
    let defaults = AxisGrid {
        draw_ticks: true,
        offset: default_offset,
        ..AxisGrid::default()
    };
    let Some(g) = opts else {
        return defaults;
    };
    let display =
        g.display.unwrap_or(defaults.display) && g.draw_on_chart_area.unwrap_or(defaults.display);
    let color = match &g.color {
        Some(ScalarOrArray::One(s)) => parse_color(s),
        Some(ScalarOrArray::Many(v)) => v.first().and_then(|s| parse_color(s)),
        None => defaults.color,
    };
    let line_width = match &g.line_width {
        Some(ScalarOrArray::One(w)) => *w,
        Some(ScalarOrArray::Many(v)) => *v.first().unwrap_or(&defaults.line_width),
        None => defaults.line_width,
    };
    let tick_color = match &g.tick_color {
        Some(ScalarOrArray::One(s)) => parse_color(s),
        Some(ScalarOrArray::Many(v)) => v.first().and_then(|s| parse_color(s)),
        None => defaults.tick_color,
    };
    let tick_width = match &g.tick_width {
        Some(ScalarOrArray::One(w)) => Some(*w),
        Some(ScalarOrArray::Many(v)) => v.first().copied(),
        None => defaults.tick_width,
    };
    // Tick marks belong to the grid: `grid.display: false` hides them too, while
    // `drawOnChartArea: false` keeps them. Chart.js keeps the tick length in the label
    // spacing either way (`getTickMarkLength` only reads `drawTicks`).
    AxisGrid {
        display,
        color,
        line_width,
        draw_ticks: g.draw_ticks.unwrap_or(defaults.draw_ticks),
        tick_marks_hidden: g.display == Some(false),
        tick_color,
        tick_width,
        tick_length: g.tick_length.unwrap_or(defaults.tick_length),
        offset: g.offset.unwrap_or(defaults.offset),
    }
}

/// `axis.border` を IR の [`AxisBorder`] に変換する。
///
/// `opts` が [`None`] のときは [`AxisBorder::default()`]。値ごとの既定値は
/// `display=true` / `width=1.0` / `dash=[]` / `color=None`。
fn axis_border_from(opts: Option<&AxisBorderOptions>) -> AxisBorder {
    let Some(b) = opts else {
        return AxisBorder::default();
    };
    AxisBorder {
        display: b.display.unwrap_or(true),
        color: b.color.as_deref().and_then(parse_color),
        width: b.width.unwrap_or(1.0),
        dash: b.dash.clone().unwrap_or_default(),
    }
}

/// Scale-level Chart.js options that apply to a whole axis.
trait ScaleLevelOptions {
    /// Chart.js `scales.<id>.display: false`: the scale keeps its domain but draws nothing
    /// (labels, grid, tick marks, border, title) and takes no room.
    fn hidden_unless_displayed(self, opts: Option<&AxisOptions>) -> Self;
    /// Chart.js `scales.<id>.reverse`, on scales that can run backwards. Also records
    /// whether `min` / `max` were given at all (see `AxisTickOptions::min_set`).
    fn reversed_if(self, opts: Option<&AxisOptions>, supported: bool) -> Self;
    /// Chart.js `scales.<id>.grace` (only linear scales use it).
    fn graced(self, opts: Option<&AxisOptions>) -> Self;
}

/// Reads Chart.js `grace` the way its `toDimension` helper does: a string ending in `%`
/// is a percentage, anything else a number. `None` when it is not a finite number.
fn axis_grace(option: &AxisGraceOption) -> Option<AxisGrace> {
    match option {
        AxisGraceOption::Value(value) => value.is_finite().then_some(AxisGrace::Value(*value)),
        AxisGraceOption::Text(text) => {
            let text = text.trim();
            if let Some(percent) = text.strip_suffix('%') {
                percent
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .map(AxisGrace::Percent)
            } else {
                text.parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .map(AxisGrace::Value)
            }
        }
    }
}

impl ScaleLevelOptions for AxisSpec {
    fn graced(mut self, opts: Option<&AxisOptions>) -> Self {
        self.ticks.grace = opts.and_then(|a| a.grace.as_ref()).and_then(axis_grace);
        self
    }

    fn reversed_if(mut self, opts: Option<&AxisOptions>, supported: bool) -> Self {
        self.ticks.reverse = supported && opts.and_then(|a| a.reverse) == Some(true);
        self.ticks.min_set = opts.is_some_and(|a| a.min.is_some());
        self.ticks.max_set = opts.is_some_and(|a| a.max.is_some());
        self
    }

    fn hidden_unless_displayed(mut self, opts: Option<&AxisOptions>) -> Self {
        if opts.and_then(|a| a.display) == Some(false) {
            self.ticks.scale_hidden = true;
            self.title = None;
            self.grid.display = false;
            self.grid.draw_ticks = false;
            self.border.display = false;
            self.ticks.hide_labels = true;
        }
        self
    }
}

/// Chart.js `scales.r` look and tick options over the chart kind's defaults.
/// Non-strict `scales.r`: keep each key (and each key of a nested option object) that
/// parses by itself, and leave out the rest. `None` when `r` is not an object.
fn lenient_radial_axis(value: &serde_json::Value) -> Option<RawRadialAxis> {
    fn parses(key: &str, value: &serde_json::Value) -> bool {
        let mut probe = serde_json::Map::new();
        probe.insert(key.to_string(), value.clone());
        serde_json::from_value::<RawRadialAxis>(serde_json::Value::Object(probe)).is_ok()
    }
    let object = value.as_object()?;
    let mut kept = serde_json::Map::new();
    for (key, value) in object {
        if parses(key, value) {
            kept.insert(key.clone(), value.clone());
            continue;
        }
        let Some(inner) = value.as_object() else {
            continue;
        };
        let mut nested = serde_json::Map::new();
        for (inner_key, inner_value) in inner {
            let mut single = serde_json::Map::new();
            single.insert(inner_key.clone(), inner_value.clone());
            if parses(key, &serde_json::Value::Object(single)) {
                nested.insert(inner_key.clone(), inner_value.clone());
            }
        }
        kept.insert(key.clone(), serde_json::Value::Object(nested));
    }
    serde_json::from_value(serde_json::Value::Object(kept)).ok()
}

fn radial_scale_style(r: &RawRadialAxis, kind: &ChartKind) -> RadialScaleStyle {
    let mut style = RadialScaleStyle::for_kind(kind);
    let color = |value: &Option<String>| value.as_deref().and_then(parse_color);
    let finite = |value: Option<f64>| value.filter(|v| v.is_finite());
    if let Some(display) = r.display {
        style.display = display;
    }
    if let Some(reverse) = r.reverse {
        style.reverse = reverse;
    }
    if let Some(angle) = finite(r.start_angle) {
        // Chart.js normalizes every index angle, so only the angle modulo 360° matters.
        style.start_angle = angle.rem_euclid(360.0);
    }
    if let Some(lines) = &r.angle_lines {
        style.angle_lines.display = lines.display.unwrap_or(style.angle_lines.display);
        style.angle_lines.color = color(&lines.color);
        if let Some(width) = finite(lines.line_width) {
            style.angle_lines.line_width = width;
        }
    }
    if let Some(grid) = &r.grid {
        style.grid.display = grid.display.unwrap_or(style.grid.display);
        style.grid.color = color(&grid.color);
        if let Some(width) = finite(grid.line_width) {
            style.grid.line_width = width;
        }
        style.circular = grid.circular.unwrap_or(style.circular);
    }
    if let Some(labels) = &r.point_labels {
        let point = &mut style.point_labels;
        point.display = labels.display.unwrap_or(point.display);
        point.color = color(&labels.color);
        if let Some(font) = &labels.font {
            if let Some(size) = finite(font.size).filter(|size| *size > 0.0) {
                point.font_size = size;
            }
            point.font_family = font.family.clone();
            point.font_weight = font_weight(&font.weight);
            point.font_style = font.style.clone();
        }
        if let Some(padding) = finite(labels.padding) {
            point.padding = padding;
        }
        point.centered = labels.center_point_labels.unwrap_or(point.centered);
        point.backdrop = color(&labels.backdrop_color);
        if let Some(padding) = finite(labels.backdrop_padding) {
            point.backdrop_padding = padding;
        }
    }
    if let Some(ticks) = &r.ticks {
        let options = &mut style.ticks;
        options.hide_labels = ticks.display == Some(false);
        options.step_size = finite(ticks.step_size).filter(|step| *step > 0.0);
        options.max_ticks_limit = ticks
            .max_ticks_limit
            .map(|limit| limit as usize)
            .filter(|limit| *limit > 0);
        options.count = ticks
            .count
            .map(|count| count as usize)
            .filter(|count| *count >= 1);
        options.precision = ticks.precision.map(usize::from);
        options.format = ticks.format.as_ref().map(number_format);
        options.label_color = color(&ticks.color);
        if let Some(font) = &ticks.font {
            options.label_font_size = finite(font.size).filter(|size| *size > 0.0);
            options.label_font_family = font.family.clone();
            options.label_font_weight = font_weight(&font.weight);
            options.label_font_style = font.style.clone();
        }
        if ticks.show_label_backdrop == Some(false) {
            style.tick_backdrop = None;
        } else if let Some(backdrop) = color(&ticks.backdrop_color) {
            style.tick_backdrop = Some(backdrop);
        }
        if let Some(padding) = finite(ticks.backdrop_padding) {
            style.tick_backdrop_padding = padding;
        }
    }
    style
}

/// `axis.ticks` の線形数値目盛オプションを IR に変換する。
fn axis_ticks_from(opts: Option<&ScaleTicksOptions>) -> AxisTickOptions {
    let Some(ticks) = opts else {
        return AxisTickOptions {
            max_ticks_limit: Some(11),
            label_padding: Some(CHARTJS_TICK_PADDING),
            label_layout: Some(TickLabelLayout::default()),
            ..AxisTickOptions::default()
        };
    };
    let defaults = TickLabelLayout::default();
    let label_layout = TickLabelLayout {
        min_rotation: ticks.min_rotation.unwrap_or(defaults.min_rotation),
        max_rotation: ticks.max_rotation.unwrap_or(defaults.max_rotation),
        auto_skip: ticks.auto_skip.unwrap_or(defaults.auto_skip),
        auto_skip_padding: ticks
            .auto_skip_padding
            .unwrap_or(defaults.auto_skip_padding),
        sample_size: ticks.sample_size.map(|size| size as usize),
    };
    let step_size = ticks
        .step_size
        .filter(|step| step.is_finite() && *step > 0.0);
    let auto_skip_limit = ticks
        .max_ticks_limit
        .map(|limit| limit as usize)
        .filter(|limit| *limit > 0);
    let max_ticks_limit = auto_skip_limit.or_else(|| step_size.is_none().then_some(11));
    let format = ticks.format.as_ref().map(number_format);
    AxisTickOptions {
        scale_hidden: false,
        time_labels: Vec::new(),
        step_size,
        max_ticks_limit,
        auto_skip_limit,
        count: ticks
            .count
            .map(|count| count as usize)
            .filter(|count| *count >= 1),
        precision: ticks.precision.map(usize::from),
        format,
        // Chart.js `ticks.includeBounds: false` keeps a hard `min` / `max` off the tick
        // list unless it falls on the tick step.
        omit_bound_ticks: ticks.include_bounds == Some(false),
        major_enabled: ticks
            .major
            .as_ref()
            .is_some_and(|major| major.enabled == Some(true)),
        major_disabled: ticks
            .major
            .as_ref()
            .is_some_and(|major| major.enabled == Some(false)),
        time_source: match ticks.source {
            None | Some(TimeTickSourceSpec::Auto) => crate::ir::TimeTickSource::Auto,
            Some(TimeTickSourceSpec::Data) => crate::ir::TimeTickSource::Data,
            Some(TimeTickSourceSpec::Labels) => crate::ir::TimeTickSource::Labels,
        },
        point_labels: Vec::new(),
        label_color: ticks.color.as_deref().and_then(parse_color),
        label_font_size: ticks.font.as_ref().and_then(|font| font.size),
        label_font_family: ticks.font.as_ref().and_then(|font| font.family.clone()),
        label_font_weight: ticks
            .font
            .as_ref()
            .and_then(|font| font_weight(&font.weight)),
        label_font_style: ticks.font.as_ref().and_then(|font| font.style.clone()),
        hide_labels: ticks.display == Some(false),
        reverse: false,
        min_set: false,
        max_set: false,
        grace: None,
        label_padding: Some(ticks.padding.unwrap_or(CHARTJS_TICK_PADDING)),
        label_layout: Some(label_layout),
        mirror: ticks.mirror == Some(true),
        cross_align: match ticks.cross_align {
            None | Some(TickCrossAlignSpec::Near) => TickCrossAlign::Near,
            Some(TickCrossAlignSpec::Center) => TickCrossAlign::Center,
            Some(TickCrossAlignSpec::Far) => TickCrossAlign::Far,
        },
        align: match ticks.align {
            None | Some(TickAlignSpec::Center) => TickAlign::Center,
            Some(TickAlignSpec::Start) => TickAlign::Start,
            Some(TickAlignSpec::End) => TickAlign::End,
            Some(TickAlignSpec::Inner) => TickAlign::Inner,
        },
        vega: None,
        vega_guides: false,
        vega_look: None,
        vega_scale: None,
        vega_stack: None,
        vega_fixed: None,
        vega_range: None,
        vega_band: None,
        vega_parts: None,
    }
}

/// Chart.js `ticks.format` (`Intl.NumberFormat` options) as a tick format.
fn number_format(format: &NumberFormatOptions) -> AxisTickFormat {
    AxisTickFormat {
        minimum_fraction_digits: format.minimum_fraction_digits,
        maximum_fraction_digits: format.maximum_fraction_digits,
        notation: format.notation.map(|notation| match notation {
            NumberFormatNotation::Standard => AxisTickNotation::Standard,
            NumberFormatNotation::Scientific => AxisTickNotation::Scientific,
            NumberFormatNotation::Engineering => AxisTickNotation::Engineering,
            NumberFormatNotation::Compact => AxisTickNotation::Compact,
        }),
        d3: None,
    }
}

/// Chart.js `ticks.padding` default: the gap between the tick marks and their labels.
const CHARTJS_TICK_PADDING: f64 = 3.0;

/// Private parser counterpart of the public line fill target schema.
#[derive(Deserialize, Default)]
#[serde(untagged)]
enum RawFillSpec {
    Bool(bool),
    Number(f64),
    Mode(String),
    Value(RawFillValue),
    Colors(RawFillColors),
    #[default]
    Absent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFillValue {
    value: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFillColors {
    target: RawFillTarget,
    above: Option<String>,
    below: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawFillTarget {
    Bool(bool),
    Number(f64),
    Mode(String),
    Value(RawFillValue),
}

impl RawFillSpec {
    fn to_area_fill(&self, source_index: usize, dataset_count: usize) -> Option<AreaFill> {
        let (target, above, below) = match self {
            Self::Bool(true) => (AreaFillTarget::Origin, None, None),
            Self::Bool(false) | Self::Absent => return None,
            Self::Number(value) => (
                decode_fill_index(*value, false, source_index, dataset_count)?,
                None,
                None,
            ),
            Self::Mode(mode) => (
                decode_fill_mode(mode, source_index, dataset_count)?,
                None,
                None,
            ),
            Self::Value(value) if value.value.is_finite() => {
                (AreaFillTarget::Value(value.value), None, None)
            }
            Self::Value(_) => return None,
            Self::Colors(colors) => (
                decode_fill_target(&colors.target, source_index, dataset_count)?,
                colors.above.as_deref().and_then(parse_color),
                colors.below.as_deref().and_then(parse_color),
            ),
        };
        Some(AreaFill {
            target,
            above,
            below,
        })
    }
}

fn decode_fill_target(
    target: &RawFillTarget,
    source_index: usize,
    dataset_count: usize,
) -> Option<AreaFillTarget> {
    match target {
        RawFillTarget::Bool(true) => Some(AreaFillTarget::Origin),
        RawFillTarget::Bool(false) => None,
        RawFillTarget::Number(value) => {
            decode_fill_index(*value, false, source_index, dataset_count)
        }
        RawFillTarget::Mode(mode) => decode_fill_mode(mode, source_index, dataset_count),
        RawFillTarget::Value(value) if value.value.is_finite() => {
            Some(AreaFillTarget::Value(value.value))
        }
        RawFillTarget::Value(_) => None,
    }
}

fn decode_fill_mode(
    mode: &str,
    source_index: usize,
    dataset_count: usize,
) -> Option<AreaFillTarget> {
    match mode {
        "origin" => Some(AreaFillTarget::Origin),
        "start" => Some(AreaFillTarget::Start),
        "end" => Some(AreaFillTarget::End),
        "stack" => Some(AreaFillTarget::Stack),
        _ => {
            let relative = mode.starts_with('+') || mode.starts_with('-');
            let value = mode.parse::<f64>().ok()?;
            decode_fill_index(value, relative, source_index, dataset_count)
        }
    }
}

fn decode_fill_index(
    value: f64,
    relative: bool,
    source_index: usize,
    dataset_count: usize,
) -> Option<AreaFillTarget> {
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    let target = if relative {
        i128::try_from(source_index)
            .ok()?
            .checked_add(value as i128)?
    } else if value >= 0.0 {
        value as i128
    } else {
        return None;
    };
    let target = usize::try_from(target).ok()?;
    (target < dataset_count && target != source_index).then_some(AreaFillTarget::Dataset(target))
}

/// Parse a chart.js spec from JSON text.
///
/// # Untrusted input
///
/// Parsing allocates memory and CPU roughly linearly in the size of `json` (datasets, labels,
/// and color arrays are decoded into owned collections; a pie's default palette expands to
/// one color per data value). It applies only a few fixed caps of its own (at the default
/// [`crate::guard::InputLimits`] values; [`parse_with_limits`] takes the caller's for the
/// candlestick / OHLC slot grid), not the limits policy. When the
/// input is untrusted, bound its byte length before calling this (the bundled server uses a
/// 100 KiB body limit) and run [`crate::guard::validate_spec`] on the result before any
/// layout, model building, or rendering. The `render_*` and `raster_direct` entry points only
/// run narrower render-time checks, not the full [`crate::guard::validate_spec`] policy, so
/// call `validate_spec` yourself before handing them an untrusted spec.
pub fn parse(json: &str, strict: bool) -> Result<ChartSpec, String> {
    parse_with_limits(json, strict, &crate::guard::InputLimits::default())
}

/// [`parse`] with caller-supplied limits for the structures the parser itself builds (a
/// candlestick / OHLC chart's dataset × timestamp slots follow `max_total_data_points`).
/// The parser's other fixed caps stay at their defaults, and the rest of
/// [`crate::guard::InputLimits`] applies only through [`crate::guard::validate_spec`].
pub fn parse_with_limits(
    json: &str,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    parse_input(ChartJsInput::Json(json), strict, limits)
}

/// Parse an already decoded chart.js spec, consuming its JSON data without serializing it again.
///
/// The same untrusted-input contract as [`parse`] applies: bound the decoded input's size and
/// validate the returned spec with [`crate::guard::validate_spec`].
pub fn parse_value(value: serde_json::Value, strict: bool) -> Result<ChartSpec, String> {
    parse_value_with_limits(value, strict, &crate::guard::InputLimits::default())
}

/// [`parse_value`] with caller-supplied limits, as [`parse_with_limits`].
pub fn parse_value_with_limits(
    value: serde_json::Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    parse_input(ChartJsInput::Value(value), strict, limits)
}

enum ChartJsInput<'a> {
    Json(&'a str),
    Value(serde_json::Value),
}

/// What the parser needs to know about a chart before its typed parse.
#[derive(Default)]
struct InputHeader {
    chart_type: Option<String>,
    /// `options` sets element defaults (`options.elements`, a root color).
    element_defaults: bool,
    /// `options.aspectRatio` / `options.maintainAspectRatio` / `options.responsive`, read
    /// for every chart type.
    canvas: CanvasOptions,
    /// The top-level `width` / `height` given in the input (fulgur's container, or the
    /// canvas attributes of a chart that is not responsive).
    size: (Option<f64>, Option<f64>),
}

/// The Chart.js options that size the canvas inside its container.
#[derive(Default)]
struct CanvasOptions {
    aspect_ratio: Option<serde_json::Value>,
    maintain_aspect_ratio: Option<serde_json::Value>,
    responsive: Option<serde_json::Value>,
}

impl CanvasOptions {
    fn from_options(options: Option<&serde_json::Value>) -> Self {
        let field = |key: &str| options.and_then(|o| o.get(key)).cloned();
        Self {
            aspect_ratio: field("aspectRatio"),
            maintain_aspect_ratio: field("maintainAspectRatio"),
            responsive: field("responsive"),
        }
    }
}

impl ChartJsInput<'_> {
    fn header(&self) -> InputHeader {
        match self {
            Self::Value(value) => InputHeader {
                chart_type: value
                    .get("type")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                element_defaults: value
                    .get("options")
                    .and_then(|v| v.as_object())
                    .is_some_and(chartjs_elements::has_element_defaults),
                canvas: CanvasOptions::from_options(value.get("options")),
                size: (
                    value.get("width").and_then(|v| v.as_f64()),
                    value.get("height").and_then(|v| v.as_f64()),
                ),
            },
            Self::Json(json) => {
                // Ignore data without materializing their arrays. Like Value, keep the last
                // type key: special wrappers historically accept duplicate types. `options`
                // is read only for the keys that name element defaults.
                struct HeaderVisitor;
                impl<'de> Visitor<'de> for HeaderVisitor {
                    type Value = InputHeader;
                    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                        formatter.write_str("a chart object")
                    }
                    fn visit_map<M: de::MapAccess<'de>>(
                        self,
                        mut map: M,
                    ) -> Result<Self::Value, M::Error> {
                        let mut header = InputHeader::default();
                        while let Some(key) = map.next_key::<String>()? {
                            match key.as_str() {
                                "type" => {
                                    header.chart_type = map
                                        .next_value::<serde_json::Value>()?
                                        .as_str()
                                        .map(str::to_owned);
                                }
                                "options" => {
                                    let options = map.next_value::<OptionsHeader>()?;
                                    header.element_defaults = options.element_defaults;
                                    header.canvas = options.canvas;
                                }
                                "width" => {
                                    header.size.0 = map.next_value::<serde_json::Value>()?.as_f64();
                                }
                                "height" => {
                                    header.size.1 = map.next_value::<serde_json::Value>()?.as_f64();
                                }
                                _ => {
                                    map.next_value::<super::ValidatedIgnored>()?;
                                }
                            }
                        }
                        Ok(header)
                    }
                }
                /// Whether an `options` object sets element defaults (other values say no),
                /// and its canvas sizing options.
                struct OptionsHeader {
                    element_defaults: bool,
                    canvas: CanvasOptions,
                }
                impl<'de> Deserialize<'de> for OptionsHeader {
                    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                        let value = serde_json::Value::deserialize(d)?;
                        Ok(Self {
                            element_defaults: value
                                .as_object()
                                .is_some_and(chartjs_elements::has_element_defaults),
                            canvas: CanvasOptions::from_options(Some(&value)),
                        })
                    }
                }
                let mut deserializer = serde_json::Deserializer::from_str(json);
                deserializer
                    .deserialize_map(HeaderVisitor)
                    .unwrap_or_default()
            }
        }
    }

    fn decode_value(self) -> Result<serde_json::Value, String> {
        match self {
            Self::Json(json) => serde_json::from_str(json).map_err(|error| error.to_string()),
            Self::Value(value) => Ok(value),
        }
    }

    fn deserialize<T: de::DeserializeOwned>(self) -> Result<T, String> {
        match self {
            Self::Json(json) => serde_json::from_str(json),
            Self::Value(value) => serde_json::from_value(value),
        }
        .map_err(|error| error.to_string())
    }

    /// Rewrites bar / line data read through `parsing` keys into points
    /// ([`chartjs_parsing::apply_parsing_keys`]). JSON text is decoded only when it
    /// mentions `parsing` or `datalabels`, or escapes a character.
    fn apply_parsing_keys(
        self,
        strict: bool,
    ) -> Result<(Self, chartjs_parsing::RewrittenTexts), String> {
        let mut value = match self {
            // A key may also be written with escapes (`"\u0070arsing"`).
            Self::Json(json)
                if !["\"parsing\"", "datalabels", "\\u"]
                    .iter()
                    .any(|needle| json.contains(needle)) =>
            {
                return Ok((self, Vec::new()));
            }
            Self::Json(json) => match serde_json::from_str(json) {
                Ok(value) => value,
                // Let the typed parser report invalid JSON.
                Err(_) => return Ok((self, Vec::new())),
            },
            Self::Value(value) => value,
        };
        let texts = chartjs_parsing::apply_parsing_keys(&mut value, strict)?;
        Ok((Self::Value(value), texts))
    }

    /// Writes `options.elements` and the root colors into the datasets that leave them
    /// unset ([`chartjs_elements::apply_element_defaults`]).
    /// Decodes JSON text; invalid text is left for the typed parser to report.
    fn into_value(self) -> Self {
        match self {
            Self::Json(json) => serde_json::from_str(json).map_or(self, Self::Value),
            value => value,
        }
    }

    fn apply_element_defaults(self) -> Result<Self, String> {
        let mut value = match self {
            Self::Json(json) => match serde_json::from_str(json) {
                Ok(value) => value,
                // Let the typed parser report invalid JSON.
                Err(_) => return Ok(self),
            },
            Self::Value(value) => value,
        };
        chartjs_elements::apply_element_defaults(&mut value)?;
        Ok(Self::Value(value))
    }

    fn check_unknown_keys(&self, kind: Option<&str>) -> Result<(), String> {
        let decoded;
        let value = match self {
            Self::Value(value) => value,
            Self::Json(json) => {
                decoded = match serde_json::from_str(json) {
                    Ok(value) => value,
                    Err(_) => return Ok(()), // Let the typed parser report invalid JSON.
                };
                &decoded
            }
        };
        match kind {
            Some("matrix") => check_unknown_keys_matrix(value),
            Some("treemap") => check_unknown_keys_treemap(value),
            Some("wordCloud" | "word") => check_unknown_keys_wordcloud(value),
            Some("sankey") => check_unknown_keys_sankey(value),
            Some("gauge" | "radialGauge") => check_unknown_keys_gauge(value),
            Some("progress" | "progressBar") => check_unknown_keys_progress(value),
            _ => check_unknown_keys(
                value,
                matches!(kind, Some("outlabeledPie" | "outlabeledDoughnut")),
                matches!(kind, Some("radar" | "polarArea")),
                matches!(kind, Some("pie" | "doughnut")),
            ),
        }
    }
}

/// Chart.js `determineAxis`: a scale's `axis`, else its `position`, else the first letter of
/// a longer id, else the axis of a dataset that names it.
fn chartjs_scale_axis(
    id: &str,
    options: Option<&serde_json::Value>,
    dataset_axis: Option<char>,
) -> Option<char> {
    if matches!(id, "x" | "y" | "r") {
        return id.chars().next();
    }
    let object = options.and_then(serde_json::Value::as_object);
    let explicit = object
        .and_then(|object| object.get("axis"))
        .and_then(serde_json::Value::as_str)
        .filter(|axis| matches!(*axis, "x" | "y" | "r"))
        .and_then(|axis| axis.chars().next());
    let from_position = object
        .and_then(|object| object.get("position"))
        .and_then(serde_json::Value::as_str)
        .and_then(|position| match position {
            "left" | "right" => Some('y'),
            "top" | "bottom" => Some('x'),
            _ => None,
        });
    let mut chars = id.chars();
    let first = chars.next().map(|first| first.to_ascii_lowercase());
    let from_id = first.filter(|first| chars.next().is_some() && matches!(first, 'x' | 'y' | 'r'));
    explicit.or(from_position).or(from_id).or(dataset_axis)
}

/// `stacked` of the first declared y scale (`scales.y` when none is declared).
/// Whether any value-axis scale (`'x'` or `'y'`) that a dataset draws on sets `stacked`
/// explicitly. Chart.js only stacks implicitly (by stack id) on scales that leave it unset;
/// a scale no dataset uses stacks nothing and is ignored.
fn any_value_scale_sets_stacked(
    scales: Option<&RawScales>,
    datasets: &[RawDataset],
    axis: char,
) -> bool {
    let Some(scales) = scales else {
        return false;
    };
    fn axis_id_of(dataset: &RawDataset, axis: char) -> Option<&str> {
        if axis == 'x' {
            dataset.x_axis_id.as_deref()
        } else {
            dataset.y_axis_id.as_deref()
        }
    }
    let used: HashSet<&str> = datasets
        .iter()
        .filter_map(|dataset| axis_id_of(dataset, axis))
        .collect();
    let default_name = if axis == 'x' { "x" } else { "y" };
    // The declared scales on the value axis, in declaration order, with their `stacked`.
    let declared: Vec<(&str, Option<bool>)> = scales
        .order
        .iter()
        .filter_map(|id| {
            if id == default_name {
                let options = if axis == 'x' { &scales.x } else { &scales.y };
                return Some((id.as_str(), options.as_ref().and_then(|o| o.stacked)));
            }
            let value = scales.others.get(id)?;
            let dataset_axis = used.contains(id.as_str()).then_some(axis);
            (chartjs_scale_axis(id, Some(value), dataset_axis) == Some(axis)).then(|| {
                (
                    id.as_str(),
                    value.get("stacked").and_then(serde_json::Value::as_bool),
                )
            })
        })
        .collect();
    // Datasets without an axis id draw on the first scale of the axis.
    let default_id = declared.first().map_or(default_name, |(id, _)| *id);
    let uses_default = datasets
        .iter()
        .any(|dataset| axis_id_of(dataset, axis).is_none());
    declared.iter().any(|(id, stacked)| {
        stacked.is_some() && (used.contains(id) || (uses_default && *id == default_id))
    })
}

fn primary_y_scale_stacked(scales: Option<&RawScales>, datasets: &[RawDataset]) -> Option<bool> {
    let scales = scales?;
    let stacked_of = |id: &str| -> Option<bool> {
        if id == "y" {
            return scales.y.as_ref().and_then(|axis| axis.stacked);
        }
        scales
            .others
            .get(id)
            .and_then(|value| value.get("stacked"))
            .and_then(serde_json::Value::as_bool)
    };
    let used: HashSet<&str> = datasets
        .iter()
        .filter_map(|dataset| dataset.y_axis_id.as_deref())
        .collect();
    // The declared y scales, in declaration order.
    let y_ids: Vec<&String> = scales
        .order
        .iter()
        .filter(|id| {
            if id.as_str() == "y" {
                return true;
            }
            let dataset_axis = used.contains(id.as_str()).then_some('y');
            chartjs_scale_axis(id, scales.others.get(*id), dataset_axis) == Some('y')
        })
        .collect();
    let mut y_ids = y_ids;
    // Chart.js also creates a scale for each undeclared `yAxisID`, after the declared ones.
    let mut known: HashSet<&String> = scales.order.iter().collect();
    for dataset in datasets {
        if let Some(id) = dataset.y_axis_id.as_ref()
            && known.insert(id)
        {
            y_ids.push(id);
        }
    }
    let Some(first) = y_ids.first() else {
        return stacked_of("y");
    };
    // A dataset without `yAxisID` uses the first y scale. A scale no dataset draws on
    // stacks nothing, so the first scale that is drawn on decides.
    let uses_default = datasets.iter().any(|dataset| dataset.y_axis_id.is_none());
    y_ids
        .iter()
        .find(|id| (uses_default && **id == *first) || used.contains(id.as_str()))
        .map_or_else(|| stacked_of(first), |id| stacked_of(id))
}

/// The value (y) scales of a chart, in Chart.js order, and the one each dataset uses.
struct ValueScales {
    /// Scale ids: the declared y scales in spec order, then ids only datasets name.
    ids: Vec<String>,
    /// Typed options of scales other than `y`, by id.
    options: HashMap<String, AxisOptions>,
    /// Each dataset's index into `ids`.
    dataset_axes: Vec<usize>,
    /// Side of each scale in `ids`.
    sides: Vec<AxisSide>,
    /// Datasets whose `yAxisID` names a declared x scale (such as a scale at
    /// `position: "top"`). Chart.js links both of their axes to horizontal scales, so a line
    /// dataset never gets a `y` and draws nothing; a bar dataset draws stray horizontal
    /// rectangles, which this approximates by drawing nothing too.
    off_plot: Vec<bool>,
}

impl ValueScales {
    fn options<'a>(
        &'a self,
        index: usize,
        scales: Option<&'a RawScales>,
    ) -> Option<&'a AxisOptions> {
        let id = self.ids.get(index).map_or("y", String::as_str);
        if id == "y" {
            scales.and_then(|scales| scales.y.as_ref())
        } else {
            self.options.get(id)
        }
    }
}

/// The value (x) scales of a horizontal bar chart (`indexAxis: "y"`): the declared x scales
/// in declaration order, `x` first, and the one each dataset is drawn on (its `xAxisID`,
/// else `x`). `None` keeps the single scale `x`.
struct HorizontalValueScales {
    ids: Vec<String>,
    /// Typed options of the scales other than `x`.
    options: HashMap<String, AxisOptions>,
    dataset_axes: Vec<usize>,
    sides: Vec<AxisSide>,
}

impl HorizontalValueScales {
    fn options<'a>(
        &'a self,
        index: usize,
        scales: Option<&'a RawScales>,
    ) -> Option<&'a AxisOptions> {
        match self.ids.get(index).map(String::as_str) {
            None | Some("x") => scales.and_then(|scales| scales.x.as_ref()),
            Some(id) => self.options.get(id),
        }
    }
}

/// Strict: annotations are placed on the scale `x` only, so one that names another x
/// scale of a horizontal bar chart (`scaleID`, `xScaleID`, `yScaleID`) is refused.
/// The scale ids count as an annotation's own, from its element scope or from `common`.
fn refuse_annotations_on_scales(
    annotation: Option<&serde_json::Value>,
    elements: Option<&serde_json::Value>,
    ids: &[String],
) -> Result<(), String> {
    for item in annotation::resolved_annotations(annotation, elements) {
        for key in ["scaleID", "xScaleID", "yScaleID"] {
            if let Some(id) = item.get(key).and_then(serde_json::Value::as_str)
                && ids.iter().any(|known| known == id)
            {
                return Err(format!(
                    "options.plugins.annotation: {key} `{id}`: annotations on x scales besides `x` are not supported"
                ));
            }
        }
    }
    Ok(())
}

fn resolve_horizontal_value_scales(
    raw_scales: Option<&RawScales>,
    datasets: &[RawDataset],
    strict: bool,
) -> Result<Option<HorizontalValueScales>, String> {
    let mut ids = vec!["x".to_owned()];
    let mut options = HashMap::new();
    if let Some(scales) = raw_scales {
        let mut dataset_axis_of: HashMap<&str, char> = HashMap::new();
        for dataset in datasets {
            for (id, axis) in [(&dataset.y_axis_id, 'y'), (&dataset.x_axis_id, 'x')] {
                if let Some(id) = id {
                    dataset_axis_of.entry(id).or_insert(axis);
                }
            }
        }
        let mut seen_x = false;
        for id in &scales.order {
            if id == "x" {
                seen_x = true;
                continue;
            }
            let value = scales.others.get(id);
            if chartjs_scale_axis(id, value, dataset_axis_of.get(id.as_str()).copied()) != Some('x')
            {
                continue;
            }
            // Chart.js `mergeScaleConfig` skips a scale whose options are not an object.
            let Some(value) = value.filter(|value| value.is_object()) else {
                if strict {
                    return Err(format!(
                        "options.scales.{id}: a scale's options must be an object"
                    ));
                }
                continue;
            };
            // The scale `x` is the first value scale here; Chart.js draws datasets without
            // an `xAxisID` on the first declared x scale (`getFirstScaleId`) and stacks
            // the axis boxes in declaration order.
            if strict && !seen_x {
                return Err(format!(
                    "options.scales.{id}: declare the value scale `x` before other x scales"
                ));
            }
            let parsed = AxisOptions::deserialize(value)
                .map_err(|error| format!("options.scales.{id}: {error}"))?;
            options.insert(id.clone(), parsed);
            ids.push(id.clone());
        }
    }
    let mut dataset_axes = Vec::with_capacity(datasets.len());
    for dataset in datasets {
        let id = dataset.x_axis_id.as_deref().unwrap_or("x");
        match ids.iter().position(|known| known == id) {
            Some(index) => dataset_axes.push(index),
            None if strict => {
                return Err(format!(
                    "data.datasets xAxisID `{id}`: declare the scale in options.scales"
                ));
            }
            None => dataset_axes.push(0),
        }
    }
    if ids.len() == 1 {
        return Ok(None);
    }
    let mut sides = vec![AxisSide::Bottom];
    for id in &ids[1..] {
        let position = options
            .get(id)
            .and_then(|axis: &AxisOptions| axis.position.as_deref());
        sides.push(match position {
            None | Some("bottom") => AxisSide::Bottom,
            Some("top") => AxisSide::Top,
            Some(other) => {
                if strict {
                    return Err(format!(
                        "options.scales.{id}.position `{other}` is not supported for a value scale of a horizontal bar chart"
                    ));
                }
                AxisSide::Bottom
            }
        });
    }
    Ok(Some(HorizontalValueScales {
        ids,
        options,
        dataset_axes,
        sides,
    }))
}

/// Resolves `options.scales` and the datasets' `yAxisID` / `xAxisID` as Chart.js does.
///
/// Several value scales are drawn for vertical bar, line and mixed charts. Elsewhere strict
/// mode rejects what would be ignored, index (x) scales other than `x` included; on those
/// charts [`resolve_index_scales`] checks the index scales.
/// The index (x) scales of a vertical bar, line or mixed chart (Chart.js `scales` entries
/// on the `x` axis) and the one each dataset is drawn on.
#[derive(Debug, Default)]
struct IndexScales {
    /// The scale `ChartSpec::x_axis` is made from: `x` when declared, else the first
    /// declared x scale (`x` when there is none).
    primary: String,
    /// The declared x scale ids, in declaration order (`x` among them when declared).
    declared: Vec<String>,
    /// Each dataset's scale id: its `xAxisID`, else the first declared x scale (Chart.js
    /// `getFirstScaleId`), else `x`.
    dataset_ids: Vec<String>,
    /// The scale each dataset's controller defaults go to (Chart.js `mergeScaleConfig`):
    /// its `xAxisID`, else `x`.
    default_ids: Vec<String>,
    /// Each dataset's bar slot group (Chart.js `_getAxis`): the position of its scale id
    /// among the ids the datasets name, in dataset order.
    dataset_slots: Vec<usize>,
    /// How many scale ids the datasets name.
    slot_count: usize,
    /// The `stacked` option of each slot group's scale.
    slot_stacked: Vec<Option<bool>>,
}

/// What [`extra_index_axes`] reads from the rest of the chart.
struct ExtraIndexContext<'a> {
    /// Whether `x_axis` is a time scale.
    primary_temporal: bool,
    primary_offset: bool,
    /// Whether `x_axis` is a reversed category scale; extra scales never are.
    primary_reverse: bool,
    /// Whether `x_axis` shows only a window of its labels (`min` / `max`).
    primary_windowed: bool,
    /// How many categories `x_axis` shows.
    category_count: usize,
    /// `data.xLabels`, else `data.labels`.
    data_labels: &'a [RawChartValue],
    /// The categories `x_axis` shows.
    categories: &'a [String],
    /// The index scales a bar dataset is drawn on.
    bar_scales: &'a HashSet<String>,
    /// The index scales a dataset with object data is drawn on.
    object_scales: &'a HashSet<String>,
    theme: &'a Theme,
}

/// The declared x scales besides the one `x_axis` is made from, as axis boxes: category
/// scales at the top or the bottom. Datasets on one must find their categories where
/// `x_axis` puts them (the same label count and `offset`); strict mode rejects the rest,
/// which lenient mode draws on `x_axis`.
fn extra_index_axes(
    raw_scales: Option<&RawScales>,
    chart_type: &str,
    scales: &IndexScales,
    context: &ExtraIndexContext,
    strict: bool,
) -> Result<Option<Box<IndexAxes>>, String> {
    let primary_at = scales
        .declared
        .iter()
        .position(|id| *id == scales.primary)
        .unwrap_or(0);
    let mut extra = Vec::new();
    let mut primary_rank = 0;
    for (declared_at, id) in scales.declared.iter().enumerate() {
        if *id == scales.primary {
            continue;
        }
        // An implicit `x` (see `resolve_index_scales`) has no options of its own.
        let value = raw_scales
            .and_then(|scales| scales.others.get(id))
            .filter(|value| value.is_object());
        let opts = value
            .map(AxisOptions::deserialize)
            .transpose()
            .map_err(|error| format!("options.scales.{id}: {error}"))?;
        let opts = opts.as_ref();
        let category = opts
            .and_then(|axis| axis.r#type.as_deref())
            .is_none_or(|scale_type| scale_type == "category");
        if !category || context.primary_temporal {
            if strict {
                return Err(format!(
                    "options.scales.{id}: an x scale besides `x` must be a category scale beside a category `x`"
                ));
            }
            continue;
        }
        let top = match opts.and_then(|axis| axis.position.as_deref()) {
            None | Some("bottom") => false,
            Some("top") => true,
            Some(other) => {
                if strict {
                    return Err(format!(
                        "options.scales.{id}.position `{other}` is not supported for an x scale"
                    ));
                }
                false
            }
        };
        if strict && opts.and_then(|axis| axis.reverse) == Some(true) {
            return Err(format!(
                "options.scales.{id}.reverse is not supported for a category x scale"
            ));
        }
        if strict && opts.is_some_and(|axis| axis.stacked.is_some()) {
            return Err(format!(
                "options.scales.{id}: `stacked` is only supported on the scale `x`"
            ));
        }
        if strict && opts.is_some_and(|axis| axis.min.is_some() || axis.max.is_some()) {
            return Err(format!(
                "options.scales.{id}: `min` / `max` are only supported on the scale `x`"
            ));
        }
        // Chart.js `mergeScaleConfig`: a `bar` base type, or a bar dataset drawn on the
        // scale, brings the bar index defaults.
        let offset_default = chart_type == "bar" || context.bar_scales.contains(id);
        let axis = AxisSpec {
            title: axis_title_from(opts.and_then(|a| a.title.as_ref()), context.theme),
            min: None,
            max: None,
            suggested_min: None,
            suggested_max: None,
            begin_at_zero: false,
            offset: opts.and_then(|a| a.offset).unwrap_or(offset_default),
            band_padding: crate::ir::BandPadding::default(),
            grid: axis_grid_from(opts.and_then(|a| a.grid.as_ref()), offset_default),
            border: axis_border_from(opts.and_then(|a| a.border.as_ref())),
            scale_kind: ScaleKind::Linear,
            time: None,
            ticks: axis_ticks_from(opts.and_then(|a| a.ticks.as_ref())),
            top,
        }
        .hidden_unless_displayed(opts)
        .reversed_if(opts, false);
        let labels = match opts.and_then(|axis| axis.labels.clone()) {
            Some(labels) => labels,
            None => labels_to_categories(context.data_labels.to_vec(), false)?,
        };
        let same_positions = labels.len() == context.category_count
            && axis.offset == context.primary_offset
            && !context.primary_reverse
            && !context.primary_windowed;
        if strict && !same_positions && scales.dataset_ids.iter().any(|named| named == id) {
            return Err(format!(
                "data.datasets xAxisID `{id}`: a dataset on an x scale besides `x` needs the scale to have as many labels and the same `offset` as `x`, and `x` not reversed"
            ));
        }
        if strict && context.object_scales.contains(id) && labels != context.categories {
            return Err(format!(
                "data.datasets xAxisID `{id}`: a dataset with object data, or a scatter or bubble dataset, on an x scale besides `x` needs the scale to have the same labels as `x`"
            ));
        }
        if declared_at < primary_at {
            primary_rank += 1;
        }
        extra.push(ExtraIndexAxis {
            id: id.clone(),
            axis,
            labels,
        });
    }
    // A primary scale not named `x` keeps its own `stacked` for the bar slots.
    Ok(
        (!extra.is_empty() || scales.slot_count > 1 || scales.primary != "x").then(|| {
            Box::new(IndexAxes {
                extra,
                primary_rank,
                dataset_scale_count: scales.slot_count,
                slot_stacked: scales.slot_stacked.clone(),
            })
        }),
    )
}

/// Chart.js index scales of a vertical bar, line or mixed chart: which scales are declared
/// on the `x` axis and which one each dataset reads. Other charts get one scale `x`.
fn resolve_index_scales(
    raw_scales: Option<&RawScales>,
    datasets: &[RawDataset],
    kind: &ChartKind,
    strict: bool,
) -> Result<IndexScales, String> {
    let multi_axis_kind = matches!(
        kind,
        ChartKind::Bar {
            horizontal: false,
            ..
        } | ChartKind::Line { .. }
            | ChartKind::Mixed {
                horizontal: false,
                ..
            }
    );
    let mut declared = Vec::new();
    if let Some(scales) = raw_scales.filter(|_| multi_axis_kind) {
        let mut dataset_axis_of: HashMap<&str, char> = HashMap::new();
        for dataset in datasets {
            for (id, axis) in [(&dataset.y_axis_id, 'y'), (&dataset.x_axis_id, 'x')] {
                if let Some(id) = id {
                    dataset_axis_of.entry(id).or_insert(axis);
                }
            }
        }
        for id in &scales.order {
            let value = if id == "x" {
                None
            } else {
                scales.others.get(id)
            };
            // Chart.js `mergeScaleConfig` skips a scale whose options are not an object.
            if value.is_some_and(|value| !value.is_object()) {
                if strict {
                    return Err(format!(
                        "options.scales.{id}: a scale's options must be an object"
                    ));
                }
                continue;
            }
            let dataset_axis = dataset_axis_of.get(id.as_str()).copied();
            if chartjs_scale_axis(id, value, dataset_axis) == Some('x') {
                declared.push(id.clone());
            }
        }
    }
    let first = declared.first().cloned().unwrap_or_else(|| "x".to_owned());
    let mut dataset_ids = Vec::with_capacity(datasets.len());
    let mut named: Vec<String> = Vec::new();
    let mut dataset_slots = Vec::with_capacity(datasets.len());
    let mut default_ids = Vec::with_capacity(datasets.len());
    for dataset in datasets {
        let id = match dataset.x_axis_id.as_deref() {
            Some(id) if multi_axis_kind => id.to_owned(),
            _ => first.clone(),
        };
        if strict && id != first && !declared.contains(&id) {
            return Err(format!(
                "data.datasets xAxisID `{id}`: declare the scale in options.scales"
            ));
        }
        let slot = named
            .iter()
            .position(|known| *known == id)
            .unwrap_or_else(|| {
                named.push(id.clone());
                named.len() - 1
            });
        dataset_slots.push(slot);
        dataset_ids.push(id);
        default_ids.push(
            dataset
                .x_axis_id
                .clone()
                .filter(|_| multi_axis_kind)
                .unwrap_or_else(|| "x".to_owned()),
        );
    }
    // `ChartSpec::x_axis` takes the scale `x`, else the first declared one.
    let primary = if declared.iter().any(|id| id == "x") {
        "x".to_owned()
    } else {
        first
    };
    // Chart.js `mergeScaleConfig` makes a scale `dataset.xAxisID || 'x'` for every dataset,
    // so a dataset without an id adds a scale `x` after the declared ones even though it
    // is drawn on the first of them.
    if multi_axis_kind
        && primary != "x"
        && datasets.iter().any(|dataset| dataset.x_axis_id.is_none())
    {
        declared.push("x".to_owned());
    }
    let slot_stacked = named
        .iter()
        .map(|id| {
            let scales = raw_scales?;
            if id == "x" {
                scales.x.as_ref()?.stacked
            } else {
                scales.others.get(id)?.get("stacked")?.as_bool()
            }
        })
        .collect();
    Ok(IndexScales {
        primary,
        slot_stacked,
        declared,
        dataset_ids,
        default_ids,
        dataset_slots,
        slot_count: named.len().max(1),
    })
}

fn resolve_value_scales(
    raw_scales: Option<&RawScales>,
    datasets: &[RawDataset],
    kind: &ChartKind,
    strict: bool,
) -> Result<ValueScales, String> {
    let multi_axis_kind = matches!(
        kind,
        ChartKind::Bar {
            horizontal: false,
            ..
        } | ChartKind::Line { .. }
            | ChartKind::Mixed {
                horizontal: false,
                ..
            }
    );
    // A horizontal bar chart's value scales are x scales ([`resolve_horizontal_value_scales`]).
    let horizontal_bar = matches!(
        kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    );
    let mut ids: Vec<String> = Vec::new();
    let mut options: HashMap<String, AxisOptions> = HashMap::new();
    // Declared scales that Chart.js makes x scales.
    let mut x_scale_ids: Vec<&str> = Vec::new();
    if let Some(scales) = raw_scales {
        // The axis of the first dataset that names each id.
        let mut dataset_axis_of: HashMap<&str, char> = HashMap::new();
        for dataset in datasets {
            for (id, axis) in [(&dataset.y_axis_id, 'y'), (&dataset.x_axis_id, 'x')] {
                if let Some(id) = id {
                    dataset_axis_of.entry(id).or_insert(axis);
                }
            }
        }
        for id in &scales.order {
            let value = scales.others.get(id);
            let dataset_axis = dataset_axis_of.get(id.as_str()).copied();
            let axis = chartjs_scale_axis(id, value, dataset_axis);
            // Chart.js `mergeScaleConfig` skips scale entries that aren't objects.
            // `x`, `y` and `r` live outside `others`, so their value is `None` here.
            if axis == Some('x') && value.is_none_or(|value| value.is_object()) {
                x_scale_ids.push(id);
            }
            match axis {
                Some('y') => {
                    if let Some(value) = value.filter(|value| !value.is_null()) {
                        let parsed = AxisOptions::deserialize(value)
                            .map_err(|error| format!("options.scales.{id}: {error}"))?;
                        options.insert(id.clone(), parsed);
                    }
                    ids.push(id.clone());
                }
                Some('r')
                    if strict
                        && !matches!(kind, ChartKind::Radar | ChartKind::PolarArea)
                        && value.is_some_and(|value| !value.is_null()) =>
                {
                    return Err(format!(
                        "options.scales.{id}: a radial scale needs a radar or polarArea chart"
                    ));
                }
                Some('x') if id != "x" && strict && !multi_axis_kind && !horizontal_bar => {
                    return Err(format!(
                        "options.scales.{id}: only the x scale `x` is supported"
                    ));
                }
                None if strict => {
                    return Err(format!(
                        "options.scales.{id}: cannot determine the axis; give `axis` or `position`"
                    ));
                }
                _ => {}
            }
        }
    }
    let mut positions: HashMap<String, usize> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.clone(), index))
        .collect();
    let mut off_plot = vec![false; datasets.len()];
    for (index, dataset) in datasets.iter().enumerate() {
        let id = dataset.y_axis_id.as_deref().unwrap_or("y");
        if multi_axis_kind && x_scale_ids.contains(&id) {
            if strict {
                return Err(format!(
                    "data.datasets[{index}].yAxisID `{id}` names an x scale; Chart.js draws nothing usable for the dataset"
                ));
            }
            off_plot[index] = true;
            continue;
        }
        if !positions.contains_key(id) {
            positions.insert(id.to_owned(), ids.len());
            ids.push(id.to_owned());
        }
        if strict
            && !multi_axis_kind
            && !horizontal_bar
            && let Some(x_id) = dataset.x_axis_id.as_deref()
            && x_id != "x"
        {
            return Err(format!(
                "data.datasets xAxisID `{x_id}`: only the x scale `x` is supported"
            ));
        }
    }
    if ids.is_empty() {
        ids.push("y".to_owned());
    }
    let dataset_axes = datasets
        .iter()
        .zip(&off_plot)
        .map(|(dataset, &off_plot)| {
            dataset
                .y_axis_id
                .as_deref()
                .filter(|_| !off_plot)
                .and_then(|id| positions.get(id).copied())
                .unwrap_or(0)
        })
        .collect::<Vec<_>>();
    let mut scales = ValueScales {
        ids,
        options,
        dataset_axes,
        sides: Vec::new(),
        off_plot,
    };
    let mut sides = Vec::with_capacity(scales.ids.len());
    for index in 0..scales.ids.len() {
        let position = scales
            .options(index, raw_scales)
            .and_then(|options| options.position.as_deref());
        sides.push(match position {
            None | Some("left") => AxisSide::Left,
            Some("right") => AxisSide::Right,
            Some(other) => {
                if strict {
                    return Err(format!(
                        "options.scales.{}.position `{other}` is not supported for a value scale",
                        scales.ids[index]
                    ));
                }
                AxisSide::Left
            }
        });
    }
    scales.sides = sides;
    let several = scales.ids.len() > 1 || scales.sides[0] == AxisSide::Right;
    if several && !multi_axis_kind {
        if strict {
            return Err(
                "several value scales, or one on the right, are only supported for vertical bar, line and mixed charts"
                    .into(),
            );
        }
        // Other kinds keep their single `y` scale on the left.
        scales.ids.truncate(1);
        scales.ids[0] = "y".to_owned();
        scales.sides = vec![AxisSide::Left];
        scales.dataset_axes.fill(0);
    }
    Ok(scales)
}

fn parse_input(
    input: ChartJsInput<'_>,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    let mut header = input.header();
    let canvas = std::mem::take(&mut header.canvas);
    if strict {
        check_canvas_options(&canvas)?;
    }
    let chart_type = header.chart_type.clone();
    let size = header.size;
    let mut spec = parse_chart(input, header, strict, limits)?;
    if !is_responsive(&canvas) {
        let (width, height) = unresponsive_canvas_size(&canvas, chart_type.as_deref(), size);
        spec.width = width;
        spec.height = height;
    } else if let Some(ratio) = canvas_aspect_ratio(&canvas, chart_type.as_deref()) {
        crate::layout::chartjs_aspect::set_container(&mut spec, ratio);
    }
    Ok(spec)
}

/// JS truthiness of `options.responsive` (default `true`).
fn is_responsive(canvas: &CanvasOptions) -> bool {
    match &canvas.responsive {
        None => true,
        Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::Bool(value)) => *value,
        Some(serde_json::Value::Number(n)) => n.as_f64().is_some_and(|v| v != 0.0),
        Some(serde_json::Value::String(s)) => !s.is_empty(),
        Some(serde_json::Value::Array(_) | serde_json::Value::Object(_)) => true,
    }
}

/// Width of a canvas element without a `width` attribute.
const INITIAL_CANVAS_WIDTH: f64 = 300.0;

/// The canvas of a chart with `responsive` off: Chart.js never resizes it, so it keeps the
/// size `initCanvas` gives the element. The input's top-level `width` / `height` stand for
/// the canvas attributes here; a missing width is the element default 300, and a missing
/// height is `width / (aspectRatio || 2)` with the chart type's resolved ratio.
fn unresponsive_canvas_size(
    canvas: &CanvasOptions,
    chart_type: Option<&str>,
    (width, height): (Option<f64>, Option<f64>),
) -> (f64, f64) {
    let width = width.unwrap_or(INITIAL_CANVAS_WIDTH);
    let height = height.unwrap_or_else(|| {
        let ratio = match &canvas.aspect_ratio {
            None => default_aspect_ratio(chart_type),
            Some(value) => js_aspect_ratio(value),
        };
        let ratio = if ratio == 0.0 || ratio.is_nan() {
            INITIAL_CANVAS_ASPECT_RATIO
        } else {
            ratio
        };
        canvas_dimension(width / ratio, INITIAL_CANVAS_HEIGHT)
    });
    (width, height)
}

/// Height of a canvas element without a `height` attribute.
const INITIAL_CANVAS_HEIGHT: f64 = 150.0;

/// What a canvas `width` / `height` reads back after a script sets it to `value`: Web IDL
/// turns the number into an `unsigned long` (NaN and infinities are 0, others truncate and
/// wrap modulo 2^32), and HTML stores the element default for a result above 2^31 - 1, so
/// a negative height falls back to 150 rather than 0.
fn canvas_dimension(value: f64, default: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let wrapped = value.trunc().rem_euclid(4_294_967_296.0);
    if wrapped > 2_147_483_647.0 {
        default
    } else {
        // `rem_euclid` keeps the sign of a zero; the attribute reads back as 0.
        wrapped + 0.0
    }
}

/// Chart types whose controller overrides `aspectRatio` to 1 (Chart.js doughnut, pie,
/// polarArea and radar; the QuickChart gauges extend the doughnut).
fn default_aspect_ratio(chart_type: Option<&str>) -> f64 {
    match chart_type {
        Some(
            "pie" | "doughnut" | "polarArea" | "radar" | "outlabeledPie" | "outlabeledDoughnut"
            | "gauge" | "radialGauge",
        ) => 1.0,
        // The canvas default (300×150) gives every other chart 2.
        _ => 2.0,
    }
}

/// Width / height of a canvas element without size attributes (300×150).
const INITIAL_CANVAS_ASPECT_RATIO: f64 = 2.0;

/// The aspect ratio the canvas keeps (Chart.js `chart.aspectRatio` when
/// `maintainAspectRatio` is truthy), or `None` to fill the container. Outside strict mode
/// a value of another type is read as JS reads it ([`js_aspect_ratio`]).
fn canvas_aspect_ratio(canvas: &CanvasOptions, chart_type: Option<&str>) -> Option<f64> {
    let maintain = match &canvas.maintain_aspect_ratio {
        Some(serde_json::Value::Bool(value)) => *value,
        Some(serde_json::Value::Number(n)) => n.as_f64().is_some_and(|v| v != 0.0),
        Some(serde_json::Value::String(s)) => !s.is_empty(),
        Some(serde_json::Value::Array(_) | serde_json::Value::Object(_)) => true,
        // An explicit null is a falsy option value; an omitted key keeps the default.
        Some(serde_json::Value::Null) => false,
        // chartjs-chart-wordcloud turns it off for its charts.
        None => !matches!(chart_type, Some("wordCloud" | "word")),
    };
    if !maintain {
        return None;
    }
    let ratio = match &canvas.aspect_ratio {
        // An explicit null masks the chart type's override, so Chart.js falls back to the
        // initial canvas ratio (300×150, the canvas element default).
        Some(serde_json::Value::Null) => INITIAL_CANVAS_ASPECT_RATIO,
        Some(value) => js_aspect_ratio(value),
        None => default_aspect_ratio(chart_type),
    };
    Some(ratio)
}

/// An `options.aspectRatio` as Chart.js uses it: its JS truthiness decides whether the
/// canvas keeps a ratio (a falsy value gives 0, which keeps none), and the division
/// coerces it like JS `Number()` ("3" works like 3, `true` like 1). A truthy value that is
/// no number ("wide") leaves Chart.js a NaN height, which it replaces with half the
/// width; that is ratio 2 (where the container is lower than that, Chart.js goes on to a
/// NaN width and draws nothing; on a canvas that is not responsive the NaN height is 0).
/// A truthy value whose number is 0 ("0", `[0]`) also gives 0 here and fills the
/// container, where Chart.js ends with a canvas 0 wide.
fn js_aspect_ratio(value: &serde_json::Value) -> f64 {
    use serde_json::Value;
    let truthy = match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    };
    if !truthy {
        return 0.0;
    }
    let ratio = js_number(value);
    if ratio.is_nan() {
        INITIAL_CANVAS_ASPECT_RATIO
    } else {
        ratio
    }
}

/// JS `Number(value)` for a JSON value.
fn js_number(value: &serde_json::Value) -> f64 {
    use serde_json::Value;
    match value {
        Value::Null => 0.0,
        Value::Bool(value) => f64::from(u8::from(*value)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => js_string_to_number(s),
        // `Number([x])` is `Number(String(x))`; `[]` is "" and `[null]` is "" too.
        Value::Array(items) => match items.as_slice() {
            [] | [Value::Null] => 0.0,
            [Value::Bool(_)] | [Value::Object(_)] => f64::NAN,
            [item] => js_number(item),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}

fn check_canvas_options(canvas: &CanvasOptions) -> Result<(), String> {
    if let Some(value) = &canvas.aspect_ratio
        && !value.is_null()
        && !value.as_f64().is_some_and(f64::is_finite)
    {
        return Err("options.aspectRatio must be a number".to_string());
    }
    if let Some(value) = &canvas.maintain_aspect_ratio
        && !value.is_boolean()
        && !value.is_null()
    {
        return Err("options.maintainAspectRatio must be a boolean".to_string());
    }
    if let Some(value) = &canvas.responsive
        && !value.is_boolean()
        && !value.is_null()
    {
        return Err("options.responsive must be a boolean".to_string());
    }
    Ok(())
}

/// Chart.js `mergeScaleConfig` fills an unconfigured scale from the datasets' type defaults
/// in order, and the first one wins (`mergeIf`). So a scatter / bubble chart whose first
/// dataset is a line gets the line's category `x` (`_index_`), not the linear default of
/// its own type. Such a chart is drawn exactly as a line chart whose other datasets keep
/// the root type, so it is rewritten into one.
fn line_first_point_chart_as_line(raw: &mut RawSpec) {
    // A configured `x` takes the root type's linear default first (the scale loop of
    // `mergeScaleConfig` runs before the dataset one), unless it names its own type.
    let scales = raw.options.scales.as_ref();
    let x_stays_linear = scales
        .and_then(|scales| scales.x.as_ref())
        .is_some_and(|x| x.r#type.as_deref() != Some("category"));
    let line_first = raw.data.datasets.first().is_some_and(|dataset| {
        dataset.dataset_type.as_deref() == Some("line")
            && matches!(dataset.x_axis_id.as_deref(), None | Some("x"))
            && dataset
                .index_axis
                .as_ref()
                .is_none_or(|axis| axis.as_str() != Some("y"))
    });
    // Points on a bar/line chart do not support these yet; such a chart keeps the point
    // chart's own layout rather than failing.
    let unsupported_value_scale = scales.is_some_and(|scales| {
        let special =
            |kind: Option<&str>| matches!(kind, Some("logarithmic" | "time" | "timeseries"));
        scales
            .y
            .as_ref()
            .is_some_and(|y| special(y.r#type.as_deref()) || y.stacked == Some(true))
            || scales.others.values().any(|axis| {
                special(axis.get("type").and_then(|kind| kind.as_str()))
                    || axis.get("stacked") == Some(&serde_json::Value::Bool(true))
            })
    }) || raw
        .data
        .datasets
        .iter()
        .any(|dataset| dataset.stack.is_some());
    if !matches!(raw.chart_type.as_str(), "scatter" | "bubble")
        || !line_first
        || x_stays_linear
        || unsupported_value_scale
        || raw.options.index_axis.as_deref() == Some("y")
    {
        return;
    }
    let root = std::mem::replace(&mut raw.chart_type, "line".to_owned());
    for dataset in &mut raw.data.datasets {
        dataset.dataset_type.get_or_insert_with(|| root.clone());
    }
}

fn parse_chart(
    input: ChartJsInput<'_>,
    header: InputHeader,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    let chart_type = header.chart_type;
    let financial_kind = financial::kind_of(chart_type.as_deref());
    if strict && financial_kind.is_none() {
        input.check_unknown_keys(chart_type.as_deref())?;
    }
    match chart_type.as_deref() {
        Some("matrix") => {
            let input = input.into_value();
            if let ChartJsInput::Value(value) = &input {
                if chartjs_matrix::has_scales(value) {
                    let ChartJsInput::Value(value) = input else {
                        unreachable!()
                    };
                    return parse_matrix_cells(value, strict, limits);
                }
                if strict
                    && value
                        .pointer("/options/scales")
                        .is_some_and(|scales| !scales.is_null())
                {
                    return Err(
                        "options.scales of a matrix chart needs a `type` (such as \"category\") when the data are named by text"
                            .to_owned(),
                    );
                }
            }
            return parse_matrix(input);
        }
        Some("treemap") => return parse_treemap(input),
        Some("wordCloud" | "word") => return parse_wordcloud(input),
        Some("sankey") => return parse_sankey(input),
        Some("gauge" | "radialGauge") => {
            return parse_gauge(input, chart_type.as_deref() == Some("radialGauge"));
        }
        _ => {}
    }
    // A candlestick / OHLC chart is drawn as a bar chart of floating `[l, h]` bars.
    let (input, mut financial) = match financial_kind {
        Some(kind) => {
            let mut value = input.decode_value()?;
            let table = financial::rewrite(&mut value, kind, strict, limits.max_total_data_points)?;
            let input = ChartJsInput::Value(value);
            if strict {
                input.check_unknown_keys(Some("bar"))?;
            }
            (input, Some(table))
        }
        None => (input, None),
    };
    let (input, rewritten_texts) = input.apply_parsing_keys(strict)?;
    let input = if header.element_defaults {
        input.apply_element_defaults()?
    } else {
        input
    };
    let mut raw: RawSpec = input.deserialize()?;
    line_first_point_chart_as_line(&mut raw);

    // 積み上げ判定: chart.js は配置(dodge/同スロット)と値累積を独立した軸で制御する。
    // index 軸の stacked → placement_stacked(棒の配置)
    // 値軸の stacked  → value_stacked(値累積・値域計算)
    // dataset.stack は同じスタック内のグループ化に使う。stacked の有効化自体は軸設定で行う。
    // indexAxis は chart.js では "x"/"y" のみ。想定外の値は orientation 判定と同様に
    // 縦棒(index 軸=x)として扱うため、"y" 以外は "x" に正規化する。
    let index_axis = if raw.options.index_axis.as_deref() == Some("y") {
        "y"
    } else {
        "x"
    };
    let value_axis = if index_axis == "y" { "x" } else { "y" };
    let get_axis_stacked_opt = |axis: &str| -> Option<bool> {
        raw.options
            .scales
            .as_ref()
            .and_then(|s| match axis {
                "x" => s.x.as_ref(),
                "y" => s.y.as_ref(),
                _ => None,
            })
            .and_then(|a| a.stacked)
    };
    let index_stacked = get_axis_stacked_opt(index_axis);
    let placement_stacked = index_stacked == Some(true);
    // Chart.js `_getStacks`: unless the index scale's `stacked` is `false`, bars naming the
    // same stack id share a slot; `stacked: false` gives every dataset its own.
    let group_explicit_stacks = index_stacked != Some(false);
    // A vertical chart's primary value scale is the first declared y scale, which need not
    // be called `y` (Chart.js multi-axis).
    let value_stacked_option = if value_axis == "y" {
        primary_y_scale_stacked(raw.options.scales.as_ref(), &raw.data.datasets)
    } else {
        get_axis_stacked_opt(value_axis)
    };
    // Chart.js `isStacked`: a value scale with `stacked` unset still stacks the bar (and
    // mixed) datasets that name a stack id; the others stand alone.
    // Only when no value scale sets `stacked`: a scale with `stacked: false` must keep its
    // bars from zero, and the chart-wide mode cannot stack some scales and not others.
    let implicit_value_stacks = value_stacked_option.is_none()
        && !any_value_scale_sets_stacked(
            raw.options.scales.as_ref(),
            &raw.data.datasets,
            if value_axis == "y" { 'y' } else { 'x' },
        )
        && matches!(raw.chart_type.as_str(), "bar" | "line")
        && raw.data.datasets.iter().any(|ds| ds.stack.is_some());
    let value_stacked = value_stacked_option == Some(true);

    // chart 基本型。bar/line のときだけ dataset 別 type による混合が起こりうる。
    // 基本型は SeriesType のフォールバックにも使う(bar→Bar, line→Line, それ以外→Bar(未使用))。
    let base_series_type = match raw.chart_type.as_str() {
        "line" | "sparkline" => SeriesType::Line,
        "scatter" => SeriesType::Scatter,
        "bubble" => SeriesType::Bubble,
        _ => SeriesType::Bar,
    };

    // dataset の実効描画種別を解決する。
    // type が "bar"/"line" ならそれを優先し、無ければ chart 基本型に従う。
    let resolve_series_type = |dt: &Option<String>| -> SeriesType {
        match dt.as_deref() {
            Some("bar") => SeriesType::Bar,
            Some("line") => SeriesType::Line,
            Some("scatter") => SeriesType::Scatter,
            Some("bubble") => SeriesType::Bubble,
            _ => base_series_type,
        }
    };

    // dataset 別 type は「基本 type が bar/line」なら bar/line/scatter/bubble、「基本 type が
    // scatter/bubble」なら scatter/bubble/line のときのみ有効。それ以外は黙って無視せず明示エラーにする。
    let is_mixable_base = matches!(raw.chart_type.as_str(), "bar" | "line");
    // Point charts (scatter / bubble) mix scatter, bubble and line datasets on their linear
    // x scale, like Chart.js.
    let is_point_base = matches!(raw.chart_type.as_str(), "scatter" | "bubble");
    for ds in &raw.data.datasets {
        if let Some(t) = &ds.dataset_type {
            if !is_mixable_base && !is_point_base {
                return Err(format!(
                    "dataset の type は基本 type が bar/line/scatter/bubble のときのみ指定できます(基本 type={})",
                    raw.chart_type
                ));
            }
            let supported = if is_mixable_base {
                matches!(t.as_str(), "bar" | "line" | "scatter" | "bubble")
            } else {
                matches!(t.as_str(), "scatter" | "bubble" | "line")
            };
            if !supported {
                return Err(format!("未対応の dataset type: {t}"));
            }
        }
    }

    // 各 dataset の実効種別。Mixed 判定と Series.series_type の双方に使う。
    let series_types: Vec<SeriesType> = raw
        .data
        .datasets
        .iter()
        .map(|ds| resolve_series_type(&ds.dataset_type))
        .collect();

    // Bar / line datasets read with Chart.js object parsing (point objects, objects named
    // by `parsing` keys, or an object `data`) sit at category positions resolved below.
    let mut rewritten_texts = rewritten_texts.into_iter();
    let mut object_datasets: Vec<Option<Vec<ObjectDatum>>> = raw
        .data
        .datasets
        .iter_mut()
        .zip(&series_types)
        .enumerate()
        .map(|(index, (dataset, series_type))| {
            let rewritten = rewritten_texts.next().flatten();
            if is_mixable_base && matches!(series_type, SeriesType::Bar | SeriesType::Line) {
                let objects = object_data(
                    &mut dataset.data,
                    index_axis == "y",
                    rewritten,
                    index,
                    matches!(series_type, SeriesType::Line),
                )?;
                if objects.is_none() && matches!(series_type, SeriesType::Bar) {
                    floating_bar_data(&mut dataset.data);
                }
                Ok(objects)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<_, String>>()?;
    let has_object_data = object_datasets.iter().any(Option::is_some);

    // 描画 kind は、基本型が bar/line のとき「解決後の dataset 種別」で決める:
    // 両方含む→Mixed、全 Line→Line、全 Bar→Bar。dataset 別 type の単独上書き
    // (例 {"type":"bar","datasets":[{"type":"line"}]})も正しく反映される。
    let has_bar = series_types.contains(&SeriesType::Bar);
    let has_line = series_types.contains(&SeriesType::Line);
    // Scatter / bubble datasets on a bar or line chart sit at category positions on the
    // shared index scale (Chart.js parses their `x` through the category scale).
    let has_category_points = is_mixable_base
        && series_types
            .iter()
            .any(|t| matches!(t, SeriesType::Scatter | SeriesType::Bubble));
    if has_category_points {
        if index_axis == "y" {
            return Err(
                "scatter/bubble dataset は indexAxis \"y\" の bar/line チャートでは未対応です"
                    .to_string(),
            );
        }
        // Chart.js merges scale defaults dataset by dataset: when a scatter/bubble dataset
        // comes before every bar/line dataset and `scales.x` is not configured, its linear x
        // scale wins over the category one.
        let x_configured = raw
            .options
            .scales
            .as_ref()
            .is_some_and(|scales| scales.x.is_some());
        let first_is_point = series_types
            .first()
            .is_some_and(|t| matches!(t, SeriesType::Scatter | SeriesType::Bubble));
        // Points sit at category positions; a numeric x scale would place them by value.
        let x_type = raw
            .options
            .scales
            .as_ref()
            .and_then(|scales| scales.x.as_ref())
            .and_then(|axis| axis.r#type.as_deref());
        if matches!(x_type, Some("linear" | "logarithmic")) {
            return Err(
                "scatter/bubble dataset を bar/line チャートに混ぜるときは x 軸を category にしてください"
                    .to_string(),
            );
        }
        if first_is_point && !x_configured {
            return Err(
                "scatter/bubble dataset を bar/line チャートに混ぜるときは、先頭に bar/line dataset を置くか options.scales.x を指定してください"
                    .to_string(),
            );
        }
    }
    let bar_kind = || ChartKind::Bar {
        horizontal: index_axis == "y",
        placement_stacked,
        value_stacked: value_stacked || implicit_value_stacks,
        group_explicit_stacks,
        implicit_value_stacks,
    };

    // A horizontal (indexAxis "y") line chart is drawn by the horizontal mixed layout,
    // which already puts lines in a transposed frame; it simply has no bar datasets.
    let horizontal_lines =
        index_axis == "y" && has_line && !has_bar && (is_mixable_base || raw.chart_type == "line");
    let kind =
        if (is_mixable_base && has_bar && has_line) || horizontal_lines || has_category_points {
            ChartKind::Mixed {
                horizontal: index_axis == "y",
                placement_stacked,
                value_stacked: value_stacked || implicit_value_stacks,
                group_explicit_stacks,
                implicit_value_stacks,
            }
        } else if is_mixable_base && has_line && !has_bar {
            ChartKind::Line {
                stacked: value_stacked || implicit_value_stacks,
                stacked_missing_values_are_gaps: true,
                layered_overlays: false,
                implicit_stacks: implicit_value_stacks,
            }
        } else if is_mixable_base && has_bar && !has_line {
            bar_kind()
        } else {
            // dataset 空(種別未確定)、または mixable でない型。基本 type で決める。
            match raw.chart_type.as_str() {
                "bar" => bar_kind(),
                "line" => ChartKind::Line {
                    stacked: value_stacked || implicit_value_stacks,
                    stacked_missing_values_are_gaps: true,
                    layered_overlays: false,
                    implicit_stacks: implicit_value_stacks,
                },
                "pie" => ChartKind::Pie {
                    cutout: PieCutout::Percent(0.0),
                    dataset_options: vec![],
                    rotation_rad: 0.0,
                    circumference_rad: std::f64::consts::TAU,
                    vega: None,
                },
                "doughnut" => ChartKind::Pie {
                    cutout: PieCutout::Percent(50.0),
                    dataset_options: vec![],
                    rotation_rad: 0.0,
                    circumference_rad: std::f64::consts::TAU,
                    vega: None,
                },
                "scatter" => ChartKind::Scatter,
                "bubble" => ChartKind::Bubble,
                "radar" => ChartKind::Radar,
                // QuickChart の正式名は "progressBar"。互換のため "progress" も受理する。
                "progress" | "progressBar" => ChartKind::Progress,
                "boxplot" => ChartKind::BoxPlot,
                "violin" => ChartKind::Violin { horizontal: false },
                "horizontalViolin" => ChartKind::Violin { horizontal: true },
                "polarArea" => ChartKind::PolarArea,
                "sparkline" => ChartKind::Sparkline,
                "outlabeledPie" => ChartKind::OutlabeledPie {
                    donut_ratio: 0.0,
                    outlabel: build_outlabel_config(&raw.options.plugins.outlabels),
                },
                "outlabeledDoughnut" => ChartKind::OutlabeledPie {
                    donut_ratio: 0.5,
                    outlabel: build_outlabel_config(&raw.options.plugins.outlabels),
                },
                other => return Err(format!("未対応の type: {other}")),
            }
        };

    let mut kind = match kind {
        ChartKind::Pie {
            cutout,
            rotation_rad,
            circumference_rad,
            ..
        } => ChartKind::Pie {
            cutout: raw
                .options
                .cutout
                .as_ref()
                .map(parse_pie_cutout)
                .transpose()?
                .unwrap_or(cutout),
            dataset_options: parse_pie_dataset_options(&raw.data.datasets)?,
            rotation_rad: raw
                .options
                .rotation
                .as_ref()
                .map(|value| parse_pie_angle(value, "options.rotation"))
                .transpose()?
                .unwrap_or(rotation_rad),
            circumference_rad: raw
                .options
                .circumference
                .as_ref()
                .map(|value| parse_pie_angle(value, "options.circumference"))
                .transpose()?
                .unwrap_or(circumference_rad),
            vega: None,
        },
        other => other,
    };

    // datalabels: 既存は「キーが存在し display!=false なら有効」。
    // progress のみ既定 ON（QuickChart 準拠）。明示 display:false は尊重する。
    let data_labels = match (&raw.options.plugins.datalabels, &kind) {
        // Bar, line, mixed, scatter, bubble, radar, pie and polarArea charts resolve the plugin per dataset
        // (`Series::data_label`).
        (
            Some(_),
            ChartKind::Bar { .. }
            | ChartKind::Line { .. }
            | ChartKind::Mixed { .. }
            | ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Radar
            | ChartKind::Pie { .. }
            | ChartKind::PolarArea,
        ) => false,
        (Some(dl), _) => {
            dl != &serde_json::Value::Bool(false)
                && dl.get("display") != Some(&serde_json::Value::Bool(false))
        }
        (None, ChartKind::Progress) => true,
        (None, _) => false,
    };

    // Chart.js の decimation は既定 off、かつ category 軸や parsing が必要な
    // データには適用しない。現行 line DSL は labels + values の parsed 形式のみで、
    // parsing:false の内部点形式を受理しないため、enabled:true でも no-op。
    // sparkline は Chart.js コア外の拡張であり、従来の自動間引きを維持する。
    let automatic_decimation = matches!(kind, ChartKind::Sparkline);
    let decimation = match &raw.options.plugins.decimation {
        Some(d) => {
            let algorithm = match d.algorithm.as_deref() {
                None | Some("min-max") => DecimationAlgorithm::MinMax,
                Some("lttb") => DecimationAlgorithm::Lttb,
                Some(other) => {
                    return Err(format!("unsupported decimation algorithm: {other}"));
                }
            };
            Decimation {
                enabled: automatic_decimation && d.enabled.unwrap_or(true),
                algorithm,
                samples: d.samples,
                threshold: d.threshold,
            }
        }
        None => Decimation {
            enabled: automatic_decimation,
            ..Decimation::default()
        },
    };

    // テーマ解決(配色に使うため色解決より先に行う)。
    let theme = build_theme(raw.options.theme);

    let is_pie = matches!(
        kind,
        ChartKind::Pie { .. } | ChartKind::PolarArea | ChartKind::OutlabeledPie { .. }
    );
    // Chart.js arcs (not the outlabels plugin's) draw each data's `borderColor` and
    // `borderWidth`.
    let arc_borders = matches!(
        kind,
        ChartKind::Pie { vega: None, .. } | ChartKind::PolarArea
    );
    // progress も pie 同様に前景をソリッド(alpha=1.0)で塗る。
    let is_progress = matches!(kind, ChartKind::Progress);
    // scatter/bubble はどちらも点データ(Series.points)を使う線形×線形チャート。
    let is_point_based = matches!(kind, ChartKind::Scatter | ChartKind::Bubble);
    let is_boxplot = matches!(kind, ChartKind::BoxPlot);
    let is_violin = matches!(kind, ChartKind::Violin { .. });
    // sparkline と violin はデータ範囲を既定ドメインにする。
    let is_sparkline = matches!(kind, ChartKind::Sparkline);

    // データ形状とチャート種の整合を検査する。点ベース(scatter/bubble)は {x,y(,r)}
    // 配列、カテゴリ系は数値配列を要する。非空の不一致は空チャート化せず明示エラーに。
    // 例外: boxplot の全 None Nums(`data:[null, null]` 等)は untagged 順で `Nums` にマッチする
    // スキーマ有効な入力で、`into_box_points` が全 NaN 行に写像するため mismatch 扱いしない。
    for ds in &raw.data.datasets {
        let mismatched = match &ds.data {
            DataField::Nums(v) => {
                if is_point_based {
                    !v.is_empty()
                } else if is_boxplot || is_violin {
                    !v.is_empty() && !v.iter().all(Option::is_none)
                } else {
                    false
                }
            }
            DataField::Boxes(v) => !(is_boxplot || is_violin || v.is_empty()),
            DataField::Samples(v) => !(is_boxplot || is_violin || v.is_empty()),
            DataField::Mixed(_) => {
                !(has_category_points
                    && matches!(
                        resolve_series_type(&ds.dataset_type),
                        SeriesType::Scatter | SeriesType::Bubble
                    ))
            }
            DataField::Map(map) => !map.is_empty(),
            DataField::Raw(_) => true,
            DataField::Floats(_) => false,
            DataField::Points(v) => {
                !is_point_based
                    && !v.is_empty()
                    && !(has_category_points
                        && matches!(
                            resolve_series_type(&ds.dataset_type),
                            SeriesType::Scatter | SeriesType::Bubble
                        ))
            }
        };
        if let DataField::Mixed(data) = &ds.data
            && mixed_parses_objects(data)
            && data.iter().any(Option::is_none)
        {
            // Chart.js throws while parsing a null item among point objects.
            return Err("点オブジェクトの data に null は含められません".to_string());
        }
        if mismatched {
            return Err(format!(
                "チャート種 {} とデータ形状が一致しません",
                raw.chart_type
            ));
        }
    }

    // line/bar/mixed/boxplot 以外の数値系チャートは layout 側で NaN/欠損を扱う保証が
    // ないため(sparkline は y=0 に丸まり、radar/polarArea/gauge/progress/pie 等は
    // 不正な control point や 0 頂点として描画されうる)、data 内の null は parse 時に
    // 拒否する。将来対応した種別を追加した段階で allowlist を広げる。
    let supports_null_data = matches!(
        kind,
        crate::ir::ChartKind::Line { .. }
            | crate::ir::ChartKind::Bar { .. }
            | crate::ir::ChartKind::Mixed { .. }
            | crate::ir::ChartKind::BoxPlot
            | crate::ir::ChartKind::Violin { .. }
    );
    if !supports_null_data {
        for ds in &raw.data.datasets {
            // Text that `+raw` does not read as a number has no value, like null.
            if let DataField::Nums(v) = &ds.data
                && v.iter().any(|value| match value {
                    None => true,
                    Some(RawChartValue::String(text)) => js_string_to_number(text).is_nan(),
                    Some(RawChartValue::Number(_)) => false,
                })
            {
                return Err(format!(
                    "{} は data 内の null を受け付けません",
                    raw.chart_type
                ));
            }
        }
    }

    // chart.js v4 の Colors プラグインはデータセットのいずれかに backgroundColor か
    // borderColor が指定されていれば chart 全体をスキップする(per-dataset ではない)。
    // An empty string is falsy in JavaScript: it sets no color. `plugins.colors` turned off
    // or forced has already been written into the datasets (`chartjs_elements`).
    let sets_color = |color: &Option<ScalarOrArray<String>>| match color {
        None => false,
        Some(ScalarOrArray::One(text)) => !text.is_empty(),
        Some(ScalarOrArray::Many(_)) => true,
    };
    let colors_plugin_skips_chart = raw
        .data
        .datasets
        .iter()
        .any(|ds| sets_color(&ds.background_color) || sets_color(&ds.border_color));

    let has_line_dataset_options = raw
        .data
        .datasets
        .iter()
        .any(|ds| ds.span_gaps.is_some() || ds.stepped.is_some());
    // The mixed layout (bars with lines, horizontal lines, scatter / bubble datasets on a
    // category chart) draws its line datasets with them too.
    if raw.chart_type == "line"
        && !matches!(kind, ChartKind::Line { .. } | ChartKind::Mixed { .. })
        && has_line_dataset_options
    {
        return Err("spanGaps and stepped are only supported for line charts".to_string());
    }

    if is_mixable_base
        && (strict || raw.chart_type == "line")
        && raw
            .data
            .datasets
            .iter()
            .zip(&series_types)
            .any(|(dataset, series_type)| {
                // A bubble dataset takes `pointStyle` and ignores the line options.
                !matches!(
                    series_type,
                    SeriesType::Line | SeriesType::Scatter | SeriesType::Bubble
                ) && (has_dataset_line_style_options(dataset)
                    || (strict && has_point_marker_options(dataset)))
            })
    {
        return Err(
            "pointStyle, showLine, borderDash, borderDashOffset, point colors, pointRotation, borderCapStyle, and borderJoinStyle are only supported for line and scatter datasets"
                .to_string(),
        );
    }

    // Read by every dataset of a line chart, and by the line datasets a mixed chart on
    // another base type draws (Chart.js resolves them per dataset type).
    // A bar root whose datasets all override to line resolves to a line chart.
    let mixed = matches!(kind, ChartKind::Mixed { .. } | ChartKind::Line { .. });
    // Bar datasets of a bar / line chart draw no line. (Scatter and radar datasets accept
    // the line element defaults copied into them, which Chart.js reads as well.)
    if strict
        && is_mixable_base
        && raw
            .data
            .datasets
            .iter()
            .zip(&series_types)
            .any(|(dataset, series_type)| {
                *series_type == SeriesType::Bar
                    && (dataset.span_gaps.is_some() || dataset.stepped.is_some())
            })
    {
        return Err("spanGaps and stepped are only supported for line datasets".to_string());
    }
    let line_dataset_options = raw
        .data
        .datasets
        .iter()
        .zip(&series_types)
        .map(|(dataset, series_type)| {
            if raw.chart_type == "line" {
                parse_line_dataset_options(dataset)
            } else if mixed && *series_type == SeriesType::Line {
                // Outside strict mode a bar root keeps ignoring values it cannot read.
                parse_line_dataset_options(dataset).or_else(|error| {
                    if strict {
                        Err(error)
                    } else {
                        Ok((false, None))
                    }
                })
            } else if matches!(kind, ChartKind::Scatter | ChartKind::Bubble) {
                // A scatter / bubble dataset that shows its line draws a Chart.js line
                // element, which reads `stepped`. (`spanGaps` waits for null points there.)
                // Strict mode rejects a dataset `stepped` on these roots by its key check
                // first, so only element defaults reach here; outside it, invalid values are
                // ignored as before.
                parse_line_dataset_options(dataset)
                    .map(|(_, step_mode)| (false, step_mode))
                    .or_else(|error| {
                        if strict {
                            Err(error)
                        } else {
                            Ok((false, None))
                        }
                    })
            } else {
                Ok((false, None))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;

    let dataset_line_styles = raw
        .data
        .datasets
        .iter()
        .enumerate()
        .map(|(index, dataset)| {
            let is_line_dataset = is_mixable_base && series_types[index] == SeriesType::Line;
            // On a point chart a line dataset is a scatter dataset that shows its line.
            let point_chart_line = is_point_base && series_types[index] == SeriesType::Line;
            // Decided by the dataset's own type, so a bubble dataset behaves the same on a
            // scatter or a bubble chart (Chart.js bubbles draw no line).
            let is_scatter_dataset = ((is_point_base || has_category_points)
                && series_types[index] == SeriesType::Scatter)
                || point_chart_line;
            if is_line_dataset {
                parse_dataset_line_style(dataset, index, true, None, strict)
                    .map(|style| Some(Box::new(style)))
            } else if matches!(kind, ChartKind::Radar) {
                // Radar datasets draw a closed line with points, styled like line datasets.
                parse_dataset_line_style(dataset, index, true, None, strict)
                    .map(|style| Some(Box::new(style)))
            } else if is_scatter_dataset {
                // Chart.js draws the line with `elements.line.borderWidth` (3) and the point
                // outlines with `elements.point.borderWidth` (1); a dataset `borderWidth`
                // sets both.
                parse_dataset_line_style(
                    dataset,
                    index,
                    point_chart_line,
                    Some(scalar_border_width(&dataset.border_width).unwrap_or(3.0)),
                    strict,
                )
                .map(|style| Some(Box::new(style)))
            } else if (is_point_base || has_category_points)
                && series_types[index] == SeriesType::Bubble
            {
                // Bubbles take `pointStyle` but never draw a connecting line, so the line
                // options stay ignored. Outside strict mode an unsupported `pointStyle` keeps
                // the default circle, as it did before bubbles read the option.
                let (point_style, styles) = match parse_dataset_point_style(dataset, index) {
                    Ok(styles) => styles,
                    Err(error) if strict => return Err(error),
                    Err(_) => (None, Vec::new()),
                };
                // Bubbles draw no line, but strict mode still checks the line options.
                let prefix = format!("data.datasets[{index}]");
                parse_border_cap_style(dataset, &prefix, strict)?;
                parse_border_join_style(dataset, &prefix, strict)?;
                let mut points = parse_point_markers(dataset, index, strict)?;
                points.style = styles;
                Ok(
                    (point_style.is_some() || points != PointMarkerOptions::default()).then(|| {
                        Box::new(DatasetLineStyle {
                            show_line: false,
                            point_style,
                            border_dash: Vec::new(),
                            border_dash_offset: 0.0,
                            chartjs: true,
                            line_width: None,
                            absent_categories: Vec::new(),
                            row_categories: Vec::new(),
                            ordered: false,
                            path_groups: Vec::new(),
                            vega_path: None,
                            points,
                            cap: Default::default(),
                            join: Default::default(),
                            clip: None,
                            window_context: None,
                            fill: None,
                            offset: (0.0, 0.0),
                            gradient: None,
                        })
                    }),
                )
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;

    let cubic_interpolation_modes = if is_mixable_base {
        raw.data
            .datasets
            .iter()
            .zip(&series_types)
            .map(|(ds, series_type)| {
                if *series_type == SeriesType::Line
                    || strict
                    || matches!(ds.cubic_interpolation_mode, RawCubicMode::Null)
                {
                    parse_cubic_interpolation_mode(ds)
                } else {
                    Ok(None)
                }
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        vec![None; raw.data.datasets.len()]
    };

    // `RawDataset` is shared by every chart type, but object-form borderRadius has
    // chart-specific meanings. Validate it as a bar option only for rendered bar datasets.
    let bar_border_radii = raw
        .data
        .datasets
        .iter()
        .enumerate()
        .map(|(i, ds)| {
            if series_types[i] != SeriesType::Bar
                || !matches!(kind, ChartKind::Bar { .. } | ChartKind::Mixed { .. })
            {
                return Ok(None);
            }
            ds.border_radius
                .as_ref()
                .map(|value| {
                    serde_json::from_value::<SchemaBorderRadius>(value.clone())
                        .map_err(|error| format!("datasets[{i}].borderRadius: {error}"))
                })
                .transpose()
        })
        .collect::<Result<Vec<_>, String>>()?;

    // typed `AxisOptions` 経由で読むことで、`beginAtZero` 等の camelCase タイポは
    // schema deserialize 時に拒否される(silent 素通り防止)。
    let index_scales = resolve_index_scales(
        raw.options.scales.as_ref(),
        &raw.data.datasets,
        &kind,
        strict,
    )?;
    // Without a scale `x`, the first declared x scale is the one `x_axis` is made from.
    if index_scales.primary != "x"
        && let Some(scales) = raw.options.scales.as_mut()
        && let Some(value) = scales
            .others
            .get(&index_scales.primary)
            .filter(|value| value.is_object())
    {
        let parsed = AxisOptions::deserialize(value)
            .map_err(|error| format!("options.scales.{}: {error}", index_scales.primary))?;
        scales.x = Some(parsed);
    }
    // The index scales a bar dataset is drawn on take the bar index defaults (`offset`).
    let bar_index_scales: HashSet<String> = index_scales
        .default_ids
        .iter()
        .zip(&series_types)
        .filter(|(_, series_type)| matches!(series_type, SeriesType::Bar))
        .map(|(id, _)| id.clone())
        .collect();
    // The index scales a dataset with object data is drawn on: Chart.js looks its labels
    // up in that scale's own labels.
    let object_index_scales: HashSet<String> = index_scales
        .dataset_ids
        .iter()
        .zip(object_datasets.iter().zip(&series_types))
        .filter(|(_, (objects, series_type))| {
            objects.is_some() || matches!(series_type, SeriesType::Scatter | SeriesType::Bubble)
        })
        .map(|(id, _)| id.clone())
        .collect();
    let x_opts = raw.options.scales.as_ref().and_then(|s| s.x.as_ref());
    let value_scales = resolve_value_scales(
        raw.options.scales.as_ref(),
        &raw.data.datasets,
        &kind,
        strict,
    )?;
    let y_opts = value_scales.options(0, raw.options.scales.as_ref());
    // The id of the scale `y_opts` comes from, for error paths.
    let y_scale_id = value_scales
        .ids
        .first()
        .map_or("y", String::as_str)
        .to_string();
    if has_category_points {
        // Scatter / bubble points in a bar/line chart are not drawn on a logarithmic value
        // scale yet; rather than place them linearly, reject it.
        if (0..value_scales.ids.len())
            .any(|index| is_logarithmic(value_scales.options(index, raw.options.scales.as_ref())))
        {
            return Err(
                "scatter/bubble dataset は対数の値軸を持つ bar/line チャートでは未対応です"
                    .to_string(),
            );
        }
    }
    // Chart.js stacks per value scale (`isStacked`): a dataset accumulates when its scale
    // sets `stacked`, or leaves it unset and the dataset names a stack id. With several
    // value scales each keeps its own setting, and the chart stacks when any dataset does.
    let value_scale_stacked: Vec<Option<bool>> = if value_scales.ids.len() > 1 {
        (0..value_scales.ids.len())
            .map(|index| {
                value_scales
                    .options(index, raw.options.scales.as_ref())
                    .and_then(|axis| axis.stacked)
            })
            .collect()
    } else {
        Vec::new()
    };
    if !value_scale_stacked.is_empty() {
        let any_stacks = raw
            .data
            .datasets
            .iter()
            .zip(&value_scales.dataset_axes)
            .any(|(dataset, &index)| match value_scale_stacked[index] {
                Some(flag) => flag,
                None => dataset.stack.is_some(),
            });
        match &mut kind {
            ChartKind::Bar { value_stacked, .. } | ChartKind::Mixed { value_stacked, .. } => {
                *value_stacked = any_stacks;
            }
            ChartKind::Line { stacked, .. } => *stacked = any_stacks,
            _ => {}
        }
    }

    // A horizontal bar chart's value scales are x scales, each stacking on its own.
    let horizontal_values = if matches!(
        kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    ) {
        resolve_horizontal_value_scales(raw.options.scales.as_ref(), &raw.data.datasets, strict)?
    } else {
        None
    };
    let horizontal_value_stacked: Vec<Option<bool>> = horizontal_values
        .as_ref()
        .map(|scales| {
            (0..scales.ids.len())
                .map(|index| {
                    scales
                        .options(index, raw.options.scales.as_ref())
                        .and_then(|axis| axis.stacked)
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(scales) = &horizontal_values {
        let any_stacks =
            raw.data
                .datasets
                .iter()
                .zip(&scales.dataset_axes)
                .any(|(dataset, &index)| match horizontal_value_stacked[index] {
                    Some(flag) => flag,
                    None => dataset.stack.is_some(),
                });
        if let ChartKind::Bar { value_stacked, .. } = &mut kind {
            *value_stacked = any_stacks;
        }
    }

    let x_is_temporal = axis_is_temporal(x_opts);
    let y_is_temporal = axis_is_temporal(y_opts);
    if has_category_points && (x_is_temporal || y_is_temporal) {
        return Err(
            "scatter/bubble dataset は時間軸の bar/line チャートでは未対応です".to_string(),
        );
    }
    let supports_cartesian_temporal = matches!(
        kind,
        ChartKind::Bar { .. }
            | ChartKind::Line { .. }
            | ChartKind::Mixed { .. }
            | ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Violin { .. }
    );
    if !supports_cartesian_temporal
        && (x_is_temporal
            || y_is_temporal
            || x_opts.is_some_and(|axis| axis.time.is_some())
            || y_opts.is_some_and(|axis| axis.time.is_some()))
    {
        return Err("temporal scales are only supported for Cartesian chart types".to_string());
    }
    for (name, opts, temporal) in [("x", x_opts, x_is_temporal), ("y", y_opts, y_is_temporal)] {
        if opts.is_some_and(|axis| axis.time.is_some()) && !temporal {
            return Err(format!(
                "options.scales.{name}.time requires type 'time' or 'timeseries'"
            ));
        }
    }
    let x_time = axis_time_options(x_opts);
    let y_time = axis_time_options(y_opts);
    for (axis, options) in [("x", x_time.as_ref()), ("y", y_time.as_ref())] {
        if let Some(options) = options {
            if let Some(format) = options.parser.as_deref() {
                crate::temporal::validate_time_format(
                    &format!("options.scales.{axis}.time.parser"),
                    format,
                    false,
                )?;
            }
            for (unit, format) in &options.display_formats {
                crate::temporal::validate_time_format(
                    &format!("options.scales.{axis}.time.displayFormats.{unit:?}"),
                    format,
                    true,
                )?;
            }
        }
    }
    let index_axis_name = match &kind {
        ChartKind::Bar {
            horizontal: true, ..
        }
        | ChartKind::Mixed {
            horizontal: true, ..
        } => Some("y"),
        ChartKind::Bar {
            horizontal: false, ..
        }
        | ChartKind::Line { .. }
        | ChartKind::Mixed {
            horizontal: false, ..
        }
        | ChartKind::Violin { horizontal: false }
        | ChartKind::BoxPlot => Some("x"),
        ChartKind::Violin { horizontal: true } => Some("y"),
        _ => None,
    };
    // Chart.js `CategoryScale.getLabels()`: the scale's own `labels`, then `data.xLabels`
    // for a horizontal scale or `data.yLabels` for a vertical one, then `data.labels`.
    let category_index_axis = index_axis_name.filter(|axis| match *axis {
        "x" => !x_is_temporal,
        _ => !y_is_temporal,
    });
    // Extra x scales without labels of their own show the data's.
    let data_index_labels = raw
        .data
        .x_labels
        .clone()
        .unwrap_or_else(|| raw.data.labels.clone());
    if let Some(axis) = category_index_axis {
        let scale_labels = index_scale_options(raw.options.scales.as_ref(), axis)
            .and_then(|options| options.labels.clone());
        let data_labels = if axis == "x" {
            raw.data.x_labels.take()
        } else {
            raw.data.y_labels.take()
        };
        if let Some(labels) = scale_labels {
            raw.data.labels = labels.into_iter().map(RawChartValue::String).collect();
        } else if let Some(labels) = data_labels {
            raw.data.labels = labels;
        }
        // `Scale.init` parses `min` then `max` before any dataset is parsed, so a bound
        // that names an unknown label appends it ahead of the labels datasets add.
        let options = index_scale_options(raw.options.scales.as_ref(), axis);
        let bounds = [
            options.and_then(|o| o.min.clone()),
            options.and_then(|o| o.max.clone()),
        ];
        for bound in bounds.into_iter().flatten() {
            if let ScaleBound::Label(label) = bound {
                let known = raw
                    .data
                    .labels
                    .iter()
                    .any(|value| matches!(value, RawChartValue::String(s) if *s == label));
                if !known {
                    raw.data.labels.push(RawChartValue::String(label));
                }
            }
        }
    }
    // A line chart whose x scale is `linear` places object data at their x values (Chart.js
    // `LinearScale.parse`: `+raw`, non-finite dropped). The datasets' x values, merged and
    // sorted, become the categories; each datum then names its category by label.
    let x_linear_values = if matches!(kind, ChartKind::Line { .. })
        && index_axis_name == Some("x")
        && x_opts.and_then(|axis| axis.r#type.as_deref()) == Some("linear")
        && !object_datasets.is_empty()
        && object_datasets.iter().all(Option::is_some)
    {
        let parse = |value: &RawChartValue| -> Option<f64> {
            let number = match value {
                RawChartValue::Number(number) => *number,
                RawChartValue::String(text) => js_string_to_number(text),
            };
            // `+ 0.0` folds -0 into 0, as Chart.js places both at 0.
            number.is_finite().then_some(number + 0.0)
        };
        // Hidden datasets leave the domain (Chart.js reads visible metas only); their points
        // are dropped with them.
        let hidden: Vec<bool> = raw
            .data
            .datasets
            .iter()
            .map(|dataset| dataset.hidden.as_ref().is_some_and(json_truthy))
            .collect();
        let mut values: Vec<f64> = object_datasets
            .iter()
            .zip(&hidden)
            .filter(|(_, hidden)| !**hidden)
            .flat_map(|(objects, _)| objects.iter().flatten())
            .filter_map(|datum| parse(&datum.index))
            .collect();
        values.sort_by(f64::total_cmp);
        values.dedup();
        for datum in object_datasets.iter_mut().flatten().flatten() {
            datum.index = match parse(&datum.index) {
                Some(value) if values.binary_search_by(|v| v.total_cmp(&value)).is_ok() => {
                    RawChartValue::String(js_number_text(value))
                }
                _ => RawChartValue::Number(f64::NAN),
            };
        }
        raw.data.labels = values
            .iter()
            .map(|&value| RawChartValue::String(js_number_text(value)))
            .collect();
        Some(values)
    } else {
        None
    };
    // A line or vertical bar chart on a time x scale places object data at their parsed
    // times (Chart.js `TimeScale.parse`; unparsable values are dropped). Without labels of
    // its own, the data's times, merged and sorted, become the labels; each datum then names
    // its label.
    let x_temporal_objects = x_is_temporal
        && index_axis_name == Some("x")
        && matches!(
            kind,
            ChartKind::Line { .. }
                | ChartKind::Bar {
                    horizontal: false,
                    ..
                }
        )
        && raw.data.labels.is_empty()
        && !object_datasets.is_empty()
        && object_datasets.iter().all(Option::is_some);
    if x_temporal_objects {
        let time = x_time.as_ref().expect("temporal x axis has options");
        let parse = |value: &RawChartValue| -> Option<i64> {
            match value {
                RawChartValue::Number(number) => {
                    parse_epoch_millis(String::new, *number, time).ok()
                }
                RawChartValue::String(text) => parse_temporal_string("", text, time).ok(),
            }
        };
        // Hidden datasets leave the axis (Chart.js reads visible metas only); their points
        // are dropped with them.
        let hidden: Vec<bool> = raw
            .data
            .datasets
            .iter()
            .map(|dataset| dataset.hidden.as_ref().is_some_and(json_truthy))
            .collect();
        let mut times: Vec<i64> = object_datasets
            .iter()
            .zip(&hidden)
            .filter(|(_, hidden)| !**hidden)
            .flat_map(|(objects, _)| objects.iter().flatten())
            .filter_map(|datum| parse(&datum.index))
            .collect();
        times.sort_unstable();
        times.dedup();
        for datum in object_datasets.iter_mut().flatten().flatten() {
            datum.index = match parse(&datum.index) {
                Some(millis) if times.binary_search(&millis).is_ok() => {
                    RawChartValue::String(crate::num::fmt_num(millis as f64))
                }
                _ => RawChartValue::Number(f64::NAN),
            };
        }
        raw.data.labels = times
            .iter()
            .map(|&millis| RawChartValue::Number(millis as f64))
            .collect();
    }
    let x_linear_index = x_linear_values.is_some();
    let x_positions = if let Some(values) = x_linear_values {
        XPositions::Linear { values }
    } else if x_is_temporal && index_axis_name == Some("x") {
        XPositions::Temporal {
            unix_millis: parse_temporal_labels(
                &raw.data.labels,
                "options.scales.x",
                x_time.as_ref().expect("temporal x axis has options"),
            )?,
        }
    } else {
        XPositions::Category
    };
    let y_positions = if y_is_temporal && index_axis_name == Some("y") {
        XPositions::Temporal {
            unix_millis: parse_temporal_labels(
                &raw.data.labels,
                "options.scales.y",
                y_time.as_ref().expect("temporal y axis has options"),
            )?,
        }
    } else {
        XPositions::Category
    };
    // Chart.js `TimeScale.getLabelTimestamps` on a chart without an index scale (scatter,
    // bubble): the scale's `labels`, else `data.xLabels` / `data.yLabels`, else
    // `data.labels`, parsed as times; labels that do not parse are dropped.
    let value_time_labels = |axis: &str, time: Option<&TimeOptions>| -> Vec<i64> {
        let Some(time) = time.filter(|_| index_axis_name.is_none()) else {
            return Vec::new();
        };
        let scale_labels = index_scale_options(raw.options.scales.as_ref(), axis)
            .and_then(|options| options.labels.clone())
            .map(|labels| labels.into_iter().map(RawChartValue::String).collect());
        let data_labels = if axis == "x" {
            raw.data.x_labels.clone()
        } else {
            raw.data.y_labels.clone()
        };
        let labels: Vec<RawChartValue> = scale_labels
            .or(data_labels)
            .unwrap_or_else(|| raw.data.labels.clone());
        let field = format!("options.scales.{axis}");
        let mut times: Vec<i64> = labels
            .iter()
            .filter_map(|label| match label {
                RawChartValue::Number(value) => {
                    parse_epoch_millis(|| field.clone(), *value, time).ok()
                }
                RawChartValue::String(value) => parse_temporal_string(&field, value, time).ok(),
            })
            .collect();
        times.sort_unstable();
        times.dedup();
        times
    };
    let x_time_labels = value_time_labels("x", x_time.as_ref().filter(|_| x_is_temporal));
    let y_time_labels = value_time_labels("y", y_time.as_ref().filter(|_| y_is_temporal));
    let temporal_index = match index_axis_name {
        Some("x") => x_is_temporal,
        Some("y") => y_is_temporal,
        _ => false,
    };
    let mut categories = labels_to_categories(raw.data.labels, temporal_index)?;
    // Chart.js parses datasets in data order, so labels a scatter dataset adds are visible
    // to the datasets after it.
    let mut category_lookup = if has_category_points || has_object_data {
        category_label_lookup(&categories)
    } else {
        CategoryLabelLookup::new()
    };
    if has_object_data && temporal_index && !x_temporal_objects {
        return Err(
            "オブジェクト形式の data は時間軸の bar/line チャートでは未対応です".to_string(),
        );
    }
    // Chart.js parses datasets in order, so a label that a scatter / bubble dataset appends
    // exists only for the datasets after it: an earlier bar / line value past the labels it
    // saw parses with `x: null` and is not drawn. Each dataset keeps that label count.
    let mut labels_at_parse = Vec::with_capacity(raw.data.datasets.len());
    let category_point_xs: Vec<Option<Vec<f64>>> = raw
        .data
        .datasets
        .iter()
        .zip(&series_types)
        .zip(&object_datasets)
        .map(|((dataset, series_type), objects)| {
            labels_at_parse.push(categories.len());
            if let Some(objects) = objects {
                return Some(
                    objects
                        .iter()
                        .enumerate()
                        .map(|(index, datum)| {
                            category_point_position(
                                &mut categories,
                                &mut category_lookup,
                                index,
                                &datum.index,
                            )
                        })
                        .collect(),
                );
            }
            (has_category_points && matches!(series_type, SeriesType::Scatter | SeriesType::Bubble))
                .then(|| {
                    category_point_positions(&mut categories, &mut category_lookup, &dataset.data)
                })
        })
        .collect();

    // 値軸(bar/line/violin)と scatter/bubble の数値 x/y 軸で log を許可する。
    // カテゴリ軸や未対応 kind への type:"logarithmic" 指定は黙って無視(Linear のまま)。
    let x_axis_is_log = matches!(
        kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        } | ChartKind::Mixed {
            horizontal: true,
            ..
        } | ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Violin { horizontal: true }
    ) && is_logarithmic(x_opts);
    let y_axis_is_log = matches!(
        kind,
        ChartKind::Bar {
            horizontal: false,
            ..
        } | ChartKind::Mixed {
            horizontal: false,
            ..
        } | ChartKind::Line { .. }
            | ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::BoxPlot
            | ChartKind::Violin { horizontal: false }
    ) && is_logarithmic(y_opts);
    let x_axis_scale_kind = if x_axis_is_log {
        ScaleKind::Logarithmic
    } else if x_is_temporal {
        axis_scale_kind(x_opts)
    } else {
        ScaleKind::Linear
    };
    let y_axis_scale_kind = if y_axis_is_log {
        ScaleKind::Logarithmic
    } else if y_is_temporal {
        axis_scale_kind(y_opts)
    } else {
        ScaleKind::Linear
    };
    // Chart.js `position: "top"` puts the x scale of a bar, line or vertical mixed chart
    // above the chart area. Elsewhere only `bottom` is drawn (strict mode rejects the rest).
    let x_top = match x_opts.and_then(|options| options.position.as_deref()) {
        None | Some("bottom") => false,
        Some("top")
            if matches!(
                kind,
                ChartKind::Bar { .. }
                    | ChartKind::Line { .. }
                    | ChartKind::Mixed {
                        horizontal: false,
                        ..
                    }
            ) =>
        {
            true
        }
        Some(other) if strict => {
            return Err(format!(
                "options.scales.x.position `{other}` is not supported for this chart"
            ));
        }
        Some(_) => false,
    };
    // `reverse` runs value scales and scatter / bubble axes backwards (here) and category
    // index scales (`x_index_reverse` / `y_index_reverse` below). A time index scale keeps
    // its order (strict mode rejects `reverse` there).
    let x_reverse_supported = matches!(
        kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        } | ChartKind::Mixed {
            horizontal: true,
            ..
        } | ChartKind::Scatter
            | ChartKind::Bubble
    ) || x_linear_index;
    let y_reverse_supported = matches!(
        kind,
        ChartKind::Bar {
            horizontal: false,
            ..
        } | ChartKind::Line { .. }
            | ChartKind::Mixed {
                horizontal: false,
                ..
            }
            | ChartKind::Scatter
            | ChartKind::Bubble
    );
    // A category index scale with `reverse` runs its categories right to left.
    let x_index_reverse = !x_is_temporal
        && !x_linear_index
        && matches!(
            kind,
            ChartKind::Bar {
                horizontal: false,
                ..
            } | ChartKind::Line { .. }
                | ChartKind::Mixed {
                    horizontal: false,
                    ..
                }
        )
        && x_opts.and_then(|a| a.reverse) == Some(true);
    let y_index_reverse = !y_is_temporal
        && matches!(
            kind,
            ChartKind::Bar {
                horizontal: true,
                ..
            } | ChartKind::Mixed {
                horizontal: true,
                ..
            }
        )
        && y_opts.and_then(|a| a.reverse) == Some(true);
    if strict {
        for (axis, opts, supported) in [
            ("x", x_opts, x_reverse_supported || x_index_reverse),
            ("y", y_opts, y_reverse_supported || y_index_reverse),
        ] {
            if !supported && opts.and_then(|a| a.reverse) == Some(true) {
                return Err(format!(
                    "options.scales.{axis}.reverse: only value scales, category index scales and scatter / bubble axes can be reversed"
                ));
            }
        }
    }
    let is_mixed = matches!(kind, ChartKind::Mixed { .. });
    let value_axis_time = if index_axis_name == Some("y") {
        x_time.as_ref().map(|time| ("options.scales.x", time))
    } else {
        y_time.as_ref().map(|time| ("options.scales.y", time))
    };
    // Whether dataset `i` is drawn on the first value scale, the only one that can be
    // temporal.
    let on_primary_value_scale = |i: usize| {
        horizontal_values.as_ref().map_or_else(
            || value_scales.dataset_axes.get(i).copied().unwrap_or(0) == 0,
            |scales| scales.dataset_axes.get(i).copied().unwrap_or(0) == 0,
        )
    };
    let dataset_count = raw.data.datasets.len();
    // Chart.js sorts bar datasets by `order` too: slots, stacking and the legend follow it.
    let sorts_by_order = is_mixed || matches!(kind, ChartKind::Bar { .. });
    let mut dataset_orders = sorts_by_order.then(|| Vec::with_capacity(raw.data.datasets.len()));
    let labels_by_dataset = matches!(
        kind,
        ChartKind::Bar { .. } | ChartKind::Line { .. } | ChartKind::Mixed { .. }
    );
    // Scatter, bubble and radar charts label every dataset's points (the plugin's `point`
    // positioner), whatever their `type`; pie, doughnut and polarArea charts their arcs.
    let points_labelled = matches!(
        kind,
        ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Radar
            | ChartKind::Pie { vega: None, .. }
            | ChartKind::PolarArea
    );
    // Object data expand to one value per category, so a few data per dataset can
    // allocate datasets × categories values: bound that before allocating.
    let expanded = object_datasets
        .iter()
        .flatten()
        .count()
        .checked_mul(categories.len());
    if expanded.is_none_or(|count| count > MAX_OBJECT_DATA_EXPANSION) {
        return Err(format!(
            "オブジェクト data のデータセット数 × カテゴリ数が多すぎます (上限 {MAX_OBJECT_DATA_EXPANSION})"
        ));
    }
    let hidden = dataset_hidden_flags(&raw.data.datasets, &kind, strict)?;
    // The Colors plugin counts one palette color per slice across the rings of a pie
    // (`colorizeDoughnutDataset`): the second ring continues where the first stopped.
    let mut arc_color_offset = 0usize;
    let mut category_legend_strokes: Vec<Option<LegendBoxStroke>> = Vec::new();
    let legend_point_style = raw
        .options
        .plugins
        .legend
        .as_ref()
        .and_then(|legend| legend.labels.as_ref())
        .is_some_and(|labels| labels.use_point_style == Some(true));
    // A fill reads its target line by category, so a chart with any fill keeps every line
    // on one value per category.
    let any_fill = raw
        .data
        .datasets
        .iter()
        .enumerate()
        .any(|(index, dataset)| dataset.fill.to_area_fill(index, dataset_count).is_some());
    let line_data_order_allowed = matches!(kind, ChartKind::Line { stacked: false, .. })
        && !any_fill
        && x_opts.is_none_or(|axis| axis.min.is_none() && axis.max.is_none());
    let series: Vec<Series> = raw
        .data
        .datasets
        .into_iter()
        .enumerate()
        .zip(dataset_line_styles)
        .zip(category_point_xs)
        .zip(object_datasets)
        .map(
            |((((i, ds), mut line_style), category_xs), objects)| -> Result<Series, String> {
                if let Some(orders) = dataset_orders.as_mut() {
                    orders.push(ds.order.unwrap_or(0.0));
                }
                let area_fill = ds.fill.to_area_fill(i, dataset_count);
                // Object data sit at the categories they name: one value per category.
                let mut objects = match (objects, &category_xs) {
                    (Some(objects), Some(xs)) => Some(CategoryObjects::new(
                        objects,
                        xs,
                        categories.len(),
                        value_axis_time.filter(|_| on_primary_value_scale(i)),
                        value_axis,
                        i,
                    )?),
                    _ => None,
                };
                // Chart.js joins a line's points in data order. The lines of an unstacked,
                // unfilled line chart without an index window draw out-of-order or repeated
                // data so; the others keep one value per category.
                let data_order_allowed =
                    series_types[i] == SeriesType::Line && line_data_order_allowed;
                if let Some(objects) = objects.as_mut().filter(|_| !data_order_allowed) {
                    objects.path = None;
                }
                let data_label = if points_labelled
                    || labels_by_dataset
                        && matches!(series_types[i], SeriesType::Bar | SeriesType::Line)
                {
                    resolve_data_label(
                        i,
                        raw.options.plugins.datalabels.as_ref(),
                        ds.datalabels.as_deref(),
                        || {
                            objects.as_ref().map_or_else(
                                || data_label_texts(&ds.data),
                                CategoryObjects::label_texts,
                            )
                        },
                        &theme,
                    )
                } else {
                    None
                };
                // Only the lines of vertical line and mixed charts draw past the axis range
                // so far; elsewhere values stay clamped to the axis edge.
                if matches!(
                    kind,
                    ChartKind::Line { .. }
                        | ChartKind::Mixed {
                            horizontal: false,
                            ..
                        }
                ) && series_types[i] == SeriesType::Line
                {
                    if let Some(style) = line_style.as_mut() {
                        let axis = value_scales.dataset_axes.get(i).copied().unwrap_or(0);
                        style.clip = Some(resolve_dataset_clip(
                            ds.clip.as_ref(),
                            i,
                            x_opts,
                            value_scales.options(axis, raw.options.scales.as_ref()),
                            strict,
                        )?);
                    }
                } else if strict && ds.clip.is_some() {
                    return Err(format!(
                        "data.datasets[{i}].clip is only supported for line datasets on a vertical line or mixed chart"
                    ));
                }
                if let (Some(objects), Some(style)) = (&objects, line_style.as_mut()) {
                    if let Some(path) = &objects.path {
                        // A vertex without a position sits on category 0 with no value.
                        style.row_categories = path
                            .iter()
                            .map(|vertex| vertex.category.unwrap_or(0))
                            .collect();
                        style.ordered = true;
                    } else if objects.absent.iter().any(|absent| *absent) {
                        style.absent_categories = objects.absent.clone();
                    }
                    let points = &mut style.points;
                    points.fill = objects.by_category(std::mem::take(&mut points.fill));
                    points.stroke = objects.by_category(std::mem::take(&mut points.stroke));
                    points.border_width =
                        objects.by_category(std::mem::take(&mut points.border_width));
                    points.radius = objects.by_category(std::mem::take(&mut points.radius));
                    points.rotation = objects.by_category(std::mem::take(&mut points.rotation));
                    points.style = objects.by_category(std::mem::take(&mut points.style));
                }
                // 点ベースは点データ、boxplot はボックスデータ、それ以外は数値配列を採る。`data` は一度だけ消費する。
                let mut bar_starts = objects.as_ref().and_then(|objects| objects.starts.clone());
                let mut past_label_values = Vec::new();
                let (values, points, box_points, violin_samples) = if let Some(objects) = &objects {
                    let values = match &objects.path {
                        Some(path) => path.iter().map(|vertex| vertex.value).collect(),
                        None => objects.values.clone(),
                    };
                    (values, vec![], vec![], vec![])
                } else if let Some(xs) = &category_xs {
                    (vec![], ds.data.into_category_points(xs, i)?, vec![], vec![])
                } else if is_point_based {
                    (
                        vec![],
                        ds.data.into_points(x_time.as_ref(), y_time.as_ref(), i)?,
                        vec![],
                        vec![],
                    )
                } else if is_boxplot {
                    (vec![], vec![], ds.data.into_box_points(), vec![])
                } else if is_violin {
                    (vec![], vec![], vec![], ds.data.into_violin_samples())
                } else {
                    // 対数軸で描画できない値のスキップは layout 層で行う。IR の values は
                    // introspection API が入力値をそのまま報告できるよう保持する。
                    // Only the primary value scale can be temporal; extra scales parse
                    // plain numbers.
                    let (mut values, starts) = ds.data.into_values_with_starts(
                        value_axis_time.filter(|_| on_primary_value_scale(i)),
                        i,
                    )?;
                    if has_category_points || has_object_data {
                        // A value past the labels this dataset saw has no category: it is
                        // not drawn, but still counts in the value scale's range.
                        for value in values.iter_mut().skip(labels_at_parse[i]) {
                            past_label_values.push(std::mem::replace(value, f64::NAN));
                        }
                    }
                    bar_starts = starts;
                    (values, vec![], vec![], vec![])
                };
                // `"flex"` bars of object data measure their width from their neighbours.
                let flex_spans = match (&objects, &category_xs) {
                    // A time index axis spaces its categories by their timestamps, which
                    // category steps cannot measure.
                    (Some(objects), Some(xs))
                        if series_types[i] == SeriesType::Bar
                            && !x_is_temporal
                            && !y_is_temporal
                            && matches!(
                                ds.bar_thickness,
                                Some(SchemaBarThickness::Mode(
                                    crate::schema::chartjs::BarThicknessMode::Flex
                                ))
                            ) =>
                    {
                        let direction = if x_index_reverse || y_index_reverse {
                            -1.0
                        } else {
                            1.0
                        };
                        Some(Box::new(objects.flex_spans(xs, direction)))
                    }
                    _ => None,
                };
                let n = if let Some(objects) = &objects {
                    objects.path.as_ref().map_or(objects.item_at.len(), Vec::len)
                } else if is_point_based || category_xs.is_some() {
                    points.len()
                } else if is_boxplot {
                    box_points.len()
                } else if is_violin {
                    violin_samples.len()
                } else {
                    values.len()
                };
                // Pies and doughnuts take the palette's solid border colors; polar areas
                // take its half-transparent background colors (`colorizePolarAreaDataset`).
                let fill_alpha = if (is_pie && !matches!(kind, ChartKind::PolarArea)) || is_progress {
                    1.0_f32
                } else {
                    0.5_f32
                };
                let color_index = if is_pie {
                    let offset = arc_color_offset;
                    arc_color_offset = arc_color_offset.saturating_add(n);
                    offset
                } else {
                    i
                };
                // An empty string sets no color (JavaScript falsy): the palette fills it.
                let background_color = ds
                    .background_color
                    .filter(|color| !matches!(color, ScalarOrArray::One(text) if text.is_empty()));
                // So does an empty array: an indexable option with no entry falls back.
                let border_color = ds.border_color.filter(|color| match color {
                    ScalarOrArray::One(text) => !text.is_empty(),
                    ScalarOrArray::Many(colors) => !colors.is_empty(),
                });
                let has_explicit_bg = background_color.is_some();
                let has_explicit_border = border_color.is_some();
                // chart.js v4 の Colors プラグインは chart 内のいずれかのデータセットに
                // backgroundColor か borderColor が指定されていれば chart 全体をスキップし、
                // 未設定側は rgba(0,0,0,0.1) になる。pie/progress は独自パレットのため除外。
                let colors_plugin_skips = !is_progress && colors_plugin_skips_chart;
                let global_default = |count: usize| {
                    vec![
                        Color {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 0.1,
                        };
                        count
                    ]
                };
                // With the plugin standing down, a color that does not parse takes the
                // default too, never a palette color.
                let palette_off_default = colors_plugin_skips.then(|| global_default(1)[0]);
                let fill = if colors_plugin_skips && !has_explicit_bg {
                    global_default(n.max(1))
                } else {
                    resolve_colors(
                        background_color,
                        is_pie,
                        color_index,
                        n,
                        &theme.palette,
                        fill_alpha,
                        theme.is_custom_palette,
                        palette_off_default,
                    )
                };
                let stroke = if colors_plugin_skips && !has_explicit_border {
                    global_default(fill.len())
                } else {
                    resolve_colors(
                        border_color,
                        is_pie,
                        color_index,
                        n,
                        &theme.palette,
                        1.0,
                        theme.is_custom_palette,
                        palette_off_default,
                    )
                };
                // Per-datum colors follow each datum to the category it names.
                let (fill, stroke) = match &objects {
                    Some(objects) => (objects.by_category(fill), objects.by_category(stroke)),
                    None => (fill, stroke),
                };
                let point_lists_vary = line_style
                    .as_ref()
                    .is_some_and(|style| style.points.varies());
                let color_index_offset = usize::from(
                    objects.is_some() && (fill.len() > 1 || stroke.len() > 1 || point_lists_vary),
                );
                // 実効描画種別。線の既定線幅(3.0)を chart 基本型でなく系列種別で決めるため、
                // 単一種別(全 Line→3.0 / 全 Bar→1.0)では従来と byte 一致し、混合では line だけ太くなる。
                let series_type = series_types[i];
                let bar_geometry = if series_type == SeriesType::Bar
                    && matches!(kind, ChartKind::Bar { .. } | ChartKind::Mixed { .. })
                    && (ds.category_percentage.is_some()
                        || ds.bar_percentage.is_some()
                        || ds.bar_thickness.is_some()
                        || ds.max_bar_thickness.is_some()
                        || ds.min_bar_length.is_some()
                        || bar_border_radii[i].is_some()
                        || ds.base.is_some()
                        || ds.border_skipped.is_some()
                        || ds.grouped == Some(false)
                        || ds.skip_null == Some(true)
                        || scalar_border_width(&ds.border_width).is_some_and(|width| width > 0.0))
                {
                    Some(BarGeometryOptions {
                        category_percentage: ds.category_percentage,
                        bar_percentage: ds.bar_percentage,
                        bar_thickness: ds.bar_thickness.map(|thickness| match thickness {
                            SchemaBarThickness::Pixels(value) => BarThickness::Pixels(value),
                            SchemaBarThickness::Mode(
                                crate::schema::chartjs::BarThicknessMode::Flex,
                            ) => BarThickness::Flex,
                        }),
                        max_bar_thickness: ds.max_bar_thickness,
                        min_bar_length: ds.min_bar_length,
                        border_radius: bar_border_radii[i].map(|radius| match radius {
                            SchemaBorderRadius::Pixels(value) => BarBorderRadius::Uniform(value),
                            SchemaBorderRadius::Corners(corners) => BarBorderRadius::Corners {
                                top_left: corners.top_left,
                                top_right: corners.top_right,
                                bottom_left: corners.bottom_left,
                                bottom_right: corners.bottom_right,
                            },
                        }),
                        base: ds.base.filter(|value| value.is_finite()),
                        border_skipped: ds.border_skipped.map(bar_border_skipped),
                        declared_first: i == 0,
                        ungrouped: ds.grouped == Some(false),
                        skip_null: ds.skip_null == Some(true),
                        border_width: scalar_border_width(&ds.border_width)
                            .filter(|width| width.is_finite() && *width > 0.0)
                            .unwrap_or(0.0),
                        vega: None,
                        flex_span: None,
                        inflate_amount: chartjs_bar_inflate_amount(
                            ds.bar_thickness.as_ref(),
                            ds.category_percentage,
                            ds.bar_percentage,
                        ),
                    })
                } else {
                    None
                };
                let border_width = scalar_border_width(&ds.border_width);
                let legend_border_width = border_width;
                // Arcs read `borderWidth` per data index (indexable); other elements take
                // one width for the dataset.
                let arc_border_widths = match &ds.border_width {
                    Some(ScalarOrArray::Many(widths)) if arc_borders => {
                        Some(Box::new(widths.clone()))
                    }
                    Some(ScalarOrArray::Many(_)) => {
                        return Err(format!(
                            "data.datasets[{i}].borderWidth arrays are only supported on pie, doughnut and polarArea charts"
                        ));
                    }
                    _ => None,
                };
                // An arc's border is `#fff` 2 px unless the dataset sets it: the colors
                // plugin only fills arcs.
                let arc_border_width_at = |index: usize| match arc_border_widths.as_deref() {
                    Some(widths) if !widths.is_empty() => widths[index % widths.len()],
                    _ => border_width.unwrap_or(2.0),
                };
                if is_pie && i == 0 {
                    // The pie legend lists dataset 0's arcs with their own outlines.
                    category_legend_strokes = (0..n)
                        .map(|index| {
                            let color = if has_explicit_border {
                                crate::ir::color_at(&stroke, index)
                            } else {
                                ARC_BORDER_COLOR
                            };
                            legend_box_stroke(color, arc_border_width_at(index))
                        })
                        .collect();
                }
                let stroke = if arc_borders && !has_explicit_border {
                    vec![ARC_BORDER_COLOR]
                } else {
                    stroke
                };
                let mut series = Series {
                    legend_stroke: None,
                    name: ds.label,
                    values,
                    points,
                    fill,
                    stroke,
                    // Point charts outline their points (1px) whatever the dataset type; a line
                    // dataset's own width lives in its line style.
                    stroke_width: border_width.unwrap_or(if arc_borders {
                        2.0
                    } else if is_point_base {
                        1.0
                    } else {
                        default_border_width(series_type)
                    }),
                    area: area_fill.is_some(),
                    area_fill,
                    interpolation: match cubic_interpolation_modes[i] {
                        Some(CubicMode::Monotone) => LineInterpolation::ChartjsMonotone,
                        Some(CubicMode::Default) | None => {
                            line_interpolation(normalize_tension(ds.tension))
                        }
                    },
                    span_gaps: line_dataset_options[i].0,
                    step_mode: line_dataset_options[i].1,
                    line_style,
                    series_type,
                    // Raw id: Chart.js places bars by the raw `meta.stack` and accumulates by
                    // `meta.stack || meta.type` (see `layout::common::stack_group_indices`).
                    stack: if is_mixable_base { ds.stack } else { None },
                    bar_geometry,
                    point_radius: parse_point_radius(ds.point_radius.as_deref(), i)?.0,
                    point_fill: None,
                    trail_widths: None,
                    violin_samples,
                    box_points,
                    tree: vec![],
                    links: vec![],
                    value_axis: horizontal_values
                        .as_ref()
                        .map_or(&value_scales.dataset_axes, |scales| &scales.dataset_axes)
                        .get(i)
                        .copied()
                        .unwrap_or(0),
                    index_scale: index_scales.dataset_slots.get(i).copied().unwrap_or(0),
                    color_index_offset,
                    past_label_values,
                    flex_spans,
                    arc_border_widths,
                    data_label,
                    bar_starts: bar_starts
                        .filter(|starts| starts.iter().any(|start| !start.is_nan()))
                        .map(Box::new),
                    financial: None,
                };
                if let Some((financial, texts, draw_order)) =
                    financial.as_mut().and_then(|table| table.take(i))
                {
                    series.financial = Some(Box::new(financial));
                    if let Some(label) = series.data_label.as_mut() {
                        label.texts = texts;
                        label.draw_order = draw_order;
                    }
                }
                if value_scales.off_plot.get(i).copied().unwrap_or(false) {
                    series.values.fill(f64::NAN);
                    for point in &mut series.points {
                        point.y = f64::NAN;
                    }
                }
                series.legend_stroke = chartjs_legend_stroke(
                    &series,
                    &kind,
                    legend_border_width,
                    legend_point_style,
                );
                Ok(series)
            },
        )
        .collect::<Result<Vec<_>, String>>()?;

    // Chart.js は order 昇順で凡例・tooltip の系列を並べ、同値では宣言順を使う。
    // 描画側はこの順序を逆にたどり、高い order を先に(背面へ)描く。
    // 非 mixed chart は追加の order 配列・並べ替え領域を確保しない。
    // Each shown series' index in `data.datasets`, when `order` moved any.
    let mut declaration_indices = Vec::new();
    let (series, hidden) = if let Some(orders) = dataset_orders {
        let mut ordered_series: Vec<(f64, usize, Series)> = series
            .into_iter()
            .zip(orders)
            .enumerate()
            .map(|(index, (series, order))| (order, index, series))
            .collect();
        ordered_series.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.1.cmp(&b.1))
        });
        let mut original_to_sorted = vec![0; ordered_series.len()];
        for (sorted_index, (_, original_index, _)) in ordered_series.iter().enumerate() {
            original_to_sorted[*original_index] = sorted_index;
        }
        for (_, _, series) in &mut ordered_series {
            if let Some(area_fill) = series.area_fill.as_mut()
                && let AreaFillTarget::Dataset(original_index) = &mut area_fill.target
            {
                *original_index = original_to_sorted[*original_index];
            }
        }
        let sorted_hidden = ordered_series
            .iter()
            .map(|(_, original_index, _)| hidden[*original_index])
            .collect::<Vec<_>>();
        if ordered_series
            .iter()
            .enumerate()
            .any(|(sorted_index, (_, original_index, _))| sorted_index != *original_index)
        {
            declaration_indices = ordered_series
                .iter()
                .zip(&sorted_hidden)
                .filter(|(_, hidden)| !**hidden)
                .map(|((_, original_index, _), _)| *original_index)
                .collect();
        }
        (
            ordered_series
                .into_iter()
                .map(|(_, _, series)| series)
                .collect(),
            sorted_hidden,
        )
    } else {
        (series, hidden)
    };
    let (mut series, hidden_series) = drop_hidden_datasets(series, &hidden);
    // Chart.js `autoPadding` counts hidden datasets too.
    let hidden_overflow = crate::layout::common::chartjs_series_max_overflow(
        &kind,
        hidden_series.iter().map(|(_, series)| series),
    );
    // Pie geometry options are indexed by dataset like the series: keep them aligned.
    if let ChartKind::Pie {
        dataset_options, ..
    } = &mut kind
        && hidden.iter().any(|&h| h)
        && dataset_options.len() == hidden.len()
    {
        let mut flags = hidden.iter();
        dataset_options.retain(|_| !flags.next().copied().unwrap_or(false));
    }
    let is_pie_like = matches!(kind, ChartKind::Pie { .. });

    // レーダーは負値に未対応。半径が負になると頂点が反対スポークへ反転し、
    // 実データと異なる多角形になるため、parse 時に明示的に拒否する。
    if matches!(kind, ChartKind::Radar)
        && series
            .iter()
            .any(|s: &Series| s.values.iter().any(|v| v.is_finite() && *v < 0.0))
    {
        return Err("レーダーチャートは負の値に未対応です".to_string());
    }

    // scatter/bubble は線形×線形軸でゼロ起点を強制しない(データ由来のドメインを使う)。
    // 縦棒: 値軸が Y → y_axis.begin_at_zero=true（デフォルト）。
    // 横棒: 値軸が X → x_axis.begin_at_zero=true（デフォルト）。
    // ライン: chart.js デフォルトは beginAtZero=false（データ密着レンジ）。Mixed は bar データセットを
    // 含むため除外せず true のまま。ユーザーが options.scales.{x,y}.beginAtZero を明示した場合は優先する。
    let is_horizontal = matches!(
        kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        } | ChartKind::Mixed {
            horizontal: true,
            ..
        } | ChartKind::Violin { horizontal: true }
    );
    // A horizontal line chart only gets the bar scale defaults (`beginAtZero`, `offset`)
    // from a `bar` base type on a scale it configures (Chart.js `mergeScaleConfig`).
    let line_only_bar_defaults = |configured: bool| raw.chart_type == "bar" && configured;
    // A vertical mixed chart without bar datasets (line + scatter / bubble) likewise only
    // begins at zero through a `bar` base type on a configured `scales.y`.
    let is_line = matches!(kind, ChartKind::Line { .. })
        || (horizontal_lines && !line_only_bar_defaults(x_opts.is_some()))
        || (has_category_points && !has_bar && !line_only_bar_defaults(y_opts.is_some()));
    let value_begin_at_zero =
        !is_point_based && !is_sparkline && !is_line && !is_boxplot && !is_violin;

    // suggestedMin/suggestedMax および beginAtZero: options.scales.{x,y} から取得する
    // (x_opts/y_opts 自体は series 構築より前に hoist 済み)。
    let x_begin_at_zero = x_opts
        .and_then(|a| a.begin_at_zero)
        .unwrap_or(is_horizontal && value_begin_at_zero);
    let mut axis_has_bars = vec![false; value_scales.ids.len()];
    for ((series_type, &axis), &off_plot) in series_types
        .iter()
        .zip(&value_scales.dataset_axes)
        .zip(&value_scales.off_plot)
    {
        // A dataset drawn off the plot is not on the scale it was parked on.
        axis_has_bars[axis] |= !off_plot && matches!(series_type, SeriesType::Bar);
    }
    let extra_axis_bar_defaults = |index: usize, configured: bool| {
        (configured && raw.chart_type == "bar") || axis_has_bars[index]
    };
    // A vertical mixed chart gives the primary `y` scale the bar defaults the same way as
    // its extra value scales: only from a bar dataset drawn on it, or a `bar` base type on a
    // configured scale (Chart.js `mergeScaleConfig`). A bar dataset on `y1` alone leaves `y`
    // fitted to its line data.
    let vertical_mixed = matches!(
        kind,
        ChartKind::Mixed {
            horizontal: false,
            ..
        }
    );
    let y_begin_at_zero = y_opts.and_then(|a| a.begin_at_zero).unwrap_or(
        !is_horizontal
            && value_begin_at_zero
            && !is_boxplot
            && (!vertical_mixed || extra_axis_bar_defaults(0, y_opts.is_some())),
    );
    // Chart.js parses `suggestedMin` / `suggestedMax` like `min` / `max`: a time scale
    // takes a date string.
    let suggested_min_y = scale_bound(
        y_opts.and_then(|a| a.suggested_min.as_ref()),
        y_time.as_ref(),
        &format!("options.scales.{y_scale_id}.suggestedMin"),
        strict,
    )?;
    let suggested_max_y = scale_bound(
        y_opts.and_then(|a| a.suggested_max.as_ref()),
        y_time.as_ref(),
        &format!("options.scales.{y_scale_id}.suggestedMax"),
        strict,
    )?;
    // Chart.js `mergeScaleConfig` gives an extra value scale the `bar` defaults
    // (`beginAtZero`) from a `bar` base type when the scale is configured, or from a bar
    // dataset drawn against it. Scales used only by line, scatter or bubble datasets do
    // not begin at zero, whatever the first y scale sets.
    let value_axes = if value_scales.ids.len() > 1
        || value_scales.sides.first() == Some(&AxisSide::Right)
    {
        let mut extra = Vec::with_capacity(value_scales.ids.len().saturating_sub(1));
        for index in 1..value_scales.ids.len() {
            let id = &value_scales.ids[index];
            let opts = value_scales.options(index, raw.options.scales.as_ref());
            // Lenient mode draws a temporal extra scale as a linear one.
            if strict && (axis_is_temporal(opts) || opts.is_some_and(|axis| axis.time.is_some())) {
                return Err(format!(
                    "options.scales.{id}: temporal scales are only supported for the y scale"
                ));
            }
            let scale_kind = if matches!(
                kind,
                ChartKind::Bar {
                    horizontal: false,
                    ..
                } | ChartKind::Mixed {
                    horizontal: false,
                    ..
                } | ChartKind::Line { .. }
            ) && is_logarithmic(opts)
            {
                ScaleKind::Logarithmic
            } else {
                ScaleKind::Linear
            };
            extra.push(ExtraValueAxis {
                id: id.clone(),
                side: value_scales.sides[index],
                axis: AxisSpec {
                    title: axis_title_from(opts.and_then(|a| a.title.as_ref()), &theme),
                    min: opts
                        .and_then(|a| a.min.as_ref())
                        .and_then(ScaleBound::number),
                    max: opts
                        .and_then(|a| a.max.as_ref())
                        .and_then(ScaleBound::number),
                    suggested_min: opts
                        .and_then(|a| a.suggested_min.as_ref())
                        .and_then(ScaleBound::number),
                    suggested_max: opts
                        .and_then(|a| a.suggested_max.as_ref())
                        .and_then(ScaleBound::number),
                    begin_at_zero: opts
                        .and_then(|a| a.begin_at_zero)
                        .unwrap_or_else(|| extra_axis_bar_defaults(index, opts.is_some())),
                    offset: opts.and_then(|a| a.offset).unwrap_or(false),
                    band_padding: crate::ir::BandPadding::default(),
                    grid: axis_grid_from(opts.and_then(|a| a.grid.as_ref()), false),
                    border: axis_border_from(opts.and_then(|a| a.border.as_ref())),
                    scale_kind,
                    time: None,
                    ticks: axis_ticks_from(opts.and_then(|a| a.ticks.as_ref())),
                    top: false,
                }
                .hidden_unless_displayed(opts)
                .reversed_if(opts, true)
                .graced(opts),
            });
        }
        Some(Box::new(ValueAxes {
            primary_side: value_scales.sides.first().copied().unwrap_or_default(),
            extra,
            stacked: value_scale_stacked,
        }))
    } else if let Some(scales) = &horizontal_values {
        let mut extra = Vec::with_capacity(scales.ids.len() - 1);
        for index in 1..scales.ids.len() {
            let id = &scales.ids[index];
            let opts = scales.options(index, raw.options.scales.as_ref());
            if strict
                && (axis_is_temporal(opts)
                    || opts.is_some_and(|axis| axis.time.is_some())
                    || opts
                        .and_then(|axis| axis.r#type.as_deref())
                        .is_some_and(|kind| kind != "linear"))
            {
                return Err(format!(
                    "options.scales.{id}: only linear scales are supported besides the value scale `x`"
                ));
            }
            extra.push(ExtraValueAxis {
                id: id.clone(),
                side: scales.sides[index],
                axis: AxisSpec {
                    title: axis_title_from(opts.and_then(|a| a.title.as_ref()), &theme),
                    min: opts
                        .and_then(|a| a.min.as_ref())
                        .and_then(ScaleBound::number),
                    max: opts
                        .and_then(|a| a.max.as_ref())
                        .and_then(ScaleBound::number),
                    suggested_min: opts
                        .and_then(|a| a.suggested_min.as_ref())
                        .and_then(ScaleBound::number),
                    suggested_max: opts
                        .and_then(|a| a.suggested_max.as_ref())
                        .and_then(ScaleBound::number),
                    // Chart.js `mergeScaleConfig` gives every value scale of a bar chart
                    // the bar defaults.
                    begin_at_zero: opts.and_then(|a| a.begin_at_zero).unwrap_or(true),
                    offset: opts.and_then(|a| a.offset).unwrap_or(false),
                    band_padding: crate::ir::BandPadding::default(),
                    grid: axis_grid_from(opts.and_then(|a| a.grid.as_ref()), false),
                    border: axis_border_from(opts.and_then(|a| a.border.as_ref())),
                    scale_kind: ScaleKind::Linear,
                    time: None,
                    ticks: axis_ticks_from(opts.and_then(|a| a.ticks.as_ref())),
                    top: scales.sides[index] == AxisSide::Top,
                }
                .hidden_unless_displayed(opts)
                .reversed_if(opts, true)
                .graced(opts),
            });
        }
        Some(Box::new(ValueAxes {
            primary_side: AxisSide::Bottom,
            extra,
            stacked: horizontal_value_stacked,
        }))
    } else {
        None
    };
    let suggested_min_x = scale_bound(
        x_opts.and_then(|a| a.suggested_min.as_ref()),
        x_time.as_ref(),
        &format!("options.scales.{}.suggestedMin", index_scales.primary),
        strict,
    )?;
    let suggested_max_x = scale_bound(
        x_opts.and_then(|a| a.suggested_max.as_ref()),
        x_time.as_ref(),
        &format!("options.scales.{}.suggestedMax", index_scales.primary),
        strict,
    )?;
    // category スケールの offset。縦棒の index 軸は Chart.js 既定が true、line は false。
    // temporal 軸と横棒の x 軸は index 軸ではないため、既定 false を保つ。
    // A vertical mixed chart's index scale is offset by its bar datasets, or by a `bar` base
    // type on a configured `scales.x` (Chart.js `mergeScaleConfig`); line and scatter
    // datasets leave it edge to edge.
    let mixed_x_offset = matches!(
        &kind,
        ChartKind::Mixed {
            horizontal: false,
            ..
        }
    ) && (bar_index_scales.contains(&index_scales.primary)
        || line_only_bar_defaults(x_opts.is_some()));
    let default_x_offset = (matches!(
        &kind,
        ChartKind::Bar {
            horizontal: false,
            ..
        }
    ) || mixed_x_offset);
    // Time axes too: the Chart.js time port honours `offset` (`initOffsets`), and bar
    // charts turn it on for their index scale whatever its type.
    let x_offset = x_opts.and_then(|a| a.offset).unwrap_or(default_x_offset);
    // A horizontal bar chart's index scale is offset, and a horizontal mixed chart's by its
    // bar datasets.
    let default_y_offset = matches!(
        &kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    ) || (matches!(
        &kind,
        ChartKind::Mixed {
            horizontal: true,
            ..
        }
    ) && (!horizontal_lines
        || line_only_bar_defaults(y_opts.is_some())));
    let y_offset = y_opts.and_then(|a| a.offset).unwrap_or(default_y_offset);
    // Chart.js `grid.offset` comes with the same bar defaults as `offset`, but the user's
    // `offset` does not move it.
    // The boxplot plugin's controllers merge the bar overrides too
    // (`BoxPlotController.overrides` / `ViolinController.overrides`).
    let default_y_grid_offset = default_y_offset
        || matches!(
            &kind,
            ChartKind::Bar {
                horizontal: true,
                ..
            } | ChartKind::Violin { horizontal: true }
        );
    let default_x_grid_offset = default_x_offset
        || matches!(
            &kind,
            ChartKind::BoxPlot | ChartKind::Violin { horizontal: false }
        );

    let index_axes = extra_index_axes(
        raw.options.scales.as_ref(),
        &raw.chart_type,
        &index_scales,
        &ExtraIndexContext {
            primary_temporal: x_is_temporal,
            primary_offset: x_offset,
            primary_reverse: x_index_reverse,
            primary_windowed: x_opts.is_some_and(|axis| axis.min.is_some() || axis.max.is_some()),
            category_count: categories.len(),
            categories: &categories,
            data_labels: &data_index_labels,
            bar_scales: &bar_index_scales,
            object_scales: &object_index_scales,
            theme: &theme,
        },
        strict,
    )?;

    // scales.r: radar / polarArea かつ scales.r にドメインキーが明示されているときのみ populate。
    // 他 kind、`scales.r` 未指定、`scales.r: null` の場合は None を保ち後方互換を維持する。
    let is_radial = matches!(kind, ChartKind::Radar | ChartKind::PolarArea);
    let mut radial_scale = None;
    let radial_axis = if is_radial {
        // ここで初めて typed に解釈する。
        //
        // 非 strict では型不一致 (例 `"r": 5`、`{"max": "100"}`) を silently 無視する
        // (Chart.js 互換)。strict では伝播させる: `check_unknown_keys` はキー名しか
        // 見ないので `{"max": "100"}` のような「キーは正しいが型が違う」入力を
        // 素通りさせてしまい、`.ok()` で握り潰すと既定ドメインで描画されてしまう。
        let parsed = match raw.options.scales.as_ref().and_then(|s| s.r.as_ref()) {
            None => None,
            Some(v) => match serde_json::from_value::<RawRadialAxis>(v.clone()) {
                Ok(r) => Some(r),
                Err(e) if strict => {
                    return Err(format!("options.scales.r の型が不正です: {e}"));
                }
                // A style value fulgur cannot read (a scriptable array, `display: "auto"`, a
                // padding object, ...) must not drop the domain keys beside it: keep every
                // key that parses on its own.
                Err(_) => lenient_radial_axis(v),
            },
        };
        radial_scale = parsed.as_ref().map(|r| radial_scale_style(r, &kind));
        parsed
            .as_ref()
            // Codex Fix 9: `scales.r: {}` や、`ticks` 等の視覚キーのみを持つ `r` は no-op とする。
            // ドメインキーが 1 つも無いのに Some(RadialAxis) を返すと layout が override 経路に
            // 入り、既定の nice ドメイン (例 0..100) が raw データ max (0..95) へ変わってしまう。
            .filter(|r| {
                r.min.is_some()
                    || r.max.is_some()
                    || r.suggested_min.is_some()
                    || r.suggested_max.is_some()
                    || r.begin_at_zero.is_some()
                    || r.grace.is_some()
            })
            .map(|r| RadialAxis {
                min: r.min,
                max: r.max,
                suggested_min: r.suggested_min,
                suggested_max: r.suggested_max,
                // Chart.js: polarArea overrides `beginAtZero: true`; radar keeps the
                // radialLinear default (false).
                begin_at_zero: r
                    .begin_at_zero
                    .unwrap_or(matches!(kind, ChartKind::PolarArea)),
                grace: r.grace.as_ref().and_then(axis_grace),
            })
    } else {
        None
    };

    // chartjs-plugin-annotation reads its values against the whole label list.
    let annotation_kind = matches!(
        kind,
        ChartKind::Bar { .. }
            | ChartKind::Line { .. }
            | ChartKind::Mixed { .. }
            | ChartKind::Scatter
            | ChartKind::Bubble
    );
    // Scatter and bubble charts put their x values on a linear (or time) scale.
    let point_chart = matches!(kind, ChartKind::Scatter | ChartKind::Bubble);
    let mut annotations = if annotation_kind {
        let horizontal_value_ids = ["x".to_owned()];
        let horizontal = index_axis_name == Some("y");
        let (index_time, index_temporal) = if horizontal {
            (y_time.as_ref(), y_is_temporal)
        } else {
            (x_time.as_ref(), x_is_temporal)
        };
        let index = match index_time.filter(|_| index_temporal) {
            Some(time) => annotation::ScaleParser::Temporal(time),
            None if point_chart => annotation::ScaleParser::Linear,
            None => annotation::ScaleParser::Category(&categories),
        };
        let value_ids: &[String] = if horizontal {
            &horizontal_value_ids
        } else {
            &value_scales.ids
        };
        let values = (0..value_ids.len())
            .map(|axis| match (axis, horizontal) {
                (0, false) if y_is_temporal => y_time.as_ref().map_or(
                    annotation::ScaleParser::Linear,
                    annotation::ScaleParser::Temporal,
                ),
                (0, true) if x_is_temporal => x_time.as_ref().map_or(
                    annotation::ScaleParser::Linear,
                    annotation::ScaleParser::Temporal,
                ),
                _ => annotation::ScaleParser::Linear,
            })
            .collect();
        let scales = annotation::Scales {
            horizontal,
            // Without a scale `x`, the first declared x scale is the index scale.
            index_id: if horizontal {
                "y"
            } else {
                index_scales.primary.as_str()
            },
            index_alias: (!horizontal
                && index_scales.primary != "x"
                && index_scales.declared.iter().any(|id| id == "x"))
            .then_some("x"),
            index,
            value_ids,
            values,
        };
        if strict && let Some(extra) = &horizontal_values {
            refuse_annotations_on_scales(
                raw.options.plugins.annotation.as_ref(),
                raw.options.elements.as_ref(),
                &extra.ids[1..],
            )?;
        }
        Some(annotation::parse(
            raw.options.plugins.annotation.as_ref(),
            raw.options.elements.as_ref(),
            &scales,
            &theme,
            strict,
        )?)
    } else {
        None
    };

    // A linear index scale reads `min` / `max` as values, not label indices.
    if let Some(axis) = category_index_axis.filter(|axis| !(x_linear_index && *axis == "x")) {
        let options = index_scale_options(raw.options.scales.as_ref(), axis);
        let start = apply_category_window(
            &mut categories,
            &mut series,
            options.and_then(|o| o.min.as_ref()),
            options.and_then(|o| o.max.as_ref()),
        );
        if let Some(parsed) = annotations.as_mut() {
            annotation::shift_index_values(&mut parsed.annotations, start as f64);
        }
    }

    let mut spec = ChartSpec {
        kind,
        series,
        categories,
        x_positions,
        y_positions,
        x_axis: AxisSpec {
            title: axis_title_from(x_opts.and_then(|a| a.title.as_ref()), &theme),
            min: scale_bound(
                x_opts.and_then(|a| a.min.as_ref()),
                x_time.as_ref(),
                &format!("options.scales.{}.min", index_scales.primary),
                strict,
            )?,
            max: scale_bound(
                x_opts.and_then(|a| a.max.as_ref()),
                x_time.as_ref(),
                &format!("options.scales.{}.max", index_scales.primary),
                strict,
            )?,
            suggested_min: suggested_min_x,
            suggested_max: suggested_max_x,
            begin_at_zero: x_begin_at_zero,
            offset: x_offset,
            band_padding: crate::ir::BandPadding {
                reverse: x_index_reverse,
                ..Default::default()
            },
            grid: axis_grid_from(x_opts.and_then(|a| a.grid.as_ref()), default_x_grid_offset),
            border: axis_border_from(x_opts.and_then(|a| a.border.as_ref())),
            scale_kind: x_axis_scale_kind,
            time: x_time,
            ticks: axis_ticks_from(x_opts.and_then(|a| a.ticks.as_ref())),
            top: x_top,
        }
        .hidden_unless_displayed(x_opts)
        .reversed_if(x_opts, x_reverse_supported)
        .graced(x_opts),
        y_axis: AxisSpec {
            title: axis_title_from(y_opts.and_then(|a| a.title.as_ref()), &theme),
            min: scale_bound(
                y_opts.and_then(|a| a.min.as_ref()),
                y_time.as_ref(),
                &format!("options.scales.{y_scale_id}.min"),
                strict,
            )?,
            max: scale_bound(
                y_opts.and_then(|a| a.max.as_ref()),
                y_time.as_ref(),
                &format!("options.scales.{y_scale_id}.max"),
                strict,
            )?,
            suggested_min: suggested_min_y,
            suggested_max: suggested_max_y,
            begin_at_zero: y_begin_at_zero,
            offset: y_offset,
            band_padding: crate::ir::BandPadding {
                reverse: y_index_reverse,
                ..Default::default()
            },
            grid: axis_grid_from(y_opts.and_then(|a| a.grid.as_ref()), default_y_grid_offset),
            border: axis_border_from(y_opts.and_then(|a| a.border.as_ref())),
            scale_kind: y_axis_scale_kind,
            time: y_time,
            ticks: axis_ticks_from(y_opts.and_then(|a| a.ticks.as_ref())),
            top: false,
        }
        .hidden_unless_displayed(y_opts)
        .reversed_if(y_opts, y_reverse_supported)
        .graced(y_opts),
        legend: legend_pos(&raw.options.plugins.legend),
        legend_options: {
            let mut options =
                legend_options(&raw.options.plugins.legend, raw.options.color.as_ref());
            options.hidden_dataset_count = hidden_series.len();
            if let Some(chartjs) = options.chartjs.as_mut() {
                chartjs.category_strokes = std::mem::take(&mut category_legend_strokes);
            }
            // Pie-like legends list labels, so hidden rings leave no entry. Their colors
            // still come from dataset 0 (`getDatasetMeta(0)`), hidden or not.
            if is_pie_like {
                options.hidden_first_fills = hidden_series
                    .iter()
                    .find(|(index, _)| *index == 0)
                    .map(|(_, series)| series.fill.clone());
            } else {
                options.hidden_entries =
                    hidden_legend_entries(hidden_series, options.labels_use_point_style);
            }
            options
        },
        legend_title: legend_title(&raw.options.plugins.legend),
        title: None,
        chartjs_title: resolve_chartjs_title(raw.options.plugins.title.as_ref(), false, &theme)?,
        chartjs_subtitle: resolve_chartjs_title(
            raw.options.plugins.subtitle.as_ref(),
            true,
            &theme,
        )?,
        width: raw.width.unwrap_or(DEFAULT_CHART_WIDTH),
        height: raw.height.unwrap_or(DEFAULT_CHART_HEIGHT),
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks: false,
        data_labels,
        theme,
        decimation,
        radial_axis,
        radial_scale,
        value_axes,
        index_axes,
        layout_padding: layout_padding(raw.options.layout.as_ref()),
        chartjs_auto_padding: auto_padding(raw.options.layout.as_ref(), hidden_overflow),
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: declaration_indices,
        chartjs_canvas_fit: None,
        chartjs_annotations: Vec::new(),
    };
    // Chart.js routes `scale.border.color` to the global `borderColor` (the theme grid
    // color here), never to the scale's own `grid.color`.
    spec.x_axis.ticks.time_labels = x_time_labels;
    spec.y_axis.ticks.time_labels = y_time_labels;
    let grid_color = spec.theme.grid_color;
    let axes = [&mut spec.x_axis, &mut spec.y_axis]
        .into_iter()
        .chain(
            spec.value_axes
                .iter_mut()
                .flat_map(|axes| axes.extra.iter_mut().map(|extra| &mut extra.axis)),
        )
        .chain(
            spec.index_axes
                .iter_mut()
                .flat_map(|axes| axes.extra.iter_mut().map(|extra| &mut extra.axis)),
        );
    for axis in axes {
        axis.border.color = axis.border.color.or(Some(grid_color));
    }
    // Chart.js stacks per index scale too (`getStackKey`), which the layouts do not.
    if strict
        && spec
            .index_axes
            .as_ref()
            .is_some_and(|axes| axes.dataset_scale_count > 1)
        && spec
            .series
            .iter()
            .any(|series| spec.series_value_stacked(series))
    {
        return Err("stacked datasets on several x scales are not supported yet".to_owned());
    }
    if let Some(parsed) = annotations {
        annotation::adjust_scale_ranges(&mut spec, &parsed, index_axis_name == Some("y"));
        spec.chartjs_annotations = parsed.annotations;
    }
    Ok(spec)
}

/// `options.theme` を [`Theme`] へ解決する。各トークンは「指定 + 妥当」なら上書き、
/// それ以外はデフォルト値を保つ。色は `parse_color` を通し、不正値はそのトークンの
/// デフォルトにフォールバックする。パレットは妥当な要素を入力順で採り、空または
/// 全要素不正ならデフォルトパレットを使う。
fn build_theme(raw: Option<RawTheme>) -> Theme {
    let mut theme = Theme::default();
    let Some(raw) = raw else {
        return theme;
    };

    if let Some(entries) = raw.palette {
        let parsed: Vec<Color> = entries.iter().filter_map(|c| parse_color(c)).collect();
        if !parsed.is_empty() {
            theme.palette = parsed;
            theme.is_custom_palette = true;
        }
    }
    if let Some(c) = raw.grid_color.as_deref().and_then(parse_color) {
        theme.grid_color = c;
    }
    if let Some(c) = raw.text_color.as_deref().and_then(parse_color) {
        theme.text_color = c;
    }
    if let Some(c) = raw.background_color.as_deref().and_then(parse_color) {
        theme.background = Some(c);
    }
    if let Some(sz) = raw.font_size
        && sz.is_finite()
        && sz > 0.0
    {
        theme.font_size = sz;
    }
    theme
}

fn build_outlabel_config(raw: &Option<RawOutlabels>) -> crate::ir::OutlabelConfig {
    use crate::ir::OutlabelConfig;
    let mut cfg = OutlabelConfig::default();
    let Some(raw) = raw else { return cfg };
    if let Some(t) = &raw.text {
        // DoS 防止: テンプレートを MAX_LABEL_BYTES でクランプ。
        const MAX_TEMPLATE_BYTES: usize = crate::guard::DEFAULT_MAX_LABEL_BYTES;
        if t.len() <= MAX_TEMPLATE_BYTES {
            cfg.text = t.clone();
        } else {
            let mut end = MAX_TEMPLATE_BYTES;
            while !t.is_char_boundary(end) {
                end -= 1;
            }
            cfg.text = t[..end].to_string();
        }
    }
    if let Some(c) = raw.color.as_deref().and_then(parse_color) {
        cfg.color = c;
    }
    if let Some(c) = raw.background_color.as_deref().and_then(parse_color) {
        cfg.background = Some(c);
    }
    if let Some(s) = raw.stretch
        && s.is_finite()
        && s >= 0.0
    {
        cfg.stretch = s;
    }
    cfg
}

/// The largest `tension` magnitude kept. Chart.js curves with any truthy tension, above 1
/// and below 0 too (`capBezierPoints` then keeps the control points in the chart area);
/// the bound only keeps control points of absurd tensions finite.
const MAX_TENSION: f64 = 1e6;

/// A Chart.js `tension`: a non-finite value draws straight, others are kept (bounded by
/// [`MAX_TENSION`]).
fn normalize_tension(tension: f64) -> f64 {
    if tension.is_finite() {
        tension.clamp(-MAX_TENSION, MAX_TENSION)
    } else {
        0.0
    }
}

fn line_interpolation(tension: f64) -> LineInterpolation {
    if tension == 0.0 {
        LineInterpolation::Linear
    } else {
        LineInterpolation::CatmullRom { tension }
    }
}

/// The outline of a dataset's Chart.js legend box (`generateLabels`): the style of the
/// dataset element (a line), else of datum 0 (`getStyle`); point-style legends always take
/// datum 0's. `lineWidth` is the element's `borderWidth`. Pie-like charts list their
/// categories instead ([`ChartJsLegend::category_strokes`]).
fn chartjs_legend_stroke(
    series: &Series,
    kind: &ChartKind,
    border_width: Option<f64>,
    use_point_style: bool,
) -> Option<LegendBoxStroke> {
    if matches!(
        kind,
        ChartKind::Pie { .. } | ChartKind::PolarArea | ChartKind::OutlabeledPie { .. }
    ) {
        return None;
    }
    let (color, width) = match series.series_type {
        // Box plots and violins outline their boxes like bars, 1 px by default.
        SeriesType::Bar if matches!(kind, ChartKind::BoxPlot | ChartKind::Violin { .. }) => {
            (series.stroke_at(0), series.stroke_width)
        }
        // A radar dataset is drawn as a line element: its dash, caps and joins style the
        // box outline too. A point-style legend takes datum 0's point options
        // (`getStyle(0)`), which have none.
        SeriesType::Bar if matches!(kind, ChartKind::Radar) && !use_point_style => {
            return legend_box_stroke(series.stroke_at(0), border_width.unwrap_or(0.0))
                .map(|stroke| with_line_style(stroke, series.line_style.as_deref()));
        }
        // A bar has no dataset element; its datum's `borderWidth` defaults to 0.
        SeriesType::Bar => (series.stroke_at(0), border_width.unwrap_or(0.0)),
        SeriesType::Scatter | SeriesType::Bubble => (
            series.legend_marker_stroke(),
            series.marker_border_width_at(0),
        ),
        SeriesType::Line if use_point_style => (
            series.legend_marker_stroke(),
            series
                .point_markers()
                .and_then(|points| points.border_width.first().copied())
                .unwrap_or(1.0),
        ),
        SeriesType::Line => {
            // The line element's dash, caps and joins style the box outline too.
            let style = series.line_style.as_deref();
            let width = style
                .and_then(|style| style.line_width)
                .unwrap_or(series.stroke_width);
            return legend_box_stroke(series.stroke_at(0), width)
                .map(|stroke| with_line_style(stroke, style));
        }
    };
    legend_box_stroke(color, width)
}

/// `stroke` with the dash, caps and joins of a line element's `style`.
fn with_line_style(
    stroke: LegendBoxStroke,
    style: Option<&crate::ir::DatasetLineStyle>,
) -> LegendBoxStroke {
    match style {
        Some(style) => LegendBoxStroke {
            dash: style.border_dash.clone(),
            dash_offset: style.border_dash_offset,
            cap: style.cap,
            join: style.join,
            ..stroke
        },
        None => stroke,
    }
}

/// A legend box outline, `None` without a positive width. The width is capped: a box is
/// 40 px wide, so anything wider paints the same.
fn legend_box_stroke(color: Color, width: f64) -> Option<LegendBoxStroke> {
    (width.is_finite() && width > 0.0)
        .then(|| LegendBoxStroke::solid(color, width.min(MAX_LEGEND_OUTLINE_WIDTH)))
}

const MAX_LEGEND_OUTLINE_WIDTH: f64 = 1_000.0;

/// 系列の既定線幅。line 系列は太く(3.0)、bar 系列は細い(1.0)。
/// chart 基本型でなく系列種別で決めることで、混合チャートの line 系列も正しく太くなる。
/// 単一種別では従来挙動(全 Line→3.0 / 非 Line→1.0)と byte 一致する。
/// The Chart.js arc default `borderColor`.
const ARC_BORDER_COLOR: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 1.0,
};

/// A dataset's scalar `borderWidth`; an array (arcs only) gives none.
fn scalar_border_width(width: &Option<ScalarOrArray<f64>>) -> Option<f64> {
    match width {
        Some(ScalarOrArray::One(width)) => Some(*width),
        _ => None,
    }
}

fn default_border_width(series_type: SeriesType) -> f64 {
    match series_type {
        SeriesType::Line => 3.0,
        SeriesType::Bar | SeriesType::Scatter | SeriesType::Bubble => 1.0,
    }
}

/// 指定色(スカラ/配列)を点ごとの Vec<Color> に解決する。
/// 未指定: pie はスライス別パレット(n色)、それ以外は系列インデックスの 1 色。
/// 不正色のフォールバックも pie はスライス位置色・非pieは系列色で、未指定時と一貫させる。
/// `invalid` が与えられたとき(Colors プラグインが働かないとき)は、不正色をパレットでなくその色にする。
/// 自動配色はテーマの `palette`(空でないことが保証済み)を巡回する。
#[allow(clippy::too_many_arguments)]
fn resolve_colors(
    spec: Option<ScalarOrArray<String>>,
    is_pie: bool,
    series_index: usize,
    n: usize,
    palette: &[Color],
    default_alpha: f32,
    is_custom_palette: bool,
    invalid: Option<Color>,
) -> Vec<Color> {
    let pick = |i: usize| {
        let c = palette[i % palette.len()];
        Color {
            a: if is_custom_palette && c.a < 1.0 {
                c.a
            } else {
                default_alpha
            },
            ..c
        }
    };
    match spec {
        Some(s) => s
            .into_vec()
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                parse_color(c).unwrap_or_else(|| {
                    if let Some(invalid) = invalid {
                        invalid
                    } else if is_pie {
                        pick(idx)
                    } else {
                        pick(series_index)
                    }
                })
            })
            .collect(),
        None if is_pie => (0..n).map(|slice| pick(series_index + slice)).collect(),
        None => vec![pick(series_index)],
    }
}

/// Strict check of `options.plugins.colors`: a boolean, or an object of booleans.
fn check_colors_plugin(colors: Option<&serde_json::Value>) -> Result<(), String> {
    match colors {
        None | Some(serde_json::Value::Null | serde_json::Value::Bool(_)) => Ok(()),
        Some(serde_json::Value::Object(colors)) => {
            check_object(
                colors,
                &["enabled", "forceOverride"],
                "options.plugins.colors",
            )?;
            for key in ["enabled", "forceOverride"] {
                if colors
                    .get(key)
                    .is_some_and(|value| !value.is_boolean() && !value.is_null())
                {
                    return Err(format!("options.plugins.colors.{key} must be a boolean"));
                }
            }
            Ok(())
        }
        Some(_) => Err("options.plugins.colors must be a boolean or an object".to_string()),
    }
}

fn legend_pos(l: &Option<RawLegend>) -> LegendPos {
    match l {
        Some(l) if !l.display => LegendPos::None,
        Some(l) => match l.position.as_deref() {
            Some("bottom") => LegendPos::Bottom,
            Some("left") => LegendPos::Left,
            Some("right") => LegendPos::Right,
            _ => LegendPos::Top,
        },
        None => LegendPos::Top,
    }
}

/// The legend style. The legend labels and title take the root `options.color` when
/// they leave their own color unset (Chart.js `color: (ctx) => ctx.chart.options.color`).
fn legend_options(l: &Option<RawLegend>, root_color: Option<&serde_json::Value>) -> LegendOptions {
    let root_color = root_color
        .and_then(serde_json::Value::as_str)
        .and_then(parse_color);
    let Some(l) = l else {
        return LegendOptions {
            labels_color: root_color,
            title_color: root_color,
            chartjs: Some(Box::default()),
            ..LegendOptions::default()
        };
    };
    let labels = l.labels.as_ref();
    let labels_font = labels.and_then(|labels| labels.font.as_ref());
    let title = l.title.as_ref();
    let title_font = title.and_then(|title| title.font.as_ref());
    LegendOptions {
        align: match l.align.as_deref() {
            Some("start") => LegendAlign::Start,
            Some("end") => LegendAlign::End,
            _ => LegendAlign::Center,
        },
        reverse: l.reverse.unwrap_or(false),
        order: None,
        legend_strokes: None,
        labels_color: match labels.and_then(|labels| labels.color.as_deref()) {
            Some(color) => parse_color(color),
            None => root_color,
        },
        labels_font_size: labels_font.and_then(|font| positive_finite(font.size)),
        labels_font_family: labels_font.and_then(|font| font.family.clone()),
        labels_font_weight: labels_font.and_then(|font| font_weight(&font.weight)),
        labels_font_style: labels_font.and_then(|font| font.style.clone()),
        labels_padding: labels.and_then(|labels| nonnegative_finite(labels.padding)),
        labels_box_width: labels.and_then(|labels| nonnegative_finite(labels.box_width)),
        labels_box_height: labels.and_then(|labels| nonnegative_finite(labels.box_height)),
        labels_use_point_style: labels
            .is_some_and(|labels| labels.use_point_style.unwrap_or(false)),
        labels_point_style: labels
            .and_then(|labels| labels.point_style.as_deref())
            .and_then(legend_point_style),
        title_display: title.is_some_and(|title| title.display.unwrap_or(false)),
        title_color: match title.and_then(|title| title.color.as_deref()) {
            Some(color) => parse_color(color),
            None => root_color,
        },
        title_font_size: title_font.and_then(|font| positive_finite(font.size)),
        title_font_family: title_font.and_then(|font| font.family.clone()),
        title_font_weight: title_font.and_then(|font| font_weight(&font.weight)),
        title_font_style: title_font.and_then(|font| font.style.clone()),
        title_padding: title
            .and_then(|title| title.padding.as_ref())
            .map(legend_title_padding)
            .unwrap_or_default(),
        hidden_entries: Vec::new(),
        hidden_dataset_count: 0,
        hidden_first_fills: None,
        chartjs: Some(Box::new(ChartJsLegend {
            // `options.maxWidth || this.maxWidth`: 0 sets no limit.
            max_width: l
                .max_width
                .filter(|width| width.is_finite() && *width > 0.0),
            max_height: l
                .max_height
                .filter(|height| height.is_finite() && *height > 0.0),
            full_size: l.full_size.unwrap_or(true),
            text_align: match labels.and_then(|labels| labels.text_align.as_deref()) {
                Some("center") => LegendTextAlign::Center,
                Some("right") => LegendTextAlign::Right,
                _ => LegendTextAlign::Left,
            },
            point_style_width: labels
                .and_then(|labels| labels.point_style_width)
                .filter(|width| width.is_finite() && *width > 0.0),
            rtl: l.rtl.unwrap_or(false),
            ..ChartJsLegend::default()
        })),
        ..Default::default()
    }
}

fn legend_title(l: &Option<RawLegend>) -> Option<String> {
    l.as_ref()?
        .title
        .as_ref()
        .filter(|title| title.display.unwrap_or(false))?
        .text
        .clone()
        .filter(|text| !text.is_empty())
}

/// A number as JavaScript's `String(number)` writes it, which the datalabels plugin's
/// default formatter uses: the shortest round-trip digits, with an exponent from 1e21 and
/// below 1e-6.
pub(crate) fn js_number_text(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if !value.is_finite() {
        return if value.is_nan() {
            "NaN".to_owned()
        } else if value > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        };
    }
    let magnitude = value.abs();
    if (1e-6..1e21).contains(&magnitude) {
        return format!("{value}");
    }
    // Rust writes `1e-7` / `1.5e21`; JavaScript adds a sign to positive exponents.
    let text = format!("{value:e}");
    match text.split_once('e') {
        Some((mantissa, exponent)) if !exponent.starts_with('-') => {
            format!("{mantissa}e+{exponent}")
        }
        _ => text,
    }
}

/// A raw datum as text, as the plugin's default formatter writes it ('' + value).
fn raw_value_text(value: &RawChartValue) -> String {
    match value {
        RawChartValue::Number(number) => js_number_text(*number),
        RawChartValue::String(text) => text.clone(),
    }
}

/// The label text of each datum: the plugin formats an object datum by its `label`, then
/// its `r`, else as `key: value` pairs.
fn data_label_texts(data: &DataField) -> Vec<Option<String>> {
    let point_text = |point: &RawPoint| match point.r {
        _ if point.label.as_deref().is_some_and(|label| !label.is_null()) => {
            chartjs_parsing::js_text(point.label.as_deref().expect("checked above"))
        }
        Some(r) => js_number_text(r),
        None => format!(
            "x: {}, y: {}",
            raw_value_text(&point.x),
            raw_value_text(&point.y)
        ),
    };
    match data {
        DataField::Nums(values) => values
            .iter()
            .map(|value| value.as_ref().map(raw_value_text))
            .collect(),
        DataField::Points(points) => points.iter().map(|point| Some(point_text(point))).collect(),
        DataField::Mixed(values) => values
            .iter()
            .map(|value| match value {
                Some(RawDatum::Point(point)) => Some(point_text(point)),
                Some(RawDatum::Value(value)) => Some(raw_value_text(value)),
                None => None,
            })
            .collect(),
        DataField::Floats(items) => items
            .iter()
            .map(|item| match item {
                FloatDatum::Missing => None,
                FloatDatum::Value(value) => Some(raw_value_text(value)),
                FloatDatum::Range { text, .. } => Some(text.clone()),
            })
            .collect(),
        DataField::Boxes(_) | DataField::Samples(_) | DataField::Map(_) | DataField::Raw(_) => {
            Vec::new()
        }
    }
}

/// Merges `over` into `base` as the plugin's `helpers.merge` does: objects key by key and
/// recursively, anything else replaced.
fn merge_json(base: &mut serde_json::Value, over: &serde_json::Value) {
    match (base, over) {
        (serde_json::Value::Object(base), serde_json::Value::Object(over)) => {
            for (key, value) in over {
                match base.get_mut(key) {
                    Some(existing) if existing.is_object() && value.is_object() => {
                        merge_json(existing, value)
                    }
                    _ => {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (base, over) => *base = over.clone(),
    }
}

/// The datalabels options of one dataset: the chart-level `options.plugins.datalabels`
/// merged with the dataset's `datalabels`. `None` draws no labels: the plugin is not used,
/// the dataset sets `false`, or every label's `display` is `false`. The first label is the
/// returned style and the others its `extra`.
fn resolve_data_label(
    dataset_index: usize,
    plugin: Option<&serde_json::Value>,
    dataset: Option<&serde_json::Value>,
    texts: impl FnOnce() -> Vec<Option<String>>,
    theme: &Theme,
) -> Option<Box<crate::ir::DataLabelStyle>> {
    use serde_json::Value;
    let mut options = match (plugin, dataset) {
        // A plugin set to `false` is not loaded, whatever the datasets say.
        (Some(Value::Bool(false)), _) | (_, Some(Value::Bool(false))) | (None, None) => {
            return None;
        }
        (Some(plugin @ Value::Object(_)), _) => plugin.clone(),
        _ => Value::Object(serde_json::Map::new()),
    };
    if let Some(dataset @ Value::Object(_)) = dataset {
        merge_json(&mut options, dataset);
    }
    // Named `labels` each draw a label of every value: the options merged with the
    // label's own, in `Object.keys` order, skipping falsy entries. Without any key the
    // options draw the one default label.
    let labels = options
        .as_object_mut()
        .and_then(|options| options.remove("labels"));
    // Only the options a label reads are copied, so many named labels over large unknown
    // options cost no more than the input itself.
    let options = known_data_label_options(&options);
    let style = |config: &Value| data_label_style(dataset_index, config, theme);
    let mut styles = Vec::new();
    match labels {
        Some(Value::Object(labels)) if !labels.is_empty() => {
            for key in js_key_order(&labels) {
                let label = &labels[key];
                if !json_truthy(label) {
                    continue;
                }
                let mut config = options.clone();
                if label.is_object() {
                    merge_json(&mut config, &known_data_label_options(label));
                }
                styles.extend(style(&config));
            }
        }
        _ => styles.extend(style(&options)),
    }
    let mut styles = styles.into_iter();
    let mut first = styles.next()?;
    first.extra = styles.collect();
    first.texts = texts();
    Some(Box::new(first))
}

/// The chartjs-plugin-datalabels options fulgur reads (`labels` aside).
const DATA_LABEL_OPTION_KEYS: [&str; 20] = [
    "display",
    "anchor",
    "align",
    "offset",
    "clamp",
    "clip",
    "rotation",
    "color",
    "font",
    "backgroundColor",
    "borderColor",
    "borderWidth",
    "borderRadius",
    "padding",
    "opacity",
    "textAlign",
    "textStrokeColor",
    "textStrokeWidth",
    "textShadowBlur",
    "textShadowColor",
];

/// The datalabels `font` keys fulgur reads.
const DATA_LABEL_FONT_KEYS: [&str; 5] = ["size", "family", "weight", "style", "lineHeight"];

/// `options` reduced to the keys a label reads, with `font` reduced to its known keys.
fn known_data_label_options(options: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Map, Value};
    let Some(options) = options.as_object() else {
        return Value::Object(Map::new());
    };
    let pick = |map: &Map<String, Value>, keys: &[&str]| -> Map<String, Value> {
        map.iter()
            .filter(|(key, _)| keys.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    };
    let mut known = Map::new();
    for (key, value) in options {
        if !DATA_LABEL_OPTION_KEYS.contains(&key.as_str()) {
            continue;
        }
        let value = match (key.as_str(), value) {
            ("font", Value::Object(font)) => Value::Object(pick(font, &DATA_LABEL_FONT_KEYS)),
            _ => value.clone(),
        };
        known.insert(key.clone(), value);
    }
    known.into()
}

/// An object's keys in `Object.keys` order: array-index keys ascending, then the others in
/// insertion order.
fn js_key_order(map: &serde_json::Map<String, serde_json::Value>) -> Vec<&str> {
    let index = |key: &str| {
        (key == "0" || !key.starts_with('0'))
            .then(|| key.parse::<u32>().ok())
            .flatten()
            .filter(|index| *index < u32::MAX && key.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut indices: Vec<(u32, &str)> = map
        .keys()
        .filter_map(|key| index(key).map(|i| (i, key.as_str())))
        .collect();
    indices.sort_unstable_by_key(|(i, _)| *i);
    indices
        .into_iter()
        .map(|(_, key)| key)
        .chain(
            map.keys()
                .map(String::as_str)
                .filter(|key| index(key).is_none()),
        )
        .collect()
}

/// One label's style from its merged options; `None` when `display` is `false`. Values of
/// the wrong type fall back to the plugin's defaults (strict mode rejects them earlier).
fn data_label_style(
    dataset_index: usize,
    options: &serde_json::Value,
    theme: &Theme,
) -> Option<crate::ir::DataLabelStyle> {
    use crate::ir::{DataLabelAlign, DataLabelAnchor, DataLabelStyle, DataLabelTextAlign};
    use serde_json::Value;
    let get = |key: &str| options.get(key).filter(|value| !value.is_null());
    let number = |key: &str| get(key).and_then(Value::as_f64).filter(|v| v.is_finite());
    let flag = |key: &str| get(key).and_then(Value::as_bool);
    if flag("display") == Some(false) {
        return None;
    }
    let maximum = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let font = get("font");
    let font_field = |key: &str| font.and_then(|font| font.get(key)).filter(|v| !v.is_null());
    let font_size = font_field("size")
        .and_then(Value::as_f64)
        .filter(|size| size.is_finite() && *size > 0.0)
        .unwrap_or(theme.font_size)
        .min(maximum);
    let line_height = resolve_title_line_height(font_field("lineHeight"), font_size);
    // Chart.js `toPadding`: a number pads every side, an object pads the sides it names
    // (others 0), and anything else unreadable is 0. Only an unset padding keeps the
    // plugin's default of 4, as the plugin merges its defaults before the overrides.
    let side = |value: Option<&Value>| {
        value
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .clamp(-maximum, maximum)
    };
    let padding = match get("padding") {
        None => [4.0; 4],
        Some(Value::Object(sides)) => {
            ["top", "right", "bottom", "left"].map(|key| side(sides.get(key)))
        }
        Some(value) => [side(Some(value)); 4],
    };
    let color = |key: &str| match options.get(key) {
        Some(Value::String(text)) => parse_color(text),
        _ => None,
    };
    // `null` hides the text; an unset color is the chart's default text color.
    let text_color = match options.get("color") {
        Some(Value::Null) => None,
        Some(Value::String(text)) => Some(parse_color(text).unwrap_or(theme.text_color)),
        _ => Some(theme.text_color),
    };
    Some(DataLabelStyle {
        dataset_index,
        anchor: match get("anchor").and_then(Value::as_str) {
            Some("start") => DataLabelAnchor::Start,
            Some("end") => DataLabelAnchor::End,
            _ => DataLabelAnchor::Center,
        },
        align: match get("align") {
            Some(Value::String(name)) => match name.as_str() {
                "start" => DataLabelAlign::Start,
                "end" => DataLabelAlign::End,
                "top" => DataLabelAlign::Top,
                "bottom" => DataLabelAlign::Bottom,
                "left" => DataLabelAlign::Left,
                "right" => DataLabelAlign::Right,
                _ => DataLabelAlign::Center,
            },
            Some(Value::Number(degrees)) => degrees
                .as_f64()
                .filter(|v| v.is_finite())
                .map_or(DataLabelAlign::Center, DataLabelAlign::Degrees),
            _ => DataLabelAlign::Center,
        },
        offset: number("offset").unwrap_or(4.0).clamp(-maximum, maximum),
        clamp: flag("clamp").unwrap_or(false),
        clip: flag("clip").unwrap_or(false),
        rotation: number("rotation").unwrap_or(0.0) % 360.0,
        color: text_color,
        font_size,
        font_family: font_field("family")
            .and_then(Value::as_str)
            .map(str::to_owned),
        font_weight: font_weight(&font_field("weight").cloned()),
        font_style: font_field("style")
            .and_then(Value::as_str)
            .map(str::to_owned),
        line_height,
        background_color: color("backgroundColor"),
        border_color: color("borderColor"),
        border_width: number("borderWidth").unwrap_or(0.0).clamp(0.0, maximum),
        border_radius: number("borderRadius").unwrap_or(0.0).clamp(0.0, maximum),
        padding,
        opacity: number("opacity").unwrap_or(1.0).clamp(0.0, 1.0),
        text_align: match get("textAlign").and_then(Value::as_str) {
            Some("center") => DataLabelTextAlign::Center,
            Some("end" | "right") => DataLabelTextAlign::End,
            _ => DataLabelTextAlign::Start,
        },
        display_auto: get("display").and_then(Value::as_str) == Some("auto"),
        // An unset stroke color is the text color; `null` draws no outline.
        text_stroke_color: match options.get("textStrokeColor") {
            None => text_color,
            Some(Value::String(text)) => parse_color(text),
            Some(_) => None,
        },
        text_stroke_width: number("textStrokeWidth").unwrap_or(0.0).clamp(0.0, maximum),
        // An unset shadow color is the text color; `null` casts no shadow.
        text_shadow_color: match options.get("textShadowColor") {
            None => text_color,
            Some(Value::String(text)) => parse_color(text),
            Some(_) => None,
        },
        text_shadow_blur: number("textShadowBlur").unwrap_or(0.0).clamp(0.0, maximum),
        texts: Vec::new(),
        draw_order: Vec::new(),
        extra: Vec::new(),
    })
}

fn font_weight(weight: &Option<serde_json::Value>) -> Option<String> {
    match weight.as_ref()? {
        serde_json::Value::String(weight) => Some(weight.clone()),
        serde_json::Value::Number(weight) => Some(weight.to_string()),
        _ => None,
    }
}

fn positive_finite(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value > 0.0)
}

fn nonnegative_finite(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= 0.0)
}

pub(super) fn legend_point_style(value: &str) -> Option<LegendPointStyle> {
    Some(match value {
        "circle" => LegendPointStyle::Circle,
        "cross" => LegendPointStyle::Cross,
        "crossRot" => LegendPointStyle::CrossRot,
        "dash" => LegendPointStyle::Dash,
        "line" => LegendPointStyle::Line,
        "rect" => LegendPointStyle::Rect,
        "rectRounded" => LegendPointStyle::RectRounded,
        "rectRot" => LegendPointStyle::RectRot,
        "star" => LegendPointStyle::Star,
        "triangle" => LegendPointStyle::Triangle,
        _ => return None,
    })
}

fn legend_title_padding(value: &serde_json::Value) -> LegendTitlePadding {
    let side = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(0.0)
    };
    if let Some(padding) = value
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0)
    {
        return LegendTitlePadding {
            top: padding,
            right: padding,
            bottom: padding,
            left: padding,
        };
    }
    LegendTitlePadding {
        top: side("top"),
        right: side("right"),
        bottom: side("bottom"),
        left: side("left"),
    }
}

/// strict モード用: 既知キーのホワイトリストに照らし、未知キーを検出する。
///
/// 防御的に走査し、ノードが欠落/想定外の形なら `Ok(())` を返す（後段の通常パースが
/// 適切な Err を出す）。最初に見つけた未知キーのパスを `Err` で返す。
// strict 用ホワイトリスト。chart.js v4 サブセットとして「認識済み」のキーを並べる。
// IR へ未マップでも、設計で v1 サポート対象に挙げたキーは strict でも受理する
// （strict が弾くのは未知キーであり、認識済み・未完成キーではない）:
//   datalabels=Task16(最小データラベル) / scales=Task9 / pointRadius=Task13。
fn check_unknown_keys(
    value: &serde_json::Value,
    allow_outlabels: bool,
    allow_radial_scale: bool,
    allow_pie: bool,
) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(()); // object でなければ後段パースに委ねる
    };

    check_object(top, &["type", "data", "options", "width", "height"], "")?;
    let chart_type = top.get("type").and_then(|value| value.as_str());
    let line_root = chart_type == Some("line");
    let bar_root = chart_type == Some("bar");
    // Point charts share one dataset key set: a dataset may switch between scatter, bubble
    // and line with its own `type`.
    let scatter_root = matches!(chart_type, Some("scatter") | Some("bubble"));
    let pie_root = matches!(chart_type, Some("pie") | Some("doughnut"));
    let polar_root = chart_type == Some("polarArea");
    let radar_root = chart_type == Some("radar");

    let chart_parsing = top
        .get("options")
        .and_then(|options| options.get("parsing"))
        .filter(|_| line_root || bar_root);
    if let Some(data) = top.get("data").and_then(|v| v.as_object()) {
        // `xLabels` / `yLabels` name the labels of a category index scale.
        let data_keys: &[&str] = if line_root || bar_root {
            &["labels", "xLabels", "yLabels", "datasets"]
        } else {
            &["labels", "datasets"]
        };
        check_object(data, data_keys, "data")?;
        if let Some(datasets) = data.get("datasets").and_then(|v| v.as_array()) {
            for (i, ds) in datasets.iter().enumerate() {
                if let Some(ds) = ds.as_object() {
                    let dataset_keys: &[&str] = if line_root {
                        &[
                            "label",
                            "hidden",
                            "order",
                            "type",
                            "stack",
                            "categoryPercentage",
                            "barPercentage",
                            "barThickness",
                            "maxBarThickness",
                            "minBarLength",
                            "borderRadius",
                            "base",
                            "borderSkipped",
                            "grouped",
                            "skipNull",
                            "data",
                            "backgroundColor",
                            "borderColor",
                            "borderWidth",
                            "fill",
                            "tension",
                            "cubicInterpolationMode",
                            "spanGaps",
                            "stepped",
                            "pointRadius",
                            "pointStyle",
                            "pointRotation",
                            "borderCapStyle",
                            "borderJoinStyle",
                            "pointBackgroundColor",
                            "pointBorderColor",
                            "pointBorderWidth",
                            "showLine",
                            "borderDash",
                            "borderDashOffset",
                            "clip",
                            "xAxisID",
                            "yAxisID",
                            "datalabels",
                            "parsing",
                        ]
                    } else if bar_root {
                        &[
                            "label",
                            "hidden",
                            "order",
                            "type",
                            "stack",
                            "categoryPercentage",
                            "barPercentage",
                            "barThickness",
                            "maxBarThickness",
                            "minBarLength",
                            "borderRadius",
                            "base",
                            "borderSkipped",
                            "grouped",
                            "skipNull",
                            "data",
                            "backgroundColor",
                            "borderColor",
                            "borderWidth",
                            "fill",
                            "tension",
                            "cubicInterpolationMode",
                            "spanGaps",
                            "stepped",
                            "pointRadius",
                            "pointStyle",
                            "pointRotation",
                            "borderCapStyle",
                            "borderJoinStyle",
                            "pointBackgroundColor",
                            "pointBorderColor",
                            "pointBorderWidth",
                            "showLine",
                            "borderDash",
                            "borderDashOffset",
                            "xAxisID",
                            "yAxisID",
                            "datalabels",
                            "parsing",
                        ]
                    } else if scatter_root || radar_root {
                        &[
                            "label",
                            "hidden",
                            "type",
                            "data",
                            "backgroundColor",
                            "borderColor",
                            "borderWidth",
                            "fill",
                            "tension",
                            "pointRadius",
                            "pointStyle",
                            "pointRotation",
                            "borderCapStyle",
                            "borderJoinStyle",
                            "pointBackgroundColor",
                            "pointBorderColor",
                            "pointBorderWidth",
                            "showLine",
                            "borderDash",
                            "borderDashOffset",
                            "datalabels",
                        ]
                    } else if pie_root {
                        &[
                            "label",
                            "hidden",
                            "type",
                            "data",
                            "backgroundColor",
                            "borderColor",
                            "borderWidth",
                            "spacing",
                            "offset",
                            "borderRadius",
                            "fill",
                            "tension",
                            "pointRadius",
                            "datalabels",
                        ]
                    } else if polar_root {
                        &[
                            "label",
                            "hidden",
                            "type",
                            "data",
                            "backgroundColor",
                            "borderColor",
                            "borderWidth",
                            "fill",
                            "tension",
                            "pointRadius",
                            "datalabels",
                        ]
                    } else {
                        &[
                            "label",
                            "hidden",
                            "type",
                            "data",
                            "backgroundColor",
                            "borderColor",
                            "borderWidth",
                            "fill",
                            "tension",
                            "pointRadius",
                        ]
                    };
                    check_object(ds, dataset_keys, &format!("data.datasets[{i}]"))?;
                    if let Some(labels) = ds.get("datalabels")
                        && !labels.is_boolean()
                        && !labels.is_null()
                    {
                        check_data_labels(labels, &format!("data.datasets[{i}].datalabels"))?;
                    }
                    if let Some(parsing) = ds.get("parsing") {
                        check_parsing(parsing, &format!("data.datasets[{i}].parsing"))?;
                    }
                    // Objects read through `parsing` keys carry fields of their own.
                    let custom_keys = (line_root || bar_root)
                        && !chartjs_parsing::reads_default_keys(ds.get("parsing"), chart_parsing);
                    // scatter/bubble の点データ {x,y,r} 各オブジェクト内のキーも検査する。
                    // RawPoint は未知キーを無視するため、ここで typo(例 radius)を検出する。
                    if let Some(points) = ds
                        .get("data")
                        .and_then(|v| v.as_array())
                        .filter(|_| !custom_keys)
                    {
                        for (j, pt) in points.iter().enumerate() {
                            if let Some(pt) = pt.as_object() {
                                // The datalabels plugin shows a bar / line / scatter / bubble
                                // datum's `label`.
                                let point_keys: &[&str] = if line_root || bar_root || scatter_root {
                                    &["x", "y", "r", "label"]
                                } else {
                                    &["x", "y", "r"]
                                };
                                check_object(
                                    pt,
                                    point_keys,
                                    &format!("data.datasets[{i}].data[{j}]"),
                                )?;
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(options) = top.get("options").and_then(|v| v.as_object()) {
        let allowed_options: &[&str] = if allow_pie {
            &[
                "indexAxis",
                "plugins",
                "scales",
                "theme",
                "cutout",
                "rotation",
                "circumference",
            ]
        } else if line_root || bar_root {
            &["indexAxis", "plugins", "scales", "theme", "parsing"]
        } else {
            &["indexAxis", "plugins", "scales", "theme"]
        };
        // Chart.js element defaults and root colors, for the chart types whose datasets
        // read them.
        let element_root = matches!(
            chart_type,
            Some(
                "bar" | "line" | "scatter" | "bubble" | "radar" | "pie" | "doughnut" | "polarArea"
            )
        );
        let element_options: &[&str] = if element_root {
            &[
                "elements",
                "backgroundColor",
                "borderColor",
                "color",
                "font",
                "layout",
            ]
        } else {
            &[]
        };
        let allowed_options: Vec<&str> = allowed_options
            .iter()
            .chain(element_options)
            .copied()
            .collect();
        check_object(options, &allowed_options, "options")?;
        if element_root {
            check_root_text_options(options)?;
            chartjs_elements::check_element_defaults(options)?;
        }
        if element_root && let Some(elements) = options.get("elements").and_then(|v| v.as_object())
        {
            // The annotation plugin's `<type>Annotation` scopes are checked with the plugin.
            let names: Vec<&str> = chartjs_elements::ELEMENT_KEYS
                .iter()
                .map(|(name, _)| *name)
                .chain(
                    chartjs_elements::ANNOTATION_SCOPES
                        .iter()
                        .map(|(name, _)| *name),
                )
                .collect();
            check_object(elements, &names, "options.elements")?;
            for (name, keys) in chartjs_elements::ELEMENT_KEYS {
                if let Some(element) = elements.get(*name).and_then(|v| v.as_object()) {
                    check_object(element, keys, &format!("options.elements.{name}"))?;
                }
            }
            annotation::check_element_scopes(options.get("elements"))?;
            chartjs_elements::check_element_types(options)?;
        }
        if let Some(parsing) = chart_parsing {
            check_parsing(parsing, "options.parsing")?;
        }
        if let Some(plugins) = options.get("plugins").and_then(|v| v.as_object()) {
            let allowed_plugins: &[&str] = if allow_outlabels {
                &[
                    "title",
                    "subtitle",
                    "legend",
                    "datalabels",
                    "outlabels",
                    "decimation",
                    "colors",
                ]
            } else {
                &[
                    "title",
                    "subtitle",
                    "legend",
                    "datalabels",
                    "decimation",
                    "colors",
                ]
            };
            // chartjs-plugin-annotation is drawn on bar, line, mixed, scatter and bubble
            // charts.
            let with_annotation: Vec<&str>;
            let allowed_plugins = if bar_root || line_root || scatter_root {
                with_annotation = allowed_plugins
                    .iter()
                    .copied()
                    .chain(["annotation"])
                    .collect();
                &with_annotation[..]
            } else {
                allowed_plugins
            };
            check_object(plugins, allowed_plugins, "options.plugins")?;
            if let Some(annotation) = plugins
                .get("annotation")
                .filter(|a| !a.is_null() && !a.is_boolean())
            {
                annotation::check(
                    annotation,
                    "options.plugins.annotation",
                    options.get("elements"),
                )?;
            }
            // A sparkline has no Chart.js palette to switch (its schema has no `colors`).
            if chart_type == Some("sparkline") && plugins.contains_key("colors") {
                return Err(
                    "options.plugins.colors is not supported on sparkline charts".to_string(),
                );
            }
            check_colors_plugin(plugins.get("colors"))?;
            check_title_plugin_keys(plugins, "options.plugins")?;
            check_legend_plugin_keys(plugins)?;
            if let Some(dl) = plugins
                .get("datalabels")
                .filter(|dl| !dl.is_null() && !dl.is_boolean())
            {
                if bar_root || line_root || scatter_root || radar_root || pie_root || polar_root {
                    check_data_labels(dl, "options.plugins.datalabels")?;
                } else {
                    check_display_only_data_labels(dl, "options.plugins.datalabels")?;
                }
            }
            if let Some(dec) = plugins.get("decimation").and_then(|v| v.as_object()) {
                check_object(
                    dec,
                    &["enabled", "algorithm", "samples", "threshold"],
                    "options.plugins.decimation",
                )?;
            }
            if allow_outlabels
                && let Some(ol) = plugins.get("outlabels").and_then(|v| v.as_object())
            {
                check_object(
                    ol,
                    &["text", "color", "backgroundColor", "stretch"],
                    "options.plugins.outlabels",
                )?;
            }
        }
        if let Some(theme) = options.get("theme").and_then(|v| v.as_object()) {
            check_object(
                theme,
                &[
                    "palette",
                    "gridColor",
                    "textColor",
                    "backgroundColor",
                    "fontSize",
                ],
                "options.theme",
            )?;
        }
        // scales 配下も検査する。stacked は描画に効く load-bearing キーなので、
        // typo(例 stakced)を strict で取りこぼさないようにする。各軸は設計が認める
        // サブセットのみ許可(stacked のみ実装、他は認識済み・未実装)。
        // radar/polarArea は直交軸を持たず、動径軸 `r` のみを受け付ける。
        if let Some(scales) = options.get("scales").and_then(|v| v.as_object()) {
            let allowed_axes: &[&str] = if allow_radial_scale {
                &["r"]
            } else {
                &["x", "y"]
            };
            // Cartesian charts may name any scale id (Chart.js multi-axis); which axis each
            // is and whether it is supported is decided by `resolve_value_scales`.
            if allow_radial_scale {
                check_object(scales, allowed_axes, "options.scales")?;
            } else if scales.contains_key("r") {
                return Err(
                    "options.scales.r: a radial scale needs a radar or polarArea chart".into(),
                );
            }
            let allowed_axis_keys: &[&str] = if allow_radial_scale {
                &[
                    "min",
                    "max",
                    "suggestedMin",
                    "suggestedMax",
                    "beginAtZero",
                    "grace",
                    "display",
                    "reverse",
                    "startAngle",
                    "angleLines",
                    "grid",
                    "pointLabels",
                    "ticks",
                ]
            } else {
                &[
                    "stacked",
                    "min",
                    "max",
                    "type",
                    "title",
                    "grid",
                    "border",
                    "beginAtZero",
                    "suggestedMin",
                    "suggestedMax",
                    "offset",
                    "ticks",
                    "time",
                    "axis",
                    "position",
                    "display",
                    "reverse",
                    "grace",
                    "labels",
                ]
            };
            let axis_ids: Vec<&str> = if allow_radial_scale {
                allowed_axes.to_vec()
            } else {
                scales.keys().map(String::as_str).collect()
            };
            // Codex Fix 7: axis 値が object でない (例: "r": 5) 場合は strict で拒否する。
            // 従来は as_object() の None 分岐で無音スキップされていた。chart.js では
            // 非 object の axis 値は常にエラーなので radial (r) / cartesian (x/y) 双方に適用。
            //
            // Codex Fix 10: ただし JSON null は「未指定」として扱う。schema 側の
            // `BarScales.y` / `RadialLinearScales.r` は `Option<_>` なので null は None に
            // deserialize される。optional フィールドを nullable に serialize する
            // クライアント (例: 多くの JSON エンコーダ) が strict で落ちないようにする。
            // null を許すのは axis レベルのみで、数値・文字列などの非 object 値は従来通り拒否する。
            for axis in &axis_ids {
                match scales.get(*axis) {
                    None => {}
                    // `"r": null` / `"y": null` → 軸未指定と同義。`options.scales: null`
                    // が上の as_object() で既に無視されるのと同じ扱い。
                    Some(v) if v.is_null() => {}
                    Some(ax_val) => {
                        let ax = ax_val.as_object().ok_or_else(|| {
                            format!("options.scales.{axis} は object でなければなりません")
                        })?;
                        check_object(ax, allowed_axis_keys, &format!("options.scales.{axis}"))?;
                        // null is the same as an absent key.
                        for key in ["display", "reverse"] {
                            if ax
                                .get(key)
                                .is_some_and(|value| !value.is_null() && !value.is_boolean())
                            {
                                return Err(format!(
                                    "options.scales.{axis}.{key}: expected a boolean"
                                ));
                            }
                        }
                        if let Some(grace) = ax.get("grace").filter(|value| !value.is_null()) {
                            let valid = serde_json::from_value::<AxisGraceOption>(grace.clone())
                                .ok()
                                .as_ref()
                                .and_then(axis_grace)
                                .is_some();
                            if !valid {
                                return Err(format!(
                                    "options.scales.{axis}.grace: expected a number or a percentage string such as \"5%\""
                                ));
                            }
                        }
                        if allow_radial_scale {
                            check_radial_axis(ax)?;
                            continue;
                        }
                        if let Some(ticks) = ax.get("ticks").and_then(|v| v.as_object()) {
                            check_object(
                                ticks,
                                &[
                                    "stepSize",
                                    "maxTicksLimit",
                                    "count",
                                    "precision",
                                    "format",
                                    "display",
                                    "color",
                                    "font",
                                    "padding",
                                    "minRotation",
                                    "maxRotation",
                                    "autoSkip",
                                    "autoSkipPadding",
                                    "sampleSize",
                                    "mirror",
                                    "crossAlign",
                                    "align",
                                    "includeBounds",
                                    "major",
                                    "source",
                                ],
                                &format!("options.scales.{axis}.ticks"),
                            )?;
                            if let Some(major) = ticks.get("major").and_then(|v| v.as_object()) {
                                check_object(
                                    major,
                                    &["enabled"],
                                    &format!("options.scales.{axis}.ticks.major"),
                                )?;
                            }
                            if let Some(format) = ticks.get("format").and_then(|v| v.as_object()) {
                                check_object(
                                    format,
                                    &["minimumFractionDigits", "maximumFractionDigits", "notation"],
                                    &format!("options.scales.{axis}.ticks.format"),
                                )?;
                            }
                        }
                        if let Some(time) = ax.get("time").and_then(|v| v.as_object()) {
                            check_object(
                                time,
                                &[
                                    "unit",
                                    "minUnit",
                                    "parser",
                                    "round",
                                    "displayFormats",
                                    "isoWeekday",
                                    "tooltipFormat",
                                ],
                                &format!("options.scales.{axis}.time"),
                            )?;
                            if let Some(day) = time.get("isoWeekday").filter(|day| {
                                !day.is_null()
                                    && !day.is_boolean()
                                    && !day.as_f64().is_some_and(|day| {
                                        day.fract() == 0.0 && (0.0..=6.0).contains(&day)
                                    })
                            }) {
                                return Err(format!(
                                    "options.scales.{axis}.time.isoWeekday: expected true, false or a whole day from 0 to 6, got {day}"
                                ));
                            }
                            if let Some(formats) =
                                time.get("displayFormats").and_then(|v| v.as_object())
                            {
                                check_object(
                                    formats,
                                    &[
                                        "millisecond",
                                        "second",
                                        "minute",
                                        "hour",
                                        "day",
                                        "week",
                                        "month",
                                        "quarter",
                                        "year",
                                    ],
                                    &format!("options.scales.{axis}.time.displayFormats"),
                                )?;
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

fn check_unknown_keys_matrix(value: &serde_json::Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    check_object(top, &["type", "data", "options", "width", "height"], "")?;
    if let Some(data) = top.get("data").and_then(|v| v.as_object()) {
        check_object(data, &["labels", "xLabels", "yLabels", "datasets"], "data")?;
        if let Some(datasets) = data.get("datasets").and_then(|v| v.as_array()) {
            for (i, ds) in datasets.iter().enumerate() {
                if let Some(ds) = ds.as_object() {
                    let mut keys = vec!["label", "data", "hidden"];
                    keys.extend(chartjs_matrix::ELEMENT_KEYS);
                    check_object(ds, &keys, &format!("data.datasets[{i}]"))?;
                    chartjs_matrix::check_element_keys(ds, &format!("data.datasets[{i}]"))?;
                    if let Some(points) = ds.get("data").and_then(|v| v.as_array()) {
                        for (j, pt) in points.iter().enumerate() {
                            if let Some(pt) = pt.as_object() {
                                check_object(
                                    pt,
                                    &["x", "y", "v"],
                                    &format!("data.datasets[{i}].data[{j}]"),
                                )?;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(options) = top.get("options").and_then(|v| v.as_object()) {
        check_object(
            options,
            &[
                "plugins", "theme", "color", "font", "layout", "scales", "elements",
            ],
            "options",
        )?;
        if let Some(elements) = options.get("elements").and_then(|v| v.as_object()) {
            check_object(elements, &["matrix"], "options.elements")?;
            if let Some(matrix) = elements.get("matrix").and_then(|v| v.as_object()) {
                check_object(
                    matrix,
                    chartjs_matrix::ELEMENT_KEYS,
                    "options.elements.matrix",
                )?;
                chartjs_matrix::check_element_keys(matrix, "options.elements.matrix")?;
            }
        }
        check_root_text_options(options)?;
        if let Some(plugins) = options.get("plugins").and_then(|v| v.as_object()) {
            // matrix の plugins は title/subtitle/legend/decimation を受理する(schema 側 MatrixPlugins と一致)。
            // decimation は matrix では no-op だが Chart.js のグローバルプラグイン挙動どおり受理して
            // 無視する。datalabels は matrix が描画しないため schema・strict とも契約から外し、
            // 危険方向のパリティ破れ(schema 受理→strict 拒否)を起こさない(27k)。
            check_object(
                plugins,
                &["title", "subtitle", "legend", "decimation"],
                "options.plugins",
            )?;
            check_title_plugin_keys(plugins, "options.plugins")?;
            if let Some(dec) = plugins.get("decimation").and_then(|v| v.as_object()) {
                check_object(
                    dec,
                    &["enabled", "algorithm", "samples", "threshold"],
                    "options.plugins.decimation",
                )?;
            }
        }
        if let Some(theme) = options.get("theme").and_then(|v| v.as_object()) {
            check_object(
                theme,
                &[
                    "palette",
                    "gridColor",
                    "textColor",
                    "backgroundColor",
                    "fontSize",
                ],
                "options.theme",
            )?;
        }
    }
    Ok(())
}

fn check_unknown_keys_sankey(value: &serde_json::Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    check_object(top, &["type", "data", "options", "width", "height"], "")?;
    let chart_parsing = top
        .get("options")
        .and_then(|v| v.get("parsing"))
        .and_then(serde_json::Value::as_object);
    if let Some(data) = top.get("data").and_then(|v| v.as_object()) {
        check_object(data, &["datasets", "labels"], "data")?;
        if let Some(datasets) = data.get("datasets").and_then(|v| v.as_array()) {
            for (i, ds) in datasets.iter().enumerate() {
                if let Some(ds) = ds.as_object() {
                    check_object(
                        ds,
                        &[
                            "label",
                            "data",
                            "colorFrom",
                            "colorTo",
                            "colorMode",
                            "hoverColorFrom",
                            "hoverColorTo",
                            "alpha",
                            "borderColor",
                            "borderWidth",
                            "color",
                            "nodeWidth",
                            "nodePadding",
                            "modeX",
                            "size",
                            "labels",
                            "priority",
                            "column",
                            "parsing",
                        ],
                        &format!("data.datasets[{i}]"),
                    )?;
                    // parsing 指定時は from/to/flow の代わりに parsing で指定された
                    // キー名を許可する(残る "color"/"colorFrom"/"colorTo" は固定)。
                    // parsing サブオブジェクト自身も strict 検証: schema (SankeyParsing)
                    // が deny_unknown_fields なので、`{"formm":"src"}` のようなタイプミスを
                    // 黙って fallback に流さず、strict モードで明示的に拒否する。
                    let dataset_parsing_value = ds.get("parsing");
                    let dataset_parsing = dataset_parsing_value.and_then(|v| v.as_object());
                    if let Some(p) = dataset_parsing {
                        check_object(
                            p,
                            &["from", "to", "flow"],
                            &format!("data.datasets[{i}].parsing"),
                        )?;
                    }
                    let dataset_disables_inheritance =
                        dataset_parsing_value.is_some_and(|v| v.as_bool() == Some(false));
                    let mapped = |k: &str, dflt: &'static str| -> String {
                        // dataset 側の null は「未指定」扱い(パーサの Option と同じく chart
                        // 側の parsing を継承する)。
                        dataset_parsing
                            .and_then(|o| o.get(k))
                            .filter(|v| !v.is_null())
                            .or_else(|| {
                                if dataset_disables_inheritance {
                                    None
                                } else {
                                    chart_parsing.and_then(|o| o.get(k))
                                }
                            })
                            .and_then(|v| v.as_str())
                            .map(str::to_owned)
                            .unwrap_or_else(|| dflt.to_string())
                    };
                    let key_from = mapped("from", "from");
                    let key_to = mapped("to", "to");
                    let key_flow = mapped("flow", "flow");
                    if let Some(points) = ds.get("data").and_then(|v| v.as_array()) {
                        for (j, pt) in points.iter().enumerate() {
                            if let Some(pt) = pt.as_object() {
                                check_object(
                                    pt,
                                    &[
                                        key_from.as_str(),
                                        key_to.as_str(),
                                        key_flow.as_str(),
                                        "color",
                                        "colorFrom",
                                        "colorTo",
                                    ],
                                    &format!("data.datasets[{i}].data[{j}]"),
                                )?;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(options) = top.get("options").and_then(|v| v.as_object()) {
        check_object(options, &["parsing", "plugins", "theme"], "options")?;
        if let Some(parsing) = chart_parsing {
            check_object(parsing, &["from", "to", "flow"], "options.parsing")?;
        }
        if let Some(plugins) = options.get("plugins").and_then(|v| v.as_object()) {
            // sankey は legend を描画しないため title/subtitle のみ受理する(schema と一致)。
            check_object(plugins, &["title", "subtitle"], "options.plugins")?;
            check_title_plugin_keys(plugins, "options.plugins")?;
        }
        if let Some(theme) = options.get("theme").and_then(|v| v.as_object()) {
            check_object(
                theme,
                &[
                    "palette",
                    "gridColor",
                    "textColor",
                    "backgroundColor",
                    "fontSize",
                ],
                "options.theme",
            )?;
        }
    }
    Ok(())
}

/// gauge と radialGauge の許可キーの**和集合**（緩い上位集合）に対して検証する。
/// 型ごとの厳密な契約は JSON Schema（`schema/chartjs.rs`）が担い、そちらは型別に
/// 厳密。ランタイムの strict 検証は真に未知のキー（タイポ）だけを安全側で弾く目的で
/// あり、スキーマ妥当な入力は必ずパースできる（緩いのは安全な方向のみ）。
/// このため gauge / radialGauge を区別する必要はなく、引数を取らない。
fn check_unknown_keys_gauge(value: &serde_json::Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    check_object(top, &["type", "data", "options", "width", "height"], "")?;
    if let Some(data) = top.get("data").and_then(|v| v.as_object()) {
        check_object(data, &["datasets"], "data")?;
        if let Some(datasets) = data.get("datasets").and_then(|v| v.as_array()) {
            for (i, ds) in datasets.iter().enumerate() {
                if let Some(ds) = ds.as_object() {
                    // gauge/radialGauge はゾーン/弧の境界線を描かないため borderColor/
                    // borderWidth は受け付けない(スキーマ・パーサと一致)。
                    check_object(
                        ds,
                        &["label", "value", "minValue", "data", "backgroundColor"],
                        &format!("data.datasets[{i}]"),
                    )?;
                }
            }
        }
    }
    if let Some(options) = top.get("options").and_then(|v| v.as_object()) {
        check_object(
            options,
            &[
                "domain",
                "trackColor",
                "centerPercentage",
                "roundedCorners",
                "centerArea",
                "needle",
                "valueLabel",
                "plugins",
                "theme",
            ],
            "options",
        )?;
        if let Some(plugins) = options.get("plugins").and_then(|v| v.as_object()) {
            // 単一ゲージには凡例が描けないため legend は受け付けない(スキーマと一致)。
            check_object(plugins, &["title", "subtitle"], "options.plugins")?;
            check_title_plugin_keys(plugins, "options.plugins")?;
        }
        if let Some(ca) = options.get("centerArea").and_then(|v| v.as_object()) {
            check_object(
                ca,
                &[
                    "displayText",
                    "fontSize",
                    "fontColor",
                    "text",
                    "subText",
                    "padding",
                ],
                "options.centerArea",
            )?;
        }
        if let Some(nd) = options.get("needle").and_then(|v| v.as_object()) {
            // 針サイズ系(*Percentage)はスキーマ非公開・内部固定のため許可しない(color のみ)。
            check_object(nd, &["color"], "options.needle")?;
        }
        if let Some(vl) = options.get("valueLabel").and_then(|v| v.as_object()) {
            check_object(
                vl,
                &[
                    "display",
                    "formatter",
                    "color",
                    "backgroundColor",
                    "borderRadius",
                    "padding",
                    "bottomMarginPercentage",
                    "fontSize",
                ],
                "options.valueLabel",
            )?;
        }
        if let Some(theme) = options.get("theme").and_then(|v| v.as_object()) {
            check_object(
                theme,
                &[
                    "palette",
                    "gridColor",
                    "textColor",
                    "backgroundColor",
                    "fontSize",
                ],
                "options.theme",
            )?;
        }
    }
    Ok(())
}

/// progress / progressBar の許可キーに対して検証する。
/// stroke を描かないため borderColor/borderWidth は受け付けない。
/// legend は描画しないため受け付けない（datalabels は % 表示制御に使用するため許可）。
fn check_unknown_keys_progress(value: &serde_json::Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    check_object(top, &["type", "data", "options", "width", "height"], "")?;
    if let Some(data) = top.get("data").and_then(|v| v.as_object()) {
        check_object(data, &["labels", "datasets"], "data")?;
        if let Some(datasets) = data.get("datasets").and_then(|v| v.as_array()) {
            for (i, ds) in datasets.iter().enumerate() {
                if let Some(ds) = ds.as_object() {
                    check_object(
                        ds,
                        &["label", "data", "backgroundColor"],
                        &format!("data.datasets[{i}]"),
                    )?;
                }
            }
        }
    }
    if let Some(options) = top.get("options").and_then(|v| v.as_object()) {
        check_object(options, &["plugins", "theme"], "options")?;
        if let Some(plugins) = options.get("plugins").and_then(|v| v.as_object()) {
            check_object(
                plugins,
                &["title", "subtitle", "datalabels"],
                "options.plugins",
            )?;
            check_title_plugin_keys(plugins, "options.plugins")?;
            if let Some(dl) = plugins
                .get("datalabels")
                .filter(|dl| !dl.is_null() && !dl.is_boolean())
            {
                check_display_only_data_labels(dl, "options.plugins.datalabels")?;
            }
        }
        if let Some(theme) = options.get("theme").and_then(|v| v.as_object()) {
            check_object(
                theme,
                &[
                    "palette",
                    "gridColor",
                    "textColor",
                    "backgroundColor",
                    "fontSize",
                ],
                "options.theme",
            )?;
        }
    }
    Ok(())
}

/// treemap 専用パース。`tree`(数値配列 or オブジェクト配列) + `key` + `groups` を
/// 挿入順でグルーピング・合算して TreeNode forest を構築する。
fn parse_treemap(input: ChartJsInput<'_>) -> Result<ChartSpec, String> {
    use crate::ir::TreeNode;

    #[derive(Deserialize)]
    struct TreemapWrapper {
        data: TreemapRawData,
        #[serde(default)]
        options: RawOptions,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        height: Option<f64>,
    }
    #[derive(Deserialize)]
    struct TreemapRawData {
        datasets: Vec<TreemapRawDataset>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct TreemapRawDataset {
        #[serde(default)]
        label: Option<serde_json::Value>,
        /// `data` in chartjs-chart-treemap 5; `tree` in earlier versions and QuickChart.
        #[serde(alias = "data")]
        tree: TreeField,
        #[serde(default)]
        key: Option<String>,
        #[serde(default)]
        groups: Vec<String>,
        #[serde(default)]
        background_color: Option<String>,
        #[serde(default)]
        border_color: Option<String>,
        #[serde(default)]
        border_width: Option<f64>,
        #[serde(default)]
        spacing: Option<f64>,
        #[serde(default)]
        captions: Option<TreemapRawText>,
        #[serde(default)]
        labels: Option<TreemapRawText>,
    }
    #[derive(Deserialize, Default)]
    struct TreemapRawText {
        #[serde(default)]
        display: Option<bool>,
        #[serde(default)]
        color: Option<String>,
    }
    /// `tree`: 数値配列(フラット) または オブジェクト配列(groups でグルーピング)。
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum TreeField {
        Nums(Vec<f64>),
        Objs(Vec<serde_json::Map<String, serde_json::Value>>),
    }

    let raw: TreemapWrapper = input.deserialize()?;
    if raw.data.datasets.len() != 1 {
        return Err("treemap チャートには dataset が 1 つ必要です".to_string());
    }
    let ds = raw.data.datasets.into_iter().next().unwrap();

    // groups 階層の深さを再帰前に検証する (build_tree_forest のスタックオーバーフロー/DoS 対策)。
    if ds.groups.len() > MAX_TREEMAP_GROUP_DEPTH {
        return Err(format!(
            "treemap の groups 階層が深すぎます (上限 {MAX_TREEMAP_GROUP_DEPTH})"
        ));
    }

    let forest: Vec<TreeNode> = match ds.tree {
        TreeField::Nums(nums) => {
            // object 分岐と対称に、TreeNode 構築前に生入力件数を上限化する
            // (各数値が String + 子 Vec を持つ TreeNode を確保するため)。
            if nums.len() > MAX_TREEMAP_INPUT_ROWS {
                return Err(format!(
                    "treemap の入力データ件数が多すぎます (上限 {MAX_TREEMAP_INPUT_ROWS})"
                ));
            }
            nums.into_iter()
                .map(|v| TreeNode {
                    label: String::new(),
                    value: v,
                    children: vec![],
                })
                .collect()
        }
        TreeField::Objs(objs) => {
            if objs.len() > MAX_TREEMAP_INPUT_ROWS {
                return Err(format!(
                    "treemap の入力データ件数が多すぎます (上限 {MAX_TREEMAP_INPUT_ROWS})"
                ));
            }
            let key = ds
                .key
                .as_deref()
                .ok_or("treemap: オブジェクト tree には key が必要です")?;
            if ds.groups.is_empty() {
                objs.iter()
                    .map(|o| TreeNode {
                        label: String::new(),
                        value: obj_num(o, key).max(0.0),
                        children: vec![],
                    })
                    .collect()
            } else {
                build_tree_forest(&objs, &ds.groups, key)
            }
        }
    };

    // ノード総数の上限 (DoS 対策、matrix の 10000 セル上限に揃える)。
    if count_nodes(&forest) > 10_000 {
        return Err("treemap のノード数が多すぎます (上限 10000)".to_string());
    }

    let theme = build_theme(raw.options.theme);

    // The Colors plugin gives the dataset the palette's first colors unless it sets a color
    // itself; then the unset one takes Chart.js's global default.
    let parse_set = |color: &Option<String>| {
        color
            .as_deref()
            .filter(|color| !color.is_empty())
            .map(|color| parse_color(color).unwrap_or(TREEMAP_GLOBAL_DEFAULT_COLOR))
    };
    let background = parse_set(&ds.background_color);
    let border = parse_set(&ds.border_color);
    let palette_color = |alpha: f32| {
        theme
            .palette
            .first()
            .map(|color| Color { a: alpha, ..*color })
            .unwrap_or(TREEMAP_GLOBAL_DEFAULT_COLOR)
    };
    let (background, border) = if background.is_none() && border.is_none() {
        (palette_color(0.5), palette_color(1.0))
    } else {
        (
            background.unwrap_or(TREEMAP_GLOBAL_DEFAULT_COLOR),
            border.unwrap_or(TREEMAP_GLOBAL_DEFAULT_COLOR),
        )
    };
    let finite_non_negative = |value: Option<f64>, default: f64| {
        value
            .filter(|v| v.is_finite())
            .map_or(default, |v| v.max(0.0))
    };
    let border_width = finite_non_negative(ds.border_width, 0.0);
    let text = |raw: &Option<TreemapRawText>, display: bool| crate::ir::TreemapText {
        display: raw.as_ref().and_then(|raw| raw.display).unwrap_or(display),
        color: raw
            .as_ref()
            .and_then(|raw| raw.color.as_deref())
            .and_then(parse_color)
            .unwrap_or(Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            }),
    };
    let style = crate::ir::TreemapStyle {
        background,
        border,
        border_width,
        spacing: finite_non_negative(ds.spacing, 0.5),
        layout_spacing: finite_non_negative(ds.spacing, 0.0),
        captions: text(&ds.captions, true),
        labels: text(&ds.labels, false),
        canvas_offset: (0.0, 0.0),
    };
    // The legend lists the dataset with its colors (`Legend.generateLabels`).
    let name = match &ds.label {
        Some(serde_json::Value::String(label)) => label.clone(),
        Some(serde_json::Value::Number(label)) => label.to_string(),
        _ => String::new(),
    };
    let legend_stroke =
        (border_width > 0.0).then(|| crate::ir::LegendBoxStroke::solid(border, border_width));

    let no_axis = AxisSpec {
        title: None,
        min: None,
        max: None,
        suggested_min: None,
        suggested_max: None,
        begin_at_zero: false,
        offset: false,
        band_padding: crate::ir::BandPadding::default(),
        grid: AxisGrid {
            display: false,
            ..Default::default()
        },
        border: AxisBorder::default(),
        scale_kind: ScaleKind::Linear,
        time: None,
        ticks: AxisTickOptions::default(),
        top: false,
    };

    let series = vec![Series {
        legend_stroke,
        name,
        values: vec![],
        points: vec![],
        fill: vec![background],
        stroke: vec![border],
        stroke_width: border_width,
        area: false,
        area_fill: None,
        interpolation: LineInterpolation::Linear,
        span_gaps: false,
        step_mode: None,
        line_style: None,
        stack: None,
        bar_geometry: None,
        series_type: SeriesType::Bar,
        point_radius: None,
        point_fill: None,
        trail_widths: None,
        violin_samples: vec![],
        box_points: vec![],
        tree: forest,
        links: vec![],
        value_axis: 0,
        index_scale: 0,
        color_index_offset: 0,
        past_label_values: Vec::new(),
        flex_spans: None,
        arc_border_widths: None,
        data_label: None,
        bar_starts: None,
        financial: None,
    }];

    Ok(ChartSpec {
        kind: ChartKind::Treemap(Box::new(style)),
        series,
        categories: vec![],
        x_positions: XPositions::Category,
        y_positions: XPositions::Category,
        x_axis: no_axis.clone(),
        y_axis: no_axis,
        legend: legend_pos(&raw.options.plugins.legend),
        legend_options: legend_options(&raw.options.plugins.legend, raw.options.color.as_ref()),
        legend_title: legend_title(&raw.options.plugins.legend),
        title: None,
        chartjs_title: resolve_chartjs_title(raw.options.plugins.title.as_ref(), false, &theme)?,
        chartjs_subtitle: resolve_chartjs_title(
            raw.options.plugins.subtitle.as_ref(),
            true,
            &theme,
        )?,
        width: raw.width.unwrap_or(DEFAULT_CHART_WIDTH),
        height: raw.height.unwrap_or(DEFAULT_CHART_HEIGHT),
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks: false,
        data_labels: false,
        theme,
        decimation: Decimation::default(),
        radial_axis: None,
        radial_scale: None,
        value_axes: None,
        layout_padding: None,
        chartjs_auto_padding: None,
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

/// オブジェクトから数値プロパティを読む (欠落/非数値は 0.0)。
fn obj_num(o: &serde_json::Map<String, serde_json::Value>, key: &str) -> f64 {
    o.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

/// オブジェクトからグルーピングキーを文字列として読む。
fn obj_group_key(o: &serde_json::Map<String, serde_json::Value>, field: &str) -> String {
    match o.get(field) {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(serde_json::Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// オブジェクト群を groups[0] でグルーピング(挿入順保持)し、groups[1..] で再帰。
/// 各レベルの value は子の合算 (最深レベルは key の合算)。
fn build_tree_forest(
    objs: &[serde_json::Map<String, serde_json::Value>],
    groups: &[String],
    key: &str,
) -> Vec<crate::ir::TreeNode> {
    use crate::ir::TreeNode;
    let field = &groups[0];
    let mut order: Vec<String> = Vec::new();
    let mut idx: HashMap<String, usize> = HashMap::new();
    let mut buckets: Vec<Vec<serde_json::Map<String, serde_json::Value>>> = Vec::new();
    for o in objs {
        let gk = obj_group_key(o, field);
        let bi = *idx.entry(gk.clone()).or_insert_with(|| {
            order.push(gk);
            buckets.push(Vec::new());
            buckets.len() - 1
        });
        buckets[bi].push(o.clone());
    }

    order
        .into_iter()
        .zip(buckets)
        .map(|(label, bucket)| {
            // 集約が +Inf に overflow すると layout が非有限の面積を 0 扱いして空描画に
            // なるため、合計を有限値(f64::MAX)にクランプして正の親値を保つ。
            if groups.len() == 1 {
                let value = bucket
                    .iter()
                    .map(|o| obj_num(o, key).max(0.0))
                    .sum::<f64>()
                    .min(f64::MAX);
                TreeNode {
                    label,
                    value,
                    children: vec![],
                }
            } else {
                let children = build_tree_forest(&bucket, &groups[1..], key);
                let value = children.iter().map(|c| c.value).sum::<f64>().min(f64::MAX);
                TreeNode {
                    label,
                    value,
                    children,
                }
            }
        })
        .collect()
}

/// treemap の groups 階層深さの上限 (スタックオーバーフロー/DoS 対策)。
/// 実用上 treemap が 50 段を超えることはない。
/// Values that object data on bar / line charts may expand to (datasets × categories),
/// the default bound on categorical primitives that the result must pass anyway.
const MAX_OBJECT_DATA_EXPANSION: usize = crate::guard::DEFAULT_MAX_CATEGORICAL_PRIMITIVES;

const MAX_TREEMAP_GROUP_DEPTH: usize = 50;

/// Chart.js's global `backgroundColor` / `borderColor`.
const TREEMAP_GLOBAL_DEFAULT_COLOR: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0.1,
};

/// treemap のオブジェクト入力行数の上限。集約 (build_tree_forest) は各グループ階層で
/// object を clone するため、ノード数上限とは別に生入力件数も制限して DoS を防ぐ。
const MAX_TREEMAP_INPUT_ROWS: usize = 10_000;

/// treemap の forest 内ノード総数を再帰的に数える (DoS ガード用)。
fn count_nodes(nodes: &[crate::ir::TreeNode]) -> usize {
    nodes.iter().map(|n| 1 + count_nodes(&n.children)).sum()
}

/// treemap の許可キーを検証する (strict モード)。
fn check_unknown_keys_treemap(value: &serde_json::Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    check_object(top, &["type", "data", "options", "width", "height"], "")?;
    if let Some(data) = top.get("data").and_then(|v| v.as_object()) {
        check_object(data, &["datasets"], "data")?;
        if let Some(datasets) = data.get("datasets").and_then(|v| v.as_array()) {
            for (i, ds) in datasets.iter().enumerate() {
                if let Some(ds) = ds.as_object() {
                    check_object(
                        ds,
                        &[
                            "label",
                            "tree",
                            "data",
                            "key",
                            "groups",
                            "backgroundColor",
                            "borderColor",
                            "borderWidth",
                            "spacing",
                            "captions",
                            "labels",
                        ],
                        &format!("data.datasets[{i}]"),
                    )?;
                    for part in ["captions", "labels"] {
                        if let Some(text) = ds.get(part).and_then(|v| v.as_object()) {
                            check_object(
                                text,
                                &["display", "color"],
                                &format!("data.datasets[{i}].{part}"),
                            )?;
                        }
                    }
                }
            }
        }
    }
    if let Some(options) = top.get("options").and_then(|v| v.as_object()) {
        check_object(options, &["plugins", "theme"], "options")?;
        if let Some(plugins) = options.get("plugins").and_then(|v| v.as_object()) {
            check_object(plugins, &["title", "subtitle", "legend"], "options.plugins")?;
            check_title_plugin_keys(plugins, "options.plugins")?;
            check_legend_plugin_keys(plugins)?;
        }
        if let Some(theme) = options.get("theme").and_then(|v| v.as_object()) {
            check_object(
                theme,
                &[
                    "palette",
                    "gridColor",
                    "textColor",
                    "backgroundColor",
                    "fontSize",
                ],
                "options.theme",
            )?;
        }
    }
    Ok(())
}

/// Strict check of `options.plugins.legend`.
fn check_legend_plugin_keys(
    plugins: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    if let Some(legend) = plugins.get("legend").and_then(|v| v.as_object()) {
        check_object(
            legend,
            &[
                "display",
                "position",
                "align",
                "reverse",
                "labels",
                "title",
                "maxWidth",
                "maxHeight",
                "fullSize",
                "rtl",
                "textDirection",
            ],
            "options.plugins.legend",
        )?;
        if let Some(labels) = legend.get("labels").and_then(|v| v.as_object()) {
            check_object(
                labels,
                &[
                    "color",
                    "font",
                    "padding",
                    "boxWidth",
                    "boxHeight",
                    "usePointStyle",
                    "pointStyle",
                    "textAlign",
                    "pointStyleWidth",
                ],
                "options.plugins.legend.labels",
            )?;
            if let Some(font) = labels.get("font").and_then(|v| v.as_object()) {
                check_object(
                    font,
                    &["size", "family", "weight", "style", "lineHeight"],
                    "options.plugins.legend.labels.font",
                )?;
            }
        }
        if let Some(title) = legend.get("title").and_then(|v| v.as_object()) {
            check_object(
                title,
                &["display", "text", "color", "font", "padding"],
                "options.plugins.legend.title",
            )?;
            if let Some(font) = title.get("font").and_then(|v| v.as_object()) {
                check_object(
                    font,
                    &["size", "family", "weight", "style", "lineHeight"],
                    "options.plugins.legend.title.font",
                )?;
            }
            if let Some(padding) = title.get("padding").and_then(|v| v.as_object()) {
                check_object(
                    padding,
                    &["top", "right", "bottom", "left"],
                    "options.plugins.legend.title.padding",
                )?;
            }
        }
    }
    Ok(())
}

fn check_unknown_keys_wordcloud(value: &serde_json::Value) -> Result<(), String> {
    let Some(top) = value.as_object() else {
        return Ok(());
    };
    // fulgur 拡張の width/height をトップレベルで許可する（他チャート種別と同様）
    check_object(top, &["type", "data", "options", "width", "height"], "")?;
    if let Some(data) = top.get("data").and_then(|v| v.as_object()) {
        check_object(data, &["labels", "datasets"], "data")?;
        if let Some(datasets) = data.get("datasets").and_then(|v| v.as_array()) {
            for (i, ds) in datasets.iter().enumerate() {
                if let Some(ds) = ds.as_object() {
                    check_object(
                        ds,
                        &[
                            "label",
                            "data",
                            "color",
                            "minRotation",
                            "maxRotation",
                            "rotationSteps",
                            "padding",
                            "randomRotationSeed",
                            "fit",
                            "autoGrow",
                        ],
                        &format!("data.datasets[{i}]"),
                    )?;
                    if let Some(grow) = ds.get("autoGrow").and_then(|v| v.as_object()) {
                        check_object(
                            grow,
                            &["maxTries", "scalingFactor"],
                            &format!("data.datasets[{i}].autoGrow"),
                        )?;
                    }
                }
            }
        }
    }
    if let Some(options) = top.get("options").and_then(|v| v.as_object()) {
        check_object(options, &["elements", "plugins", "theme"], "options")?;
        if let Some(elements) = options.get("elements").and_then(|v| v.as_object()) {
            check_object(elements, &["word"], "options.elements")?;
            if let Some(word) = elements.get("word").and_then(|v| v.as_object()) {
                check_object(
                    word,
                    &[
                        "color",
                        "minRotation",
                        "maxRotation",
                        "rotationSteps",
                        "padding",
                    ],
                    "options.elements.word",
                )?;
            }
        }
        if let Some(plugins) = options.get("plugins").and_then(|v| v.as_object()) {
            check_object(plugins, &["title", "subtitle", "legend"], "options.plugins")?;
            check_title_plugin_keys(plugins, "options.plugins")?;
            check_legend_plugin_keys(plugins)?;
        }
        if let Some(theme) = options.get("theme").and_then(|v| v.as_object()) {
            check_object(
                theme,
                &[
                    "palette",
                    "gridColor",
                    "textColor",
                    "backgroundColor",
                    "fontSize",
                ],
                "options.theme",
            )?;
        }
    }
    Ok(())
}

/// A matrix chart on real scales: read as a scatter chart, drawn as rectangles.
fn parse_matrix_cells(
    value: serde_json::Value,
    strict: bool,
    limits: &crate::guard::InputLimits,
) -> Result<ChartSpec, String> {
    let mut lowered = chartjs_matrix::lower(value)?;
    let input = ChartJsInput::Value(lowered.chart.take());
    let header = input.header();
    let spec = parse_chart(input, header, strict, limits)?;
    lowered.raise(spec, parse_color)
}

/// A matrix chart without scales, whose data are named by text: fulgur's own heat map, one
/// cell per pair of names, shaded by `v`.
fn parse_matrix(input: ChartJsInput<'_>) -> Result<ChartSpec, String> {
    #[derive(Deserialize)]
    struct MatrixWrapper {
        data: MatrixRawData,
        #[serde(default)]
        options: RawOptions,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        height: Option<f64>,
    }

    #[derive(Deserialize)]
    struct MatrixRawData {
        datasets: Vec<MatrixRawDataset>,
    }

    #[derive(Deserialize)]
    struct MatrixRawDataset {
        #[allow(dead_code)]
        #[serde(default)]
        label: String,
        data: Vec<MatrixRawCell>,
        #[serde(rename = "backgroundColor", default)]
        background_color: Option<ScalarOrArray<String>>,
        #[serde(rename = "borderColor", default)]
        border_color: Option<ScalarOrArray<String>>,
        #[serde(rename = "borderWidth", default)]
        border_width: Option<f64>,
    }

    #[derive(Deserialize)]
    struct MatrixRawCell {
        x: String,
        y: String,
        v: f64,
    }

    let raw: MatrixWrapper = input.deserialize()?;

    if raw.data.datasets.len() > 1 {
        return Err("matrix チャートは dataset が 1 つのみサポートされます".to_string());
    }
    if raw.data.datasets.is_empty() {
        return Err("matrix チャートには dataset が 1 つ必要です".to_string());
    }

    let ds = raw.data.datasets.into_iter().next().unwrap();

    // x/y カテゴリを出現順に収集（重複除去）— HashMap で O(n) ルックアップ
    let mut x_cats: Vec<String> = Vec::new();
    let mut x_idx: HashMap<String, usize> = HashMap::new();
    let mut y_cats: Vec<String> = Vec::new();
    let mut y_idx: HashMap<String, usize> = HashMap::new();
    for cell in &ds.data {
        if !x_idx.contains_key(&cell.x) {
            x_idx.insert(cell.x.clone(), x_cats.len());
            x_cats.push(cell.x.clone());
        }
        if !y_idx.contains_key(&cell.y) {
            y_idx.insert(cell.y.clone(), y_cats.len());
            y_cats.push(cell.y.clone());
        }
    }

    let n_cols = x_cats.len();
    let n_rows = y_cats.len();

    // グリッドサイズ上限チェック
    if n_cols.saturating_mul(n_rows) > 10_000 {
        return Err(format!(
            "matrix grid too large: {}×{} = {} cells (limit 10000)",
            n_cols,
            n_rows,
            n_cols * n_rows
        ));
    }

    // NaN で初期化したグリッドを構築
    let mut grid: Vec<Vec<f64>> = vec![vec![f64::NAN; n_cols]; n_rows];
    for cell in &ds.data {
        let ci = x_idx[&cell.x];
        let ri = y_idx[&cell.y];
        grid[ri][ci] = cell.v;
    }

    let theme = build_theme(raw.options.theme);

    let color_hi = ds
        .background_color
        .as_ref()
        .and_then(|c| match c {
            ScalarOrArray::One(v) => parse_color(v),
            ScalarOrArray::Many(vs) => vs.first().and_then(|v| parse_color(v)),
        })
        .unwrap_or(theme.palette[0]);
    let color_lo = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 1.0,
    };

    let stroke_color: Vec<Color> = ds
        .border_color
        .as_ref()
        .and_then(|c| match c {
            ScalarOrArray::One(v) => parse_color(v),
            ScalarOrArray::Many(vs) => vs.first().and_then(|v| parse_color(v)),
        })
        .map(|c| vec![c])
        .unwrap_or_default();

    let series: Vec<Series> = y_cats
        .iter()
        .enumerate()
        .map(|(i, name)| Series {
            legend_stroke: None,
            name: name.clone(),
            values: grid[i].clone(),
            points: vec![],
            fill: vec![color_hi],
            stroke: stroke_color.clone(),
            stroke_width: ds.border_width.unwrap_or(0.0),
            area: false,
            area_fill: None,
            interpolation: LineInterpolation::Linear,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            stack: None,
            bar_geometry: None,
            series_type: SeriesType::Bar,
            point_radius: None,
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        })
        .collect();

    Ok(ChartSpec {
        kind: ChartKind::Matrix { color_lo, color_hi },
        series,
        categories: x_cats,
        x_positions: XPositions::Category,
        y_positions: XPositions::Category,
        x_axis: AxisSpec {
            title: None,
            min: None,
            max: None,
            suggested_min: None,
            suggested_max: None,
            begin_at_zero: false,
            offset: false,
            band_padding: crate::ir::BandPadding::default(),
            grid: AxisGrid {
                display: false,
                ..Default::default()
            },
            border: AxisBorder::default(),
            scale_kind: ScaleKind::Linear,
            time: None,
            ticks: AxisTickOptions::default(),
            top: false,
        },
        y_axis: AxisSpec {
            title: None,
            min: None,
            max: None,
            suggested_min: None,
            suggested_max: None,
            begin_at_zero: false,
            offset: false,
            band_padding: crate::ir::BandPadding::default(),
            grid: AxisGrid {
                display: false,
                ..Default::default()
            },
            border: AxisBorder::default(),
            scale_kind: ScaleKind::Linear,
            time: None,
            ticks: AxisTickOptions::default(),
            top: false,
        },
        legend: legend_pos(&raw.options.plugins.legend),
        legend_options: legend_options(&raw.options.plugins.legend, raw.options.color.as_ref()),
        legend_title: legend_title(&raw.options.plugins.legend),
        title: None,
        chartjs_title: resolve_chartjs_title(raw.options.plugins.title.as_ref(), false, &theme)?,
        chartjs_subtitle: resolve_chartjs_title(
            raw.options.plugins.subtitle.as_ref(),
            true,
            &theme,
        )?,
        width: raw.width.unwrap_or(DEFAULT_CHART_WIDTH),
        height: raw.height.unwrap_or(DEFAULT_CHART_HEIGHT),
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks: false,
        data_labels: false,
        theme,
        decimation: Decimation::default(),
        radial_axis: None,
        radial_scale: None,
        value_axes: None,
        layout_padding: layout_padding(raw.options.layout.as_ref()),
        chartjs_auto_padding: None,
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

fn resolve_sankey_parsing(
    chart: Option<SchemaSankeyParsingSpec>,
    dataset: Option<SchemaSankeyParsingSpec>,
) -> (Option<SchemaSankeyParsing>, bool) {
    let chart = chart.and_then(|parsing| match parsing {
        SchemaSankeyParsingSpec::Keys(keys) => Some(keys),
        SchemaSankeyParsingSpec::Disabled(_) => None,
    });

    match dataset {
        Some(SchemaSankeyParsingSpec::Disabled(_)) => (None, false),
        Some(SchemaSankeyParsingSpec::Keys(dataset)) => (
            Some(SchemaSankeyParsing {
                from: dataset
                    .from
                    .or_else(|| chart.as_ref().and_then(|keys| keys.from.clone())),
                to: dataset
                    .to
                    .or_else(|| chart.as_ref().and_then(|keys| keys.to.clone())),
                flow: dataset
                    .flow
                    .or_else(|| chart.as_ref().and_then(|keys| keys.flow.clone())),
            }),
            true,
        ),
        None => chart.map_or((None, false), |keys| (Some(keys), true)),
    }
}

fn parse_sankey(input: ChartJsInput<'_>) -> Result<ChartSpec, String> {
    use crate::ir::{ChartKind, SankeyColorMode, SankeyLink, SankeyModeX, SankeySize};
    use std::collections::HashMap;

    #[derive(Deserialize)]
    struct W {
        data: D,
        // Accept an explicit `options: null` as the default (schema renders options nullable).
        #[serde(default, deserialize_with = "null_or_default")]
        options: RawSankeyOptions,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        height: Option<f64>,
    }
    #[derive(Deserialize)]
    struct D {
        datasets: Vec<DS>,
    }
    #[derive(Deserialize)]
    struct DS {
        #[serde(default)]
        label: String,
        data: Vec<serde_json::Value>,
        #[serde(rename = "colorFrom", default)]
        color_from: Option<String>,
        #[serde(rename = "colorTo", default)]
        color_to: Option<String>,
        #[serde(rename = "colorMode", default)]
        color_mode: Option<String>,
        #[serde(rename = "hoverColorFrom", default)]
        hover_color_from: Option<String>,
        #[serde(rename = "hoverColorTo", default)]
        hover_color_to: Option<String>,
        #[serde(default)]
        alpha: Option<f64>,
        #[serde(rename = "borderColor", default)]
        border_color: Option<String>,
        #[serde(rename = "borderWidth", default)]
        border_width: Option<f64>,
        #[serde(default)]
        color: Option<String>,
        #[serde(rename = "nodeWidth", default)]
        node_width: Option<f64>,
        #[serde(rename = "nodePadding", default)]
        node_padding: Option<f64>,
        #[serde(rename = "modeX", default)]
        mode_x: Option<String>,
        #[serde(default)]
        size: Option<String>,
        #[serde(default)]
        labels: Option<HashMap<String, String>>,
        #[serde(default)]
        priority: Option<HashMap<String, f64>>,
        #[serde(default)]
        column: Option<HashMap<String, u32>>,
        #[serde(default)]
        parsing: Option<SchemaSankeyParsingSpec>,
    }

    let raw: W = input.deserialize()?;
    if raw.data.datasets.len() != 1 {
        return Err("sankey requires exactly one dataset".to_string());
    }
    let ds = raw.data.datasets.into_iter().next().unwrap();

    // chart-level options.parsing を dataset.parsing がフィールド単位で上書きする。
    // `dataset.parsing: false` は chart-level 設定の継承も止め、標準キーを使う。
    let (parsing, parsing_active) = resolve_sankey_parsing(raw.options.parsing, ds.parsing);
    // parsing の effective key。未指定なら default 名 (from/to/flow) を使う。
    // 指定時は入力 JSON からそのキー名で値を取り出す(chartjs 挙動)。
    // per-link color/colorFrom/colorTo は parsing で remap しない(chartjs 互換)。
    let key_from = parsing
        .as_ref()
        .and_then(|p| p.from.as_deref())
        .unwrap_or("from");
    let key_to = parsing
        .as_ref()
        .and_then(|p| p.to.as_deref())
        .unwrap_or("to");
    let key_flow = parsing
        .as_ref()
        .and_then(|p| p.flow.as_deref())
        .unwrap_or("flow");

    // リンク構築: 各要素を Value としてパースし、parsing で指定された effective key で
    // from/to/flow を拾ってから正規化 Value を組み立てる。parsing 未指定なら key_* は
    // default 名なので、既存 spec に対する挙動は変わらない。
    // per-link 色 precedence:
    //   effective_from = flow.color_from ?? flow.color ?? None  (None なら dataset フォールバック)
    //   effective_to   = flow.color_to   ?? flow.color ?? None  (None なら dataset フォールバック)
    // 不正な色文字列は明示エラー(silent default にしない)。
    let mut links = Vec::with_capacity(ds.data.len());
    for (i, raw_entry) in ds.data.into_iter().enumerate() {
        let obj = raw_entry
            .as_object()
            .ok_or_else(|| format!("sankey data[{i}] must be an object"))?;
        let take_str = |k: &str| -> Result<String, String> {
            let hint = if parsing_active {
                " (mapped via parsing)"
            } else {
                ""
            };
            let v = obj
                .get(k)
                .ok_or_else(|| format!("sankey data[{i}] missing key '{k}'{hint}"))?;
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("sankey data[{i}].{k} must be a string"))
        };
        let take_num = |k: &str| -> Result<f64, String> {
            let hint = if parsing_active {
                " (mapped via parsing)"
            } else {
                ""
            };
            let v = obj
                .get(k)
                .ok_or_else(|| format!("sankey data[{i}] missing key '{k}'{hint}"))?;
            v.as_f64()
                .ok_or_else(|| format!("sankey data[{i}].{k} must be a number"))
        };
        let from = take_str(key_from)?;
        let to = take_str(key_to)?;
        let flow = take_num(key_flow)?;
        if !flow.is_finite() || flow < 0.0 {
            return Err("sankey flow must be a non-negative finite number".to_string());
        }
        // per-link color は常に固定キー ("color"/"colorFrom"/"colorTo") で読む。
        // 値が存在するが文字列でない場合は silent-ignore せず明示エラー(Phase B の
        // typed struct 挙動を維持)。ただし schema 側で Option<ColorString> は nullable
        // なので、明示的な null は "未指定" と等価に扱う。
        // また、parsing で from/to/flow を "color"/"colorFrom"/"colorTo" に再マップした
        // 場合は同一キーがノードIDや flow 値と衝突するため、色としては読まない。
        let take_color = |name: &str| -> Result<Option<String>, String> {
            if name == key_from || name == key_to || name == key_flow {
                return Ok(None);
            }
            match obj.get(name) {
                None => Ok(None),
                Some(v) if v.is_null() => Ok(None),
                Some(v) => match v.as_str() {
                    Some(s) => Ok(Some(s.to_owned())),
                    None => Err(format!("sankey data[{i}].{name} must be a string")),
                },
            }
        };
        let color = take_color("color")?;
        let color_from_str = take_color("colorFrom")?;
        let color_to_str = take_color("colorTo")?;
        let parse_flow_color = |name: &str, s: &str| -> Result<Color, String> {
            parse_color(s)
                .ok_or_else(|| format!("sankey data[{i}].{name} is not a valid color: {s}"))
        };
        let shared = match color.as_deref() {
            Some(s) => Some(parse_flow_color("color", s)?),
            None => None,
        };
        let cf = match color_from_str.as_deref() {
            Some(s) => Some(parse_flow_color("colorFrom", s)?),
            None => shared,
        };
        let ct = match color_to_str.as_deref() {
            Some(s) => Some(parse_flow_color("colorTo", s)?),
            None => shared,
        };
        links.push(SankeyLink {
            from,
            to,
            flow,
            color_from: cf,
            color_to: ct,
        });
    }

    let theme = build_theme(raw.options.theme);
    let red = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 1.0,
    };
    let green = Color {
        r: 0,
        g: 128,
        b: 0,
        a: 1.0,
    };
    let black = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 1.0,
    };

    let color_from = ds
        .color_from
        .as_deref()
        .and_then(parse_color)
        .unwrap_or(red);
    let color_to = ds
        .color_to
        .as_deref()
        .and_then(parse_color)
        .unwrap_or(green);
    // hoverColorFrom / hoverColorTo は静的レンダラでは描画されないため IR に流さないが、
    // 指定時は色値としてパース可能かは検証する(silent ignore を防ぐ)。
    if let Some(s) = ds.hover_color_from.as_deref()
        && parse_color(s).is_none()
    {
        return Err(format!("sankey hoverColorFrom is not a valid color: {s}"));
    }
    if let Some(s) = ds.hover_color_to.as_deref()
        && parse_color(s).is_none()
    {
        return Err(format!("sankey hoverColorTo is not a valid color: {s}"));
    }
    // 未知値(タイポ)は silent default にせず明示エラーにする(schema の enum 制約と一致)。
    let color_mode = match ds.color_mode.as_deref() {
        None | Some("gradient") => SankeyColorMode::Gradient,
        Some("from") => SankeyColorMode::From,
        Some("to") => SankeyColorMode::To,
        Some(other) => return Err(format!("unsupported sankey colorMode: {other}")),
    };
    let alpha = ds.alpha.map(|a| a as f32).unwrap_or(0.5).clamp(0.0, 1.0);
    let border = ds
        .border_color
        .as_deref()
        .and_then(parse_color)
        .unwrap_or(black);
    let border_width = ds.border_width.unwrap_or(1.0);
    let label_color = ds.color.as_deref().and_then(parse_color).unwrap_or(black);
    let node_width = ds.node_width.unwrap_or(10.0);
    let node_padding = ds.node_padding.unwrap_or(10.0);
    // 寸法は [0, MAX_DIMENSION_PX] に収める。負値は <rect width="-5"> 等の不正 SVG を生み、
    // 巨大な有限値(例 nodePadding=1e308)は layout の (max_y/height)*node_padding で ∞ に
    // overflow し py(inf)=0 で図形を潰す。canvas 最大寸法を超える寸法は無意味なので拒否する。
    let max_dim = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    for (name, v) in [
        ("nodeWidth", node_width),
        ("nodePadding", node_padding),
        ("borderWidth", border_width),
    ] {
        if !v.is_finite() || v < 0.0 || v > max_dim {
            return Err(format!(
                "sankey {name} must be within [0, {max_dim}] (got {v})"
            ));
        }
    }
    let mode_x = match ds.mode_x.as_deref() {
        None | Some("edge") => SankeyModeX::Edge,
        Some("even") => SankeyModeX::Even,
        Some(other) => return Err(format!("unsupported sankey modeX: {other}")),
    };
    let size = match ds.size.as_deref() {
        None | Some("max") => SankeySize::Max,
        Some("min") => SankeySize::Min,
        Some(other) => return Err(format!("unsupported sankey size: {other}")),
    };
    let labels = ds.labels.unwrap_or_default();
    let priority = ds.priority.unwrap_or_default();
    let columns: HashMap<String, usize> = ds
        .column
        .unwrap_or_default()
        .into_iter()
        .map(|(k, v)| (k, v as usize))
        .collect();

    let series = vec![Series {
        legend_stroke: None,
        // 他のパーサと同様、dataset の label を Series.name に保持する(inspect/bindings で観測可能)。
        name: ds.label,
        values: vec![],
        points: vec![],
        fill: vec![],
        stroke: vec![],
        stroke_width: 0.0,
        area: false,
        area_fill: None,
        interpolation: LineInterpolation::Linear,
        span_gaps: false,
        step_mode: None,
        line_style: None,
        stack: None,
        bar_geometry: None,
        series_type: SeriesType::Bar,
        point_radius: None,
        point_fill: None,
        trail_widths: None,
        violin_samples: vec![],
        box_points: vec![],
        tree: vec![],
        links,
        value_axis: 0,
        index_scale: 0,
        color_index_offset: 0,
        past_label_values: Vec::new(),
        flex_spans: None,
        arc_border_widths: None,
        data_label: None,
        bar_starts: None,
        financial: None,
    }];

    Ok(ChartSpec {
        kind: ChartKind::Sankey {
            color_from,
            color_to,
            color_mode,
            alpha,
            node_width,
            node_padding,
            mode_x,
            size,
            border,
            border_width,
            label_color,
            labels,
            priority,
            columns,
        },
        series,
        categories: vec![],
        x_positions: XPositions::Category,
        y_positions: XPositions::Category,
        x_axis: zero_axis(),
        y_axis: zero_axis(),
        legend: crate::ir::LegendPos::None,
        legend_options: crate::ir::LegendOptions::default(),
        legend_title: None,
        title: None,
        chartjs_title: resolve_chartjs_title(raw.options.plugins.title.as_ref(), false, &theme)?,
        chartjs_subtitle: resolve_chartjs_title(
            raw.options.plugins.subtitle.as_ref(),
            true,
            &theme,
        )?,
        width: raw.width.unwrap_or(DEFAULT_CHART_WIDTH),
        height: raw.height.unwrap_or(DEFAULT_CHART_HEIGHT),
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks: false,
        data_labels: false,
        theme,
        decimation: Decimation::default(),
        radial_axis: None,
        radial_scale: None,
        value_axes: None,
        layout_padding: None,
        chartjs_auto_padding: None,
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

fn parse_gauge(input: ChartJsInput<'_>, radial: bool) -> Result<ChartSpec, String> {
    use crate::ir::ChartKind;

    #[derive(Deserialize)]
    struct GaugeWrapper {
        data: GaugeRawData,
        #[serde(default)]
        options: serde_json::Value,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        height: Option<f64>,
    }
    #[derive(Deserialize)]
    struct GaugeRawData {
        datasets: Vec<GaugeRawDataset>,
    }
    #[derive(Deserialize)]
    struct GaugeRawDataset {
        #[serde(default)]
        value: Option<f64>,
        #[serde(rename = "minValue", default)]
        min_value: Option<f64>,
        #[serde(default)]
        data: Vec<f64>,
        #[serde(rename = "backgroundColor", default)]
        background_color: Option<ScalarOrArray<String>>,
    }

    let raw: GaugeWrapper = input.deserialize()?;
    // gauge/radialGauge は 1 dataset = 1 ゲージ。余剰 dataset を無言で捨てない(matrix と同様)。
    if raw.data.datasets.len() != 1 {
        return Err("gauge/radialGauge チャートには dataset が 1 つ必要です".to_string());
    }
    let ds = raw.data.datasets.into_iter().next().unwrap();
    let opt = &raw.options;
    let raw_theme: Option<RawTheme> = opt
        .get("theme")
        .and_then(|t| serde_json::from_value(t.clone()).ok());
    let theme = build_theme(raw_theme);
    let plugins = raw_plugins_from_value(opt.get("plugins"))?;

    // 色解決ヘルパ(背景色配列を Color に)。
    let colors: Vec<crate::ir::Color> = ds
        .background_color
        .map(|c| c.into_vec())
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, s)| parse_color(s).unwrap_or_else(|| theme.palette[i % theme.palette.len()]))
        .collect();

    let (kind, values, fill) = if radial {
        // radialGauge: data[0]=値、color[0]=塗り色、domain/track/centerPercentage/...
        // 値は単一。余剰要素を無言で捨てない。
        if ds.data.len() != 1 {
            return Err("radialGauge の datasets[0].data は単一値のみ対応です".to_string());
        }
        let value = ds.data.first().copied().unwrap_or(0.0);
        let domain = opt.get("domain").and_then(|d| d.as_array());
        let min = domain
            .and_then(|a| a.first())
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let max = domain
            .and_then(|a| a.get(1))
            .and_then(|v| v.as_f64())
            .unwrap_or(100.0);
        let track = opt
            .get("trackColor")
            .and_then(|v| v.as_str())
            .and_then(parse_color)
            .unwrap_or(crate::ir::Color {
                r: 204,
                g: 221,
                b: 238,
                a: 1.0,
            });
        let center_pct = opt
            .get("centerPercentage")
            .and_then(|v| v.as_f64())
            .filter(|p| p.is_finite() && *p >= 0.0 && *p < 100.0)
            .unwrap_or(80.0);
        let rounded = opt
            .get("roundedCorners")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let display_text = opt
            .get("centerArea")
            .and_then(|c| c.get("displayText"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        // centerArea.fontSize: 指定時は中央値テキストのサイズを上書き(未指定は内径比で自動)。
        let center_font_size = opt
            .get("centerArea")
            .and_then(|c| c.get("fontSize"))
            .and_then(|v| v.as_f64())
            .filter(|s| s.is_finite() && *s > 0.0);
        let fill = if colors.is_empty() {
            vec![theme.palette[0]]
        } else {
            vec![colors[0]]
        };
        (
            ChartKind::RadialGauge {
                min,
                max,
                track,
                inner_ratio: center_pct / 100.0,
                rounded,
                display_text,
                center_font_size,
            },
            vec![value],
            fill,
        )
    } else {
        // gauge: data=累積閾値、value=針、min=minValue、backgroundColor=ゾーン色。
        let value = ds.value.unwrap_or(0.0);
        let min = ds.min_value.unwrap_or(0.0);
        let needle = opt
            .get("needle")
            .and_then(|n| n.get("color"))
            .and_then(|v| v.as_str())
            .and_then(parse_color)
            .unwrap_or(crate::ir::Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            });
        let vl = opt.get("valueLabel");
        let label = vl
            .and_then(|v| v.get("display"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let label_color = vl
            .and_then(|v| v.get("color"))
            .and_then(|v| v.as_str())
            .and_then(parse_color)
            .unwrap_or(crate::ir::Color {
                r: 255,
                g: 255,
                b: 255,
                a: 1.0,
            });
        let label_bg = vl
            .and_then(|v| v.get("backgroundColor"))
            .and_then(|v| v.as_str())
            .and_then(parse_color)
            .unwrap_or(crate::ir::Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            });
        // ゾーン色: 未指定はパレットをゾーンごとに割り当て、指定があれば fill_at の
        // ブロードキャスト/巡回規則に委ねる(スカラ "#f00" は全ゾーンへブロードキャスト、
        // 配列はゾーンごと、足りなければ巡回)。
        let n = ds.data.len();
        let fill: Vec<crate::ir::Color> = if colors.is_empty() {
            (0..n)
                .map(|i| theme.palette[i % theme.palette.len()])
                .collect()
        } else {
            colors
        };
        (
            ChartKind::Gauge {
                value,
                min,
                needle,
                label,
                label_color,
                label_bg,
            },
            ds.data.clone(),
            fill,
        )
    };

    let series = vec![Series {
        legend_stroke: None,
        name: String::new(),
        values,
        points: vec![],
        fill,
        stroke: vec![],
        stroke_width: 0.0,
        area: false,
        area_fill: None,
        interpolation: LineInterpolation::Linear,
        span_gaps: false,
        step_mode: None,
        line_style: None,
        stack: None,
        bar_geometry: None,
        series_type: SeriesType::Bar,
        point_radius: None,
        point_fill: None,
        trail_widths: None,
        violin_samples: vec![],
        box_points: vec![],
        tree: vec![],
        links: vec![],
        value_axis: 0,
        index_scale: 0,
        color_index_offset: 0,
        past_label_values: Vec::new(),
        flex_spans: None,
        arc_border_widths: None,
        data_label: None,
        bar_starts: None,
        financial: None,
    }];

    Ok(ChartSpec {
        kind,
        series,
        categories: vec![],
        x_positions: XPositions::Category,
        y_positions: XPositions::Category,
        x_axis: zero_axis(),
        y_axis: zero_axis(),
        legend: LegendPos::None,
        legend_options: crate::ir::LegendOptions::default(),
        legend_title: None,
        title: None,
        chartjs_title: resolve_chartjs_title(plugins.title.as_ref(), false, &theme)?,
        chartjs_subtitle: resolve_chartjs_title(plugins.subtitle.as_ref(), true, &theme)?,
        width: raw.width.unwrap_or(DEFAULT_CHART_WIDTH),
        height: raw.height.unwrap_or(DEFAULT_CHART_HEIGHT),
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks: false,
        data_labels: false,
        theme,
        decimation: Decimation::default(),
        radial_axis: None,
        radial_scale: None,
        value_axes: None,
        layout_padding: None,
        chartjs_auto_padding: None,
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

/// gauge 用の最小 AxisSpec(軸を使わないチャート向け)。
fn zero_axis() -> AxisSpec {
    AxisSpec {
        title: None,
        min: None,
        max: None,
        suggested_min: None,
        suggested_max: None,
        begin_at_zero: false,
        offset: false,
        band_padding: crate::ir::BandPadding::default(),
        grid: AxisGrid {
            display: false,
            draw_ticks: false,
            ..Default::default()
        },
        border: AxisBorder {
            display: false,
            ..Default::default()
        },
        scale_kind: ScaleKind::Linear,
        time: None,
        ticks: AxisTickOptions::default(),
        top: false,
    }
}

/// wordCloud 専用パース。labels + datasets[0].data を WordEntry に変換する。
fn parse_wordcloud(input: ChartJsInput<'_>) -> Result<ChartSpec, String> {
    use serde_json::Value;

    #[derive(serde::Deserialize)]
    struct WcWrapper {
        data: WcData,
        #[serde(default)]
        options: Option<WcOptions>,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        height: Option<f64>,
    }
    #[derive(serde::Deserialize)]
    struct WcData {
        labels: Vec<String>,
        datasets: Vec<WcDataset>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct WcDataset {
        #[serde(default)]
        label: Option<Value>,
        data: Vec<f64>,
        #[serde(default)]
        random_rotation_seed: Option<Value>,
        #[serde(default)]
        fit: Option<bool>,
        #[serde(default)]
        auto_grow: Option<WcAutoGrow>,
        #[serde(flatten)]
        word: WcWordOpts,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase")]
    struct WcAutoGrow {
        #[serde(default)]
        max_tries: Option<u32>,
        #[serde(default)]
        scaling_factor: Option<f64>,
    }
    #[derive(serde::Deserialize, Default)]
    struct WcOptions {
        #[serde(default)]
        color: Option<Value>,
        #[serde(default)]
        elements: Option<WcElements>,
        #[serde(default)]
        plugins: Option<Value>,
        #[serde(default)]
        theme: Option<Value>,
    }
    #[derive(serde::Deserialize, Default)]
    struct WcElements {
        #[serde(default)]
        word: Option<WcWordOpts>,
    }
    /// Word options, set on the dataset or, for every word, in `options.elements.word`.
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase")]
    struct WcWordOpts {
        #[serde(default)]
        color: Option<Value>,
        #[serde(default)]
        min_rotation: Option<f64>,
        #[serde(default)]
        max_rotation: Option<f64>,
        #[serde(default)]
        rotation_steps: Option<u32>,
        #[serde(default)]
        padding: Option<f64>,
    }
    /// Word `i`'s value of an option given once or as an array, which repeats.
    fn at(option: &Option<Value>, i: usize) -> Option<&Value> {
        match option.as_ref()? {
            Value::Array(values) if values.is_empty() => None,
            Value::Array(values) => values.get(i % values.len()),
            value => Some(value),
        }
    }

    let raw: WcWrapper = input.deserialize()?;
    if raw.data.datasets.len() != 1 {
        return Err(format!(
            "wordCloud チャートは dataset が 1 つのみサポートされます ({}件指定)",
            raw.data.datasets.len()
        ));
    }
    let ds = &raw.data.datasets[0];
    if ds.data.len() != raw.data.labels.len() {
        return Err(format!(
            "wordCloud: labels ({}) と data ({}) の長さが一致しません",
            raw.data.labels.len(),
            ds.data.len(),
        ));
    }

    let options = raw.options.unwrap_or_default();
    let shared = options
        .elements
        .and_then(|elements| elements.word)
        .unwrap_or_default();
    let raw_theme = options
        .theme
        .and_then(|theme| serde_json::from_value::<RawTheme>(theme).ok());
    let theme = build_theme(raw_theme);
    let mut plugins = raw_plugins_from_value(options.plugins.as_ref())?;
    plugins.legend = options
        .plugins
        .as_ref()
        .and_then(|plugins| plugins.get("legend"))
        .and_then(|legend| match legend {
            // Chart.js turns a plugin off with `false`.
            Value::Bool(display) => serde_json::from_value(serde_json::json!({
                "display": display,
            }))
            .ok(),
            legend => serde_json::from_value(legend.clone()).ok(),
        });

    let root_color = options
        .color
        .as_ref()
        .and_then(Value::as_str)
        .and_then(parse_color);
    let entries: Vec<crate::ir::WordEntry> = raw
        .data
        .labels
        .iter()
        .zip(&ds.data)
        .enumerate()
        .map(|(i, (text, &size))| crate::ir::WordEntry {
            text: text.clone(),
            size,
            color: at(&ds.word.color, i)
                .or_else(|| at(&shared.color, i))
                .and_then(Value::as_str)
                .and_then(parse_color)
                .or(root_color)
                // A palette set in `options.theme` still colors the words in turn.
                .or_else(|| {
                    (theme.is_custom_palette && !theme.palette.is_empty())
                        .then(|| theme.palette[i % theme.palette.len()])
                }),
        })
        .collect();

    let defaults = crate::ir::WordCloudLayout::default();
    let grow = ds.auto_grow.as_ref();
    let layout = crate::ir::WordCloudLayout {
        min_rotation: ds
            .word
            .min_rotation
            .or(shared.min_rotation)
            .unwrap_or(defaults.min_rotation),
        max_rotation: ds
            .word
            .max_rotation
            .or(shared.max_rotation)
            .unwrap_or(defaults.max_rotation),
        rotation_steps: ds
            .word
            .rotation_steps
            .or(shared.rotation_steps)
            .unwrap_or(defaults.rotation_steps),
        padding: ds
            .word
            .padding
            .or(shared.padding)
            .unwrap_or(defaults.padding),
        // Without a seed the plugin takes the chart's id, 0 for the first one on a page.
        seed: match &ds.random_rotation_seed {
            Some(Value::Number(seed)) => seed.as_f64().unwrap_or(defaults.seed),
            Some(Value::String(seed)) => seed
                .chars()
                // `charCodeAt(0)`: the first half of a surrogate pair.
                .map(|char| f64::from(char.encode_utf16(&mut [0; 2])[0]))
                .sum(),
            _ => defaults.seed,
        },
        fit: ds.fit.unwrap_or(defaults.fit),
        max_tries: grow
            .and_then(|grow| grow.max_tries)
            .unwrap_or(defaults.max_tries),
        scaling_factor: grow
            .and_then(|grow| grow.scaling_factor)
            .unwrap_or(defaults.scaling_factor),
    };

    // The legend lists the dataset. Its box has the default text color: the plugin's words
    // have no `backgroundColor`.
    let name = match &ds.label {
        Some(Value::String(label)) => label.clone(),
        Some(Value::Number(label)) => label.to_string(),
        _ => String::new(),
    };
    let series = (!name.is_empty())
        .then(|| Series {
            legend_stroke: None,
            name,
            values: vec![],
            points: vec![],
            fill: vec![theme.text_color],
            stroke: vec![],
            stroke_width: 0.0,
            area: false,
            area_fill: None,
            interpolation: LineInterpolation::Linear,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            stack: None,
            bar_geometry: None,
            series_type: SeriesType::Bar,
            point_radius: None,
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        })
        .into_iter()
        .collect();

    Ok(ChartSpec {
        kind: ChartKind::WordCloud { entries, layout },
        series,
        categories: vec![],
        x_positions: XPositions::Category,
        y_positions: XPositions::Category,
        x_axis: zero_axis(),
        y_axis: zero_axis(),
        legend: legend_pos(&plugins.legend),
        legend_options: legend_options(&plugins.legend, options.color.as_ref()),
        legend_title: legend_title(&plugins.legend),
        title: None,
        chartjs_title: resolve_chartjs_title(plugins.title.as_ref(), false, &theme)?,
        chartjs_subtitle: resolve_chartjs_title(plugins.subtitle.as_ref(), true, &theme)?,
        width: raw.width.unwrap_or(500.0),
        height: raw.height.unwrap_or(300.0),
        size_mode: SizeMode::Canvas,
        view_frame: None,
        view_box: None,
        clip_marks: false,
        data_labels: false,
        theme,
        decimation: Decimation::default(),
        radial_axis: None,
        radial_scale: None,
        value_axes: None,
        layout_padding: None,
        chartjs_auto_padding: None,
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: None,
        index_axes: None,
        chartjs_annotations: Vec::new(),
    })
}

/// Chart.js `options.layout.autoPadding` (default `true`), read as JavaScript truthiness
/// as Chart.js does (`autoPadding ? minPadding : 0`). `hidden_overflow` is the widest
/// overflow of the hidden datasets, which Chart.js counts too.
fn auto_padding(
    layout: Option<&serde_json::Value>,
    hidden_overflow: f64,
) -> Option<crate::ir::ChartJsAutoPadding> {
    use serde_json::Value;
    let on = match layout.and_then(|layout| layout.get("autoPadding")) {
        None => true,
        Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    };
    Some(crate::ir::ChartJsAutoPadding {
        outside: crate::ir::LayoutPadding::default(),
        hidden_overflow,
        enabled: on,
    })
}

/// Chart.js `options.layout.padding` (`toPadding`): a number for every side, or an
/// object whose sides fall back to `x` (left, right) and `y` (top, bottom). A side that is
/// not a number reads as 0, as `+value || 0` does. Sides are bounded so that a padded
/// chart stays within the layout limits.
fn layout_padding(layout: Option<&serde_json::Value>) -> Option<crate::ir::LayoutPadding> {
    use serde_json::Value;
    const LIMIT: f64 = crate::guard::DEFAULT_MAX_DIMENSION_PX;
    let number = |value: Option<&Value>| -> f64 {
        let value = match value {
            Some(Value::Number(number)) => number.as_f64(),
            Some(Value::String(text)) => {
                let text = text.trim();
                if text.is_empty() {
                    Some(0.0)
                } else {
                    text.parse::<f64>().ok()
                }
            }
            Some(Value::Bool(flag)) => Some(f64::from(u8::from(*flag))),
            _ => None,
        };
        value
            .filter(|value| value.is_finite())
            .map_or(0.0, |value| value.clamp(-LIMIT, LIMIT))
    };
    let padding = layout?.get("padding")?;
    let padding = match padding {
        Value::Object(sides) => {
            let side = |name: &str, fallback: &str| {
                number(sides.get(name).or_else(|| sides.get(fallback)))
            };
            crate::ir::LayoutPadding {
                top: side("top", "y"),
                right: side("right", "x"),
                bottom: side("bottom", "y"),
                left: side("left", "x"),
            }
        }
        other => {
            let all = number(Some(other));
            crate::ir::LayoutPadding {
                top: all,
                right: all,
                bottom: all,
                left: all,
            }
        }
    };
    (padding != crate::ir::LayoutPadding::default()).then_some(padding)
}

/// Strict checks for the root `options.color` (a color string), `options.font` (a font
/// object; Chart.js 4 draws no text with it) and `options.layout` (the published schema).
fn check_root_text_options(
    options: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    if options
        .get("color")
        .is_some_and(|color| !color.is_null() && !color.is_string())
    {
        return Err("options.color must be a color string".to_owned());
    }
    if let Some(layout) = options.get("layout").filter(|v| !v.is_null()) {
        serde_json::from_value::<crate::schema::common::LayoutOptions>(layout.clone())
            .map_err(|error| format!("options.layout: {error}"))?;
    }
    if let Some(font) = options.get("font").filter(|v| !v.is_null()) {
        let Some(font) = font.as_object() else {
            return Err("options.font must be an object".to_owned());
        };
        check_object(
            font,
            &["size", "family", "weight", "style", "lineHeight"],
            "options.font",
        )?;
    }
    Ok(())
}

/// title/subtitle のネストした設定も strict モードで検証する。
fn check_title_plugin_keys(
    plugins: &serde_json::Map<String, serde_json::Value>,
    path: &str,
) -> Result<(), String> {
    for name in ["title", "subtitle"] {
        let Some(config) = plugins.get(name).and_then(serde_json::Value::as_object) else {
            continue;
        };
        let plugin_path = format!("{path}.{name}");
        check_object(
            config,
            &[
                "display", "text", "align", "position", "color", "font", "padding", "fullSize",
            ],
            &plugin_path,
        )?;
        if let Some(font) = config.get("font").and_then(serde_json::Value::as_object) {
            check_object(
                font,
                &["size", "family", "weight", "style", "lineHeight"],
                &format!("{plugin_path}.font"),
            )?;
        }
        if let Some(padding) = config.get("padding").and_then(serde_json::Value::as_object) {
            check_object(
                padding,
                &["top", "bottom"],
                &format!("{plugin_path}.padding"),
            )?;
        }
    }
    Ok(())
}

/// Strict checks of the datalabels options of charts that only read `display`: an object
/// whose `display` is a boolean or null.
/// Strict check of a bar / line `parsing` option: a boolean, or the keys that name each
/// datum's coordinates.
fn check_parsing(value: &serde_json::Value, path: &str) -> Result<(), String> {
    match value {
        serde_json::Value::Null | serde_json::Value::Bool(_) => Ok(()),
        serde_json::Value::Object(object) => {
            check_object(object, &["xAxisKey", "yAxisKey"], path)?;
            for (key, value) in object {
                if !(value.is_string() || value.is_null()) {
                    return Err(format!("{path}.{key} must be a string"));
                }
            }
            Ok(())
        }
        _ => Err(format!("{path} must be a boolean or an object")),
    }
}

fn check_display_only_data_labels(value: &serde_json::Value, path: &str) -> Result<(), String> {
    let Some(options) = value.as_object() else {
        return Err(format!("{path}: expected an object"));
    };
    check_object(options, &["display"], path)?;
    match options.get("display") {
        Some(display) if !display.is_boolean() && !display.is_null() => {
            Err(format!("{path}.display: unsupported value {display}"))
        }
        _ => Ok(()),
    }
}

/// Strict checks of chartjs-plugin-datalabels options (chart level or a dataset's object):
/// the static options fulgur draws, each of its documented type.
fn check_data_labels(value: &serde_json::Value, path: &str) -> Result<(), String> {
    use serde_json::Value;
    let Some(options) = value.as_object() else {
        return Err(format!("{path}: expected an object"));
    };
    if let Some(labels) = options.get("labels").filter(|labels| !labels.is_null()) {
        let Some(labels) = labels.as_object() else {
            return Err(format!("{path}.labels: expected an object"));
        };
        for (key, label) in labels {
            // `null` and `false` leave a label out; `true` draws the plain options. A
            // label's own `labels` is merged in but never read, as in the plugin.
            if !matches!(label, Value::Null | Value::Bool(_)) {
                check_data_labels(label, &format!("{path}.labels.{key}"))?;
            }
        }
    }
    let mut keys = DATA_LABEL_OPTION_KEYS.to_vec();
    keys.push("labels");
    check_object(options, &keys, path)?;
    let finite = |value: &Value| value.as_f64().is_some_and(f64::is_finite);
    for (key, value) in options {
        // A null option is an unset option, as the renderer reads it.
        if value.is_null() {
            continue;
        }
        let ok = match key.as_str() {
            "labels" => true,
            "display" => value.is_boolean() || value.as_str() == Some("auto"),
            "clamp" | "clip" => value.is_boolean(),
            "anchor" => matches!(value.as_str(), Some("start" | "center" | "end")),
            "align" => {
                finite(value)
                    || matches!(
                        value.as_str(),
                        Some("center" | "start" | "end" | "top" | "bottom" | "left" | "right")
                    )
            }
            "textAlign" => matches!(
                value.as_str(),
                Some("start" | "center" | "end" | "left" | "right")
            ),
            "offset" | "rotation" => finite(value),
            "borderWidth" | "borderRadius" | "textStrokeWidth" | "textShadowBlur" => {
                finite(value) && value.as_f64() >= Some(0.0)
            }
            "opacity" => finite(value) && (0.0..=1.0).contains(&value.as_f64().unwrap_or(-1.0)),
            "color" | "backgroundColor" | "borderColor" | "textStrokeColor" | "textShadowColor" => {
                value.is_null()
                    || value
                        .as_str()
                        .is_some_and(|text| parse_color(text).is_some())
            }
            "padding" => match value {
                Value::Object(sides) => {
                    check_object(
                        sides,
                        &["top", "right", "bottom", "left"],
                        &format!("{path}.padding"),
                    )?;
                    sides.values().all(|side| side.is_null() || finite(side))
                }
                other => finite(other),
            },
            "font" => {
                let Some(font) = value.as_object() else {
                    return Err(format!("{path}.font: expected an object"));
                };
                check_object(font, &DATA_LABEL_FONT_KEYS, &format!("{path}.font"))?;
                font.iter().all(|(name, value)| {
                    value.is_null()
                        || match name.as_str() {
                            "size" => finite(value) && value.as_f64() > Some(0.0),
                            "family" | "style" => value.is_string(),
                            "weight" => value.is_string() || finite(value),
                            _ => value.is_string() || finite(value),
                        }
                })
            }
            _ => true,
        };
        if !ok {
            return Err(format!("{path}.{key}: unsupported value {value}"));
        }
    }
    Ok(())
}

/// `obj` のキーを `allowed` に照らし、最初の未知キーを `Err(パス)` で返す。
/// Strict checks of the nested `options.scales.r` objects (their keys; types are checked
/// when the scale is parsed).
fn check_radial_axis(ax: &serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let nested: [(&str, &[&str]); 4] = [
        ("angleLines", &["display", "color", "lineWidth"]),
        ("grid", &["display", "color", "lineWidth", "circular"]),
        (
            "pointLabels",
            &[
                "display",
                "color",
                "font",
                "padding",
                "centerPointLabels",
                "backdropColor",
                "backdropPadding",
            ],
        ),
        (
            "ticks",
            &[
                "display",
                "stepSize",
                "maxTicksLimit",
                "count",
                "precision",
                "format",
                "color",
                "font",
                "showLabelBackdrop",
                "backdropColor",
                "backdropPadding",
            ],
        ),
    ];
    for (key, allowed) in nested {
        match ax.get(key) {
            None => {}
            Some(value) if value.is_null() => {}
            Some(value) => {
                let object = value
                    .as_object()
                    .ok_or_else(|| format!("options.scales.r.{key}: expected an object"))?;
                check_object(object, allowed, &format!("options.scales.r.{key}"))?;
                for color in ["color", "backdropColor"] {
                    if let Some(text) = object.get(color).and_then(|v| v.as_str())
                        && parse_color(text).is_none()
                    {
                        return Err(format!(
                            "options.scales.r.{key}.{color}: unsupported color {text:?}"
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn check_object(
    obj: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
    path: &str,
) -> Result<(), String> {
    // Every chart type's root `options` take the canvas sizing keys, typed by
    // `check_canvas_options`.
    let canvas_keys: &[&str] = if path == "options" {
        &["aspectRatio", "maintainAspectRatio", "responsive"]
    } else {
        &[]
    };
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) && !canvas_keys.contains(&key.as_str()) {
            let full = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            return Err(format!("未知のキー: {full}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_inflate_amount_auto_follows_the_ruler_ratio() {
        use crate::schema::chartjs::BarThicknessMode;
        let flex = SchemaBarThickness::Mode(BarThicknessMode::Flex);
        let pixels = |value| SchemaBarThickness::Pixels(value);
        assert_eq!(chartjs_bar_inflate_amount(None, None, None), 0.0);
        assert_eq!(
            chartjs_bar_inflate_amount(Some(&pixels(12.0)), None, None),
            0.33
        );
        // `barThickness: 0` is falsy: the percentages decide.
        assert_eq!(
            chartjs_bar_inflate_amount(Some(&pixels(0.0)), None, None),
            0.0
        );
        // `"flex"` is truthy, so `_getRuler` sets `ratio: 1` whatever the percentages.
        assert_eq!(
            chartjs_bar_inflate_amount(Some(&flex), None, Some(0.5)),
            0.33
        );
        assert_eq!(chartjs_bar_inflate_amount(None, Some(1.0), Some(1.0)), 0.33);
        assert_eq!(chartjs_bar_inflate_amount(None, Some(1.0), Some(0.9)), 0.0);
    }

    #[test]
    fn stack_group_ids_use_chart_type_defaults_and_are_allowed_in_strict_mode() {
        use crate::layout::common::{BarSlotMode, stack_group_indices, stack_placement_indices};
        let bar = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1]},{"data":[2],"stack":"bar"},{"data":[3],"stack":"fruit"}
            ]}}"#,
            true,
        )
        .expect("strict bar stack parse");
        assert_eq!(bar.series[0].stack, None);
        assert_eq!(bar.series[1].stack.as_deref(), Some("bar"));
        assert_eq!(bar.series[2].stack.as_deref(), Some("fruit"));
        // With the value scale's `stacked` unset only datasets naming a stack id stack
        // (`isStacked`), so the unnamed one sums alone.
        assert_eq!(stack_group_indices(&bar), (vec![0, 1, 2], 3));
        assert!(matches!(
            bar.kind,
            crate::ir::ChartKind::Bar {
                value_stacked: true,
                implicit_value_stacks: true,
                ..
            }
        ));
        let explicit = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1]},{"data":[2],"stack":"bar"},{"data":[3],"stack":"fruit"}
            ]},"options":{"scales":{"y":{"stacked":true}}}}"#,
            true,
        )
        .expect("strict stacked bar parse");
        // A stacked value scale sums by `stack || type`; placement keeps the raw id apart.
        assert_eq!(stack_group_indices(&explicit), (vec![0, 0, 1], 2));
        assert_eq!(
            stack_placement_indices(&bar.series, BarSlotMode::AllIds),
            (vec![0, 1, 2], 3)
        );
        // With the index scale's `stacked` unset only the explicit ids may share a slot.
        assert!(matches!(
            bar.kind,
            crate::ir::ChartKind::Bar {
                placement_stacked: false,
                group_explicit_stacks: true,
                ..
            }
        ));

        let line = parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[
              {"data":[1]},{"data":[2],"stack":"line"}
            ]}}"#,
            true,
        )
        .expect("strict line stack parse");
        // `y.stacked` is unset, so only the dataset naming a stack stacks (Chart.js
        // `isStacked`); the other stands alone in a group of its own.
        assert_eq!(stack_group_indices(&line), (vec![0, 1], 2));
    }

    #[test]
    fn parse_boxplot_basic() {
        let json = r#"{
            "type": "boxplot",
            "data": {
                "labels": ["Mon", "Tue"],
                "datasets": [{
                    "label": "Values",
                    "data": [
                        [10, 25, 50, 75, 90],
                        [5, 20, 45, 70, 95]
                    ]
                }]
            }
        }"#;
        let spec = parse(json, false).expect("parse error");
        assert!(matches!(spec.kind, crate::ir::ChartKind::BoxPlot));
        assert_eq!(spec.series.len(), 1);
        let bp = &spec.series[0].box_points;
        assert_eq!(bp.len(), 2);
        assert_eq!(bp[0].min, 10.0);
        assert_eq!(bp[0].q1, 25.0);
        assert_eq!(bp[0].median, 50.0);
        assert_eq!(bp[0].q3, 75.0);
        assert_eq!(bp[0].max, 90.0);
        assert_eq!(bp[1].min, 5.0);
        assert_eq!(bp[1].median, 45.0);
    }

    /// chartjs-chart-boxplot reads every array as samples (any length, in any order) and
    /// copies it into a Float64Array, which turns null into 0.
    #[test]
    fn parse_boxplot_rows_are_samples() {
        let json = r#"{"type":"boxplot","data":{"labels":["A","B"],
            "datasets":[{"data":[[9,1,5],[5,null,1,3]]}]}}"#;
        let spec = parse(json, true).expect("parse error");
        let bp = &spec.series[0].box_points;
        assert_eq!((bp[0].min, bp[0].median, bp[0].max), (1.0, 5.0, 9.0));
        assert_eq!((bp[0].q1, bp[0].q3, bp[0].mean), (3.0, 7.0, 5.0));
        assert_eq!((bp[1].min, bp[1].median, bp[1].max), (0.0, 2.0, 5.0));
        assert_eq!(bp[1].sample_slots, 4);
    }

    #[test]
    fn parse_boxplot_rejects_flat_nums() {
        let json = r#"{
            "type": "boxplot",
            "data": {
                "labels": ["A"],
                "datasets": [{"data": [10, 25, 50, 75, 90]}]
            }
        }"#;
        assert!(
            parse(json, false).is_err(),
            "boxplot with flat numbers should fail"
        );
    }

    #[test]
    fn parse_violin_accepts_nested_samples() {
        let json = r#"{"type":"violin","data":{"labels":["A"],"datasets":[{"data":[[1,2,3]]}]}}"#;
        let spec = parse(json, false).expect("nested violin samples should parse");
        assert!(matches!(
            spec.kind,
            crate::ir::ChartKind::Violin { horizontal: false }
        ));
        assert_eq!(
            spec.series[0].violin_samples,
            vec![vec![Some(1.0), Some(2.0), Some(3.0)]]
        );
    }

    #[test]
    fn parse_horizontal_violin_accepts_inner_null_samples() {
        let json = r#"{"type":"horizontalViolin","data":{"labels":["A"],"datasets":[{"data":[[1,null,3]]}]}}"#;
        let spec = parse(json, false).expect("horizontal violin samples should parse");
        assert!(matches!(
            spec.kind,
            crate::ir::ChartKind::Violin { horizontal: true }
        ));
        assert_eq!(
            spec.series[0].violin_samples,
            vec![vec![Some(1.0), None, Some(3.0)]]
        );
    }

    #[test]
    fn parse_violin_accepts_null_and_empty_groups() {
        let json = r#"{"type":"violin","data":{"labels":["A","B","C"],"datasets":[{"data":[null,[],[null,null]]}]}}"#;
        let spec = parse(json, false).expect("empty violin groups should parse");
        assert_eq!(
            spec.series[0].violin_samples,
            vec![vec![], vec![], vec![None, None]]
        );
    }

    #[test]
    fn parse_violin_rejects_non_null_flat_numbers() {
        let json = r#"{"type":"violin","data":{"labels":["A"],"datasets":[{"data":[1,2]}]}}"#;
        let error = parse(json, false).unwrap_err();
        assert!(error.contains("データ形状"), "unexpected error: {error}");
    }

    #[test]
    fn parse_violin_rejects_non_numeric_samples() {
        let json = r#"{"type":"violin","data":{"labels":["A"],"datasets":[{"data":[[1,"bad"]]}]}}"#;
        let error = parse(json, false).unwrap_err();
        assert!(
            !error.contains("未対応の type"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn chartjs_violin_schema_round_trips_exact_type_names() {
        for name in ["violin", "horizontalViolin"] {
            let json = format!(
                r#"{{"type":"{name}","data":{{"labels":["A"],"datasets":[{{"data":[[1,null,3]]}}]}}}}"#
            );
            let schema: crate::schema::ChartJsSpec = serde_json::from_str(&json).unwrap();
            let round_trip = serde_json::to_value(schema).unwrap();
            assert_eq!(round_trip["type"], name);
            assert_eq!(
                round_trip["data"]["datasets"][0]["data"][0][1],
                serde_json::Value::Null
            );
        }
    }

    #[test]
    fn auto_fill_gets_half_alpha() {
        // backgroundColor 未指定のバーチャートで fill が alpha=0.5 になること。
        let json = r#"{
            "type": "bar",
            "data": {
                "labels": ["A", "B"],
                "datasets": [{"label": "S1", "data": [1, 2]}]
            }
        }"#;
        let spec = parse(json, false).expect("parse error");
        let fill_alpha = spec.series[0].fill[0].a;
        assert!(
            (fill_alpha - 0.5).abs() < 1e-6,
            "fill alpha は 0.5 であるべき、実際は {}",
            fill_alpha
        );
    }

    #[test]
    fn auto_stroke_gets_full_alpha() {
        // borderColor 未指定のバーチャートで stroke が alpha=1.0 になること。
        let json = r#"{
            "type": "bar",
            "data": {
                "labels": ["A", "B"],
                "datasets": [{"label": "S1", "data": [1, 2]}]
            }
        }"#;
        let spec = parse(json, false).expect("parse error");
        let stroke_alpha = spec.series[0].stroke[0].a;
        assert!(
            (stroke_alpha - 1.0).abs() < 1e-6,
            "stroke alpha は 1.0 であるべき、実際は {}",
            stroke_alpha
        );
    }

    #[test]
    fn pie_auto_fill_gets_full_alpha() {
        // pie チャートは chart.js v4 の colorizeDoughnutDataset が BORDER_COLORS を使うため alpha=1.0。
        let json =
            r#"{"type": "pie", "data": {"labels": ["A", "B"], "datasets": [{"data": [1, 2]}]}}"#;
        let spec = parse(json, false).expect("parse error");
        let fill_alpha = spec.series[0].fill[0].a;
        assert!(
            (fill_alpha - 1.0).abs() < 1e-6,
            "pie の fill alpha は 1.0 であるべき、実際は {}",
            fill_alpha
        );
    }

    #[test]
    fn pie_cutout_accepts_pixels_and_percentage() {
        let pixels = parse(
            r#"{"type":"doughnut","data":{"datasets":[{"data":[1,1]}]},"options":{"cutout":40}}"#,
            false,
        )
        .unwrap();
        let percent = parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1,1]}]},"options":{"cutout":"25%"}}"#,
            false,
        )
        .unwrap();
        assert!(matches!(
            pixels.kind,
            ChartKind::Pie {
                cutout: PieCutout::Pixels(40.0),
                ..
            }
        ));
        assert!(matches!(
            percent.kind,
            ChartKind::Pie {
                cutout: PieCutout::Percent(25.0),
                ..
            }
        ));
    }

    #[test]
    fn pie_cutout_rejects_invalid_percent_strings() {
        let error = parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1,1]}]},"options":{"cutout":"half"}}"#,
            false,
        )
        .unwrap_err();
        assert!(
            error.contains("options.cutout"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn pie_cutout_and_offsets_reject_wrong_json_types() {
        for json in [
            r#"{"type":"pie","data":{"datasets":[{"data":[1]}]},"options":{"cutout":true}}"#,
            r#"{"type":"pie","data":{"datasets":[{"data":[1],"offset":"7"}]}}"#,
        ] {
            assert!(parse(json, false).is_err(), "should reject {json}");
        }
    }

    #[test]
    fn pie_dataset_arc_options_parse_in_strict_mode() {
        let spec = parse(
            r#"{"type":"pie","data":{"datasets":[
              {"data":[1,2,3],"spacing":2,"offset":5,"borderRadius":4},
              {"data":[3,2,1],"spacing":3,"offset":[1,2],"borderRadius":[1,{"outerStart":2,"outerEnd":3,"innerStart":4,"innerEnd":5}]},
              {"data":[1]}
            ]}}"#,
            true,
        )
        .unwrap();
        assert!(matches!(&spec.kind, ChartKind::Pie { .. }));
        if let ChartKind::Pie {
            dataset_options, ..
        } = spec.kind
        {
            assert_eq!(dataset_options.len(), 3);
            assert_eq!(dataset_options[0].spacing, 2.0);
            assert_eq!(dataset_options[0].offset_at(2), 5.0);
            assert!(matches!(
                dataset_options[0].border_radius_at(0),
                ArcBorderRadius::Uniform(4.0)
            ));
            assert_eq!(dataset_options[1].spacing, 3.0);
            assert_eq!(dataset_options[1].offset_at(0), 1.0);
            assert_eq!(dataset_options[1].offset_at(1), 2.0);
            assert_eq!(dataset_options[1].offset_at(2), 1.0);
            assert!(matches!(
                dataset_options[1].border_radius_at(0),
                ArcBorderRadius::Uniform(1.0)
            ));
            assert_eq!(
                dataset_options[1].border_radius_at(1),
                ArcBorderRadius::Corners {
                    outer_start: 2.0,
                    outer_end: 3.0,
                    inner_start: 4.0,
                    inner_end: 5.0,
                }
            );
            assert_eq!(dataset_options[2].spacing, 0.0);
            assert_eq!(dataset_options[2].offset_at(1), 0.0);
            assert_eq!(
                dataset_options[2].border_radius_at(1),
                ArcBorderRadius::Uniform(0.0)
            );
        }
    }

    #[test]
    fn pie_without_dataset_arc_options_keeps_implicit_defaults() {
        let spec = parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1,2,3]}]}}"#,
            false,
        )
        .unwrap();
        assert!(matches!(
            spec.kind,
            ChartKind::Pie {
                dataset_options,
                ..
            } if dataset_options.is_empty()
        ));
    }

    #[test]
    fn non_pie_arc_options_are_not_validated() {
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1],"spacing":{"bad":1},"offset":{"bad":1},"borderRadius":{"outerStart":"bad"}}]},"options":{"cutout":{"bad":1}}}"#,
            false,
        );
        assert!(spec.is_ok(), "non-pie options should be ignored: {spec:?}");
    }

    #[test]
    fn pie_dataset_arc_options_report_dataset_path_on_invalid_values() {
        let json = r#"{"type":"pie","data":{"datasets":[{"data":[1],"borderRadius":{"outerStart":"bad"}}]}}"#;
        let error = parse(json, false).unwrap_err();
        assert!(
            error.contains("data.datasets[0]"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn bubble_no_border_color_stroke_is_global_default() {
        // chart.js v4: backgroundColor 指定・borderColor 未指定の bubble は
        // Colors プラグインをスキップし、グローバルデフォルト rgba(0,0,0,0.1) になる。
        let json = r##"{
            "type": "bubble",
            "data": {
                "datasets": [{"backgroundColor": "#9966ff", "data": [{"x":1,"y":2,"r":5}]}]
            }
        }"##;
        let spec = parse(json, false).expect("parse error");
        let stroke = spec.series[0].stroke[0];
        assert_eq!(stroke.r, 0, "stroke.r must be 0 (black)");
        assert_eq!(stroke.g, 0, "stroke.g must be 0 (black)");
        assert_eq!(stroke.b, 0, "stroke.b must be 0 (black)");
        assert!(
            (stroke.a - 0.1).abs() < 1e-6,
            "stroke alpha must be 0.1 (global default), got {}",
            stroke.a
        );
    }

    #[test]
    fn scatter_no_border_color_stroke_is_global_default() {
        // chart.js v4: backgroundColor 指定・borderColor 未指定の scatter も同様。
        let json = r##"{
            "type": "scatter",
            "data": {
                "datasets": [{"backgroundColor": "#36a2eb", "data": [{"x":1,"y":2}]}]
            }
        }"##;
        let spec = parse(json, false).expect("parse error");
        let stroke = spec.series[0].stroke[0];
        assert_eq!(stroke.r, 0, "stroke.r must be 0 (black)");
        assert_eq!(stroke.g, 0, "stroke.g must be 0 (black)");
        assert_eq!(stroke.b, 0, "stroke.b must be 0 (black)");
        assert!(
            (stroke.a - 0.1).abs() < 1e-6,
            "stroke alpha must be 0.1 (global default), got {}",
            stroke.a
        );
    }

    #[test]
    fn scatter_no_colors_stroke_derives_from_auto_fill() {
        // backgroundColor も borderColor も未指定の scatter では
        // stroke が fill と同 RGB (= palette色)、alpha=1.0 になる。
        let json = r#"{
            "type": "scatter",
            "data": {
                "datasets": [{"data": [{"x":1,"y":2}]}]
            }
        }"#;
        let spec = parse(json, false).expect("parse error");
        let fill = spec.series[0].fill[0];
        let stroke = spec.series[0].stroke[0];
        // stroke RGB は fill (パレット由来) と一致する
        assert_eq!(
            stroke.r, fill.r,
            "stroke.r must match fill.r (palette color)"
        );
        assert_eq!(
            stroke.g, fill.g,
            "stroke.g must match fill.g (palette color)"
        );
        assert_eq!(
            stroke.b, fill.b,
            "stroke.b must match fill.b (palette color)"
        );
        // stroke alpha は 1.0
        assert!(
            (stroke.a - 1.0).abs() < 1e-6,
            "stroke alpha must be 1.0, got {}",
            stroke.a
        );
        // fill alpha は 0.5 (scatter は半透明)
        assert!(
            (fill.a - 0.5).abs() < 1e-6,
            "fill alpha must be 0.5, got {}",
            fill.a
        );
    }

    #[test]
    fn scatter_explicit_border_color_is_respected() {
        // borderColor を明示した場合はその色が使われる。
        let json = r##"{
            "type": "scatter",
            "data": {
                "datasets": [{"backgroundColor": "#ff0000", "borderColor": "#0000ff", "data": [{"x":1,"y":2}]}]
            }
        }"##;
        let spec = parse(json, false).expect("parse error");
        let stroke = spec.series[0].stroke[0];
        assert_eq!(stroke.r, 0);
        assert_eq!(stroke.g, 0);
        assert_eq!(stroke.b, 255);
    }

    #[test]
    fn sparkline_parses_to_sparkline_kind() {
        let json = r#"{"type":"sparkline","data":{"datasets":[{"data":[1,2,3]}]}}"#;
        let spec = parse(json, false).unwrap();
        assert!(matches!(spec.kind, crate::ir::ChartKind::Sparkline));
    }

    #[test]
    fn tension_keeps_chartjs_values_and_bounds_absurd_ones() {
        let spec = parse(
            r#"{"type":"sparkline","data":{"datasets":[{"data":[1,2,3],"tension":1e308}]}}"#,
            false,
        )
        .unwrap();
        assert_eq!(
            spec.series[0].interpolation,
            LineInterpolation::CatmullRom {
                tension: MAX_TENSION
            }
        );

        // Chart.js curves with any truthy tension, negative ones too.
        let spec = parse(
            r#"{"type":"sparkline","data":{"datasets":[{"data":[1,2,3],"tension":-2}]}}"#,
            false,
        )
        .unwrap();
        assert_eq!(
            spec.series[0].interpolation,
            LineInterpolation::CatmullRom { tension: -2.0 }
        );
        let spec = parse(
            r#"{"type":"sparkline","data":{"datasets":[{"data":[1,2,3],"tension":1.5}]}}"#,
            false,
        )
        .unwrap();
        assert_eq!(
            spec.series[0].interpolation,
            LineInterpolation::CatmullRom { tension: 1.5 }
        );
    }

    #[test]
    fn cubic_interpolation_mode_monotone_overrides_tension() {
        let spec = parse(
            r#"{"type":"line","data":{"datasets":[{"data":[1,2,3],"tension":0.8,"cubicInterpolationMode":"monotone"},{"data":[1,2,3],"tension":0.4,"cubicInterpolationMode":"default"}]}}"#,
            false,
        )
        .unwrap();

        assert_eq!(
            spec.series[0].interpolation,
            LineInterpolation::ChartjsMonotone
        );
        assert_eq!(
            spec.series[1].interpolation,
            LineInterpolation::CatmullRom { tension: 0.4 }
        );
    }

    #[test]
    fn cubic_interpolation_mode_rejects_unknown_values() {
        let error = parse(
            r#"{"type":"line","data":{"datasets":[{"data":[1,2,3],"cubicInterpolationMode":"smooth"}]}}"#,
            false,
        )
        .unwrap_err();

        assert!(error.contains("cubicInterpolationMode"));
    }

    #[test]
    fn cubic_interpolation_mode_rejects_explicit_null() {
        let json = r#"{"type":"line","data":{"datasets":[{"data":[1,2,3],"cubicInterpolationMode":null}]}}"#;
        for strict in [false, true] {
            let error = parse(json, strict).unwrap_err();
            assert!(error.contains("cubicInterpolationMode"));
        }
    }

    #[test]
    fn mixed_line_dataset_accepts_monotone_cubic_mode() {
        let spec = parse(
            r#"{"type":"line","data":{"datasets":[{"data":[0,2,7],"tension":0.8,"cubicInterpolationMode":"monotone"},{"type":"bar","data":[1,2,3]}]}}"#,
            false,
        )
        .unwrap();

        assert!(matches!(spec.kind, ChartKind::Mixed { .. }));
        assert_eq!(
            spec.series[0].interpolation,
            LineInterpolation::ChartjsMonotone
        );
    }

    #[test]
    fn strict_bar_parser_accepts_cubic_mode_for_line_overrides() {
        parse(
            r#"{"type":"bar","data":{"datasets":[{"type":"line","data":[0,2,7],"tension":0.8,"cubicInterpolationMode":"monotone"},{"data":[1,2,3]}]}}"#,
            true,
        )
        .unwrap();
    }

    #[test]
    fn strict_bar_parser_rejects_unknown_cubic_mode_even_for_bar_series() {
        let error = parse(
            r#"{"type":"bar","data":{"datasets":[{"data":[1,2,3],"cubicInterpolationMode":"smooth"}]}}"#,
            true,
        )
        .unwrap_err();

        assert!(error.contains("cubicInterpolationMode"));
    }

    #[test]
    fn cubic_interpolation_mode_rejects_explicit_null_for_bar_series() {
        let json = r#"{"type":"bar","data":{"datasets":[{"data":[1,2,3],"cubicInterpolationMode":null}]}}"#;
        for strict in [false, true] {
            let error = parse(json, strict).unwrap_err();
            assert!(error.contains("cubicInterpolationMode"));
        }
    }

    #[test]
    fn strict_line_parser_accepts_cubic_interpolation_mode() {
        parse(
            r#"{"type":"line","data":{"datasets":[{"data":[1,2,3],"cubicInterpolationMode":"monotone"}]}}"#,
            true,
        )
        .unwrap();
    }

    #[test]
    fn normalize_tension_edge_cases() {
        assert_eq!(normalize_tension(0.5), 0.5);
        assert_eq!(normalize_tension(0.0), 0.0);
        // Chart.js curves with negative and above-one tensions too.
        assert_eq!(normalize_tension(-0.5), -0.5);
        assert_eq!(normalize_tension(1.5), 1.5);
        assert_eq!(normalize_tension(1e308), MAX_TENSION);
        assert_eq!(normalize_tension(f64::NAN), 0.0);
        assert_eq!(normalize_tension(f64::INFINITY), 0.0);
        assert_eq!(normalize_tension(f64::NEG_INFINITY), 0.0);
    }

    #[test]
    fn parse_outlabeled_pie_kind() {
        let json = r#"{"type":"outlabeledPie","data":{"labels":["A","B","C"],"datasets":[{"data":[10,20,30]}]}}"#;
        let spec = parse(json, false).expect("parse error");
        assert!(matches!(
            spec.kind,
            crate::ir::ChartKind::OutlabeledPie { donut_ratio, .. } if (donut_ratio - 0.0).abs() < 1e-9
        ));
    }

    #[test]
    fn parse_outlabeled_doughnut_kind() {
        let json = r#"{"type":"outlabeledDoughnut","data":{"labels":["A","B"],"datasets":[{"data":[40,60]}]}}"#;
        let spec = parse(json, false).expect("parse error");
        assert!(matches!(
            spec.kind,
            crate::ir::ChartKind::OutlabeledPie { donut_ratio, .. } if (donut_ratio - 0.5).abs() < 1e-9
        ));
    }

    #[test]
    fn parse_outlabeled_pie_outlabels_plugin() {
        let json = r#"{
            "type": "outlabeledPie",
            "data": {"labels": ["X"], "datasets": [{"data": [100]}]},
            "options": {"plugins": {"outlabels": {"stretch": 60.0, "color": "black"}}}
        }"#;
        let spec = parse(json, false).expect("parse error");
        if let crate::ir::ChartKind::OutlabeledPie { outlabel, .. } = &spec.kind {
            assert!((outlabel.stretch - 60.0).abs() < 1e-9, "stretch mismatch");
            assert_eq!(outlabel.color.r, 0, "color should be black");
        } else {
            panic!("wrong kind");
        }
    }

    #[test]
    fn outlabeled_pie_fill_alpha_is_one() {
        // outlabeledPie も pie 同様に fill alpha = 1.0 であるべき。
        let json =
            r#"{"type":"outlabeledPie","data":{"labels":["A","B"],"datasets":[{"data":[1,2]}]}}"#;
        let spec = parse(json, false).expect("parse error");
        assert!(
            (spec.series[0].fill[0].a - 1.0).abs() < 1e-6,
            "fill alpha must be 1.0"
        );
    }

    #[test]
    fn parse_outlabeled_pie_strict_with_outlabels_plugin() {
        // strict モードで outlabels プラグインが正しく受け付けられること。
        let json = r#"{
            "type": "outlabeledPie",
            "data": {"labels": ["A", "B"], "datasets": [{"data": [60, 40]}]},
            "options": {"plugins": {"outlabels": {"stretch": 50.0, "text": "%l: %p%"}}}
        }"#;
        let result = parse(json, true);
        assert!(
            result.is_ok(),
            "strict mode should accept outlabels plugin: {:?}",
            result
        );
    }

    #[test]
    fn strict_allows_border_on_scales() {
        // schema は options.scales.<axis>.border を typed で受理するので、
        // strict モードでも allow-list に "border" が含まれていなければならない。
        // schema/strict 契約の分岐(schema 通過→strict 拒否)を防ぐ回帰テスト。
        let json = r#"{
            "type": "bar",
            "data": {"labels":["a"],"datasets":[{"data":[1]}]},
            "options": {"scales":{"x":{"border":{"width":2}}}}
        }"#;
        let result = parse(json, true);
        assert!(
            result.is_ok(),
            "strict モードで options.scales.x.border を許可すべき: {:?}",
            result
        );
    }

    #[test]
    fn parse_treemap_numeric_tree() {
        let json = r#"{
            "type": "treemap",
            "data": { "datasets": [{ "tree": [6, 4, 3, 2, 1] }] }
        }"#;
        let spec = parse(json, false).expect("parse error");
        assert!(matches!(spec.kind, crate::ir::ChartKind::Treemap(_)));
        assert_eq!(spec.series.len(), 1);
        let t = &spec.series[0].tree;
        assert_eq!(t.len(), 5);
        assert_eq!(t[0].value, 6.0);
        assert!(t[0].children.is_empty());
    }

    #[test]
    fn parse_treemap_grouped_sums_and_preserves_order() {
        let json = r#"{
            "type": "treemap",
            "data": { "datasets": [{
                "key": "value",
                "groups": ["cat", "sub"],
                "tree": [
                    {"cat": "B", "sub": "x", "value": 2},
                    {"cat": "A", "sub": "p", "value": 5},
                    {"cat": "A", "sub": "p", "value": 1},
                    {"cat": "A", "sub": "q", "value": 4},
                    {"cat": "B", "sub": "x", "value": 3}
                ]
            }] }
        }"#;
        let spec = parse(json, false).expect("parse error");
        let t = &spec.series[0].tree;
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].label, "B");
        assert_eq!(t[1].label, "A");
        assert_eq!(t[0].value, 5.0);
        assert_eq!(t[0].children.len(), 1);
        assert_eq!(t[0].children[0].label, "x");
        assert_eq!(t[0].children[0].value, 5.0);
        assert!(t[0].children[0].children.is_empty());
        assert_eq!(t[1].value, 10.0);
        assert_eq!(t[1].children.len(), 2);
        assert_eq!(t[1].children[0].label, "p");
        assert_eq!(t[1].children[0].value, 6.0);
        assert_eq!(t[1].children[1].label, "q");
        assert_eq!(t[1].children[1].value, 4.0);
    }

    #[test]
    fn treemap_rejects_excessive_group_depth() {
        let groups: String = (0..60)
            .map(|i| format!("\"g{i}\""))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(
            r#"{{"type":"treemap","data":{{"datasets":[{{"key":"v","groups":[{groups}],"tree":[{{"v":1}}]}}]}}}}"#
        );
        assert!(parse(&json, false).is_err());
    }

    #[test]
    fn treemap_strict_rejects_unknown_dataset_key() {
        let json = r#"{
            "type": "treemap",
            "data": { "datasets": [{ "tree": [1,2], "bogus": true }] }
        }"#;
        assert!(parse(json, true).is_err());
    }

    #[test]
    fn treemap_strict_accepts_known_keys() {
        let json = r#"{
            "type": "treemap",
            "data": { "datasets": [{ "key": "v", "groups": ["g"],
                "tree": [{"g": "a", "v": 1}] }] }
        }"#;
        assert!(parse(json, true).is_ok());
    }

    #[test]
    fn treemap_rejects_too_many_nodes() {
        let nums: String = (0..10_001).map(|_| "1").collect::<Vec<_>>().join(",");
        let json = format!(r#"{{"type":"treemap","data":{{"datasets":[{{"tree":[{nums}]}}]}}}}"#);
        assert!(parse(&json, false).is_err());
    }

    #[test]
    fn parse_line_null_becomes_nan_in_series() {
        let json = r#"{"type":"line","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, null, 3]}]}}"#;
        let spec = parse(json, false).unwrap();
        assert_eq!(spec.series[0].values.len(), 3);
        assert_eq!(spec.series[0].values[0], 1.0);
        assert!(spec.series[0].values[1].is_nan());
        assert_eq!(spec.series[0].values[2], 3.0);
    }

    #[test]
    fn parse_line_maps_span_gaps_and_every_stepped_value() {
        let cases = [
            (true, "false", None),
            (false, "true", Some(crate::ir::StepMode::Before)),
            (false, r#""before""#, Some(crate::ir::StepMode::Before)),
            (false, r#""after""#, Some(crate::ir::StepMode::After)),
            (false, r#""middle""#, Some(crate::ir::StepMode::Middle)),
        ];

        for (span_gaps, stepped, step_mode) in cases {
            let json = format!(
                r#"{{"type":"line","data":{{"datasets":[{{"data":[1,null,3],"spanGaps":{span_gaps},"stepped":{stepped}}}]}}}}"#
            );
            let spec = parse(&json, false).unwrap();
            assert_eq!(spec.series[0].span_gaps, span_gaps);
            assert_eq!(spec.series[0].step_mode, step_mode);
        }

        let default = parse(
            r#"{"type":"line","data":{"datasets":[{"data":[1,null,3]}]}}"#,
            false,
        )
        .unwrap();
        assert!(!default.series[0].span_gaps);
    }

    #[test]
    fn strict_line_parser_and_public_schema_match_for_span_gaps_and_stepped() {
        for (key, value) in [
            ("spanGaps", "true"),
            ("spanGaps", "false"),
            ("spanGaps", "null"),
            ("stepped", "false"),
            ("stepped", "true"),
            ("stepped", r#""before""#),
            ("stepped", r#""after""#),
            ("stepped", r#""middle""#),
            ("stepped", "null"),
        ] {
            let json = format!(
                r#"{{"type":"line","data":{{"datasets":[{{"data":[1,2],"{key}":{value}}}]}}}}"#
            );
            assert!(
                serde_json::from_str::<crate::schema::chartjs::ChartJsSpec>(&json).is_ok(),
                "public schema rejected {key}: {value}"
            );
            assert!(
                parse(&json, true).is_ok(),
                "strict parser rejected {key}: {value}"
            );
        }

        let invalid = r#"{"type":"line","data":{"datasets":[{"data":[1,2],"stepped":"left"}]}}"#;
        assert!(serde_json::from_str::<crate::schema::chartjs::ChartJsSpec>(invalid).is_err());
        assert!(parse(invalid, false).is_err());
        assert!(parse(invalid, true).is_err());
    }

    #[test]
    fn bar_dataset_geometry_options_parse_per_dataset_in_strict_mode() {
        let json = r#"{
            "type":"bar",
            "data":{"labels":["A"],"datasets":[{
                "data":[1],"categoryPercentage":0.6,"barPercentage":0.5,
                "barThickness":"flex","maxBarThickness":18,"minBarLength":3
            }]}
        }"#;
        assert!(
            serde_json::from_str::<crate::schema::chartjs::ChartJsSpec>(json).is_ok(),
            "the public schema should expose bar geometry on datasets"
        );
        let spec = parse(json, true).expect("strict parsing should accept bar geometry options");
        let geometry = spec.series[0]
            .bar_geometry
            .expect("bar geometry should be present");
        assert_eq!(geometry.category_percentage, Some(0.6));
        assert_eq!(geometry.bar_percentage, Some(0.5));
        assert_eq!(geometry.bar_thickness, Some(BarThickness::Flex));
        assert_eq!(geometry.max_bar_thickness, Some(18.0));
        assert_eq!(geometry.min_bar_length, Some(3.0));

        let mixed_line_root = r#"{
            "type":"line",
            "data":{"labels":["A"],"datasets":[
                {"type":"bar","data":[1],"barThickness":12},
                {"data":[2]}
            ]}
        }"#;
        assert!(
            serde_json::from_str::<crate::schema::chartjs::ChartJsSpec>(mixed_line_root).is_ok()
        );
        let mixed_spec = parse(mixed_line_root, true).expect("mixed chart should parse");
        let geometry = mixed_spec.series[0]
            .bar_geometry
            .expect("bar geometry should be present");
        assert_eq!(geometry.bar_thickness, Some(BarThickness::Pixels(12.0)));
        assert_eq!(geometry.category_percentage, None);
        assert_eq!(geometry.bar_percentage, None);
        assert_eq!(geometry.max_bar_thickness, None);
        assert_eq!(geometry.min_bar_length, None);

        let no_geometry = r#"{
            "type":"bar",
            "data":{"datasets":[{"data":[1]}]}
        }"#;
        let no_geometry_spec = parse(no_geometry, true).expect("bar chart should parse");
        assert!(no_geometry_spec.series[0].bar_geometry.is_none());
    }

    #[test]
    fn bar_dataset_border_radius_parses_per_dataset_in_strict_mode() {
        let cases = [
            r#"{"type":"bar","data":{"datasets":[{"data":[1],"borderRadius":6}]}}"#,
            r#"{"type":"line","data":{"datasets":[{"type":"bar","data":[1],"borderRadius":{"topLeft":4}}]}}"#,
        ];
        for json in cases {
            let spec = parse(json, false).unwrap();
            assert!(spec.series[0].bar_geometry.is_some(), "{json}");
            assert!(parse(json, true).is_ok(), "strict parse rejected {json}");
        }
        assert!(
            parse(
                r#"{"type":"bar","data":{"datasets":[{"data":[1],"borderRaduis":6}]}}"#,
                true
            )
            .is_err()
        );
    }

    #[test]
    fn non_bar_border_radius_is_not_validated_as_a_bar_option() {
        let doughnut = r#"{"type":"doughnut","data":{"datasets":[{"data":[1,2],"borderRadius":{"outerStart":4}}]}}"#;
        assert!(
            parse(doughnut, false).is_ok(),
            "non-bar borderRadius must retain the chart's existing permissive parsing"
        );

        let invalid_bar =
            r#"{"type":"bar","data":{"datasets":[{"data":[1],"borderRadius":{"topCentre":4}}]}}"#;
        assert!(
            parse(invalid_bar, false).is_err(),
            "bar borderRadius must reject unsupported corner keys"
        );
    }

    #[test]
    fn bar_roots_ignore_line_only_options_but_strict_rejects_them() {
        for option in [r#""stepped":"left""#, r#""spanGaps":1"#] {
            let cases = [
                (
                    "bar",
                    r#"{"type":"bar","data":{"datasets":[{"data":[3,4]}]}}"#.to_string(),
                    format!(
                        r#"{{"type":"bar","data":{{"datasets":[{{"data":[3,4],{option}}}]}}}}"#
                    ),
                ),
                (
                    "mixed",
                    r#"{"type":"bar","data":{"datasets":[{"data":[3,4]},{"type":"line","data":[1,2]}]}}"#.to_string(),
                    format!(
                        r#"{{"type":"bar","data":{{"datasets":[{{"data":[3,4]}},{{"type":"line","data":[1,2],{option}}}]}}}}"#
                    ),
                ),
            ];

            for (name, absent, with_line_option) in cases {
                assert_eq!(
                    parse(&with_line_option, false).unwrap(),
                    parse(&absent, false).unwrap(),
                    "non-strict {name} root changed for {option}"
                );
                assert!(
                    parse(&with_line_option, true).is_err(),
                    "strict {name} root accepted {option}"
                );
            }
        }
    }

    #[test]
    fn bar_roots_ignore_line_style_options_on_bar_datasets_but_strict_rejects_them() {
        let plain = r#"{"type":"bar","data":{"datasets":[{"data":[3,4]}]}}"#;
        for (name, option) in [
            ("pointStyle", r#""pointStyle":"triangle""#),
            ("showLine", r#""showLine":false"#),
            ("borderDash", r#""borderDash":[4,2]"#),
            ("borderDashOffset", r#""borderDashOffset":2"#),
        ] {
            let with_option =
                plain.replace(r#""data":[3,4]"#, &format!(r#""data":[3,4],{option}"#));
            let parsed_with_option = parse(&with_option, false)
                .unwrap_or_else(|error| panic!("{name}: {error} in {with_option}"));
            assert_eq!(
                parsed_with_option,
                parse(plain, false).unwrap(),
                "non-strict bar root must ignore {name} on a bar dataset"
            );
            assert!(
                parse(&with_option, true).is_err(),
                "strict bar root must reject {name} on a bar dataset"
            );
        }
    }

    #[test]
    fn mixed_charts_step_and_span_their_line_datasets() {
        // Chart.js reads both options on every line dataset, whatever the root type.
        for root in ["line", "bar"] {
            let json = format!(
                r#"{{"type":"{root}","data":{{"datasets":[{{"type":"line","data":[1,null,3],"spanGaps":true,"stepped":"middle"}},{{"type":"bar","data":[2,3,4]}}]}}}}"#
            );
            for strict in [false, true] {
                let spec = parse(&json, strict).unwrap();
                assert!(matches!(spec.kind, ChartKind::Mixed { .. }), "{root}");
                assert!(spec.series[0].span_gaps, "{root}");
                assert_eq!(spec.series[0].step_mode, Some(StepMode::Middle), "{root}");
            }
        }
    }

    #[test]
    fn line_root_all_bar_override_rejects_line_only_options() {
        for option in [r#""spanGaps":true"#, r#""stepped":"middle""#] {
            let json = format!(
                r#"{{"type":"line","data":{{"datasets":[{{"type":"bar","data":[1,2],{option}}},{{"type":"bar","data":[3,4]}}]}}}}"#
            );

            for strict in [false, true] {
                let error = parse(&json, strict)
                    .expect_err("line-only options must be rejected for all-bar overrides");
                assert!(error.contains("only supported"), "{error}");
            }
        }
    }

    #[test]
    fn parse_bar_null_becomes_nan_in_series() {
        let json = r#"{"type":"bar","data":{"labels":["a","b"],
            "datasets":[{"data":[null, 5]}]}}"#;
        let spec = parse(json, false).unwrap();
        assert!(spec.series[0].values[0].is_nan());
        assert_eq!(spec.series[0].values[1], 5.0);
    }

    #[test]
    fn parse_boxplot_null_row_becomes_nan_box_point() {
        let json = r#"{"type":"boxplot","data":{"labels":["a","b"],
            "datasets":[{"data":[[1,2,3,4,5], null]}]}}"#;
        let spec = parse(json, false).unwrap();
        let bp = &spec.series[0].box_points[1];
        assert!(bp.min.is_nan());
        assert!(bp.max.is_nan());
        assert!(bp.median.is_nan());
    }

    #[test]
    fn parse_boxplot_all_null_data_accepted() {
        // untagged enum は Boxes より先に Nums に match するため、行が全て null の
        // boxplot(スキーマ有効入力)は Nums(Vec<None>) として届く。全 NaN 行の box 列
        // として受理されるべき(空チャート化させない)。
        let json = r#"{"type":"boxplot","data":{"labels":["a","b"],
            "datasets":[{"data":[null, null]}]}}"#;
        let spec = parse(json, false).unwrap();
        assert_eq!(spec.series[0].box_points.len(), 2);
        for bp in &spec.series[0].box_points {
            assert!(bp.min.is_nan() && bp.max.is_nan());
        }
    }

    #[test]
    fn parse_boxplot_single_null_data_accepted() {
        let json = r#"{"type":"boxplot","data":{"labels":["a"],
            "datasets":[{"data":[null]}]}}"#;
        let spec = parse(json, false).unwrap();
        assert_eq!(spec.series[0].box_points.len(), 1);
        assert!(spec.series[0].box_points[0].min.is_nan());
    }

    #[test]
    fn parse_sparkline_rejects_null() {
        // sparkline は layout 側で NaN 欠損を扱えないため、data 内の null は parse 段階で拒否。
        let json = r#"{"type":"sparkline","data":{"datasets":[{"data":[1, null, 3]}]}}"#;
        let err = parse(json, false).expect_err("sparkline should reject null");
        assert!(
            err.contains("sparkline"),
            "error should mention sparkline: {err}"
        );
    }

    #[test]
    fn parse_pie_rejects_null() {
        // pie は layout 側で NaN スライスを扱えない(0 頂点・不正な弧になる)ため
        // data 内の null は parse 段階で拒否。
        let json = r#"{"type":"pie","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, null, 3]}]}}"#;
        let err = parse(json, false).expect_err("pie should reject null");
        assert!(err.contains("pie"), "error should mention pie: {err}");
    }

    #[test]
    fn parse_radar_rejects_null() {
        // radar は layout 側で NaN 頂点を 0 に丸めるため、data 内の null は parse
        // 段階で拒否する(silent に 0 頂点で描画されないように)。
        let json = r#"{"type":"radar","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, null, 3]}]}}"#;
        let err = parse(json, false).expect_err("radar should reject null");
        assert!(err.contains("radar"), "error should mention radar: {err}");
    }

    #[test]
    fn parse_polar_area_rejects_null() {
        // polarArea も radar と同じく NaN を安全に扱えないため parse 段階で拒否。
        let json = r#"{"type":"polarArea","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, null, 3]}]}}"#;
        let err = parse(json, false).expect_err("polarArea should reject null");
        assert!(
            err.contains("polarArea"),
            "error should mention polarArea: {err}"
        );
    }

    #[test]
    fn treemap_grouped_overflow_value_is_finite() {
        // 同一バケットの大きな有限値が +Inf に overflow しても、集約値は有限に
        // クランプされる(layout の空描画を防ぐ)。
        let json = r#"{
            "type": "treemap",
            "data": { "datasets": [{
                "key": "v", "groups": ["a"],
                "tree": [
                    {"a":"X","v":1e308},
                    {"a":"X","v":1e308},
                    {"a":"X","v":1e308}
                ]
            }] }
        }"#;
        let spec = parse(json, false).expect("parse error");
        let t = &spec.series[0].tree;
        assert_eq!(t.len(), 1);
        assert!(
            t[0].value.is_finite(),
            "grouped overflow must clamp to finite, got {}",
            t[0].value
        );
        assert!(t[0].value > 0.0);
    }

    // ----- Task 6: Schema→IR ヘルパ (axis_title_from / axis_grid_from / axis_border_from) -----

    #[test]
    fn axis_title_from_returns_none_when_display_is_unset() {
        // Chart.js 4.6.2 defaults `title.display` to false: the title takes no room.
        let opts = AxisTitleOptions {
            text: Some("Y".into()),
            ..Default::default()
        };
        assert!(axis_title_from(Some(&opts), &Theme::default()).is_none());
    }

    #[test]
    fn axis_title_from_returns_none_when_display_false() {
        let opts = AxisTitleOptions {
            display: Some(false),
            text: Some("Y".into()),
            ..Default::default()
        };
        assert!(axis_title_from(Some(&opts), &Theme::default()).is_none());
    }

    #[test]
    fn axis_title_from_returns_none_when_text_missing_or_empty() {
        let opts_no_text = AxisTitleOptions {
            display: Some(true),
            text: None,
            ..Default::default()
        };
        assert!(axis_title_from(Some(&opts_no_text), &Theme::default()).is_none());
        let opts_empty = AxisTitleOptions {
            display: Some(true),
            text: Some("".into()),
            ..Default::default()
        };
        assert!(axis_title_from(Some(&opts_empty), &Theme::default()).is_none());
    }

    #[test]
    fn axis_title_from_joins_a_text_array_and_counts_its_lines() {
        use crate::schema::common::ScalarOrArray;
        let lines = AxisTitleOptions {
            display: Some(true),
            text: Some(ScalarOrArray::Many(vec!["A".into(), "B".into()])),
            ..Default::default()
        };
        let t = axis_title_from(Some(&lines), &Theme::default()).expect("title");
        assert_eq!(t.text, "A\nB");
        assert_eq!(t.chartjs.unwrap().lines, 2);
        // A newline inside an entry stays on its line.
        let inner = AxisTitleOptions {
            display: Some(true),
            text: Some(ScalarOrArray::Many(vec!["A\nB".into(), "C".into()])),
            ..Default::default()
        };
        let t = axis_title_from(Some(&inner), &Theme::default()).expect("title");
        assert_eq!(t.text, "A B\nC");
        assert_eq!(t.chartjs.unwrap().lines, 2);
        // A string is one line whatever it holds, as `fillText` draws it.
        let one = AxisTitleOptions {
            display: Some(true),
            text: Some("A\nB".into()),
            ..Default::default()
        };
        assert_eq!(
            axis_title_from(Some(&one), &Theme::default())
                .unwrap()
                .chartjs
                .unwrap()
                .lines,
            1
        );
        let empty = AxisTitleOptions {
            display: Some(true),
            text: Some(ScalarOrArray::Many(Vec::new())),
            ..Default::default()
        };
        assert!(axis_title_from(Some(&empty), &Theme::default()).is_none());
    }

    #[test]
    fn axis_title_from_maps_text_and_align() {
        let opts = AxisTitleOptions {
            display: Some(true),
            text: Some("Y (円)".into()),
            align: Some(SchemaAxisTitleAlign::End),
            ..Default::default()
        };
        let t = axis_title_from(Some(&opts), &Theme::default()).expect("title");
        assert_eq!(t.text, "Y (円)");
        assert_eq!(t.align, crate::ir::AxisTitleAlign::End);
        assert!(t.color.is_none());
        assert!(t.font_size.is_none());
    }

    #[test]
    fn axis_title_from_maps_color_and_font_size() {
        use crate::schema::common::FontSpec;
        let opts = AxisTitleOptions {
            display: Some(true),
            text: Some("A".into()),
            color: Some("#123456".into()),
            font: Some(FontSpec {
                size: Some(14.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let t = axis_title_from(Some(&opts), &Theme::default()).expect("title");
        assert!(t.color.is_some());
        assert_eq!(t.font_size, Some(14.0));
    }

    #[test]
    fn axis_grid_from_defaults_when_none() {
        let g = axis_grid_from(None, false);
        assert!(g.display);
        assert!((g.line_width - 1.0).abs() < 1e-9);
        // Chart.js draws 8px tick marks by default.
        assert!(g.draw_ticks);
        assert!((g.tick_length - 8.0).abs() < 1e-9);
        assert!(g.color.is_none());
    }

    #[test]
    fn axis_grid_from_display_false_kills_grid() {
        let opts = GridLineOptions {
            display: Some(false),
            ..Default::default()
        };
        assert!(!axis_grid_from(Some(&opts), false).display);
    }

    #[test]
    fn axis_grid_from_draw_on_chart_area_false_kills_grid_in_v1() {
        let opts = GridLineOptions {
            display: Some(true),
            draw_on_chart_area: Some(false),
            ..Default::default()
        };
        assert!(
            !axis_grid_from(Some(&opts), false).display,
            "v1: drawOnChartArea=false は display=false と同義"
        );
    }

    #[test]
    fn axis_grid_from_scalar_line_width() {
        use crate::schema::common::ScalarOrArray;
        let opts = GridLineOptions {
            line_width: Some(ScalarOrArray::One(2.5)),
            ..Default::default()
        };
        assert!((axis_grid_from(Some(&opts), false).line_width - 2.5).abs() < 1e-9);
    }

    #[test]
    fn axis_grid_from_array_line_width_uses_first() {
        use crate::schema::common::ScalarOrArray;
        let opts = GridLineOptions {
            line_width: Some(ScalarOrArray::Many(vec![3.0, 5.0])),
            ..Default::default()
        };
        assert!((axis_grid_from(Some(&opts), false).line_width - 3.0).abs() < 1e-9);
    }

    #[test]
    fn axis_grid_from_maps_tick_style_scalars_and_array_heads() {
        use crate::schema::common::ScalarOrArray;

        let opts = GridLineOptions {
            color: Some(ScalarOrArray::One("#0000ff".into())),
            line_width: Some(ScalarOrArray::One(2.0)),
            draw_ticks: Some(true),
            tick_color: Some(ScalarOrArray::Many(vec![
                "#ff0000".into(),
                "#00ff00".into(),
            ])),
            tick_width: Some(ScalarOrArray::Many(vec![3.0, 4.0])),
            tick_length: Some(12.0),
            ..Default::default()
        };

        let g = axis_grid_from(Some(&opts), false);
        assert!(g.draw_ticks);
        assert_eq!(g.tick_color.unwrap().r, 255);
        assert_eq!(g.tick_width, Some(3.0));
        assert!((g.tick_length - 12.0).abs() < 1e-9);
    }

    #[test]
    fn axis_border_from_defaults_when_none() {
        let b = axis_border_from(None);
        assert!(b.display);
        assert!((b.width - 1.0).abs() < 1e-9);
        assert!(b.color.is_none());
        assert!(b.dash.is_empty());
    }

    #[test]
    fn axis_border_from_dash_and_width_flow_through() {
        let opts = AxisBorderOptions {
            dash: Some(vec![4.0, 4.0]),
            width: Some(2.0),
            ..Default::default()
        };
        let b = axis_border_from(Some(&opts));
        assert_eq!(b.dash, vec![4.0, 4.0]);
        assert!((b.width - 2.0).abs() < 1e-9);
    }

    #[test]
    fn axis_border_from_display_false() {
        let opts = AxisBorderOptions {
            display: Some(false),
            ..Default::default()
        };
        assert!(!axis_border_from(Some(&opts)).display);
    }

    #[test]
    fn scales_x_title_flows_into_spec_x_axis() {
        // 統合: options.scales.x.title.text が ChartSpec.x_axis.title へ流れることを検証。
        // Task 6 の unit テストは helper 単体だけ、Task 7 では bridge 側の配線を確認する。
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"x":{"title":{"display":true,"text":"時刻"}}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        let t = spec.x_axis.title.as_ref().expect("x title should be Some");
        assert_eq!(t.text, "時刻");
    }

    #[test]
    fn scales_y_border_dash_flows_into_spec_y_axis() {
        // 統合: options.scales.y.border.{dash,width} が ChartSpec.y_axis.border に反映される。
        let json = r##"{
          "type":"line",
          "data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"y":{"border":{"dash":[4,4],"width":2}}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert_eq!(spec.y_axis.border.dash, vec![4.0, 4.0]);
        assert!((spec.y_axis.border.width - 2.0).abs() < 1e-9);
    }

    #[test]
    fn time_x_axis_parses_iso_dates_into_temporal_positions() {
        let json = r##"{
          "type":"line",
          "data":{"labels":["1970-01-01","1970-01-02"],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"x":{"type":"time"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert_eq!(
            spec.x_positions,
            XPositions::Temporal {
                unix_millis: vec![0, 86_400_000]
            }
        );
    }

    #[test]
    fn time_parser_uses_supported_custom_format() {
        let json = r##"{
          "type":"line",
          "data":{"labels":["01/02/1970"],"datasets":[{"data":[1]}]},
          "options":{"scales":{"x":{"type":"time","time":{"parser":"%m/%d/%Y"}}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert_eq!(
            spec.x_positions,
            XPositions::Temporal {
                unix_millis: vec![86_400_000]
            }
        );
    }

    #[test]
    fn time_x_axis_accepts_numeric_epoch_milliseconds() {
        let json = r##"{
          "type":"line",
          "data":{"labels":[0,86400000],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"x":{"type":"time"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert_eq!(
            spec.x_positions,
            XPositions::Temporal {
                unix_millis: vec![0, 86_400_000]
            }
        );
    }

    #[test]
    fn temporal_coordinate_range_error_identifies_field_and_value() {
        let json = r##"{
          "type":"scatter",
          "data":{"datasets":[{"data":[{"x":8640000000000001,"y":0}]}]},
          "options":{"scales":{"x":{"type":"time"}}}
        }"##;
        let err = parse(json, false).unwrap_err();
        assert!(err.contains("data.datasets[0].data[0].x"));
        assert!(err.contains("8640000000000001"));
    }

    #[test]
    fn time_value_axis_accepts_timestamp_strings_and_numeric_milliseconds() {
        let json = r##"{
          "type":"line",
          "data":{"labels":["a","b"],"datasets":[{"data":["1970-01-01","1970-01-02"]}]},
          "options":{"scales":{"y":{"type":"time"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert_eq!(spec.series[0].values, vec![0.0, 86_400_000.0]);
    }

    #[test]
    fn scales_y_type_logarithmic_flows_into_spec_for_vertical_bar() {
        // 縦棒の値軸は y。type:"logarithmic" が y_axis.scale_kind::Logarithmic になり、
        // カテゴリ軸である x はそのまま Linear であること。
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"y":{"type":"logarithmic"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Logarithmic));
        assert!(matches!(spec.x_axis.scale_kind, ScaleKind::Linear));
    }

    #[test]
    fn scales_x_type_logarithmic_flows_into_spec_for_horizontal_bar() {
        // 横棒(indexAxis:y)の値軸は x。type:"logarithmic" が x_axis.scale_kind::Logarithmic に
        // なり、カテゴリ軸である y はそのまま Linear であること。
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
          "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert!(matches!(spec.x_axis.scale_kind, ScaleKind::Logarithmic));
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Linear));
    }

    #[test]
    fn scales_x_type_logarithmic_is_ignored_on_vertical_bar_category_axis() {
        // v1 スコープ外: 縦棒の x はカテゴリ軸なので type:"logarithmic" を黙って無視する
        // (Linear のまま)。
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"x":{"type":"logarithmic"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert!(matches!(spec.x_axis.scale_kind, ScaleKind::Linear));
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Linear));
    }

    #[test]
    fn scales_y_type_logarithmic_is_ignored_on_pie() {
        // v1 スコープ外: pie には値軸自体が無い。type:"logarithmic" を指定しても
        // strict でなければエラーにせず、単に無視する。
        let json = r##"{
          "type":"pie",
          "data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"y":{"type":"logarithmic"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Linear));
    }

    #[test]
    fn logarithmic_y_axis_preserves_negative_values_and_zero() {
        // 描画時のスキップ判定と入力値の保持を分離する。負値も 0 も IR では元の値を保つ。
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a","b","c"],"datasets":[{"data":[-5, 0, 10]}]},
          "options":{"scales":{"y":{"type":"logarithmic"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        let values = &spec.series[0].values;
        assert_eq!(values[0], -5.0, "negative value should remain in the IR");
        assert_eq!(values[1], 0.0, "zero should stay 0.0");
        assert_eq!(values[2], 10.0);
    }

    #[test]
    fn linear_y_axis_does_not_mask_negative_values() {
        // 対数軸でない場合は負値を一切変更しない(既存挙動を保つ)。
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a","b"],"datasets":[{"data":[-5, 10]}]}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert_eq!(spec.series[0].values[0], -5.0);
        assert_eq!(spec.series[0].values[1], 10.0);
    }

    #[test]
    fn strict_mode_accepts_scales_y_type_key() {
        // Task 4: strict allow-list に "type" を追加したことを確認する回帰テスト。
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a"],"datasets":[{"data":[1]}]},
          "options":{"scales":{"y":{"type":"logarithmic"}}}
        }"##;
        assert!(
            parse(json, true).is_ok(),
            "strict mode should accept scales.y.type"
        );
    }

    #[test]
    fn strict_mode_accepts_logarithmic_axes_for_scatter_and_bubble() {
        let scatter = r##"{
          "type":"scatter",
          "data":{"datasets":[{"data":[{"x":1,"y":2},{"x":10,"y":20}]}]},
          "options":{"scales":{"x":{"type":"logarithmic"},"y":{"type":"logarithmic"}}}
        }"##;
        let scatter_spec = parse(scatter, true).expect("strict scatter with log axes should parse");
        assert_eq!(scatter_spec.x_axis.scale_kind, ScaleKind::Logarithmic);
        assert_eq!(scatter_spec.y_axis.scale_kind, ScaleKind::Logarithmic);

        let bubble = r##"{
          "type":"bubble",
          "data":{"datasets":[{"data":[{"x":1,"y":2,"r":5},{"x":10,"y":20,"r":10}]}]},
          "options":{"scales":{"x":{"type":"logarithmic"},"y":{"type":"logarithmic"}}}
        }"##;
        let bubble_spec = parse(bubble, true).expect("strict bubble with log axes should parse");
        assert_eq!(bubble_spec.x_axis.scale_kind, ScaleKind::Logarithmic);
        assert_eq!(bubble_spec.y_axis.scale_kind, ScaleKind::Logarithmic);
    }

    #[test]
    fn scales_y_type_logarithmic_flows_into_spec_for_line() {
        // y_axis_is_log は `Bar{horizontal:false} | Line` の2アーム。この
        // テストは type:"line" 単体を通すことで、Line アームだけが担う被覆を
        // 固定する(`| ChartKind::Line` を消しても Bar 側テストは全部通ってしまうため)。
        let json = r##"{
          "type":"line",
          "data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
          "options":{"scales":{"y":{"type":"logarithmic"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Logarithmic));
        assert!(matches!(spec.x_axis.scale_kind, ScaleKind::Linear));
    }

    #[test]
    fn scales_y_type_logarithmic_applies_to_mixed() {
        // Chart.js maps a bar+line chart's value scale logarithmically, in both orientations.
        let json = r##"{
          "type":"bar",
          "data":{"labels":["a","b","c"],
            "datasets":[{"label":"棒","data":[1,2,3]},{"type":"line","label":"折れ線","data":[4,5,6]}]},
          "options":{"scales":{"y":{"type":"logarithmic"}}}
        }"##;
        let spec = parse(json, false).expect("parse ok");
        assert!(matches!(spec.kind, ChartKind::Mixed { .. }));
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Logarithmic));
        let horizontal = json
            .replace(r#""y":{"type""#, r#""x":{"type""#)
            .replace(r#""options":{"#, r#""options":{"indexAxis":"y","#);
        let spec = parse(&horizontal, false).expect("parse ok");
        assert!(matches!(
            spec.kind,
            ChartKind::Mixed {
                horizontal: true,
                ..
            }
        ));
        assert!(matches!(spec.x_axis.scale_kind, ScaleKind::Logarithmic));
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Linear));
    }

    #[test]
    fn logarithmic_value_stacked_y_axis_is_supported() {
        let json = r#"{ "type":"bar",
          "data":{"labels":["a"],"datasets":[
            {"label":"s1","data":[10]},{"label":"s2","data":[10]}
          ]},
          "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"type":"logarithmic"}}} }"#;
        let spec = parse(json, false).expect("stacked + log y軸を受け付ける");
        assert!(
            matches!(
                spec.kind,
                ChartKind::Bar {
                    horizontal: false,
                    value_stacked: true,
                    ..
                }
            ),
            "stacked value axis should be represented in the ChartSpec"
        );
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Logarithmic));
    }

    #[test]
    fn logarithmic_value_stacked_x_axis_is_supported_on_horizontal_bar() {
        let json = r#"{ "type":"bar",
          "data":{"labels":["a"],"datasets":[
            {"label":"s1","data":[10]},{"label":"s2","data":[10]}
          ]},
          "options":{"indexAxis":"y",
            "scales":{"x":{"stacked":true,"type":"logarithmic"},"y":{"stacked":true}}} }"#;
        let spec = parse(json, false).expect("stacked + log x軸を受け付ける");
        assert!(
            matches!(
                spec.kind,
                ChartKind::Bar {
                    horizontal: true,
                    value_stacked: true,
                    ..
                }
            ),
            "stacked value axis should be represented in the horizontal ChartSpec"
        );
        assert!(matches!(spec.x_axis.scale_kind, ScaleKind::Logarithmic));
    }

    #[test]
    fn logarithmic_placement_stacked_only_is_still_allowed() {
        // placement_stacked(index軸のみの積み上げ、値域は個別値のまま)は
        // log_value_domain のドメイン計算に影響しないため、対数軸と併用可能。
        let json = r#"{ "type":"bar",
          "data":{"labels":["a"],"datasets":[
            {"label":"s1","data":[10]},{"label":"s2","data":[20]}
          ]},
          "options":{"scales":{"x":{"stacked":true},"y":{"type":"logarithmic"}}} }"#;
        let spec = parse(json, false).expect("placement_stacked のみは対数軸と両立できる");
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Logarithmic));
    }

    #[test]
    fn chartjs_title_non_finite_line_height_falls_back_to_default_multiplier() {
        let json = r#"{"type":"bar","data":{"datasets":[{"data":[1]}]},"options":{"plugins":{"title":{"display":true,"font":{"size":12,"lineHeight":"1e309"}}}}}"#;
        let spec = parse(json, false).expect("invalid line height falls back");
        assert!((spec.chartjs_title.unwrap().line_height - 14.4).abs() < 1e-9);
    }

    const MULTI_AXIS_LINE: &str = r#"{"type":"line","data":{"labels":["Jan","Feb","Mar"],"datasets":[
      {"label":"A","data":[10,-20,80],"yAxisID":"y"},
      {"label":"B","data":[300,-100,700],"yAxisID":"y1"}]},
      "options":{"scales":{"y":{"type":"linear","display":true,"position":"left"},
      "y1":{"type":"linear","display":true,"position":"right","grid":{"drawOnChartArea":false},
      "title":{"display":true,"text":"Right"}}}}}"#;

    #[test]
    fn multi_axis_datasets_use_their_y_axis_id() {
        let spec = parse(MULTI_AXIS_LINE, true).expect("strict multi-axis parse");
        let axes = spec.value_axes.as_ref().expect("value axes");
        assert_eq!(axes.primary_side, AxisSide::Left);
        assert_eq!(axes.extra.len(), 1);
        assert_eq!(axes.extra[0].id, "y1");
        assert_eq!(axes.extra[0].side, AxisSide::Right);
        assert!(!axes.extra[0].axis.grid.display);
        assert_eq!(
            axes.extra[0]
                .axis
                .title
                .as_ref()
                .map(|title| title.text.as_str()),
            Some("Right")
        );
        assert_eq!(spec.series[0].value_axis, 0);
        assert_eq!(spec.series[1].value_axis, 1);
        // A declared `x` is an x scale too.
        let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1,2]},
            {"label":"B","data":[3,4],"yAxisID":"x"}]},"options":{"scales":{"x":{"ticks":{"display":true}}}}}"#;
        let spec = parse(json, false).unwrap();
        assert!(spec.series[1].values.iter().all(|value| value.is_nan()));
    }

    #[test]
    fn single_y_axis_charts_keep_no_value_axes() {
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1],"yAxisID":"y"}]},
              "options":{"scales":{"y":{"position":"left"}}}}"#,
            true,
        )
        .expect("single axis");
        assert!(spec.value_axes.is_none());
    }

    #[test]
    fn datasets_default_to_the_first_declared_y_scale() {
        // Chart.js links a dataset without `yAxisID` to the first y scale in options order;
        // the implicit `y` scale still exists and is drawn with no data.
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[5]}]},
              "options":{"scales":{"right":{"position":"right"}}}}"#,
            true,
        )
        .expect("default axis");
        let axes = spec.value_axes.as_ref().expect("value axes");
        assert_eq!(axes.primary_side, AxisSide::Right);
        assert_eq!(axes.extra.len(), 1);
        assert_eq!(axes.extra[0].id, "y");
        assert_eq!(spec.series[0].value_axis, 0);
    }

    #[test]
    fn scale_axis_follows_axis_position_and_id() {
        assert_eq!(chartjs_scale_axis("y", None, None), Some('y'));
        let left = serde_json::json!({"position": "left"});
        assert_eq!(chartjs_scale_axis("a", Some(&left), None), Some('y'));
        let top = serde_json::json!({"position": "top"});
        assert_eq!(chartjs_scale_axis("a", Some(&top), None), Some('x'));
        let explicit = serde_json::json!({"axis": "y", "position": "top"});
        assert_eq!(chartjs_scale_axis("a", Some(&explicit), None), Some('y'));
        assert_eq!(chartjs_scale_axis("yRight", None, None), Some('y'));
        assert_eq!(chartjs_scale_axis("other", None, Some('y')), Some('y'));
        assert_eq!(chartjs_scale_axis("other", None, None), None);
    }

    #[test]
    fn strict_rejects_unsupported_multi_axis_forms() {
        let cases = [
            // A value scale on top.
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1],"yAxisID":"t"}]},
              "options":{"scales":{"t":{"axis":"y","position":"top"}}}}"#,
            // A second index scale.
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1],"xAxisID":"x2"}]}}"#,
            // An x axis on top of a scatter chart, or in the middle.
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2}]}]},
              "options":{"scales":{"x":{"position":"top"}}}}"#,
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{"position":"center"}}}}"#,
            // An undeterminable scale id.
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"other":{}}}}"#,
            // Several value scales on a chart type without them.
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2}],"yAxisID":"y1"}]},
              "options":{"scales":{"y1":{"position":"right"}}}}"#,
            // Temporal extra value scale.
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]},{"data":[2],"yAxisID":"y1"}]},
              "options":{"scales":{"y":{},"y1":{"type":"time","position":"right"}}}}"#,
        ];
        for case in cases {
            assert!(parse(case, true).is_err(), "strict accepted {case}");
        }
    }

    #[test]
    fn extra_x_scales_are_axis_boxes_with_their_own_labels() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["Jan","Feb"],"datasets":[
                {"data":[3,5]},{"data":[2,3],"xAxisID":"x2"}]},
              "options":{"scales":{"x":{},"x2":{"position":"top","labels":["Q1","Q2"],
                "title":{"display":true,"text":"Quarter"}}}}}"#,
            true,
        )
        .expect("extra x scale");
        let axes = spec.index_axes.as_ref().expect("index axes");
        assert_eq!(axes.extra.len(), 1);
        assert_eq!(axes.extra[0].id, "x2");
        assert_eq!(axes.extra[0].labels, ["Q1", "Q2"]);
        assert!(axes.extra[0].axis.top);
        // A `bar` base type gives every index scale the bar defaults.
        assert!(axes.extra[0].axis.offset);
        assert_eq!(axes.primary_rank, 0);
        assert_eq!(axes.dataset_scale_count, 2);
        let slots: Vec<usize> = spec
            .series
            .iter()
            .map(|series| series.index_scale)
            .collect();
        assert_eq!(slots, [0, 1]);
    }

    #[test]
    fn extra_x_scales_keep_their_declaration_order_and_the_data_labels() {
        // Without labels of its own an extra scale shows the data's; declared before `x`,
        // it sits nearer the plot.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
              "options":{"scales":{"x2":{"axis":"x"},"x":{"labels":["c","d"]}}}}"#,
            true,
        )
        .expect("extra x scale");
        assert_eq!(spec.categories, ["c", "d"]);
        let axes = spec.index_axes.as_ref().expect("index axes");
        assert_eq!(axes.extra[0].labels, ["a", "b"]);
        assert!(!axes.extra[0].axis.offset);
        assert_eq!(axes.primary_rank, 1);
        assert_eq!(axes.dataset_scale_count, 1);
    }

    #[test]
    fn the_first_declared_x_scale_stands_in_for_a_missing_x() {
        // Datasets without `xAxisID` are drawn on the first declared x scale, and still make
        // Chart.js add a scale `x` (with the data labels) after the declared ones.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
              "options":{"scales":{"bottom":{"position":"bottom","title":{"display":true,"text":"T"}}}}}"#,
            true,
        )
        .expect("only x scale");
        assert_eq!(
            spec.x_axis.title.as_ref().map(|title| title.text.as_str()),
            Some("T")
        );
        let axes = spec.index_axes.as_ref().expect("implicit x");
        assert_eq!(axes.extra.len(), 1);
        assert_eq!(axes.extra[0].id, "x");
        assert_eq!(axes.extra[0].labels, ["a", "b"]);
        assert!(axes.extra[0].axis.title.is_none());
        assert_eq!(axes.primary_rank, 0);
        // A dataset naming the declared scale adds nothing.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"xAxisID":"bottom"}]},
              "options":{"scales":{"bottom":{"position":"bottom"}}}}"#,
            true,
        )
        .expect("named scale");
        assert!(
            spec.index_axes
                .as_ref()
                .is_some_and(|axes| axes.extra.is_empty()
                    && axes.dataset_scale_count == 1
                    && axes.slot_stacked == [None])
        );
    }

    #[test]
    fn annotations_find_a_first_declared_x_scale_by_its_id() {
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"data":[1,2],"xAxisID":"x2"}]},
              "options":{"scales":{"x2":{"axis":"x"}},
                "plugins":{"annotation":{"annotations":{"l":{"type":"line","scaleID":"x2","value":"B"}}}}}}"#,
            true,
        )
        .expect("annotation on x2");
        let annotation = &spec.chartjs_annotations[0];
        assert!(matches!(
            annotation.shape,
            crate::ir::AnnotationShape::Line {
                scale: Some(crate::ir::AnnotationAxis::Index),
                value: Some(value),
                ..
            } if value == 1.0
        ));
        // The scale `x` Chart.js adds for a dataset without an id shows the same labels.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"data":[1,2]}]},
              "options":{"scales":{"x2":{"axis":"x"}},
                "plugins":{"annotation":{"annotations":{"l":{"type":"line","scaleID":"x","value":"B"}}}}}}"#,
            true,
        )
        .expect("annotation on the implicit x");
        let annotation = &spec.chartjs_annotations[0];
        assert!(matches!(
            annotation.shape,
            crate::ir::AnnotationShape::Line {
                scale: Some(crate::ir::AnnotationAxis::Index),
                value: Some(value),
                ..
            } if value == 1.0
        ));
    }

    #[test]
    fn bar_defaults_offset_only_the_scales_bar_datasets_are_on() {
        // Chart.js 4.6.2: a line chart with a bar dataset on `x2` offsets `x2` only.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
                {"type":"line","data":[1,2,3]},{"type":"bar","data":[3,2,1],"xAxisID":"x2"}]},
              "options":{"scales":{"x":{},"x2":{"position":"top"}}}}"#,
            false,
        )
        .expect("mixed");
        assert!(!spec.x_axis.offset);
        assert!(spec.index_axes.as_ref().unwrap().extra[0].axis.offset);
    }

    #[test]
    fn scale_options_that_are_not_objects_are_skipped() {
        // Chart.js `mergeScaleConfig` drops them (v2 `xAxes: [...]`); strict mode rejects them.
        let case = r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"xAxes":[{"display":true}]}}}"#;
        let spec = parse(case, false).expect("lenient");
        assert!(spec.index_axes.is_none());
        assert!(parse(case, true).is_err());
    }

    #[test]
    fn line_datasets_with_a_stack_id_stack_when_y_stacked_is_unset() {
        // Chart.js 4.6.2 `isStacked`: with `y.stacked` unset only datasets naming a stack
        // stack; A and B (stack s) give B at 3, N stands alone at 5.
        let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
            {"label":"A","data":[1,2],"stack":"s"},{"label":"N","data":[5,5]},
            {"label":"B","data":[2,1],"stack":"s"}]}}"#;
        let spec = parse(json, true).unwrap();
        assert!(matches!(
            spec.kind,
            ChartKind::Line {
                stacked: true,
                implicit_stacks: true,
                ..
            }
        ));
        let stacked: Vec<bool> = spec
            .series
            .iter()
            .map(|series| spec.series_value_stacked(series))
            .collect();
        assert_eq!(stacked, [true, false, true]);
        // `y.stacked: false` keeps every line on its own values.
        let json = json.replace("]}}", r#"]},"options":{"scales":{"y":{"stacked":false}}}}"#);
        let spec = parse(&json, true).unwrap();
        assert!(
            spec.series
                .iter()
                .all(|series| !spec.series_value_stacked(series))
        );
    }

    #[test]
    fn a_dataset_on_an_x_scale_by_yaxisid_is_drawn_off_the_plot() {
        // Chart.js 4.6.2: `y1` at `position: "top"` is an x scale (axisFromPosition), so
        // both of dataset B's axes are horizontal, its points never get a `y` and nothing is
        // drawn; `y` spans only dataset A (1..3) and `y1` is a top category axis.
        let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"label":"A","data":[1,3,2]},
            {"label":"B","data":[20,10,30],"yAxisID":"y1"}]},"options":{"scales":{"y1":{"position":"top"}}}}"#;
        let error = parse(json, true).unwrap_err().to_string();
        assert!(error.contains("yAxisID `y1` names an x scale"), "{error}");
        let spec = parse(json, false).unwrap();
        assert!(spec.value_axes.is_none());
        assert_eq!(spec.series[1].value_axis, 0);
        assert!(spec.series[1].values.iter().all(|value| value.is_nan()));
        assert_eq!(spec.series[1].name, "B");
        assert_eq!(spec.series[0].values, [1.0, 3.0, 2.0]);
        // An off-plot bar dataset leaves the line-only y scale its line defaults (no
        // beginAtZero), as in Chart.js.
        let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"label":"A","data":[100,110]},
            {"type":"bar","label":"B","data":[1,2],"yAxisID":"x"}]},"options":{"scales":{"x":{}}}}"#;
        let spec = parse(json, false).unwrap();
        assert!(spec.series[1].values.iter().all(|value| value.is_nan()));
        assert!(!spec.y_axis.begin_at_zero);
    }

    #[test]
    fn a_scatter_dataset_on_an_x_scale_by_yaxisid_draws_nothing() {
        // Chart.js ScatterController: both axes are horizontal, so `y` is never set.
        let json = r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1,2]},
            {"type":"scatter","label":"S","data":[{"x":"a","y":5},{"x":"b","y":6}],"yAxisID":"y1"}]},
            "options":{"scales":{"y1":{"position":"bottom"}}}}"#;
        let spec = parse(json, false).unwrap();
        assert!(spec.value_axes.is_none());
        assert!(spec.series[1].points.iter().all(|point| point.y.is_nan()));
        // A scale entry that isn't an object is skipped, so `x2` is a y scale.
        let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"label":"A","data":[1,2]},
            {"label":"B","data":[3,4],"yAxisID":"x2"}]},"options":{"scales":{"x2":5}}}"#;
        let spec = parse(json, false).unwrap();
        assert_eq!(spec.series[1].values, [3.0, 4.0]);
        assert_eq!(spec.series[1].value_axis, 1);
    }

    #[test]
    fn horizontal_bars_put_datasets_on_extra_x_value_scales() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[3]},
                {"data":[20],"xAxisID":"x2"},{"data":[5],"xAxisID":"x3"}]},
              "options":{"indexAxis":"y","scales":{"x":{},"x2":{"position":"top","max":80},
                "x3":{"axis":"x","beginAtZero":false}}}}"#,
            true,
        )
        .unwrap();
        let axes = spec.value_axes.as_deref().unwrap();
        assert_eq!(axes.primary_side, AxisSide::Bottom);
        assert_eq!(
            axes.extra
                .iter()
                .map(|extra| (extra.id.as_str(), extra.side, extra.axis.top))
                .collect::<Vec<_>>(),
            [("x2", AxisSide::Top, true), ("x3", AxisSide::Bottom, false)]
        );
        assert_eq!(axes.extra[0].axis.max, Some(80.0));
        assert!(axes.extra[0].axis.begin_at_zero);
        assert!(!axes.extra[1].axis.begin_at_zero);
        assert_eq!(
            spec.series.iter().map(|s| s.value_axis).collect::<Vec<_>>(),
            [0, 1, 2]
        );

        // Only `x` parses dates: an `x2` dataset keeps its plain numbers.
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":["2024-01-02"]},
                {"data":[1.5],"xAxisID":"x2"}]},
              "options":{"indexAxis":"y","scales":{"x":{"type":"time"},"x2":{}}}}"#,
            false,
        )
        .unwrap();
        assert_eq!(spec.series[1].values, [1.5]);

        // A scale a dataset names without declaring it: strict refuses it, lenient
        // draws the dataset on `x`.
        let undeclared = r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[3]},{"data":[2],"xAxisID":"x2"}]},
              "options":{"indexAxis":"y","scales":{"x":{}}}}"#;
        assert!(
            parse(undeclared, true)
                .unwrap_err()
                .to_string()
                .contains("xAxisID `x2`: declare the scale")
        );
        let spec = parse(undeclared, false).unwrap();
        assert!(spec.value_axes.is_none());
        assert_eq!(spec.series[1].value_axis, 0);

        for (case, message) in [
            (
                r#"{"scales":{"x":{},"x2":{"axis":"x","position":"right"}}}"#,
                "options.scales.x2.position `right`",
            ),
            (
                r#"{"scales":{"x":{},"x2":{"type":"logarithmic"}}}"#,
                "only linear scales",
            ),
            (
                r#"{"scales":{"x":{},"x2":{"type":"time"}}}"#,
                "only linear scales",
            ),
            (
                r#"{"scales":{"x":{},"x2":{"type":"category"}}}"#,
                "only linear scales",
            ),
            (
                r#"{"scales":{"x":{},"x2":{}},"plugins":{"annotation":{"annotations":{"a":{"type":"line","scaleID":"x2","value":3}}}}}"#,
                "scaleID `x2`",
            ),
            (
                r#"{"scales":{"x2":{},"x":{}}}"#,
                "declare the value scale `x` before",
            ),
        ] {
            let json = format!(
                r#"{{"type":"bar","data":{{"labels":["A"],"datasets":[{{"data":[3]}},{{"data":[2],"xAxisID":"x2"}}]}},
                  "options":{{"indexAxis":"y",{}}}}}"#,
                &case[1..case.len() - 1]
            );
            let error = parse(&json, true).unwrap_err().to_string();
            assert!(error.contains(message), "{case}: {error}");
            parse(&json, false).expect(case);
        }
    }

    #[test]
    fn strict_rejects_extra_x_scales_it_cannot_place() {
        let cases = [
            // A dataset on a scale with other positions than `x`.
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,2],"xAxisID":"x2"}]},
              "options":{"scales":{"x":{},"x2":{"labels":["only"]}}}}"#,
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"data":[1,2],"xAxisID":"x2"}]},
              "options":{"scales":{"x":{},"x2":{"offset":true}}}}"#,
            // A time scale, a window, or a side an x scale has not.
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{},"x2":{"axis":"x","type":"time"}}}}"#,
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{},"x2":{"axis":"x","min":0}}}}"#,
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{},"x2":{"axis":"x","position":"center"}}}}"#,
            // `reverse` on an extra scale.
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{},"x2":{"axis":"x","reverse":true}}}}"#,
            // `stacked` on an extra scale.
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[1],"xAxisID":"x2"}]},
              "options":{"scales":{"x":{},"x2":{"stacked":true}}}}"#,
            // Stacks on several index scales.
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[1]},{"data":[2],"xAxisID":"x2"}]},
              "options":{"scales":{"x":{},"x2":{},"y":{"stacked":true}}}}"#,
            // Object data looked up in other labels than those of `x`.
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"xAxisID":"x2",
              "data":[{"x":"A","y":3},{"x":"B","y":5}]}]},
              "options":{"scales":{"x":{},"x2":{"labels":["B","A"]}}}}"#,
        ];
        for case in cases {
            assert!(parse(case, true).is_err(), "strict accepted {case}");
        }
        // Object data on a scale with the labels of `x` finds the same categories.
        parse(
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"xAxisID":"x2",
              "data":[{"x":"A","y":3},{"x":"B","y":5}]}]},
              "options":{"scales":{"x":{},"x2":{"labels":["A","B"]}}}}"#,
            true,
        )
        .expect("same labels");
        // Lenient mode draws the dataset on `x`.
        let spec = parse(cases[0], false).expect("lenient");
        assert_eq!(
            spec.index_axes.as_ref().map(|axes| axes.extra.len()),
            Some(1)
        );
    }

    #[test]
    fn lenient_mode_collapses_value_scales_of_other_chart_types() {
        let spec = parse(
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2}],"yAxisID":"y1"}]},
              "options":{"scales":{"y1":{"position":"right"}}}}"#,
            false,
        )
        .expect("lenient scatter");
        assert!(spec.value_axes.is_none());
        assert_eq!(spec.series[0].value_axis, 0);
    }

    #[test]
    fn multi_axis_series_map_through_their_own_axis() {
        use crate::layout::common;
        use crate::scene::{Anchor, Prim};
        let spec = parse(MULTI_AXIS_LINE, true).unwrap();
        let m = crate::text::TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        assert_eq!(frame.value_axes.len(), 2);
        let right = frame.for_value_axis(1);
        assert_eq!((right.ticks.min, right.ticks.max), (-100.0, 700.0));
        assert_eq!((frame.ticks.min, frame.ticks.max), (-20.0, 80.0));
        assert!((right.ys.map(700.0) - frame.plot_top).abs() < 1e-9);

        let scene = crate::layout::line::build(&spec, &m);
        // Right axis labels start beyond the plot; its title reads top to bottom.
        assert!(scene.items.iter().any(|item| matches!(
            item,
            Prim::Text { x, anchor: Anchor::Start, content, .. }
                if content == "700" && *x > frame.plot_right
        )));
        assert!(scene.items.iter().any(|item| matches!(
            item,
            Prim::StyledText(text)
                if text.content == "Right"
                    && text.rotate_deg.is_some_and(|deg| (deg - 90.0).abs() < 1e-9)
        )));
        // drawOnChartArea: false keeps the right axis out of the grid: one line per left
        // tick, plus the x border along the bottom.
        let grid_lines = scene
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Line { x1, x2, y1, y2, .. }
                        if (*x1 - frame.plot_left).abs() < 1e-9
                            && (*x2 - frame.plot_right).abs() < 1e-9
                            && (y1 - y2).abs() < 1e-9
                )
            })
            .count();
        assert_eq!(grid_lines, frame.ticks.ticks.len() + 1);
    }

    #[test]
    fn stacks_on_different_value_axes_do_not_share_sums() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[10]},{"data":[1000],"yAxisID":"y1"}]},
              "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true},
              "y1":{"position":"right","stacked":true}}}}"#,
            true,
        )
        .unwrap();
        assert_eq!(
            crate::layout::common::value_domain(&spec, &spec.y_axis).1,
            10.0
        );
        let (groups, count) = crate::layout::common::stack_group_indices(&spec);
        assert_eq!(count, 2);
        assert_ne!(groups[0], groups[1]);
    }

    #[test]
    fn value_scales_stack_independently() {
        use crate::layout::common::stack_group_indices;
        // Chart.js `isStacked` per scale: `y` leaves `stacked` unset (no stack ids, so
        // nothing stacks there) while `y1` stacks its two lines.
        let json = r#"{"type":"line","data":{"labels":["A","B"],"datasets":[
          {"data":[1,2]},{"data":[10,20],"yAxisID":"y1"},{"data":[10,20],"yAxisID":"y1"}]},
          "options":{"scales":{"y":{},"y1":{"position":"right","stacked":true}}}}"#;
        let spec = parse(json, true).expect("per-scale stacking is accepted");
        assert!(matches!(
            spec.kind,
            crate::ir::ChartKind::Line { stacked: true, .. }
        ));
        assert!(!spec.series_value_stacked(&spec.series[0]));
        assert!(spec.series_value_stacked(&spec.series[1]));
        let (groups, _) = stack_group_indices(&spec);
        assert_eq!(groups[1], groups[2]);
        assert_ne!(groups[0], groups[1]);

        // Unset `stacked` stacks the datasets naming a stack id; an explicit `false`
        // keeps stack ids on its scale apart.
        let bars = r#"{"type":"bar","data":{"labels":["A"],"datasets":[
          {"data":[1],"stack":"s"},{"data":[2],"stack":"s"},
          {"data":[3],"stack":"t","yAxisID":"y1"},{"data":[4],"stack":"t","yAxisID":"y1"}]},
          "options":{"scales":{"y":{},"y1":{"position":"right","stacked":false}}}}"#;
        let spec = parse(bars, true).expect("unset and false scales are accepted");
        let stacked: Vec<bool> = spec
            .series
            .iter()
            .map(|series| spec.series_value_stacked(series))
            .collect();
        assert_eq!(stacked, [true, true, false, false]);
        let (groups, count) = stack_group_indices(&spec);
        assert_eq!(groups[0], groups[1]);
        assert_eq!(count, 3);

        // A line on an unset scale stacks by its stack id even when another scale sets
        // `stacked: true` (Chart.js 4.6.2: d lands on 6, 5, 3).
        let lines = r#"{"type":"line","data":{"labels":["A","B","C"],"datasets":[
          {"data":[3,4,2]},{"data":[2,1,2]},
          {"data":[5,2,1],"yAxisID":"y1","stack":"s"},{"data":[1,3,2],"yAxisID":"y1","stack":"s"}]},
          "options":{"scales":{"y":{"stacked":true},"y1":{"position":"right"}}}}"#;
        let spec = parse(lines, true).unwrap();
        let stacked: Vec<bool> = spec
            .series
            .iter()
            .map(|series| spec.series_value_stacked(series))
            .collect();
        assert_eq!(stacked, [true, true, true, true]);
        let (groups, _) = stack_group_indices(&spec);
        assert_eq!(groups[2], groups[3]);
        assert_ne!(groups[0], groups[2]);

        // No dataset stacks anywhere: the chart does not stack.
        let unnamed = bars.replace(r#","stack":"s""#, "");
        let spec = parse(&unnamed, true).unwrap();
        assert!(matches!(
            spec.kind,
            crate::ir::ChartKind::Bar {
                value_stacked: false,
                ..
            }
        ));
    }

    #[test]
    fn fills_to_a_dataset_on_another_axis_use_the_target_axis() {
        use crate::scene::Prim;
        // 5 on y (0..10) and 500 on y1 (0..1000) sit at the same height, so the fill
        // between them has no area.
        let spec = parse(
            r##"{"type":"line","data":{"labels":["A","B"],"datasets":[
              {"data":[5,5]},
              {"data":[500,500],"yAxisID":"y1","fill":0,"backgroundColor":"#ff000080"}]},
              "options":{"scales":{"y":{"min":0,"max":10},
              "y1":{"position":"right","min":0,"max":1000}}}}"##,
            true,
        )
        .unwrap();
        let m = crate::text::TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let scene = crate::layout::line::build(&spec, &m);
        let fill = crate::color::parse_color("#ff000080").unwrap();
        let areas: Vec<&str> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d,
                    fill: Some(color),
                    ..
                } if *color == fill => Some(d.as_str()),
                _ => None,
            })
            .collect();
        assert!(!areas.is_empty(), "fill area is drawn");
        for d in &areas {
            let numbers: Vec<f64> = d
                .split(|c: char| c == ' ' || c == ',' || c.is_ascii_alphabetic())
                .filter_map(|token| token.parse().ok())
                .collect();
            let ys: Vec<f64> = numbers.iter().skip(1).step_by(2).copied().collect();
            assert!(
                ys.iter().all(|y| (y - ys[0]).abs() < 1e-6),
                "fill between coincident lines has area: {d}"
            );
        }
    }

    #[test]
    fn guard_checks_value_axes() {
        use crate::guard::{InputLimits, validate_spec};
        let limits = InputLimits::default();
        let spec = parse(MULTI_AXIS_LINE, true).unwrap();
        validate_spec(&spec, &limits).expect("valid multi-axis spec");

        let mut out_of_range = spec.clone();
        out_of_range.series[1].value_axis = 5;
        assert!(validate_spec(&out_of_range, &limits).is_err());

        let mut too_many = spec.clone();
        let extra = too_many.value_axes.as_ref().unwrap().extra[0].clone();
        too_many.value_axes.as_mut().unwrap().extra = vec![extra; 40];
        assert!(validate_spec(&too_many, &limits).is_err());

        let mut temporal = spec.clone();
        temporal.value_axes.as_mut().unwrap().extra[0]
            .axis
            .scale_kind = ScaleKind::Time;
        assert!(validate_spec(&temporal, &limits).is_err());

        let mut long_title = spec;
        long_title.value_axes.as_mut().unwrap().extra[0]
            .axis
            .title
            .as_mut()
            .unwrap()
            .text = "x".repeat(limits.max_label_bytes + 1);
        assert!(validate_spec(&long_title, &limits).is_err());
    }

    #[test]
    fn extra_scale_values_are_not_parsed_as_times() {
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[
              {"data":[0,86400000]},{"data":[0.1,0.9],"yAxisID":"y1"}]},
              "options":{"scales":{"y":{"type":"time"},"y1":{"position":"right"}}}}"#,
            true,
        )
        .unwrap();
        assert_eq!(spec.series[1].values, vec![0.1, 0.9]);
    }

    #[test]
    fn right_axis_bands_leave_the_plot_its_minimum_width() {
        let scales: Vec<String> = (0..30)
            .map(|k| {
                format!(
                    r#""r{k}":{{"position":"right","title":{{"display":true,"text":"Axis {k}"}}}}"#
                )
            })
            .collect();
        let datasets: Vec<String> = (0..30)
            .map(|k| format!(r#"{{"data":[1000000,2000000],"yAxisID":"r{k}"}}"#))
            .collect();
        let json = format!(
            r#"{{"type":"line","data":{{"labels":["A","B"],"datasets":[{}]}},"options":{{"scales":{{"y":{{}},{}}}}}}}"#,
            datasets.join(","),
            scales.join(",")
        );
        let spec = parse(&json, true).unwrap();
        let m = crate::text::TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let min = crate::layout::bar::MIN_HORIZONTAL_PLOT_WIDTH - 1e-9;
        let frame = crate::layout::common::compute(&spec, &m);
        assert!(
            frame.plot_right - frame.plot_left >= min,
            "plot {}..{}",
            frame.plot_left,
            frame.plot_right
        );
        // Primary on the right too, with ticks and long edge labels pushing the left edge.
        let mut spec = spec;
        spec.value_axes.as_mut().unwrap().primary_side = AxisSide::Right;
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_length = 8.0;
        spec.categories = vec!["long x-axis label".into(); 2];
        let frame = crate::layout::common::compute(&spec, &m);
        assert!(
            frame.plot_right - frame.plot_left >= min,
            "plot {}..{}",
            frame.plot_left,
            frame.plot_right
        );
    }

    #[test]
    fn stack_fills_only_look_below_on_their_own_axis() {
        use crate::scene::Prim;
        // The only earlier line is on another axis, so the `y1` dataset fills to the bottom.
        let spec = parse(
            r##"{"type":"line","data":{"labels":["A","B"],"datasets":[
              {"data":[5,5]},
              {"data":[500,500],"yAxisID":"y1","fill":"stack","backgroundColor":"#ff000080"}]},
              "options":{"scales":{"y":{"min":0,"max":10},
              "y1":{"position":"right","min":0,"max":1000}}}}"##,
            true,
        )
        .unwrap();
        let m = crate::text::TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = crate::layout::common::compute(&spec, &m);
        let scene = crate::layout::line::build(&spec, &m);
        let fill = crate::color::parse_color("#ff000080").unwrap();
        let bottom = crate::num::fmt_num(frame.plot_bottom);
        assert!(scene.items.iter().any(|item| matches!(
            item,
            Prim::Path { d, fill: Some(color), .. } if *color == fill && d.contains(&bottom)
        )));
    }

    #[test]
    fn stacking_follows_the_first_declared_value_scale() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1],"yAxisID":"a"},{"data":[2],"yAxisID":"a"},{"data":[5],"yAxisID":"b"}]},
              "options":{"scales":{"x":{"stacked":true},
              "a":{"position":"left","stacked":true},"b":{"position":"right","stacked":true}}}}"#,
            true,
        )
        .expect("agreeing custom scales");
        assert!(matches!(
            spec.kind,
            ChartKind::Bar {
                value_stacked: true,
                ..
            }
        ));
        assert_eq!(
            crate::layout::common::value_domain(&spec, &spec.y_axis).1,
            3.0
        );
    }

    #[test]
    fn unused_implicit_scales_do_not_vote_on_stacking() {
        // Datasets without `yAxisID` go to `a`; Chart.js still creates an unused `y`.
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[1]},{"data":[2]}]},
              "options":{"scales":{"x":{"stacked":true},"a":{"axis":"y","stacked":true}}}}"#,
            true,
        )
        .expect("the implicit y scale stacks nothing");
        assert!(matches!(
            spec.kind,
            ChartKind::Bar {
                value_stacked: true,
                ..
            }
        ));
    }

    #[test]
    fn stacking_follows_the_first_value_scale_a_dataset_uses() {
        // `y` comes first but no dataset draws on it, so `a` decides.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[
              {"data":[1],"yAxisID":"a"},{"data":[2],"yAxisID":"a"}]},
              "options":{"scales":{"y":{},"a":{"axis":"y","stacked":true}}}}"#,
            true,
        )
        .expect("the unused y scale stacks nothing");
        assert!(matches!(spec.kind, ChartKind::Line { stacked: true, .. }));
    }

    #[test]
    fn stacking_comes_from_scales_that_datasets_create() {
        // Every dataset uses the undeclared `y1`, which is not stacked; the stacked `y` is unused.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[
              {"data":[1],"yAxisID":"y1"},{"data":[2],"yAxisID":"y1"}]},
              "options":{"scales":{"y":{"stacked":true}}}}"#,
            true,
        )
        .expect("only the used y1 decides");
        assert!(matches!(spec.kind, ChartKind::Line { stacked: false, .. }));
    }

    #[test]
    fn bars_with_one_stack_id_share_a_slot_across_value_axes() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1],"stack":"s"},{"data":[2],"stack":"s","yAxisID":"y1"}]},
              "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true},
              "y1":{"position":"right","stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let m = crate::text::TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = crate::layout::common::compute(&spec, &m);
        let boxes = crate::layout::bar::vertical_bar_boxes(&spec, &frame);
        assert_eq!(boxes.len(), 2);
        // Same slot, as Chart.js places bars by stack id; each starts from its own axis' zero.
        assert_eq!((boxes[0].x, boxes[0].w), (boxes[1].x, boxes[1].w));
        let zero_y = |k: usize| {
            let (ticks, ys) = frame.value_axis_scale(k);
            ys.map(0.0_f64.clamp(ticks.min, ticks.max))
        };
        assert!((boxes[0].y + boxes[0].h - zero_y(0)).abs() < 1e-6);
        assert!((boxes[1].y + boxes[1].h - zero_y(1)).abs() < 1e-6);
    }

    #[test]
    fn null_scales_and_axis_fields_count_as_absent() {
        // `y: null` takes no place in the axis order: the dataset goes to `y`, as when omitted.
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"y":null,"right":{"position":"right"},
              "x":{"position":null,"display":null}}}}"#,
            true,
        )
        .expect("nulls are absent");
        let axes = spec.value_axes.as_ref().expect("value axes");
        assert_eq!(axes.primary_side, AxisSide::Right);
        assert_eq!(axes.extra[0].id, "y");
        assert_eq!(spec.series[0].value_axis, 0);
    }

    #[test]
    fn lenient_mode_draws_a_temporal_extra_scale_as_linear() {
        let spec = parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]},{"data":[2],"yAxisID":"y1"}]},
              "options":{"scales":{"y":{},"y1":{"type":"time","position":"right"}}}}"#,
            false,
        )
        .expect("lenient temporal extra");
        assert_eq!(
            spec.value_axes.as_ref().unwrap().extra[0].axis.scale_kind,
            ScaleKind::Linear
        );
    }
}
