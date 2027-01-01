//! Common schema types shared by the chartjs and vegalite frontends.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A CSS color string (e.g. "#rrggbb", "rgba(...)"). Represented as a plain string in the schema.
pub type ColorString = String;

/// A value that can be either a single item or an array.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ScalarOrArray<T> {
    One(T),
    Many(Vec<T>),
}

impl From<&str> for ScalarOrArray<String> {
    fn from(text: &str) -> Self {
        Self::One(text.to_string())
    }
}

/// Visual token overrides (options.theme).
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThemeOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub palette: Option<Vec<ColorString>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_color: Option<ColorString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    /// Base font size for labels in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
}

/// Horizontal alignment for Chart.js title and subtitle plugins.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TitleAlign {
    Start,
    Center,
    End,
}

/// Side where a Chart.js title or subtitle is placed.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TitlePosition {
    Top,
    Left,
    Bottom,
    Right,
}

/// Chart.js `options.layout`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct LayoutOptions {
    /// Space kept free around the whole chart, titles and legend included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<LayoutPaddingSpec>,
    /// Keep room at the chart edges for the points and lines that reach past the chart
    /// area (Chart.js `autoPadding`, on by default).
    #[serde(
        default,
        rename = "autoPadding",
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_padding: Option<bool>,
}

/// Chart.js layout padding: one number for every side, or per side. `x` and `y` give the
/// left and right, or top and bottom, sides that the object leaves out.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq)]
#[serde(untagged)]
pub enum LayoutPaddingSpec {
    Number(f64),
    Sides(LayoutPaddingSides),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LayoutPaddingSides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
}

/// Chart.js title padding, either shared between top and bottom or set per side.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq)]
#[serde(untagged)]
pub enum TitlePadding {
    Number(#[schemars(range(min = 0.0))] f64),
    Sides(TitlePaddingSides),
}

/// Per-side vertical padding for a Chart.js title or subtitle.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TitlePaddingSides {
    #[schemars(range(min = 0.0))]
    pub top: Option<f64>,
    #[schemars(range(min = 0.0))]
    pub bottom: Option<f64>,
}

/// options.plugins.title and options.plugins.subtitle configuration.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TitlePlugin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<ScalarOrArray<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TitleAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<TitlePosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<TitlePadding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_size: Option<bool>,
}

/// options.plugins.legend configuration.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegendPlugin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<LegendPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<LegendAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<LegendLabelsOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<LegendTitleOptions>,
    /// The most width the legend box takes. A top or bottom legend keeps the width of its
    /// stack (Chart.js's layout), so this clips only a left or right legend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f64>,
    /// The most height the legend box takes. A left or right legend keeps the height of its
    /// stack, so this clips only a top or bottom legend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<f64>,
    /// Span the whole canvas (default `true`) instead of the chart area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_size: Option<bool>,
    /// Lay the entries out right to left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtl: Option<bool>,
    /// The canvas text direction (`"ltr"` / `"rtl"`). It changes only how mixed-direction
    /// text is ordered, which fulgur does not reorder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_direction: Option<String>,
}

/// Chart.js `labels.textAlign`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LegendTextAlignName {
    Left,
    Center,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LegendPosition {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LegendAlign {
    Start,
    Center,
    End,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LegendPointStyle {
    Circle,
    Cross,
    CrossRot,
    Dash,
    Line,
    Rect,
    RectRounded,
    RectRot,
    Star,
    Triangle,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegendLabelsOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_point_style: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_style: Option<LegendPointStyle>,
    /// Horizontal alignment of the label text. In a left or right legend `"right"` and
    /// `"center"` place it against the legend's right edge or between box and edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<LegendTextAlignName>,
    /// Width of a point-style box (`usePointStyle`); the style is stretched to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_style_width: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegendTitleOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js numeric or side-specific padding object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<serde_json::Value>,
}

/// options.plugins.datalabels configuration.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct DataLabelsPlugin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
}

/// chartjs-plugin-datalabels options for bar and line charts (`options.plugins.datalabels`
/// and a dataset's `datalabels`). Scriptable options (functions) are not supported.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DataLabelsOptions {
    /// `false` hides the labels; `"auto"` hides a label where it overlaps a label drawn
    /// above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<DataLabelDisplay>,
    /// Named labels: each entry draws a label of every value, its options merged over
    /// these. `false` or `null` leaves an entry out; `true` draws these options as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::BTreeMap<String, Option<DataLabelEntry>>>,
    /// Where the label sits on its element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<DataLabelAnchorName>,
    /// Which way the label moves from its anchor: a name or a clockwise angle in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<DataLabelAlignOption>,
    /// Distance in pixels from the anchor along the align direction (default 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    /// Keeps the anchor inside the chart area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clamp: Option<bool>,
    /// Clips the label to the chart area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Clockwise rotation in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_radius: Option<f64>,
    /// Padding inside the frame (default 4 on each side).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<DataLabelPadding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Alignment of the lines inside the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<DataLabelTextAlignName>,
    /// Text outline color (the label color by default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_stroke_color: Option<ColorString>,
    /// Text outline width in pixels (default 0: no outline).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub text_stroke_width: Option<f64>,
    /// Text shadow blur in pixels (default 0: no shadow).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub text_shadow_blur: Option<f64>,
    /// Text shadow color (the label color by default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_shadow_color: Option<ColorString>,
}

