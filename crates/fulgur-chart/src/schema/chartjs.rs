//! JSON Schema types for the chart.js v4 input DSL.
//!
//! [`ChartJsSpec`] is the root type emitted by `fulgur-chart schema --dsl chartjs`.
//! It is a `#[serde(tag = "type")]` discriminated union so that each chart kind
//! exposes only the data and options fields that are valid for it.

use super::common::{
    AnnotationPlugin, AxisOptions, ColorString, ColorsPluginOption, DataLabelsOptions,
    DataLabelsPlugin, DatasetDataLabels, DecimationPlugin, FontSpec, LayoutOptions, LegendPlugin,
    LegendPointStyle, PluginOption, ScalarOrArray, ThemeOptions, TitlePlugin,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ────────────────────────────────────────────────
// Top-level discriminated union
// ────────────────────────────────────────────────

/// Root type for a chart.js v4 compatible spec accepted by fulgur-chart.
/// The `"type"` field selects the per-chart-kind schema variant.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum ChartJsSpec {
    Bar(BarSpec),
    Line(LineSpec),
    Pie(PieSpec),
    Doughnut(PieSpec),
    Scatter(ScatterSpec),
    Bubble(BubbleSpec),
    Radar(RadarSpec),
    Matrix(MatrixSpec),
    Treemap(TreemapSpec),
    /// QuickChart's canonical name is `progressBar`; `progress` is accepted too.
    #[serde(alias = "progressBar")]
    Progress(ProgressSpec),
    Boxplot(BoxplotSpec),
    Violin(ViolinSpec),
    #[serde(rename = "horizontalViolin")]
    HorizontalViolin(ViolinSpec),
    /// QuickChart-compatible sparkline: minimal line chart with no axes, labels, or legend.
    Sparkline(SparklineSpec),
    Gauge(GaugeSpec),
    #[serde(rename = "polarArea")]
    PolarArea(PolarAreaSpec),
    #[serde(rename = "radialGauge")]
    RadialGauge(RadialGaugeSpec),
    #[serde(rename = "outlabeledPie")]
    OutlabeledPie(OutlabeledPieSpec),
    #[serde(rename = "outlabeledDoughnut")]
    OutlabeledDoughnut(OutlabeledPieSpec),
    #[serde(rename = "wordCloud")]
    WordCloud(WordCloudSpec),
    Sankey(SankeySpec),
    /// chartjs-chart-financial candlestick chart: `{x, o, h, l, c}` data on a time scale.
    Candlestick(FinancialSpec),
    /// chartjs-chart-financial OHLC chart: `{x, o, h, l, c}` data on a time scale.
    Ohlc(FinancialSpec),
}

// ────────────────────────────────────────────────
// Financial charts (chartjs-chart-financial)
// ────────────────────────────────────────────────

/// A `candlestick` / `ohlc` chart. The plugin's overrides apply where the options leave
/// them unset: a `timeseries` x scale (`offset`, `ticks.source: "data"`, no rotation,
/// `autoSkipPadding: 75`, major ticks) and a linear y scale that does not begin at zero.
/// `indexAxis: "y"` and x scales other than `time` / `timeseries` are not supported.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinancialSpec {
    pub data: FinancialData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<FinancialOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

/// The options of a `candlestick` / `ohlc` chart.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FinancialOptions {
    /// Only `"x"`: horizontal financial charts are not supported.
    #[serde(rename = "indexAxis", skip_serializing_if = "Option::is_none")]
    pub index_axis: Option<FinancialIndexAxis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<FinancialPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<FinancialScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 2).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    /// Only `false`, which the plugin sets itself: the data are always `{x, o, h, l, c}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsing: Option<FalseOnly>,
    /// Element defaults of the financial elements (`options.elements.candlestick` /
    /// `.ohlc`). A chart reads the entry of its own type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<FinancialElements>,
    /// Defaults for the datasets of a type (`options.datasets.candlestick` / `.ohlc`),
    /// after the dataset's own options. A chart reads the entry of its own type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<FinancialDatasetsOptions>,
    /// Border colors of every mark no nearer option scope colors.
    #[serde(rename = "borderColors", skip_serializing_if = "Option::is_none")]
    pub border_colors: Option<FinancialColorsSpec>,
    /// Candlestick body colors no nearer option scope sets.
    #[serde(rename = "backgroundColors", skip_serializing_if = "Option::is_none")]
    pub background_colors: Option<FinancialColorsSpec>,
    /// Candlestick outline width no nearer option scope sets.
    #[serde(rename = "borderWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "lineWidth", skip_serializing_if = "Option::is_none")]
    pub line_width: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "armLength", skip_serializing_if = "Option::is_none")]
    pub arm_length: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "armLengthRatio", skip_serializing_if = "Option::is_none")]
    pub arm_length_ratio: Option<f64>,
    /// Legend box fill of every dataset that leaves `backgroundColor` unset.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Legend box outline of every dataset that leaves `borderColor` unset.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default text color (Chart.js `options.color`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it, so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FinancialIndexAxis {
    X,
}

/// The plugins of a financial chart.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FinancialPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<PluginOption<LegendPlugin>>,
    /// chartjs-plugin-datalabels. The default formatter writes each datum object as
    /// `x: …, o: …, h: …, l: …, c: …`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datalabels: Option<PluginOption<DataLabelsOptions>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimation: Option<PluginOption<DecimationPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<ColorsPluginOption>,
    /// chartjs-plugin-annotation: line, box, label, point, ellipse and polygon annotations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotation: Option<PluginOption<AnnotationPlugin>>,
}

/// The `x` (time / timeseries) and `y` (value) scales; no other scales.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FinancialScales {
    /// The time axis: `type` is `"timeseries"` (the default) or `"time"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<AxisOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<AxisOptions>,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FinancialElements {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candlestick: Option<FinancialElementOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ohlc: Option<FinancialElementOptions>,
}

/// The options a financial element reads.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FinancialElementOptions {
    #[serde(rename = "borderColors", skip_serializing_if = "Option::is_none")]
    pub border_colors: Option<FinancialColorsSpec>,
    #[serde(rename = "backgroundColors", skip_serializing_if = "Option::is_none")]
    pub background_colors: Option<FinancialColorsSpec>,
    #[serde(rename = "borderWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FinancialDatasetsOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candlestick: Option<FinancialTypeOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ohlc: Option<FinancialTypeOptions>,
}

/// `options.datasets.<type>`: the element options, and their own `elements.<type>`, which
/// comes before them.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct FinancialTypeOptions {
    #[serde(rename = "borderColors", skip_serializing_if = "Option::is_none")]
    pub border_colors: Option<FinancialColorsSpec>,
    #[serde(rename = "backgroundColors", skip_serializing_if = "Option::is_none")]
    pub background_colors: Option<FinancialColorsSpec>,
    #[serde(rename = "borderWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "lineWidth", skip_serializing_if = "Option::is_none")]
    pub line_width: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "armLength", skip_serializing_if = "Option::is_none")]
    pub arm_length: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "armLengthRatio", skip_serializing_if = "Option::is_none")]
    pub arm_length_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<FinancialElements>,
}

/// An option that takes only `false`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(try_from = "bool", into = "bool")]
pub struct FalseOnly;

impl TryFrom<bool> for FalseOnly {
    type Error = &'static str;

    fn try_from(value: bool) -> Result<Self, Self::Error> {
        if value {
            Err("only false is accepted")
        } else {
            Ok(Self)
        }
    }
}

impl From<FalseOnly> for bool {
    fn from(_: FalseOnly) -> Self {
        false
    }
}

impl JsonSchema for FalseOnly {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "FalseOnly".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "boolean", "const": false })
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinancialData {
    pub datasets: Vec<FinancialDataset>,
}

/// One candlestick / OHLC series. Datasets of other types cannot be mixed in.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinancialDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// chartjs-plugin-datalabels options for this dataset: `false` hides its labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datalabels: Option<DatasetDataLabels>,
    /// The chart's own type, if given (it must match the chart's `type`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub dataset_type: Option<FinancialDatasetType>,
    pub data: Vec<FinancialPoint>,
    /// Leaves the dataset out of the chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Candlestick: one color for every direction, or colors by direction. OHLC: colors by
    /// direction (a string leaves the defaults).
    #[serde(rename = "borderColors", skip_serializing_if = "Option::is_none")]
    pub border_colors: Option<FinancialColorsSpec>,
    /// Candlestick body colors by direction. An unchanged body always takes the default.
    #[serde(rename = "backgroundColors", skip_serializing_if = "Option::is_none")]
    pub background_colors: Option<FinancialColorsSpec>,
    /// Candlestick outline width (default 1). OHLC marks are always 2 px wide.
    #[serde(rename = "borderWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    /// Legend box fill.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Legend box outline.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Fraction of the time slot the group of marks takes (default: 0.8).
    #[serde(rename = "categoryPercentage", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub category_percentage: Option<f64>,
    /// Fraction of each mark's slot it takes (default: 0.9).
    #[serde(rename = "barPercentage", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub bar_percentage: Option<f64>,
    /// Accepted and ignored, as by the OHLC element (it reads these from itself).
    #[serde(rename = "lineWidth", skip_serializing_if = "Option::is_none")]
    pub line_width: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "armLength", skip_serializing_if = "Option::is_none")]
    pub arm_length: Option<f64>,
    /// Accepted and ignored, as by the OHLC element.
    #[serde(rename = "armLengthRatio", skip_serializing_if = "Option::is_none")]
    pub arm_length_ratio: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FinancialDatasetType {
    Candlestick,
    Ohlc,
}

/// A datum read with parsing off: `x` is epoch milliseconds.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinancialPoint {
    pub x: f64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
}

/// One color, or colors by direction.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FinancialColorsSpec {
    Single(ColorString),
    Directional(FinancialDirectionalColors),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinancialDirectionalColors {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchanged: Option<ColorString>,
}