/// A datalabels `display` value.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(untagged)]
pub enum DataLabelDisplay {
    Flag(bool),
    Name(DataLabelDisplayName),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DataLabelDisplayName {
    Auto,
}

/// One named datalabels label: its options, or a flag (`false` leaves it out, `true` draws
/// the shared options).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DataLabelEntry {
    Flag(bool),
    Options(Box<DataLabelsOptions>),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DataLabelAnchorName {
    Start,
    Center,
    End,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DataLabelAlignName {
    Center,
    Start,
    End,
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq)]
#[serde(untagged)]
pub enum DataLabelAlignOption {
    Name(DataLabelAlignName),
    /// Clockwise angle in degrees.
    Degrees(f64),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DataLabelTextAlignName {
    Start,
    Center,
    End,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq)]
#[serde(untagged)]
pub enum DataLabelPadding {
    Number(f64),
    Sides(DataLabelPaddingSides),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DataLabelPaddingSides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
}

/// chartjs-plugin-annotation options (`options.plugins.annotation`) for bar, line and mixed
/// charts: line, box, label, point, ellipse and polygon annotations. Events, animations and
/// scriptable options are not supported.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct AnnotationPlugin {
    /// The annotations, by id or as a list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<AnnotationList>,
    /// Clips the annotations to the chart area (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Options every annotation falls back to after its type's defaults: only the keys no
    /// annotation type defines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common: Option<AnnotationCommonOptions>,
}

/// `common`: the coordinates, scale ids and draw time annotations fall back to.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationCommonOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_time: Option<AnnotationDrawTimeName>,
    #[serde(default, rename = "xScaleID", skip_serializing_if = "Option::is_none")]
    pub x_scale_id: Option<String>,
    #[serde(default, rename = "yScaleID", skip_serializing_if = "Option::is_none")]
    pub y_scale_id: Option<String>,
    #[serde(default, rename = "scaleID", skip_serializing_if = "Option::is_none")]
    pub scale_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_min: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_max: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_min: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_max: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_value: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_value: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_value: Option<AnnotationValue>,
    /// What a line annotation's label takes when its own and its type's defaults leave it
    /// unset (a box or ellipse label falls back to its box instead).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<AnnotationCommonLabel>,
}

/// `common.label`: the line label options the line type's defaults leave undefined.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationCommonLabel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_time: Option<AnnotationDrawTimeName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_stroke_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<AnnotationCommonLabelFont>,
}

/// `common.label.font`: the font keys a line label's defaults leave undefined.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationCommonLabelFont {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AnnotationList {
    ById(std::collections::BTreeMap<String, AnnotationOptions>),
    List(Vec<AnnotationOptions>),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationType {
    Line,
    Box,
    Label,
    Point,
    Ellipse,
    Polygon,
}

/// A point annotation's `pointStyle`: a Chart.js point style. A boolean draws the default
/// circle, as the plugin does.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(untagged)]
pub enum AnnotationPointStyle {
    Style(LegendPointStyle),
    Toggle(bool),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AnnotationDrawTimeName {
    BeforeDraw,
    BeforeDatasetsDraw,
    AfterDatasetsDraw,
    AfterDraw,
}

/// A value on a scale: a number, a category label or a date string.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(untagged)]
pub enum AnnotationValue {
    Number(f64),
    Text(String),
}

/// `start`, `center`, `end` or a percentage such as `"25%"`.
pub type AnnotationPositionName = String;

#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(untagged)]
pub enum AnnotationPositionOption {
    Both(AnnotationPositionName),
    Sides {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<AnnotationPositionName>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<AnnotationPositionName>,
    },
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(untagged)]
pub enum AnnotationPadding {
    Number(f64),
    Sides(AnnotationPaddingSides),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AnnotationPaddingSides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
}

/// Text lines: one string or number, or a list of them.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(untagged)]
pub enum AnnotationContent {
    Line(AnnotationValue),
    Lines(Vec<AnnotationValue>),
}

/// Clockwise rotation in degrees, or `"auto"` along a line.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(untagged)]
pub enum AnnotationRotation {
    Degrees(f64),
    Auto(AnnotationRotationAuto),
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationRotationAuto {
    Auto,
}

/// A label's text color: one for every line, or one per line (lines past the end take the
/// last).
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(untagged)]
pub enum AnnotationColors {
    One(ColorString),
    PerLine(#[schemars(length(min = 1))] Vec<ColorString>),
}

/// A label's font: one for every line, or one per line (lines past the end take the last).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AnnotationFonts {
    One(FontSpec),
    PerLine(#[schemars(length(min = 1))] Vec<FontSpec>),
}

/// Options of the label of a line or box annotation.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationLabelOptions {
    /// Shows the label (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_time: Option<AnnotationDrawTimeName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<AnnotationContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<AnnotationColors>,
    /// Background of a line's label (a box's label has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<AnnotationFonts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<AnnotationPadding>,
    /// An outline drawn under the text (`textStrokeWidth` > 0; default color black).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_stroke_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub text_stroke_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<AnnotationPositionOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<DataLabelTextAlignName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_adjust: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_adjust: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<AnnotationRotation>,
    /// Shadow of the fill (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_shadow_color: Option<ColorString>,
    /// Shadow of the border (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_shadow_color: Option<ColorString>,
    /// Blur of the shadows (default 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub shadow_blur: Option<f64>,
    /// Offsets of the shadows (default 0); a shadow shows only with a blur or an offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_y: Option<f64>,
}

/// One annotation. `type` picks what it draws (default `line`): a `line` (across the chart at `value` of
/// `scaleID`, or between the min / max values), a `box` (the min / max values), a
/// `label` (text at `xValue` / `yValue`, or in the middle of the min / max values), a
/// `point` or `polygon` (`radius` around `xValue` / `yValue`, or in the middle of the min /
/// max values) or an `ellipse` (inscribed in the min / max values).
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationOptions {
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub annotation_type: Option<AnnotationType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Widens the scales to show the annotation (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjust_scale_range: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_time: Option<AnnotationDrawTimeName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    #[serde(default, rename = "xScaleID", skip_serializing_if = "Option::is_none")]
    pub x_scale_id: Option<String>,
    #[serde(default, rename = "yScaleID", skip_serializing_if = "Option::is_none")]
    pub y_scale_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_min: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_max: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_min: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_max: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
    /// The scale a line runs across (`type: "line"`).
    #[serde(default, rename = "scaleID", skip_serializing_if = "Option::is_none")]
    pub scale_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_value: Option<AnnotationValue>,
    /// The label of a line or box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<AnnotationLabelOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_radius: Option<f64>,
    /// Where a label annotation points (`type: "label"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_value: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_value: Option<AnnotationValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<AnnotationContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<AnnotationColors>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<AnnotationFonts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<AnnotationPadding>,
    /// An outline drawn under the text (`textStrokeWidth` > 0; default color black).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_stroke_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub text_stroke_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<AnnotationPositionOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_align: Option<DataLabelTextAlignName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_adjust: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_adjust: Option<f64>,
    /// Degrees clockwise: a label's turn (`"auto"` along its line), or a box's, point's,
    /// ellipse's or polygon's (a number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<AnnotationRotation>,
    /// A point annotation's shape (default `circle`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_style: Option<AnnotationPointStyle>,
    /// A point's or polygon's radius (default 10). Away from `xValue` / `yValue`, 0 takes
    /// half the shorter side of the min / max box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// A polygon's corners (default 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 1000.0))]
    pub sides: Option<f64>,
    /// How the annotation's border ends where it stops or a dash breaks it (default `butt`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<crate::schema::chartjs::BorderCapStyle>,
    /// How the annotation's border turns its corners (default `miter`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<crate::schema::chartjs::BorderJoinStyle>,
    /// A line's arrow heads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_heads: Option<AnnotationArrowHeads>,
    /// Draws a line as a quadratic curve through `controlPoint` (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<bool>,
    /// A curved line's control point, offset from the line's centre along (`x`) and across
    /// (`y`) it, in pixels or percent of its length (default `{y: "-50%"}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_point: Option<AnnotationControlPoint>,
    /// Shadow of the fill (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_shadow_color: Option<ColorString>,
    /// Shadow of the border (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_shadow_color: Option<ColorString>,
    /// Blur of the shadows (default 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub shadow_blur: Option<f64>,
    /// Offsets of the shadows (default 0); a shadow shows only with a blur or an offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_y: Option<f64>,
    /// A label annotation's callout: a line from the box to `xValue` / `yValue`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callout: Option<AnnotationCallout>,
}

/// A label annotation's `callout`. It is drawn only when the point lies outside the box
/// (`margin` away from the chosen side).
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationCallout {
    /// Shows the callout (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Defaults to Chart.js's default color (`#666`), not the label's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    /// Default 1; 0 hides the callout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_cap_style: Option<crate::schema::chartjs::BorderCapStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_join_style: Option<crate::schema::chartjs::BorderJoinStyle>,
    /// Gap between the box and the separator line along its side (default 5; 0 draws no
    /// separator unless the label has no border).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<f64>,
    /// The side the callout leaves from (default `auto`: the side nearest the point).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<AnnotationCalloutPosition>,
    /// Length of the short line out of the separator (default 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<f64>,
    /// Where that line leaves the separator, from the box's top or left edge, in pixels or
    /// percent (0–100) of the side (default `"50%"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<AnnotationOffset>,
}

/// A callout's side.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AnnotationCalloutPosition {
    Auto,
    Left,
    Bottom,
    Top,
    Right,
}

/// A line annotation's `arrowHeads`: options for both heads, and `start` / `end` for each.
/// Unset border options come from the line.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationArrowHeads {
    /// Shows the head (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// How far the head's sides reach back along the line (default 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// How far each side reaches out from the line (default 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Closes and fills the head with `backgroundColor` (else the border color).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<AnnotationArrowHead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<AnnotationArrowHead>,
    /// Shadow of the fill (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_shadow_color: Option<ColorString>,
    /// Shadow of the border (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_shadow_color: Option<ColorString>,
    /// Blur of the shadows (default 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub shadow_blur: Option<f64>,
    /// Offsets of the shadows (default 0); a shadow shows only with a blur or an offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_y: Option<f64>,
}