// ────────────────────────────────────────────────
// Bar chart
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BarSpec {
    pub data: BarData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<BarOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BarData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    /// Labels of a horizontal category scale, used ahead of `labels`.
    #[serde(rename = "xLabels", default, skip_serializing_if = "Option::is_none")]
    pub x_labels: Option<Vec<String>>,
    /// Labels of a vertical category scale, used ahead of `labels`.
    #[serde(rename = "yLabels", default, skip_serializing_if = "Option::is_none")]
    pub y_labels: Option<Vec<String>>,
    pub datasets: Vec<BarDataset>,
}

/// Chart.js `borderSkipped`: `false` skips no edge, `true` every edge, or one named edge.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum BorderSkipped {
    Flag(bool),
    Edge(BorderSkippedEdge),
}

/// A bar edge for `borderSkipped`. `start`/`end` are the bar's base and head; `middle`
/// skips the edges that touch other bars of a stack.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BorderSkippedEdge {
    Start,
    End,
    Middle,
    Bottom,
    Left,
    Top,
    Right,
}

/// Per-bar corner radii in pixels. An object can override individual corners.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
pub enum BorderRadius {
    Pixels(#[schemars(range(min = 0.0))] f64),
    Corners(BorderRadiusCorners),
}

/// Optional radii for individual corners of a bar.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BorderRadiusCorners {
    #[schemars(range(min = 0.0))]
    pub top_left: Option<f64>,
    #[schemars(range(min = 0.0))]
    pub top_right: Option<f64>,
    #[schemars(range(min = 0.0))]
    pub bottom_left: Option<f64>,
    #[schemars(range(min = 0.0))]
    pub bottom_right: Option<f64>,
}

/// Bar dataset. Supports mixed bar+line charts via the per-dataset `type` field.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BarDataset {
    /// chartjs-plugin-datalabels options for this dataset: `false` hides its labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datalabels: Option<DatasetDataLabels>,
    /// Value scale id this dataset is drawn against (Chart.js multi-axis). Defaults to the
    /// first declared y scale.
    #[serde(rename = "yAxisID", skip_serializing_if = "Option::is_none")]
    pub y_axis_id: Option<String>,
    /// Index scale id. Only `x` is supported.
    #[serde(rename = "xAxisID", skip_serializing_if = "Option::is_none")]
    pub x_axis_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Leaves the dataset out of the chart (scales, slots, stacks and drawing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Drawing order for mixed bar+line charts. Higher values are painted behind lower values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<f64>,
    /// Per-dataset chart type for mixed charts. Scatter and bubble datasets sit at category
    /// positions: their point `x` names a label (or falls back to the data index).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub dataset_type: Option<CategoryDatasetType>,
    /// Stack group id. Datasets with the same id share a stack.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    /// Fraction of the category slot occupied by the group of bars (default: 0.8).
    #[serde(rename = "categoryPercentage", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub category_percentage: Option<f64>,
    /// Fraction of each bar slot occupied by the bar (default: 0.9).
    #[serde(rename = "barPercentage", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub bar_percentage: Option<f64>,
    /// Fixed bar thickness in pixels, or `"flex"` for category-derived sizing.
    #[serde(rename = "barThickness", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub bar_thickness: Option<BarThickness>,
    /// Upper bound for this dataset's bar thickness in pixels.
    #[serde(rename = "maxBarThickness", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub max_bar_thickness: Option<f64>,
    /// Minimum rendered length along the value axis in pixels.
    #[serde(rename = "minBarLength", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub min_bar_length: Option<f64>,
    /// Value the bars start from instead of zero (floating bars keep their own start).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    /// Bar edge left square (default `"start"`, the base).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_skipped: Option<BorderSkipped>,
    /// `false` centres the bars on their category instead of giving each its own slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grouped: Option<bool>,
    /// Leave no slot for datasets without a value at a category.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_null: Option<bool>,
    /// Corner radius in pixels. Corner objects override specific corners.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<BorderRadius>,
    pub data: CategoryData,
    /// Keys that name each object datum's coordinates (dot paths reach nested fields).
    /// Overrides `options.parsing` key by key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsing: Option<ObjectParsing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "f64")]
    pub tension: Option<f64>,
    /// Cubic interpolation mode for line overrides in mixed charts.
    #[serde(
        rename = "cubicInterpolationMode",
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "CubicMode")]
    pub cubic_interpolation_mode: Option<CubicMode>,
    /// Joins a line dataset across missing values (bar datasets ignore it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_gaps: Option<bool>,
    /// Steps a line dataset (bar datasets ignore it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stepped: Option<Stepped>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<LineFillSpec>,
    /// Point radius of line and scatter datasets, one value or one per point (bubbles use
    /// each point's `r` and fall back to it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_radius: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_style: Option<ScalarOrArray<DatasetPointStyle>>,
    /// Point marker rotation in degrees, one value or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_rotation: Option<ScalarOrArray<f64>>,
    /// How the dataset line ends (default `butt`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<BorderCapStyle>,
    /// How the dataset line's segments meet (default `miter`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<BorderJoinStyle>,
    /// Fill of the point markers (defaults to `backgroundColor`), one color or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_background_color: Option<ScalarOrArray<ColorString>>,
    /// Outline color of the point markers (defaults to `borderColor`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_color: Option<ScalarOrArray<ColorString>>,
    /// Outline width of the point markers (defaults to `borderWidth`, else 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_width: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_line: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_border_dash",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<NonNegativeDashValue>", length(max = crate::guard::MAX_BORDER_DASH_ELEMENTS))]
    pub border_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CategoryDatasetType {
    Bar,
    Line,
    Scatter,
    Bubble,
}

/// The data of a bar / line chart dataset: values or objects in order, or an object keyed
/// by the index-scale value (`{"Jan": 10, "Feb": 20}`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, PartialEq)]
#[serde(untagged)]
pub enum CategoryData {
    Items(Vec<CategoryDatum>),
    /// Keys keep their written order (`preserve_order`), as Chart.js reads them.
    Keyed(serde_json::Map<String, serde_json::Value>),
}

/// One value of a bar / line chart dataset: a number (or null), or an object. A point
/// object's `x` names its category (`y` with `indexAxis: "y"`); other objects are read
/// through the `parsing` keys.
#[derive(Serialize, Deserialize, JsonSchema, Debug, PartialEq)]
#[serde(untagged)]
pub enum CategoryDatum {
    Value(Option<f64>),
    Point(CategoryPoint),
    Record(serde_json::Map<String, serde_json::Value>),
}

/// Chart.js `parsing` of bar / line object data: `false` (pre-parsed data) is not
/// supported yet, `true` keeps the default keys.
#[derive(Serialize, Deserialize, JsonSchema, Debug, PartialEq)]
#[serde(untagged)]
pub enum ObjectParsing {
    Enabled(bool),
    Keys(ObjectParsingKeys),
}

/// The keys of each datum's coordinates, per axis direction (default `x` / `y`). A dot
/// separates nested keys; `\.` is a literal dot.
#[derive(Serialize, Deserialize, JsonSchema, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObjectParsingKeys {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_axis_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_axis_key: Option<String>,
}

/// A scatter / bubble point on a category chart.
#[derive(Serialize, Deserialize, JsonSchema, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CategoryPoint {
    /// A category label, or a number that falls back to the point's data index.
    pub x: CategoryX,
    pub y: f64,
    /// Bubble radius in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r: Option<f64>,
    /// Text chartjs-plugin-datalabels shows for this datum.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The `x` of a point on a category chart.
#[derive(Serialize, Deserialize, JsonSchema, Debug, PartialEq)]
#[serde(untagged)]
pub enum CategoryX {
    Label(String),
    Index(f64),
}