/// One arrow head's options.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnotationArrowHead {
    /// Shows the head (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// How far the head's sides reach back along the line (default 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// How far each side reaches out from the line (default 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Closes and fills the head with `backgroundColor` (else the border color).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub border_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_dash_offset: Option<f64>,
    /// Shadow of the fill (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_shadow_color: Option<ColorString>,
    /// Shadow of the border (default transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_shadow_color: Option<ColorString>,
    /// Blur of the shadows (default 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub shadow_blur: Option<f64>,
    /// Offsets of the shadows (default 0); a shadow shows only with a blur or an offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset_y: Option<f64>,
}

/// A control point: one offset for both directions, or `x` / `y`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AnnotationControlPoint {
    Both(AnnotationOffset),
    Sides {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<AnnotationOffset>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<AnnotationOffset>,
    },
}

/// Pixels, or a percentage string such as `"-50%"`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AnnotationOffset {
    Pixels(f64),
    Percent(String),
}

/// A dataset's `datalabels`: `false` hides its labels, `true` or an object overrides the
/// chart-level options.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DatasetDataLabels {
    Enabled(bool),
    Options(Box<DataLabelsOptions>),
}

/// A plugin's options, or `false` to turn the plugin off and `true` for its defaults
/// (Chart.js reads plugin options that way).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PluginOption<T> {
    Toggle(bool),
    Options(T),
}

/// `options.plugins.colors`: the Chart.js Colors plugin. `false` turns it off.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ColorsPluginOption {
    Toggle(bool),
    Options(ColorsPlugin),
}

/// Chart.js Colors plugin options. It colors the datasets from its palette only when no
/// dataset, `options.elements` entry or root option sets a `backgroundColor` or
/// `borderColor`, unless `forceOverride` is set.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct ColorsPlugin {
    /// Default `true`. Off, every color left unset is `rgba(0,0,0,0.1)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Color every dataset from the palette, replacing the colors it sets (default `false`).
    #[serde(
        rename = "forceOverride",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub force_override: Option<bool>,
}

/// options.plugins.decimation（Chart.js 互換）。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct DecimationPlugin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<DecimationAlgorithmName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
}

/// decimation algorithm 名（Chart.js: "min-max" | "lttb"）。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DecimationAlgorithmName {
    MinMax,
    Lttb,
}

/// Chart.js font weight, represented by a CSS name or a numeric weight.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
enum FontWeightSchema {
    Number(f64),
    Name(String),
}

/// Chart.js の共通 font オブジェクト。size は描画に反映される。family / weight / style は
/// 目盛りラベル・凡例・タイトル・軸タイトルで SVG の font 属性として出力する。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FontSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// number | "bold" 等。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<FontWeightSchema>")]
    pub weight: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Chart.js `font.lineHeight` (number | string)。チャートタイトル・サブタイトルと軸タイトルの
    /// 行の高さに使い、それ以外では受理のみ。
    /// non-strict Chart.js JSON 互換維持のため、typo 検出よりも tolerance を優先する。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AxisTitleAlign {
    Start,
    Center,
    End,
}

/// options.scales.<axis>.title (Chart.js 準拠, camelCase)。
/// The title box is `font.lineHeight` plus `padding` tall (top and bottom), as in Chart.js.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AxisTitleOptions {
    /// Draw the title (default `false`, as in Chart.js: a title needs `display: true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// The title text; an array draws one line per entry (Chart.js `renderText`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<ScalarOrArray<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Chart.js `title.padding`: a number for top and bottom, or an object whose `top` /
    /// `bottom` override the 4px default. Left and right are accepted but unused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<AxisTitleAlign>,
}

/// options.scales.<axis>.grid (Chart.js 準拠)。
/// per-tick 配列などは v1 では先頭値のみ描画する。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GridLineOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ScalarOrArray<ColorString>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_width: Option<ScalarOrArray<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_on_chart_area: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_ticks: Option<bool>,
    /// v1 では未使用(受理のみ)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_length: Option<f64>,
    /// v1 では未使用(受理のみ)。chart.js は band 中心/端で grid を描く挙動の切替。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<bool>,
    /// Chart.js `grid.z` (レンダリング Z-順)。v1 では受理のみ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<serde_json::Value>,
    /// Chart.js `grid.tickColor`。配列は先頭要素だけ描画に使う。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_color: Option<ScalarOrArray<ColorString>>,
    /// Chart.js `grid.tickWidth`。配列は先頭要素だけ描画に使う。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_width: Option<ScalarOrArray<f64>>,
    /// Chart.js `grid.tickBorderDash` / `tickBorderDashOffset` (tick 短線の破線)。v1 では受理のみ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_border_dash: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_border_dash_offset: Option<serde_json::Value>,
    /// Chart.js 3 `grid.drawBorder`. Chart.js 4 moved it to `border.display` and ignores
    /// it here, so it is accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_border: Option<bool>,
}

/// options.scales.<axis>.border (Chart.js 準拠)。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AxisBorderOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<Vec<f64>>,
    /// Chart.js `border.dashOffset` (破線オフセット)。v1 では受理のみ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash_offset: Option<serde_json::Value>,
    /// Chart.js `border.z` (レンダリング Z-順)。v1 では受理のみ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<serde_json::Value>,
}

/// Numeric tick generation options for `options.scales.{x,y}.ticks`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScaleTicksOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_ticks_limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<NumberFormatOptions>,
    /// Draw the tick labels (default `true`). `false` also frees their room.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Tick label color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorString>,
    /// Tick label font. `size`, `family`, `weight` and `style` are drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<FontSpec>,
    /// Gap in pixels between the tick marks and the tick labels (default 3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<f64>,
    /// Smallest rotation in degrees of the x-axis tick labels (default 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_rotation: Option<f64>,
    /// Largest rotation in degrees that the x-axis tick labels may take to fit (default 50).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rotation: Option<f64>,
    /// Drop x-axis tick labels that would still overlap (default true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_skip: Option<bool>,
    /// Extra room in pixels kept between labels when auto-skipping (default 3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_skip_padding: Option<f64>,
    /// Measure only this many evenly spaced labels when sizing the labels (rotation,
    /// label band, edge padding). Default: every label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_size: Option<u32>,
    /// Draw the tick labels inside the chart area, past the axis line (default false);
    /// they then take no room beside the plot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror: Option<bool>,
    /// How the tick labels line up across their band (default `near`). On an x axis it
    /// moves flat labels only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cross_align: Option<TickCrossAlignSpec>,
    /// How the tick labels line up with their ticks along the axis (default `center`).
    /// `inner` applies to horizontal axes only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<TickAlignSpec>,
    /// Add an explicit `min` / `max` that is off the tick step as a tick of its own
    /// (default true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_bounds: Option<bool>,
    /// Major tick options. On a time axis, `enabled` gives ticks on the start of the next
    /// larger unit that unit's display format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub major: Option<TickMajorSpec>,
    /// Where the ticks of a time axis come from: `auto` (every unit step; a `timeseries`
    /// scale puts them on the data), `data` (each step snaps to the next data timestamp)
    /// or `labels` (the label timestamps).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<TimeTickSourceSpec>,
}

/// Chart.js `ticks.source`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TimeTickSourceSpec {
    Auto,
    Data,
    Labels,
}

/// Chart.js `ticks.major`.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct TickMajorSpec {
    /// Generate major ticks (default false).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// Chart.js `ticks.align`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TickAlignSpec {
    Start,
    Center,
    End,
    Inner,
}

/// Chart.js `ticks.crossAlign`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TickCrossAlignSpec {
    Near,
    Center,
    Far,
}

/// Supported subset of Intl.NumberFormat options for linear-axis labels.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct NumberFormatOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_fraction_digits: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum_fraction_digits: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notation: Option<NumberFormatNotation>,
}

/// Intl.NumberFormat notation values supported for linear-axis labels.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NumberFormatNotation {
    Standard,
    Scientific,
    Engineering,
    Compact,
}

/// Calendar units accepted by Chart.js temporal scales.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TimeUnitOption {
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

/// Per-unit display format overrides for Chart.js time scales.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimeDisplayFormats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub millisecond: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minute: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hour: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quarter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<String>,
}

/// Parsing, tick-unit, rounding, and display options for a temporal axis.
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimeScaleOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<TimeUnitOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_unit: Option<TimeUnitOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parser: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<TimeUnitOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_formats: Option<TimeDisplayFormats>,
    /// Chart.js `time.isoWeekday`: with the `week` unit (ticks, or `round`), weeks start
    /// on Monday for `true`, or on the given day (0 Sunday to 6 Saturday). Default `false`:
    /// Sunday.
    #[serde(
        default,
        deserialize_with = "deserialize_iso_weekday",
        skip_serializing_if = "Option::is_none"
    )]
    pub iso_weekday: Option<IsoWeekday>,
    /// Chart.js `time.tooltipFormat`: only tooltips read it. Accepted and ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip_format: Option<String>,
}