/// Per-dataset chart type on a scatter or bubble chart.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PointDatasetType {
    Scatter,
    Bubble,
    /// A scatter dataset that shows its line (3px) by default.
    Line,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BarOptions {
    #[serde(rename = "indexAxis", skip_serializing_if = "Option::is_none")]
    pub index_axis: Option<IndexAxis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<BarPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<BarScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    /// Chart-wide `parsing` keys for bar / line object data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsing: Option<ObjectParsing>,
    /// Element defaults for the options a dataset leaves unset (Chart.js `options.elements`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<ElementsOptions>,
    /// Fill color of every element no dataset or element default colors.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Border color of every element no dataset or element default colors.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default text color (Chart.js `options.color`). The legend labels and the legend
    /// title use it when they leave `color` unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it (text falls back to
    /// `Chart.defaults.font`), so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
pub enum BarThickness {
    Pixels(f64),
    Mode(BarThicknessMode),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BarThicknessMode {
    Flex,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum IndexAxis {
    X,
    Y,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct BarPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<PluginOption<LegendPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datalabels: Option<PluginOption<DataLabelsOptions>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimation: Option<PluginOption<DecimationPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<ColorsPluginOption>,
    /// chartjs-plugin-annotation: line, box, label, point, ellipse and polygon annotations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotation: Option<PluginOption<AnnotationPlugin>>,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
pub struct BarScales {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<AxisOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<AxisOptions>,
    /// Further value scales by id (Chart.js multi-axis), for vertical bar, line and mixed
    /// charts. Datasets pick one with `yAxisID`; `position` puts it on the left or right.
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, AxisOptions>,
}

// ────────────────────────────────────────────────
// Element defaults (options.elements)
// ────────────────────────────────────────────────

/// Element defaults a dataset falls back to for the options it leaves unset (Chart.js
/// `options.elements`). A dataset's own value wins; the root `backgroundColor` /
/// `borderColor` come after these. Values are single values, not per-datum arrays.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct ElementsOptions {
    /// Point markers of line, radar, scatter and bubble datasets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<PointElementOptions>,
    /// The line of line and radar datasets (and scatter datasets that show it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<LineElementOptions>,
    /// Bars of bar datasets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar: Option<BarElementOptions>,
    /// Slices of pie, doughnut and polarArea datasets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arc: Option<ArcElementOptions>,
    /// chartjs-plugin-annotation: options every box annotation falls back to, after its own
    /// and before the type's defaults.
    #[serde(rename = "boxAnnotation", skip_serializing_if = "Option::is_none")]
    pub box_annotation: Option<Box<crate::schema::common::AnnotationOptions>>,
    /// The same for ellipse annotations.
    #[serde(rename = "ellipseAnnotation", skip_serializing_if = "Option::is_none")]
    pub ellipse_annotation: Option<Box<crate::schema::common::AnnotationOptions>>,
    /// The same for label annotations.
    #[serde(rename = "labelAnnotation", skip_serializing_if = "Option::is_none")]
    pub label_annotation: Option<Box<crate::schema::common::AnnotationOptions>>,
    /// The same for line annotations.
    #[serde(rename = "lineAnnotation", skip_serializing_if = "Option::is_none")]
    pub line_annotation: Option<Box<crate::schema::common::AnnotationOptions>>,
    /// The same for point annotations.
    #[serde(rename = "pointAnnotation", skip_serializing_if = "Option::is_none")]
    pub point_annotation: Option<Box<crate::schema::common::AnnotationOptions>>,
    /// The same for polygon annotations.
    #[serde(rename = "polygonAnnotation", skip_serializing_if = "Option::is_none")]
    pub polygon_annotation: Option<Box<crate::schema::common::AnnotationOptions>>,
}

/// `options.elements.point`. A line dataset's own `pointBackgroundColor` or
/// `backgroundColor` (and so on) wins over these.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PointElementOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    /// Marker radius in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_style: Option<DatasetPointStyle>,
    /// Marker rotation in degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
}

/// `options.elements.line`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LineElementOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_border_dash",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<NonNegativeDashValue>", length(max = crate::guard::MAX_BORDER_DASH_ELEMENTS))]
    pub border_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<BorderCapStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<BorderJoinStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<LineFillSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stepped: Option<Stepped>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cubic_interpolation_mode: Option<CubicMode>,
    /// Joins the line across missing values when truthy (a number counts as `true` here;
    /// only a dataset's own number limits the gap length).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_gaps: Option<ElementSpanGaps>,
}

/// `options.elements.line.spanGaps`: a flag, or a number read by its truthiness.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ElementSpanGaps {
    Flag(bool),
    Number(f64),
}

/// `options.elements.bar`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BarElementOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_skipped: Option<BorderSkipped>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<BorderRadius>,
}

/// `options.elements.arc`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArcElementOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    /// How far each slice is pushed out from the center, in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<SchemaArcBorderRadius>,
}

// ────────────────────────────────────────────────
// Line chart
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineSpec {
    pub data: LineData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<LineOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    /// Labels of a horizontal category scale, used ahead of `labels`.
    #[serde(rename = "xLabels", default, skip_serializing_if = "Option::is_none")]
    pub x_labels: Option<Vec<String>>,
    /// Labels of a vertical category scale, used ahead of `labels`.
    #[serde(rename = "yLabels", default, skip_serializing_if = "Option::is_none")]
    pub y_labels: Option<Vec<String>>,
    pub datasets: Vec<LineDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LineDataset {
    /// chartjs-plugin-datalabels options for this dataset: `false` hides its labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datalabels: Option<DatasetDataLabels>,
    /// Value scale id this dataset is drawn against (Chart.js multi-axis). Defaults to the
    /// first declared y scale.
    #[serde(rename = "yAxisID", skip_serializing_if = "Option::is_none")]
    pub y_axis_id: Option<String>,
    /// Index scale id. Only `x` is supported.
    #[serde(rename = "xAxisID", skip_serializing_if = "Option::is_none")]
    pub x_axis_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Leaves the dataset out of the chart (scales, slots, stacks and drawing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Drawing order for mixed bar+line charts. Higher values are painted behind lower values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<f64>,
    /// Stack group id. Datasets with the same id share a stack.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    /// Per-dataset chart type for mixed charts. Scatter and bubble datasets sit at category
    /// positions: their point `x` names a label (or falls back to the data index).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub dataset_type: Option<CategoryDatasetType>,
    /// Fraction of the category slot occupied by the group of bars (default: 0.8).
    #[serde(rename = "categoryPercentage", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub category_percentage: Option<f64>,
    /// Fraction of each bar slot occupied by the bar (default: 0.9).
    #[serde(rename = "barPercentage", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub bar_percentage: Option<f64>,
    /// Fixed bar thickness in pixels, or "flex" for category-derived sizing.
    #[serde(rename = "barThickness", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub bar_thickness: Option<BarThickness>,
    /// Upper bound for this dataset's bar thickness in pixels.
    #[serde(rename = "maxBarThickness", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub max_bar_thickness: Option<f64>,
    /// Minimum rendered length along the value axis in pixels.
    #[serde(rename = "minBarLength", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub min_bar_length: Option<f64>,
    /// Value the bars start from instead of zero (floating bars keep their own start).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    /// Bar edge left square (default `"start"`, the base).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_skipped: Option<BorderSkipped>,
    /// `false` centres the bars on their category instead of giving each its own slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grouped: Option<bool>,
    /// Leave no slot for datasets without a value at a category.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_null: Option<bool>,
    /// Corner radius in pixels for bar datasets in mixed charts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<BorderRadius>,
    pub data: CategoryData,
    /// Keys that name each object datum's coordinates (dot paths reach nested fields).
    /// Overrides `options.parsing` key by key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsing: Option<ObjectParsing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "f64")]
    pub tension: Option<f64>,
    /// Cubic interpolation mode. `monotone` preserves the direction of adjacent segments.
    #[serde(
        rename = "cubicInterpolationMode",
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "CubicMode")]
    pub cubic_interpolation_mode: Option<CubicMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_gaps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stepped: Option<Stepped>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<LineFillSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_radius: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_style: Option<ScalarOrArray<DatasetPointStyle>>,
    /// Point marker rotation in degrees, one value or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_rotation: Option<ScalarOrArray<f64>>,
    /// How the dataset line ends (default `butt`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<BorderCapStyle>,
    /// How the dataset line's segments meet (default `miter`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<BorderJoinStyle>,
    /// How far the dataset may draw past the chart area, in pixels: one number for every
    /// side, `false` for no clipping, or per side. Without it, sides whose scale sets
    /// `min`/`max` clip at the chart area and the others leave room for the line and points.
    #[serde(
        default,
        deserialize_with = "deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub clip: Option<DatasetClip>,
    /// Fill of the point markers (defaults to `backgroundColor`), one color or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_background_color: Option<ScalarOrArray<ColorString>>,
    /// Outline color of the point markers (defaults to `borderColor`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_color: Option<ScalarOrArray<ColorString>>,
    /// Outline width of the point markers (defaults to `borderWidth`, else 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_width: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_line: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_border_dash",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<NonNegativeDashValue>", length(max = crate::guard::MAX_BORDER_DASH_ELEMENTS))]
    pub border_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
}

/// Dataset point style. `false` disables drawing point markers.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(untagged)]
pub enum DatasetPointStyle {
    Named(LegendPointStyle),
    Disabled(PointStyleDisabled),
}

/// Schema marker for Chart.js's `pointStyle: false` value.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(try_from = "bool", into = "bool")]
pub struct PointStyleDisabled;

impl TryFrom<bool> for PointStyleDisabled {
    type Error = &'static str;

    fn try_from(value: bool) -> Result<Self, Self::Error> {
        if value {
            Err("pointStyle only accepts false as a boolean")
        } else {
            Ok(Self)
        }
    }
}

impl From<PointStyleDisabled> for bool {
    fn from(_: PointStyleDisabled) -> Self {
        false
    }
}

impl JsonSchema for PointStyleDisabled {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PointStyleDisabled".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "boolean",
            "const": false,
            "description": "Explicit `false` disables dataset point markers."
        })
    }
}

struct NonNegativeDashValue;

impl JsonSchema for NonNegativeDashValue {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NonNegativeDashValue".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "number", "minimum": 0.0 })
    }
}

fn deserialize_optional_border_dash<'de, D>(deserializer: D) -> Result<Option<Vec<f64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values = Option::<Vec<f64>>::deserialize(deserializer)?;
    if values
        .as_ref()
        .is_some_and(|values| values.len() > crate::guard::MAX_BORDER_DASH_ELEMENTS)
    {
        return Err(serde::de::Error::custom(format!(
            "borderDash must contain at most {} numbers",
            crate::guard::MAX_BORDER_DASH_ELEMENTS
        )));
    }
    if values.as_ref().is_some_and(|values| {
        values
            .iter()
            .any(|value| !value.is_finite() || *value < 0.0)
    }) {
        return Err(serde::de::Error::custom(
            "borderDash values must be finite and non-negative",
        ));
    }
    Ok(values)
}

/// Chart.js `borderCapStyle`: how the dataset line ends.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BorderCapStyle {
    Butt,
    Round,
    Square,
}

/// Chart.js dataset `clip`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
pub enum DatasetClip {
    /// Pixels past every side of the chart area, or `false` for no clipping (`true` clips at
    /// the area).
    All(ClipValue),
    /// `null`: every side clips at the chart area (unlike an omitted `clip`, whose default
    /// depends on the scale bounds).
    Null,
    /// One value per side.
    Sides {
        left: ClipValue,
        top: ClipValue,
        right: ClipValue,
        bottom: ClipValue,
    },
}

/// One side of a Chart.js dataset `clip`: pixels past the chart area, or a boolean.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
pub enum ClipValue {
    Pixels(f64),
    Flag(bool),
}

/// Chart.js `borderJoinStyle`: how the dataset line's segments meet.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BorderJoinStyle {
    Miter,
    Round,
    Bevel,
}

/// Cubic line interpolation algorithm from Chart.js.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CubicMode {
    Default,
    Monotone,
}

pub(crate) fn deserialize_optional_non_null<'de, D, T>(
    deserializer: D,
) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Line stepping setting: a boolean or one of Chart.js's named step modes.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Stepped {
    Bool(bool),
    Mode(SteppedMode),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SteppedMode {
    Before,
    After,
    Middle,
}

/// Area fill setting: `true`/`false` or a mode string (e.g. `"origin"`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FillSpec {
    Bool(bool),
    Mode(String),
}

/// Line area fill target and optional colors for the two sides of another line.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum LineFillSpec {
    Bool(bool),
    Index(f64),
    Mode(String),
    Value(FillValue),
    Colors(FillWithColors),
}

/// A value target for a line area fill.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FillValue {
    pub value: f64,
}

/// A fill target with optional colors above and below its line.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FillWithColors {
    pub target: FillTargetSpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub above: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub below: Option<ColorString>,
}

/// A line fill target accepted inside `FillWithColors`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FillTargetSpec {
    Bool(bool),
    Index(f64),
    Mode(String),
    Value(FillValue),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<BarPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<BarScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    /// Chart-wide `parsing` keys for bar / line object data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsing: Option<ObjectParsing>,
    /// Element defaults for the options a dataset leaves unset (Chart.js `options.elements`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<ElementsOptions>,
    /// Fill color of every element no dataset or element default colors.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Border color of every element no dataset or element default colors.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default text color (Chart.js `options.color`). The legend labels and the legend
    /// title use it when they leave `color` unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it (text falls back to
    /// `Chart.defaults.font`), so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

/// Plugin options shared by chart types that have no scales (pie, doughnut, radar).
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct CommonPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<PluginOption<LegendPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datalabels: Option<PluginOption<DataLabelsPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimation: Option<PluginOption<DecimationPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<ColorsPluginOption>,
}

/// gauge / radialGauge が受け付ける plugins(title/subtitle のみ)。
/// 単一ゲージには凡例が描けないため legend は非公開(datalabels も非対応)。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct GaugePlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
}

/// progress バーには凡例が描けないため legend は非公開。datalabels は % 表示制御に使用。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct ProgressPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datalabels: Option<PluginOption<DataLabelsPlugin>>,
}

// ────────────────────────────────────────────────
// Pie and doughnut charts
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PieSpec {
    pub data: PieArcData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<PieOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PieData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    pub datasets: Vec<PieDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PieDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    /// Outline width of each arc (default 2); an array gives one per data index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<ScalarOrArray<f64>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PieArcData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    pub datasets: Vec<PieArcDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PieArcDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Leaves the dataset out of the chart (scales, slots, stacks and drawing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    /// Outline width of each arc (default 2); an array gives one per data index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<ScalarOrArray<SchemaArcBorderRadius>>,
}

/// Chart.js arc border radius: uniform pixels or independently rounded corners.
#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SchemaArcBorderRadius {
    Pixels(f64),
    Corners(SchemaArcBorderRadiusCorners),
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SchemaArcBorderRadiusCorners {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outer_start: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outer_end: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner_start: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner_end: Option<f64>,
}

/// Chart.js `options.cutout`: a pixel value or a percentage string.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SchemaPieCutout {
    Pixels(f64),
    Percent(SchemaPieCutoutPercent),
}

/// A finite numeric percentage ending in `%`.
///
/// The JSON Schema pattern is conservative because JSON Schema cannot check whether a parsed
/// number is a finite `f64`.
#[derive(Serialize, JsonSchema)]
#[serde(transparent)]
#[schemars(transparent)]
pub struct SchemaPieCutoutPercent(
    #[schemars(regex(
        pattern = r"^[+-]?(?:(?:0*[0-9]{1,308}(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?0+)?|(?:0*[0-9](?:\.[0-9]*)?|\.[0-9]+)[eE](?:-[0-9]+|\+?0*(?:[0-9]{1,2}|[12][0-9]{2}|30[0-7]))|(?:0*0(?:\.[0-9]*)?|0*1(?:\.(?:0*|[0-6][0-9]*|70*|7[0-8][0-9]*|790*|79[0-6][0-9]*|7970*|797[0-5][0-9]*|79760*|7976[0-8][0-9]*|797690*|79769[0-2][0-9]*|7976930*|797693[0-0][0-9]*|79769310*|7976931[0-2][0-9]*|797693130*|79769313[0-3][0-9]*|7976931340*|797693134[0-7][0-9]*|79769313480*|7976931348[0-5][0-9]*|797693134860*|79769313486[0-1][0-9]*|7976931348620*|797693134862[0-2][0-9]*|79769313486230*|7976931348623[0-0][0-9]*|797693134862310*|79769313486231[0-4][0-9]*|7976931348623150*|797693134862315[0-6][0-9]*|79769313486231570*))?|\.[0-9]+)[eE]\+?0*308)%$"
    ))]
    String,
);

impl<'de> Deserialize<'de> for SchemaPieCutoutPercent {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Error;