/// Chart.js `time.isoWeekday`: `true` (Monday), `false` (Sunday) or a day of the week.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum IsoWeekday {
    Flag(bool),
    /// 0 (Sunday) to 6 (Saturday), as date-fns `weekStartsOn`.
    Day(#[schemars(range(min = 0, max = 6))] u8),
}

impl IsoWeekday {
    /// The day weeks start on (0 Sunday), or `None` for weeks that start on the unit's
    /// own boundary (`false`).
    pub fn week_start(self) -> Option<u8> {
        match self {
            Self::Flag(true) => Some(1),
            Self::Flag(false) => None,
            Self::Day(day) => Some(day),
        }
    }
}

/// Reads `isoWeekday` as the adapter does: a number is truncated to a whole day and
/// refused past 0..=6 (date-fns `RangeError`); any other value is not a number to
/// Chart.js (`isNumber`) and leaves weeks on Sunday. Strict mode refuses those itself.
fn deserialize_iso_weekday<'de, D>(deserializer: D) -> Result<Option<IsoWeekday>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Bool(flag) => Ok(Some(IsoWeekday::Flag(flag))),
        serde_json::Value::Number(number) => number
            .as_f64()
            .map(f64::trunc)
            .filter(|day| (0.0..=6.0).contains(day))
            .map(|day| Some(IsoWeekday::Day(day as u8)))
            .ok_or_else(|| {
                D::Error::custom(format!(
                    "time.isoWeekday must be a day from 0 to 6, got {number}"
                ))
            }),
        _ => Ok(None),
    }
}

/// Chart.js scale `grace`: a number in data units or a string such as `"5%"`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum AxisGraceOption {
    Value(f64),
    Text(String),
}

/// Reads `grace` leniently: a value of another type is dropped here (strict mode reports it
/// from the raw JSON), so it never fails the whole spec.
pub(crate) fn deserialize_lenient_grace<'de, D>(
    deserializer: D,
) -> Result<Option<AxisGraceOption>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// A scale's `min` / `max`: a number, or a string (a category label, a date on a time
/// scale, or a number written as text on other scales).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum ScaleBound {
    Number(f64),
    Label(String),
}

impl ScaleBound {
    /// The bound as a number on a linear or logarithmic scale. Chart.js reads it with
    /// `+raw`, so a numeric string counts and any other string leaves the bound unset.
    pub fn number(&self) -> Option<f64> {
        match self {
            ScaleBound::Number(value) => value.is_finite().then_some(*value),
            ScaleBound::Label(text) => {
                let text = text.trim();
                if text.is_empty() {
                    return Some(0.0);
                }
                text.parse::<f64>().ok().filter(|value| value.is_finite())
            }
        }
    }
}