        let value = String::deserialize(deserializer)?;
        let percent = value
            .strip_suffix('%')
            .and_then(|number| number.parse::<f64>().ok())
            .filter(|number| number.is_finite());
        if percent.is_some() {
            Ok(Self(value))
        } else {
            Err(D::Error::custom(
                "cutout percentage must be a finite number followed by '%'",
            ))
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PieOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cutout: Option<SchemaPieCutout>,
    /// Starting angle in degrees; 0 begins at 12 o'clock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    /// Clockwise sweep in degrees. Defaults to a full circle (360).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circumference: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<CommonPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    /// Element defaults for the options a dataset leaves unset (Chart.js `options.elements`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<ElementsOptions>,
    /// Fill color of every element no dataset or element default colors.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Border color of every element no dataset or element default colors.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default text color (Chart.js `options.color`). The legend labels and the legend
    /// title use it when they leave `color` unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it (text falls back to
    /// `Chart.defaults.font`), so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

// ────────────────────────────────────────────────
// PolarArea chart
// Pie とデータ形状は共通(PieData を再利用)だが r スケールを持つため
// options を分けている。PieOptions に scales を足すと pie/doughnut が
// 黙って scales を受理してしまい "schema 受理 → 効かない" パリティ破れになる。
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolarAreaSpec {
    pub data: PieData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<PolarAreaOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolarAreaOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<CommonPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<RadialLinearScales>,
    /// Element defaults for the options a dataset leaves unset (Chart.js `options.elements`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<ElementsOptions>,
    /// Fill color of every element no dataset or element default colors.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Border color of every element no dataset or element default colors.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default text color (Chart.js `options.color`). The legend labels and the legend
    /// title use it when they leave `color` unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it (text falls back to
    /// `Chart.defaults.font`), so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

// ────────────────────────────────────────────────
// Scatter chart
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScatterSpec {
    pub data: ScatterData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<XYOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScatterData {
    pub datasets: Vec<ScatterDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScatterDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Leaves the dataset out of the chart (scales, slots, stacks and drawing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Per-dataset type: `"bubble"` sizes points by `r`, `"line"` shows the line.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub dataset_type: Option<PointDatasetType>,
    pub data: Vec<XYRPoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_radius: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_style: Option<ScalarOrArray<DatasetPointStyle>>,
    /// Point marker rotation in degrees, one value or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_rotation: Option<ScalarOrArray<f64>>,
    /// How the dataset line ends (default `butt`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<BorderCapStyle>,
    /// How the dataset line's segments meet (default `miter`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<BorderJoinStyle>,
    /// Fill of the point markers (defaults to `backgroundColor`), one color or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_background_color: Option<ScalarOrArray<ColorString>>,
    /// Outline color of the point markers (defaults to `borderColor`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_color: Option<ScalarOrArray<ColorString>>,
    /// Outline width of the point markers (defaults to `borderWidth`, else 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_width: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_line: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_border_dash",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<NonNegativeDashValue>", length(max = crate::guard::MAX_BORDER_DASH_ELEMENTS))]
    pub border_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XYPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XYOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<CommonPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<BarScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    /// Element defaults for the options a dataset leaves unset (Chart.js `options.elements`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<ElementsOptions>,
    /// Fill color of every element no dataset or element default colors.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Border color of every element no dataset or element default colors.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default text color (Chart.js `options.color`). The legend labels and the legend
    /// title use it when they leave `color` unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it (text falls back to
    /// `Chart.defaults.font`), so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

// ────────────────────────────────────────────────
// Bubble chart
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BubbleSpec {
    pub data: BubbleData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<XYOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BubbleData {
    pub datasets: Vec<BubbleDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BubbleDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Leaves the dataset out of the chart (scales, slots, stacks and drawing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Per-dataset type: `"scatter"` and `"line"` datasets use `pointRadius` instead of `r`.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub dataset_type: Option<PointDatasetType>,
    pub data: Vec<XYRPoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    /// Point radius of scatter and line datasets, one value or one per point (bubbles use
    /// each point's `r` and fall back to it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_radius: Option<ScalarOrArray<f64>>,
    /// Point style of scatter and line datasets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_style: Option<ScalarOrArray<DatasetPointStyle>>,
    /// Point marker rotation in degrees, one value or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_rotation: Option<ScalarOrArray<f64>>,
    /// How the dataset line ends (default `butt`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<BorderCapStyle>,
    /// How the dataset line's segments meet (default `miter`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<BorderJoinStyle>,
    /// Fill of the point markers (defaults to `backgroundColor`), one color or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_background_color: Option<ScalarOrArray<ColorString>>,
    /// Outline color of the point markers (defaults to `borderColor`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_color: Option<ScalarOrArray<ColorString>>,
    /// Outline width of the point markers (defaults to `borderWidth`, else 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_width: Option<ScalarOrArray<f64>>,
    /// Whether a scatter or line dataset connects its points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_line: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_border_dash",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<NonNegativeDashValue>", length(max = crate::guard::MAX_BORDER_DASH_ELEMENTS))]
    pub border_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XYRPoint {
    pub x: f64,
    pub y: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r: Option<f64>,
}

// ────────────────────────────────────────────────
// Radar chart
// ────────────────────────────────────────────────

// Radar / polarArea 共有の radial linear scale。cartesian AxisOptions とは別立て:
// radial では意味を持たない stacked / offset / title / grid を混ぜない。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RadialLinearAxisOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub begin_at_zero: Option<bool>,
    /// Room added past the data range: a value in data units, or a percentage of half the
    /// range such as `"5%"`. An explicit `min` / `max` is kept.
    #[serde(
        default,
        deserialize_with = "super::common::deserialize_lenient_grace",
        skip_serializing_if = "Option::is_none"
    )]
    pub grace: Option<super::common::AxisGraceOption>,
    /// Draw the scale (default `true`). `false` keeps the domain but draws no grid,
    /// angle lines, point labels or tick labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Put the largest value at the center (default `false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    /// Angle in degrees, clockwise from the top, of the first category (default 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_angle: Option<f64>,
    /// Lines from the center to each category (radar default on, polarArea off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_lines: Option<RadialAngleLinesOptions>,
    /// The rings at each tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<RadialGridOptions>,
    /// The category labels around the scale (radar default on, polarArea off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_labels: Option<RadialPointLabelsOptions>,
    /// Tick generation and the tick labels along the first spoke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks: Option<RadialTicksOptions>,
}

/// `scales.r.angleLines`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct RadialAngleLinesOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Line color (default `rgba(0,0,0,0.1)`, Chart.js `borderColor`; `grid.color` does not
    /// apply).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Line width in pixels (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_width: Option<f64>,
}

/// `scales.r.grid`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct RadialGridOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Ring color (default `rgba(0,0,0,0.1)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Ring width in pixels (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_width: Option<f64>,
    /// Circles instead of polygons (radar default `false`, polarArea `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circular: Option<bool>,
}

/// `scales.r.pointLabels`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct RadialPointLabelsOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Label color (default `#666`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Label font; `size` (default 10), `family`, `weight` and `style` are drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Gap in pixels between the scale and the labels (default 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<f64>,
    /// Put the labels between the angle lines (default `false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center_point_labels: Option<bool>,
    /// Box color behind each label (default none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_color: Option<ColorString>,
    /// Room in pixels around the label inside its box (default 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_padding: Option<f64>,
}

/// `scales.r.ticks`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct RadialTicksOptions {
    /// Draw the tick labels (default `true`). `false` also frees their room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_ticks_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precision: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<super::common::NumberFormatOptions>,
    /// Label color (default `#666`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Label font; `size` (default 12), `family`, `weight` and `style` are drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Draw a box behind each label (default `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_label_backdrop: Option<bool>,
    /// Box color (default `rgba(255,255,255,0.75)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_color: Option<ColorString>,
    /// Room in pixels around the label inside its box (default 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_padding: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RadialLinearScales {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<RadialLinearAxisOptions>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RadarSpec {
    pub data: RadarData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<RadarOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RadarData {
    pub labels: Vec<String>,
    pub datasets: Vec<RadarDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RadarDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<FillSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_radius: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_style: Option<ScalarOrArray<DatasetPointStyle>>,
    /// Point marker rotation in degrees, one value or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_rotation: Option<ScalarOrArray<f64>>,
    /// How the dataset line ends (default `butt`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<BorderCapStyle>,
    /// How the dataset line's segments meet (default `miter`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<BorderJoinStyle>,
    /// Fill of the point markers (defaults to `backgroundColor`), one color or one per point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_background_color: Option<ScalarOrArray<ColorString>>,
    /// Outline color of the point markers (defaults to `borderColor`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_color: Option<ScalarOrArray<ColorString>>,
    /// Outline width of the point markers (defaults to `borderWidth`, else 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_border_width: Option<ScalarOrArray<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_line: Option<bool>,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_border_dash",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<NonNegativeDashValue>", length(max = crate::guard::MAX_BORDER_DASH_ELEMENTS))]
    pub border_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RadarOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<CommonPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<RadialLinearScales>,
    /// Element defaults for the options a dataset leaves unset (Chart.js `options.elements`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<ElementsOptions>,
    /// Fill color of every element no dataset or element default colors.
    #[serde(rename = "backgroundColor", skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Border color of every element no dataset or element default colors.
    #[serde(rename = "borderColor", skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default text color (Chart.js `options.color`). The legend labels and the legend
    /// title use it when they leave `color` unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it (text falls back to
    /// `Chart.defaults.font`), so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

// ────────────────────────────────────────────────
// Matrix chart
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatrixSpec {
    pub data: MatrixData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<MatrixOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatrixData {
    /// Labels of the category scales.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<MatrixCoordinate>>,
    /// Labels of a horizontal category scale, used ahead of `labels`.
    #[serde(rename = "xLabels", default, skip_serializing_if = "Option::is_none")]
    pub x_labels: Option<Vec<MatrixCoordinate>>,
    /// Labels of a vertical category scale, used ahead of `labels`.
    #[serde(rename = "yLabels", default, skip_serializing_if = "Option::is_none")]
    pub y_labels: Option<Vec<MatrixCoordinate>>,
    pub datasets: Vec<MatrixDataset>,
}

/// One rectangle per datum. Arrays give one value per datum. Everything except the
/// background color applies to charts with scales only (see `options.scales`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub data: Vec<MatrixPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    /// Border width in px (default 0), drawn inside the rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<ScalarOrArray<MatrixBorderWidth>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<ScalarOrArray<BorderRadius>>,
    /// Width in px (default 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<ScalarOrArray<f64>>,
    /// Height in px (default 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<ScalarOrArray<f64>>,
    /// Which part of the rectangle sits on the datum's x position (default `center`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_x: Option<ScalarOrArray<MatrixAnchorX>>,
    /// Which part of the rectangle sits on the datum's y position (default `center`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_y: Option<ScalarOrArray<MatrixAnchorY>>,
}

/// Defaults of the rectangles' options.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixElementOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    /// Border width in px (default 0), drawn inside the rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<ScalarOrArray<MatrixBorderWidth>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_radius: Option<ScalarOrArray<BorderRadius>>,
    /// Width in px (default 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<ScalarOrArray<f64>>,
    /// Height in px (default 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<ScalarOrArray<f64>>,
    /// Which part of the rectangle sits on the datum's x position (default `center`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_x: Option<ScalarOrArray<MatrixAnchorX>>,
    /// Which part of the rectangle sits on the datum's y position (default `center`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_y: Option<ScalarOrArray<MatrixAnchorY>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MatrixAnchorX {
    Left,
    Start,
    Center,
    Right,
    End,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MatrixAnchorY {
    Top,
    Start,
    Center,
    Bottom,
    End,
}

/// One border width, or one per side.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MatrixBorderWidth {
    Pixels(#[schemars(range(min = 0.0))] f64),
    Sides(MatrixBorderSides),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatrixBorderSides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
}

/// A position: a number, or a text naming a label or a date.
#[derive(Serialize, Deserialize, JsonSchema, Debug, PartialEq)]
#[serde(untagged)]
pub enum MatrixCoordinate {
    Number(f64),
    Text(String),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatrixPoint {
    pub x: Option<MatrixCoordinate>,
    pub y: Option<MatrixCoordinate>,
    /// The cell's value. It shades the cells of a chart without scales, where it is
    /// required; with scales, `backgroundColor` colors the cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<f64>,
}

/// Matrix axes. Naming a scale `type`, or numeric positions, places the cells like
/// chartjs-chart-matrix. Otherwise the texts in the data become the rows and columns of a
/// heat map shaded by `v`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct MatrixScales {
    /// Default: `linear` with `offset: true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<AxisOptions>,
    /// Default: `linear` with `reverse: true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<AxisOptions>,
}

/// Defaults of every dataset of a matrix chart (Chart.js `options.elements`).
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct MatrixElements {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matrix: Option<MatrixElementOptions>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatrixOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<MatrixScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<MatrixElements>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<MatrixPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
    /// Default text color (Chart.js `options.color`): colors the legend of a chart with
    /// scales. The heat map without scales draws no legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Chart.js `options.font`. Chart.js 4 draws no text with it (text falls back to
    /// `Chart.defaults.font`), so it changes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `options.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutOptions>,
}

/// matrix の plugins。`CommonPlugins` を流用すると `plugins.datalabels` を schema が受理するが、
/// matrix は datalabels を描画しない(parse_matrix は theme のみ消費)ため strict パーサ
/// (check_unknown_keys_matrix)は datalabels を弾く。schema 受理→strict 拒否の危険方向パリティ
/// 破れを避けて matrix 専用に定義し datalabels を契約から外す(sankey #87 と同型)。
/// title/subtitle/legend/decimation は schema・strict とも受理する(decimation は no-op)。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct MatrixPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<PluginOption<LegendPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimation: Option<PluginOption<DecimationPlugin>>,
}

// ────────────────────────────────────────────────
// Treemap chart (QuickChart / chartjs-chart-treemap)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreemapSpec {
    pub data: TreemapData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<TreemapOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreemapData {
    pub datasets: Vec<TreemapDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("oneOf" = [{"required": ["tree"]}, {"required": ["data"]}]))]
pub struct TreemapDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Hierarchical data: either a flat array of numbers, or an array of objects
    /// grouped via `key` + `groups`. Give exactly one of `tree` and `data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<TreemapTree>,
    /// chartjs-chart-treemap 5's name for `tree`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<TreemapTree>,
    /// Numeric property name to sum. Required when `tree` holds objects (strict
    /// parsing errors without it); ignored for a flat numeric `tree`. Modeled as
    /// optional here because the untagged number/object `tree` cannot express the
    /// conditional requirement in JSON Schema.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Grouping property names, outermost first, defining the hierarchy levels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<String>>,
    /// Fill of every rectangle (default: the palette's first color at half opacity).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Border color (default: the palette's first color).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Border width in px inside each rectangle (default 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    /// Gap in px around each rectangle (default 0.5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    /// Group captions at the top of each group (shown by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub captions: Option<TreemapTextOptions>,
    /// Leaf labels: name and value in the middle of each leaf (hidden by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<TreemapTextOptions>,
}

/// `captions` / `labels` of a treemap dataset.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreemapTextOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Text color (default black).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
}

/// `tree`: flat numeric array, or an array of data objects (grouped via `key`/`groups`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TreemapTree {
    Numbers(Vec<f64>),
    Objects(Vec<serde_json::Map<String, serde_json::Value>>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreemapOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<TreemapPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct TreemapPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    /// The legend lists the dataset (shown by default, as in Chart.js).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<PluginOption<LegendPlugin>>,
}

// ────────────────────────────────────────────────
// Progress bar chart (QuickChart-compatible)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgressSpec {
    pub data: ProgressData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<ProgressOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgressData {
    /// Per-bar names, one per value in the first dataset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    /// First dataset = per-bar values; optional second dataset = per-bar max (default 100).
    pub datasets: Vec<ProgressDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProgressDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgressOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<ProgressPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

// ────────────────────────────────────────────────
// Violin charts
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViolinSpec {
    pub data: ViolinData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<ViolinOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViolinData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    pub datasets: Vec<ViolinDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViolinDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Each category contains raw observations; null observations are ignored by KDE.
    pub data: Vec<Option<Vec<Option<f64>>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViolinOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<CommonPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<BarScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

// ────────────────────────────────────────────────
// Boxplot chart
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoxplotSpec {
    pub data: BoxplotData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<BoxplotOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoxplotData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    pub datasets: Vec<BoxplotDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoxplotDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Each data point is an array of samples (chartjs-chart-boxplot): the box shows their
    /// quartiles (R type 7), whiskers at the farthest samples within 1.5 IQR, outliers beyond
    /// them and the mean as a dot. A null sample counts as 0, as in the plugin; a null data
    /// point leaves its box out.
    pub data: Vec<Option<Vec<Option<f64>>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoxplotOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<CommonPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<BarScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

// ────────────────────────────────────────────────
// Sparkline chart (QuickChart-compatible)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SparklineSpec {
    pub data: SparklineData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<SparklineOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SparklineData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    pub datasets: Vec<SparklineDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SparklineDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<FillSpec>,
}

/// sparkline が受け付ける plugins。sparkline は title/legend/datalabels を描画しないため
/// title/subtitle を共有 scene stage で描画し、line と同じ巨大データ間引きを許可する。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct SparklinePlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimation: Option<PluginOption<DecimationPlugin>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SparklineOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<SparklinePlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scales: Option<BarScales>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

// ────────────────────────────────────────────────
// Gauge chart (QuickChart chartjs-gauge: semicircle, zones + needle)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GaugeSpec {
    pub data: GaugeData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<GaugeOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GaugeData {
    pub datasets: Vec<GaugeDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GaugeDataset {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Needle value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Domain minimum (default 0; max = last threshold).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_value: Option<f64>,
    /// Cumulative zone thresholds.
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GaugeOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needle: Option<NeedleOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_label: Option<ValueLabelOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<GaugePlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

/// 針のスタイル。針の形状(長さ・太さ)は QuickChart 実物に合わせた内部定数で固定して
/// おり、サイズ系オプション(*Percentage)はスキーマには公開しない。色のみ上書き可能。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NeedleOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValueLabelOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
}

// ────────────────────────────────────────────────
// Radial gauge chart (QuickChart radial-gauge: full circle, fill-to-value)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RadialGaugeSpec {
    pub data: RadialGaugeData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<RadialGaugeOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RadialGaugeData {
    pub datasets: Vec<RadialGaugeDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RadialGaugeDataset {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Single value [value].
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RadialGaugeOptions {
    /// [min, max] domain (default [0, 100]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_percentage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounded_corners: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_area: Option<CenterAreaOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<GaugePlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CenterAreaOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_text: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
}

// ────────────────────────────────────────────────
// outlabeledPie / outlabeledDoughnut
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlabeledPieData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    pub datasets: Vec<OutlabeledPieDataset>,
}

/// An outlabeled pie's dataset: like [`PieDataset`], but the outlabels plugin draws one
/// `borderWidth` for the whole dataset.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlabeledPieDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ScalarOrArray<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlabeledPieSpec {
    pub data: OutlabeledPieData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<OutlabeledPieOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlabeledPieOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<OutlabeledPiePlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct OutlabeledPiePlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<PluginOption<LegendPlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outlabels: Option<OutlabelsPlugin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<ColorsPluginOption>,
}

/// `chartjs-plugin-piechart-outlabels` 互換の引き出しラベル設定。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlabelsPlugin {
    /// ラベルテキストのテンプレート。%l=カテゴリ名, %v=値, %p=パーセント。
    /// デフォルト: "%l\n%p%"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// ラベル文字色。デフォルト: "white"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// ラベル背景色。省略時はスライス色を使用。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// 引き出し線の長さ(px)。デフォルト: 40
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stretch: Option<f64>,
}

// ────────────────────────────────────────────────
// WordCloud chart (QuickChart / chartjs-chart-wordcloud)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordCloudSpec {
    pub data: WordCloudData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<WordCloudOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordCloudData {
    pub labels: Vec<String>,
    pub datasets: Vec<WordCloudDataset>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WordCloudDataset {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Word sizes in pixels (same length as labels).
    pub data: Vec<f64>,
    /// Optional color(s) for words. Scalar = all same, array = per-word (repeats when
    /// shorter). Default: the text color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ScalarOrArray<ColorString>>,
    /// Overrides `options.elements.word.minRotation`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_rotation: Option<f64>,
    /// Overrides `options.elements.word.maxRotation`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rotation: Option<f64>,
    /// Overrides `options.elements.word.rotationSteps`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation_steps: Option<u32>,
    /// Overrides `options.elements.word.padding`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<f64>,
    /// Seed of the random positions and rotations: a number or a string. Default: 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub random_rotation_seed: Option<WordCloudSeed>,
    /// Scale the finished cloud to fill the chart area. Default: false.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<bool>,
    /// How the area grows when some words do not fit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_grow: Option<WordCloudAutoGrow>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WordCloudSeed {
    Number(f64),
    Text(String),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WordCloudAutoGrow {
    /// How many times to try again on a larger area. Default: 3
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tries: Option<u32>,
    /// How much larger the area gets each time. Default: 1.2
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scaling_factor: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordCloudOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<WordCloudElements>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<WordCloudPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordCloudElements {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word: Option<WordElementOptions>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WordElementOptions {
    /// Color(s) of the words whose dataset sets none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ScalarOrArray<ColorString>>,
    /// Minimum rotation angle in degrees. Default: -90.0
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_rotation: Option<f64>,
    /// Maximum rotation angle in degrees. Default: 0.0
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rotation: Option<f64>,
    /// Number of discrete rotation steps; 1 keeps the words level. Default: 2
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation_steps: Option<u32>,
    /// Padding around each word in pixels. Default: 1.0
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct WordCloudPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<PluginOption<LegendPlugin>>,
}

// ────────────────────────────────────────────────
// Sankey chart (QuickChart / chartjs-chart-sankey)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SankeySpec {
    pub data: SankeyData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<SankeyOptions>,
    /// Container width in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas width attribute (default 300).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub width: Option<f64>,
    /// Container height in px (default: fulgur's built-in size). While
    /// `options.maintainAspectRatio` is true (the default), the canvas keeps
    /// `options.aspectRatio` inside the container, so it can be smaller: a bar chart in a 1200 px wide, 450 px high container is 900 × 450.
    /// With `maintainAspectRatio: false` the canvas is exactly this size.
    /// With `responsive: false` this is the canvas height attribute (default `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 32768.0))]
    pub height: Option<f64>,
}

/// sankey の options。`MatrixOptions` を流用すると `CommonPlugins` 経由で
/// `plugins.datalabels` を許してしまうが、strict パーサは title/legend のみ受理するため、
/// schema と parser の乖離(schema 受理→strict 拒否)を避けて sankey 専用に定義する。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SankeyOptions {
    /// Fallback parsing key mapping used by datasets that do not override it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsing: Option<SankeyParsingSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<SankeyPlugins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeOptions>,
    /// Chart.js `options.aspectRatio`: width / height of the canvas inside its container
    /// (default 1 for radial charts, 2 otherwise).
    #[serde(rename = "aspectRatio", skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f64>,
    /// Chart.js `options.maintainAspectRatio` (default true). `false` fills the container.
    #[serde(
        rename = "maintainAspectRatio",
        skip_serializing_if = "Option::is_none"
    )]
    pub maintain_aspect_ratio: Option<bool>,
    /// Chart.js `options.responsive` (default true). `false` keeps the canvas at its
    /// attribute size: the top-level `width` (default 300) and `height` (default
    /// `width / aspectRatio`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<bool>,
}

/// sankey が受理する plugins(title/subtitle のみ)。legend は描画されないため契約から外す。
/// datalabels も持たない(strict パーサと一致)。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SankeyPlugins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<PluginOption<TitlePlugin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<PluginOption<TitlePlugin>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SankeyData {
    /// sankey は dataset がちょうど 1 個(parser の契約と一致)。
    #[schemars(length(min = 1, max = 1))]
    pub datasets: Vec<SankeyDataset>,
    /// chart.js 互換のため受理するが sankey では未使用。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
}

/// Chart-level `options.parsing` または dataset-level `dataset.parsing` による
/// from/to/flow キー再マップ。dataset の値は options の値より優先する。
///
/// 指定したキーがある場合、入力 JSON の flow 要素はそのキーから値を読む。
/// 例: `parsing: { flow: "value" }` を与えると `{ from, to, value }` の形式で受理する。
/// 指定なしの場合は default キー名 (`from`/`to`/`flow`) を使う。
///
/// 注意: parsing 指定時は入力 JSON が本 schema の `SankeyFlow` と乖離する(schema 上は
/// 常に `from`/`to`/`flow` を要求している)。schema-driven なクライアントで parsing を
/// 使う場合、data 部分は事前検証を無効化する必要がある。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SankeyParsing {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
}