/// Axis options for options.scales.x / options.scales.y.
///
/// `deny_unknown_fields` is intentionally NOT set here. Chart.js のスケールには
/// v1 で未モデル化のフィールド(`time`/`position`/`reverse`/`grid.z`
/// など)が多数あり、これらを deserialize 段でハードエラーにすると non-strict
/// モードでの Chart.js JSON 互換が壊れる。strict モードのタイポ検出は
/// `frontend/chartjs.rs::check_unknown_keys` の allow-list が担い、
/// sub-object(`title`/`grid`/`border`/`font`)は各構造体の
/// `deny_unknown_fields` でタイポを弾く二段構えを維持している。
#[derive(Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct AxisOptions {
    /// Chart.js axis of the scale: `"x"` or `"y"`. Derived from `position` or the scale id
    /// when omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<String>,
    /// Side the axis is drawn on: `"left"` / `"right"` for value scales; `"bottom"` or
    /// `"top"` for x scales (`"top"` on vertical bar, line and mixed charts). Those charts
    /// also take category x scales besides `x` (datasets pick one with `xAxisID`); the axis
    /// boxes of one side stack outwards in declaration order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    /// Whether the axis is drawn. `false` keeps the scale but draws no labels, grid, tick
    /// marks, border or title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<bool>,
    /// Run the scale backwards (minimum at the top or right end, last category first).
    /// Supported on value scales, category index scales and scatter / bubble axes, not on a
    /// time index scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    /// Room added past the data range of a linear scale: a value in data units, or a
    /// percentage of half the range such as `"5%"`. An explicit `min` / `max` is kept.
    #[serde(
        default,
        deserialize_with = "deserialize_lenient_grace",
        skip_serializing_if = "Option::is_none"
    )]
    pub grace: Option<AxisGraceOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stacked: Option<bool>,
    /// Lower bound of the scale. A category scale also takes a label, or a label index;
    /// a time scale takes epoch milliseconds or a date string; other scales read a string
    /// as a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<ScaleBound>,
    /// Upper bound of the scale. A category scale also takes a label, or a label index;
    /// a time scale takes epoch milliseconds or a date string; other scales read a string
    /// as a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<ScaleBound>,
    /// Labels of a category scale, in place of `data.labels` (or `data.xLabels` /
    /// `data.yLabels`) for this axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
    /// Chart.js scale type. `"logarithmic"`/`"time"`/`"timeseries"` は振る舞いを変える。
    /// その他の値 (`"category"`/`"linear"` やタイポ)は従来どおり既定扱いする。
    /// `Option<String>` にして厳格な enum にしない
    /// のは、既存の Chart.js JSON が(デフォルト値と同じでも)`"type":"category"`
    /// のように明示することが非常に多く、closed enum だと deserialize
    /// エラーで既存互換を壊すため。
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// Axis title configuration (parsed but not yet mapped to IR).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<AxisTitleOptions>,
    /// Grid line configuration (parsed but not yet mapped to IR).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridLineOptions>,
    /// Axis border/base-line configuration (parsed but not yet mapped to IR).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<AxisBorderOptions>,
    /// Parsing, tick, rounding, and label options for `time` / `timeseries` axes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<TimeScaleOptions>,
    /// Linear numeric tick generation and number formatting options.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<ScaleTicksOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begin_at_zero: Option<bool>,
    /// When true, category points/bands are centered (band center) instead of edge-to-edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<bool>,
    /// Suggested lower bound: the data may extend past it. Read like `min`: a time scale
    /// takes epoch milliseconds or a date string, other scales read a string as a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_min: Option<ScaleBound>,
    /// Suggested upper bound, read like `max`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_max: Option<ScaleBound>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_title_options_accepts_full_shape() {
        let v: AxisTitleOptions = serde_json::from_str(
            r##"{"display":true,"text":"Y (円)","color":"#333","font":{"size":14},"align":"center"}"##,
        ).unwrap();
        assert!(matches!(v.text, Some(ScalarOrArray::One(ref t)) if t == "Y (円)"));
        assert!(matches!(v.align, Some(AxisTitleAlign::Center)));
    }

    #[test]
    fn grid_line_options_rejects_unknown_key() {
        let e = serde_json::from_str::<GridLineOptions>(r##"{"colorx":"#eee"}"##);
        assert!(e.is_err(), "unknown key must be rejected");
    }

    #[test]
    fn grid_line_options_rejects_wrong_tick_style_types() {
        for json in [
            r#"{"tickColor":42}"#,
            r#"{"tickWidth":"wide"}"#,
            r#"{"tickLength":"long"}"#,
        ] {
            assert!(
                serde_json::from_str::<GridLineOptions>(json).is_err(),
                "invalid tick style must be rejected: {json}"
            );
        }
    }

    #[test]
    fn grid_line_options_roundtrips_static_tick_style_shapes() {
        let json = r##"{
            "tickColor":["#ff0000","#00ff00"],
            "tickWidth":[2.0,3.0],
            "tickLength":6.0
        }"##;
        let parsed: GridLineOptions = serde_json::from_str(json).unwrap();
        let value = serde_json::to_value(parsed).unwrap();

        assert_eq!(
            value["tickColor"],
            serde_json::json!(["#ff0000", "#00ff00"])
        );
        assert_eq!(value["tickWidth"], serde_json::json!([2.0, 3.0]));
        assert_eq!(value["tickLength"], serde_json::json!(6.0));
    }

    #[test]
    fn axis_border_options_accepts_dash_array() {
        let v: AxisBorderOptions =
            serde_json::from_str(r##"{"color":"#000","width":2,"dash":[4,4]}"##).unwrap();
        assert_eq!(v.dash.as_deref(), Some(&[4.0, 4.0][..]));
    }

    /// Chart.js が公式に定義する v1 未描画の追加フィールドは、typo 検出を維持しつつ
    /// non-strict モードで silently 受理して既存 Chart.js JSON 互換を保つ。
    /// (typo は key 名が Chart.js docs にないものが該当し、`deny_unknown_fields` が捕捉する。)
    #[test]
    fn schema_accepts_documented_chartjs_v1_noop_fields() {
        // FontSpec: Chart.js docs で定義される lineHeight。
        let f: FontSpec = serde_json::from_str(r##"{"size":14,"lineHeight":1.2}"##).unwrap();
        assert_eq!(f.size, Some(14.0));
        assert!(f.line_height.is_some());

        // GridLineOptions: tickColor / tickWidth は typed static subset。
        // z / tickBorderDash{,Offset} は引き続き v1 では未描画だが parse 通過が必要。
        let g: GridLineOptions = serde_json::from_str(
            r##"{"z":1,"tickColor":"#ccc","tickWidth":2,"tickBorderDash":[3,3],"tickBorderDashOffset":1.5}"##,
        )
        .unwrap();
        assert!(g.z.is_some());
        assert!(g.tick_color.is_some());
        assert!(g.tick_width.is_some());
        assert!(g.tick_border_dash.is_some());
        assert!(g.tick_border_dash_offset.is_some());

        // AxisBorderOptions: Chart.js docs で定義される dashOffset / z。
        let b: AxisBorderOptions =
            serde_json::from_str(r##"{"width":2,"dash":[4,4],"dashOffset":1.5,"z":2}"##).unwrap();
        assert!(b.dash_offset.is_some());
        assert!(b.z.is_some());
    }

    #[test]
    fn font_weight_schema_matches_chartjs_parser_types() {
        let schema =
            serde_json::to_value(schemars::schema_for!(crate::schema::chartjs::ChartJsSpec))
                .unwrap();
        let weight_types = schema["$defs"]["FontWeightSchema"]["anyOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|variant| variant["type"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(weight_types, ["number", "string"]);
    }

    /// `deny_unknown_fields` が sub-object タイポを検出し続けることの回帰テスト。
    /// tolerance を広げても未定義キーは弾くことを担保する(silently 通ってしまうと typo が難読化する)。
    #[test]
    fn schema_still_rejects_true_unknown_sub_object_keys() {
        assert!(
            serde_json::from_str::<GridLineOptions>(r##"{"colorx":"#eee"}"##).is_err(),
            "grid の typo (colorx) は変わらず拒否されるべき"
        );
        assert!(
            serde_json::from_str::<AxisBorderOptions>(r##"{"colorr":"#000"}"##).is_err(),
            "border の typo (colorr) は変わらず拒否されるべき"
        );
        assert!(
            serde_json::from_str::<FontSpec>(r##"{"weightt":"bold"}"##).is_err(),
            "font の typo (weightt) は変わらず拒否されるべき"
        );
    }

    #[test]
    fn grid_line_options_camel_case_field_names() {
        let v: GridLineOptions = serde_json::from_str(
            r##"{"lineWidth":2,"drawOnChartArea":false,"drawTicks":false,"tickLength":6}"##,
        )
        .unwrap();
        match v.line_width {
            Some(ScalarOrArray::One(w)) => assert!((w - 2.0).abs() < 1e-9),
            _ => panic!("expected ScalarOrArray::One(2.0) for lineWidth"),
        }
        assert_eq!(v.draw_on_chart_area, Some(false));
        assert_eq!(v.draw_ticks, Some(false));
        assert_eq!(v.tick_length, Some(6.0));
    }

    #[test]
    fn axis_options_accepts_typed_title_grid_border() {
        // is_some() だけだと配線ミス(例: title の中身が読めていない/border.width が別 field
        // に流れている)を検出できない。値まで assert して回帰を防ぐ。
        // grid.color は Option<ScalarOrArray<ColorString>> でワンライナに書きにくいため
        // is_some() のままにしている(シリアライズ経路が生きていることだけを確認)。
        let v: AxisOptions = serde_json::from_str(
            r##"{"title":{"text":"X"},"grid":{"color":"#eee"},"border":{"width":2}}"##,
        )
        .unwrap();
        assert!(
            matches!(v.title.as_ref().and_then(|t| t.text.as_ref()), Some(ScalarOrArray::One(t)) if t == "X")
        );
        assert!(v.grid.is_some(), "grid のシリアライズ経路が生きている");
        assert_eq!(v.border.as_ref().and_then(|b| b.width), Some(2.0));
    }

    #[test]
    fn axis_options_rejects_unknown_border_field() {
        let e = serde_json::from_str::<AxisOptions>(r##"{"border":{"colorr":"#000"}}"##);
        assert!(e.is_err(), "unknown key in border must be rejected");
    }

    #[test]
    fn axis_options_rejects_typo_in_title() {
        let e = serde_json::from_str::<AxisOptions>(r##"{"title":{"txt":"X"}}"##);
        assert!(e.is_err(), "unknown key in title must be rejected");
    }

    #[test]
    fn axis_options_silently_accepts_unmodeled_chartjs_fields() {
        // Chart.js の未実装フィールドは non-strict で silently 通す方針。
        // strict モードのタイポ検出は frontend の check_unknown_keys が担当する。
        // AxisOptions は Debug を実装しないため、失敗時はエラー側だけを表示する。
        let v = serde_json::from_str::<AxisOptions>(
            r##"{"ticks":{"stepSize":5},"type":"linear","position":"bottom","reverse":true}"##,
        );
        assert!(
            v.is_ok(),
            "unmodeled Chart.js fields should not hard-error: {:?}",
            v.err()
        );
    }

    #[test]
    fn axis_options_still_rejects_subobject_typo_in_title() {
        // sub-object 側は deny_unknown_fields が生きているので typo は落ちる。
        let e = serde_json::from_str::<AxisOptions>(r##"{"title":{"txt":"X"}}"##);
        assert!(e.is_err());
    }
}