/// `parsing` は object または `false` を受理する。`false` は chartjs-chart-sankey の
/// 「remap しない」慣習で、fulgur-chart の内部 flow フォーマット({from,to,flow})が既に
/// 期待形なので標準キーを使う。dataset-level の `false` は chart-level 設定も無効にする。
///
/// variant 順に注意: `Keys` を先に置くことで空オブジェクト `{}` は `SankeyParsing`
/// (all-None) として通り、`Disabled` にフォールバックしない。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SankeyParsingSpec {
    Keys(SankeyParsing),
    Disabled(SankeyParsingDisabled),
}

/// `false` のみを受理するマーカ型。schema では `{"type":"boolean","const":false}` を
/// 出力し、schema-driven クライアントが `true` を送って runtime error になるのを防ぐ。
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "bool", into = "bool")]
pub struct SankeyParsingDisabled;

impl TryFrom<bool> for SankeyParsingDisabled {
    type Error = &'static str;
    fn try_from(b: bool) -> Result<Self, Self::Error> {
        if b {
            Err("sankey parsing accepts an object or `false`; `true` is not supported")
        } else {
            Ok(SankeyParsingDisabled)
        }
    }
}

impl From<SankeyParsingDisabled> for bool {
    fn from(_: SankeyParsingDisabled) -> Self {
        false
    }
}

impl JsonSchema for SankeyParsingDisabled {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SankeyParsingDisabled".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "boolean",
            "const": false,
            "description": "Explicit `false` disables parsing key remapping (equivalent to omitting `parsing`)."
        })
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SankeyDataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub data: Vec<SankeyFlow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_from: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_to: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_mode: Option<SankeyColorModeOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover_color_from: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover_color_to: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpha: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    // 寸法は [0, 32768](= DEFAULT_MAX_DIMENSION_PX)。parser の上限と一致させる。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub border_width: Option<f64>,
    /// ノードラベル色
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub node_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub node_padding: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode_x: Option<SankeyModeXOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<SankeySizeOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<std::collections::HashMap<String, f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<std::collections::HashMap<String, u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsing: Option<SankeyParsingSpec>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SankeyFlow {
    pub from: String,
    pub to: String,
    /// フロー量は非負(parser が flow < 0 を拒否するのに合わせる)。
    #[schemars(range(min = 0.0))]
    pub flow: f64,
    /// per-link 色上書き(shorthand): colorFrom/colorTo が個別に指定されない場合、
    /// この値が両端の stop 色として使われる。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// per-link の from 側 stop 色上書き。指定なしは dataset の colorFrom を使用。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_from: Option<ColorString>,
    /// per-link の to 側 stop 色上書き。指定なしは dataset の colorTo を使用。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_to: Option<ColorString>,
}

/// sankey の colorMode。enum 化することで schema が値を列挙制約し、タイポ(例 "form")を
/// schema・parser とも拒否できる(silent default を防ぐ)。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SankeyColorModeOption {
    From,
    To,
    Gradient,
}

/// sankey の modeX(列配置モード)。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SankeyModeXOption {
    Edge,
    Even,
}

/// sankey の size(ノード高さの算出方式)。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SankeySizeOption {
    Min,
    Max,
}

#[cfg(test)]
mod tests {
    use super::{
        BarDataset, BoxplotDataset, ChartJsSpec, CubicMode, LineDataset, RadarOptions,
        SankeyOptions, SankeyParsing, SankeyParsingSpec, Stepped, SteppedMode,
    };

    #[test]
    fn only_chartjs_arcs_take_a_border_width_per_data_index() {
        let widths = r#"{"data":[1,2],"borderWidth":[1,2]}"#;
        assert!(serde_json::from_str::<super::PieDataset>(widths).is_ok());
        assert!(serde_json::from_str::<super::OutlabeledPieDataset>(widths).is_err());
        assert!(
            serde_json::from_str::<super::OutlabeledPieDataset>(
                r#"{"data":[1,2],"borderWidth":1}"#
            )
            .is_ok()
        );
    }

    #[test]
    fn line_dataset_accepts_null_in_data() {
        let json = r#"{"data":[1,null,3]}"#;
        let d: LineDataset = serde_json::from_str(json).unwrap();
        assert_eq!(
            d.data,
            super::CategoryData::Items(vec![
                super::CategoryDatum::Value(Some(1.0)),
                super::CategoryDatum::Value(None),
                super::CategoryDatum::Value(Some(3.0))
            ])
        );
    }

    #[test]
    fn line_dataset_accepts_cubic_interpolation_modes() {
        let default: LineDataset =
            serde_json::from_str(r#"{"data":[1,2],"cubicInterpolationMode":"default"}"#).unwrap();
        let monotone: LineDataset =
            serde_json::from_str(r#"{"data":[1,2],"cubicInterpolationMode":"monotone"}"#).unwrap();

        assert_eq!(default.cubic_interpolation_mode, Some(CubicMode::Default));
        assert_eq!(monotone.cubic_interpolation_mode, Some(CubicMode::Monotone));
    }

    #[test]
    fn line_dataset_rejects_unknown_cubic_interpolation_mode() {
        assert!(
            serde_json::from_str::<LineDataset>(
                r#"{"data":[1,2],"cubicInterpolationMode":"smooth"}"#
            )
            .is_err()
        );
    }

    #[test]
    fn cubic_interpolation_mode_fields_reject_explicit_null() {
        assert!(
            serde_json::from_str::<LineDataset>(r#"{"data":[1,2],"cubicInterpolationMode":null}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<BarDataset>(r#"{"data":[1,2],"cubicInterpolationMode":null}"#)
                .is_err()
        );
    }

    #[test]
    fn tension_fields_reject_explicit_null() {
        assert!(serde_json::from_str::<LineDataset>(r#"{"data":[1,2],"tension":null}"#).is_err());
        assert!(serde_json::from_str::<BarDataset>(r#"{"data":[1,2],"tension":null}"#).is_err());
    }

    #[test]
    fn cubic_interpolation_mode_fields_are_optional_but_not_nullable_in_schema() {
        fn contains_null_type(value: &serde_json::Value) -> bool {
            match value {
                serde_json::Value::Object(object) => {
                    object.get("type").is_some_and(|ty| {
                        ty == "null"
                            || ty
                                .as_array()
                                .is_some_and(|types| types.iter().any(|kind| kind == "null"))
                    }) || object.values().any(contains_null_type)
                }
                serde_json::Value::Array(values) => values.iter().any(contains_null_type),
                _ => false,
            }
        }

        let line_schema = serde_json::to_value(schemars::schema_for!(LineDataset)).unwrap();
        let bar_schema = serde_json::to_value(schemars::schema_for!(BarDataset)).unwrap();
        for schema in [&line_schema, &bar_schema] {
            let properties = schema["properties"]
                .as_object()
                .expect("dataset schema properties");
            for field in ["cubicInterpolationMode", "tension"] {
                let property = properties.get(field).expect("line option property");
                let is_required = schema["required"].as_array().is_some_and(|required| {
                    required
                        .iter()
                        .any(|required_field| required_field == field)
                });
                assert!(!is_required, "{field} must remain optional");
                assert!(
                    !contains_null_type(property),
                    "{field} must exclude null: {property}"
                );
            }
        }
    }

    #[test]
    fn line_dataset_accepts_span_gaps_and_typed_stepped_values() {
        let cases = [
            (
                r#"{"data":[1,2],"spanGaps":true,"stepped":false}"#,
                Some(true),
                Stepped::Bool(false),
            ),
            (
                r#"{"data":[1,2],"spanGaps":false,"stepped":true}"#,
                Some(false),
                Stepped::Bool(true),
            ),
            (
                r#"{"data":[1,2],"stepped":"before"}"#,
                None,
                Stepped::Mode(SteppedMode::Before),
            ),
            (
                r#"{"data":[1,2],"stepped":"after"}"#,
                None,
                Stepped::Mode(SteppedMode::After),
            ),
            (
                r#"{"data":[1,2],"stepped":"middle"}"#,
                None,
                Stepped::Mode(SteppedMode::Middle),
            ),
        ];

        for (json, span_gaps, stepped) in cases {
            let dataset: LineDataset = serde_json::from_str(json).unwrap();
            assert_eq!(dataset.span_gaps, span_gaps);
            assert_eq!(dataset.stepped, Some(stepped));
        }
    }

    #[test]
    fn line_dataset_rejects_unknown_stepped_mode() {
        let json = r#"{"data":[1,2],"stepped":"left"}"#;
        assert!(serde_json::from_str::<LineDataset>(json).is_err());
    }

    #[test]
    fn bar_dataset_accepts_null_in_data() {
        let json = r#"{"data":[10,null,30]}"#;
        let d: BarDataset = serde_json::from_str(json).unwrap();
        assert_eq!(
            d.data,
            super::CategoryData::Items(vec![
                super::CategoryDatum::Value(Some(10.0)),
                super::CategoryDatum::Value(None),
                super::CategoryDatum::Value(Some(30.0))
            ])
        );
    }

    #[test]
    fn bar_dataset_accepts_cubic_mode_for_line_overrides() {
        assert!(
            serde_json::from_str::<BarDataset>(
                r#"{"type":"line","data":[1,2],"cubicInterpolationMode":"monotone"}"#
            )
            .is_ok()
        );
    }

    #[test]
    fn bar_and_line_datasets_accept_stack_group_ids() {
        assert!(serde_json::from_str::<BarDataset>(r#"{"data":[1],"stack":"sales"}"#).is_ok());
        assert!(serde_json::from_str::<LineDataset>(r#"{"data":[1],"stack":"sales"}"#).is_ok());
    }

    #[test]
    fn bar_datasets_accept_bar_geometry_controls() {
        let json = r#"{
          "data":[1],
          "barPercentage":0.5,
          "categoryPercentage":0.7,
          "barThickness":"flex",
          "maxBarThickness":18,
          "minBarLength":3
        }"#;
        assert!(
            serde_json::from_str::<BarDataset>(json).is_ok(),
            "bar geometry settings are per-dataset Chart.js options"
        );
        assert!(
            serde_json::from_str::<BarDataset>(
                r#"{"data":[1],"categoryPercentage":1.25,"barPercentage":1.5}"#
            )
            .is_ok()
        );
    }

    #[test]
    fn bar_datasets_accept_border_radius() {
        for json in [
            r#"{"data":[1],"borderRadius":6}"#,
            r#"{"data":[1],"borderRadius":{"topLeft":4,"bottomRight":2}}"#,
        ] {
            assert!(serde_json::from_str::<BarDataset>(json).is_ok(), "{json}");
        }
        assert!(
            serde_json::from_str::<BarDataset>(r#"{"data":[1],"borderRadius":{"topCentre":4}}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<LineDataset>(r#"{"type":"bar","data":[1],"borderRadius":6}"#)
                .is_ok()
        );
    }

    #[test]
    fn bar_thickness_accepts_pixels_or_flex_only() {
        for value in ["12", "\"flex\""] {
            let json = format!(r#"{{"data":[1],"barThickness":{value}}}"#);
            assert!(serde_json::from_str::<BarDataset>(&json).is_ok(), "{value}");
        }

        let json = r#"{"data":[1],"barThickness":"auto"}"#;
        assert!(serde_json::from_str::<BarDataset>(json).is_err());
    }

    #[test]
    fn line_root_can_describe_a_bar_dataset_override() {
        let json = r#"{
          "type":"line",
          "data":{"datasets":[{
            "type":"bar","data":[1],"barThickness":12,"minBarLength":2
          }]}
        }"#;
        assert!(serde_json::from_str::<ChartJsSpec>(json).is_ok());
    }

    #[test]
    fn boxplot_dataset_accepts_null_row() {
        let json = r#"{"data":[[1,2,3,4,5], null, [10,20,30,40,50]]}"#;
        let d: BoxplotDataset = serde_json::from_str(json).unwrap();
        assert_eq!(d.data.len(), 3);
        assert!(d.data[1].is_none());
    }

    /// sankey の dataset 契約(ちょうど 1 個)が生成 JSON Schema に minItems/maxItems=1
    /// として現れること。parser の `datasets.len() != 1` チェックと一致させ、schema 駆動の
    /// クライアントが 0/複数 dataset を事前に弾けるようにする。
    #[test]
    fn sankey_datasets_constrained_to_one_in_schema() {
        let schema = schemars::schema_for!(ChartJsSpec);
        let json = serde_json::to_string(&schema).unwrap();
        assert!(
            json.contains("\"minItems\":1"),
            "sankey datasets に minItems:1 が必要"
        );
        assert!(
            json.contains("\"maxItems\":1"),
            "sankey datasets に maxItems:1 が必要"
        );
        // flow / nodeWidth 等の非負制約(parser と一致)が minimum として出ること。
        assert!(
            json.contains("\"minimum\":0"),
            "sankey の寸法/flow に minimum:0 が必要"
        );
        // 寸法上限(parser の MAX_DIMENSION_PX と一致)が maximum として出ること。
        assert!(
            json.contains("\"maximum\":32768"),
            "sankey の寸法に maximum:32768 が必要"
        );
    }

    #[test]
    fn pie_cutout_percentage_is_constrained_in_schema() {
        fn has_percentage_pattern(value: &serde_json::Value) -> bool {
            match value {
                serde_json::Value::Object(object) => {
                    object
                        .get("pattern")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|pattern| pattern.ends_with("%$"))
                        || object.values().any(has_percentage_pattern)
                }
                serde_json::Value::Array(values) => values.iter().any(has_percentage_pattern),
                _ => false,
            }
        }

        let schema = schemars::schema_for!(ChartJsSpec);
        let value = serde_json::to_value(schema).unwrap();
        assert!(
            has_percentage_pattern(&value),
            "cutout percentage must be constrained to a numeric string ending with '%'"
        );
    }

    #[test]
    fn pie_cutout_schema_rejects_percentages_that_overflow_f64() {
        fn find_percentage_pattern(value: &serde_json::Value) -> Option<&str> {
            match value {
                serde_json::Value::Object(object) => object
                    .get("pattern")
                    .and_then(serde_json::Value::as_str)
                    .or_else(|| object.values().find_map(find_percentage_pattern)),
                serde_json::Value::Array(values) => values.iter().find_map(find_percentage_pattern),
                _ => None,
            }
        }

        let schema = schemars::schema_for!(ChartJsSpec);
        let value = serde_json::to_value(schema).unwrap();
        let pattern = find_percentage_pattern(&value).expect("cutout percentage pattern");
        let regex = regex::Regex::new(pattern).expect("valid cutout percentage pattern");
        let overflow_values = [
            "1e999%".to_owned(),
            "999e307%".to_owned(),
            "1.8e308%".to_owned(),
            format!("{}%", "9".repeat(309)),
        ];

        for percentage in overflow_values {
            assert!(
                !regex.is_match(&percentage),
                "schema pattern must reject overflow value {percentage}"
            );
            let json = format!(
                r#"{{"type":"doughnut","data":{{"datasets":[{{"data":[1]}}]}},"options":{{"cutout":"{percentage}"}}}}"#
            );
            assert!(serde_json::from_str::<ChartJsSpec>(&json).is_err());
            assert!(crate::frontend::chartjs::parse(&json, true).is_err());
        }

        for percentage in [
            "25%",
            "25e0%",
            "1e307%",
            "1e308%",
            "1.79e308%",
            "1.7976931348623157e308%",
        ] {
            assert!(regex.is_match(percentage), "schema rejected {percentage}");
            let json = format!(
                r#"{{"type":"doughnut","data":{{"datasets":[{{"data":[1]}}]}},"options":{{"cutout":"{percentage}"}}}}"#
            );
            assert!(serde_json::from_str::<ChartJsSpec>(&json).is_ok());
            assert!(crate::frontend::chartjs::parse(&json, true).is_ok());
        }
    }

    #[test]
    fn radar_options_accepts_scales_r_all_knobs() {
        let json = r##"{
            "plugins": {},
            "scales": { "r": {
                "min": 0, "max": 100,
                "suggestedMin": -5, "suggestedMax": 120,
                "beginAtZero": true
            }}
        }"##;
        let v: RadarOptions = serde_json::from_str(json).unwrap();
        let r = v.scales.unwrap().r.unwrap();
        assert_eq!(r.min, Some(0.0));
        assert_eq!(r.max, Some(100.0));
        assert_eq!(r.suggested_min, Some(-5.0));
        assert_eq!(r.suggested_max, Some(120.0));
        assert_eq!(r.begin_at_zero, Some(true));
    }

    #[test]
    fn radar_scales_rejects_typo_in_r_axis() {
        let json = r##"{
            "scales": { "r": { "beginAtZeroo": true } }
        }"##;
        // RadarOptions doesn't derive Debug (mirrors other schema structs); use
        // `.err().unwrap()` so we don't need `T: Debug` for `unwrap_err()`.
        let err = serde_json::from_str::<RadarOptions>(json)
            .err()
            .expect("expected deserialization error");
        assert!(err.to_string().contains("beginAtZeroo"), "err: {err}");
    }

    #[test]
    fn radar_scales_rejects_unknown_axis() {
        let json = r##"{ "scales": { "x": { "min": 0 } } }"##;
        let err = serde_json::from_str::<RadarOptions>(json)
            .err()
            .expect("expected deserialization error");
        assert!(err.to_string().contains("x"), "err: {err}");
    }

    #[test]
    fn polar_area_spec_accepts_scales_r() {
        let json = r##"{
            "type": "polarArea",
            "data": { "labels": ["A","B"], "datasets": [{"data":[1,2]}] },
            "options": { "scales": { "r": { "beginAtZero": true, "max": 100 } } }
        }"##;
        let v: ChartJsSpec = serde_json::from_str(json).unwrap();
        match v {
            ChartJsSpec::PolarArea(spec) => {
                let r = spec.options.unwrap().scales.unwrap().r.unwrap();
                assert_eq!(r.max, Some(100.0));
                assert_eq!(r.begin_at_zero, Some(true));
            }
            _ => panic!("expected PolarArea"),
        }
    }

    #[test]
    fn pie_spec_still_rejects_scales() {
        let json = r##"{
            "type": "pie",
            "data": { "labels": ["A","B"], "datasets": [{"data":[1,2]}] },
            "options": { "scales": { "r": { "min": 0 } } }
        }"##;
        let err = serde_json::from_str::<ChartJsSpec>(json)
            .err()
            .expect("expected pie to reject options.scales");
        let msg = format!("{err}");
        assert!(msg.contains("scales"), "err: {msg}");
    }

    #[test]
    fn sankey_options_accepts_parsing_mapping_and_false() {
        let mapping: SankeyOptions =
            serde_json::from_str(r#"{"parsing":{"from":"src","to":"dst","flow":"value"}}"#)
                .unwrap();
        assert!(matches!(
            mapping.parsing,
            Some(SankeyParsingSpec::Keys(SankeyParsing {
                from: Some(_),
                to: Some(_),
                flow: Some(_),
            }))
        ));

        let disabled: SankeyOptions = serde_json::from_str(r#"{"parsing":false}"#).unwrap();
        assert!(matches!(
            disabled.parsing,
            Some(SankeyParsingSpec::Disabled(_))
        ));
    }
}
