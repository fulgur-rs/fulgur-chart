//! JSON Schema types for the Vega-Lite subset input DSL.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Root type for a Vega-Lite subset spec accepted by fulgur-chart.
/// The `mark` field value selects the per-chart-kind schema variant.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VegaLiteSpec {
    ErrorBar(VlErrorBarSpec),
    ErrorBand(VlErrorBandSpec),
    Tick(VlTickSpec),
    Rule(VlRuleSpec),
    BoxPlot(VlBoxPlotSpec),
    Bar(Box<VlBarSpec>),
    TemporalTrail(VlTemporalTrailSpec),
    CategoricalTrail(VlCategoricalTrailSpec),
    FreeTrail(Box<VlFreeTrailSpec>),
    TemporalLine(VlTemporalLineSpec),
    CategoricalLine(VlCategoricalLineSpec),
    FreeLine(Box<VlFreeLineSpec>),
    TemporalArea(VlTemporalAreaSpec),
    CategoricalArea(VlCategoricalAreaSpec),
    Text(Box<VlTextSpec>),
    Point(VlPointSpec),
    Circle(VlCircleSpec),
    Square(VlSquareSpec),
    Arc(VlArcSpec),
    Rect(VlRectSpec),
    RangedBar(VlRangedBarSpec),
    RangedRect(VlRangedRectSpec),
    RangedArea(VlRangedAreaSpec),
    Image(VlImageSpec),
    GeoShape(Box<VlGeoShapeSpec>),
    Map(Box<VlMapSpec>),
    ArcLayer(Box<VlArcLayerSpec>),
    Layer(Box<VlLayerSpec>),
    HConcat(Box<VlHConcatSpec>),
    VConcat(Box<VlVConcatSpec>),
    Concat(Box<VlConcatSpec>),
    Repeat(Box<VlRepeatSpec>),
    Facet(Box<VlFacetSpec>),
    FacetedUnit(Box<VlFacetedUnitSpec>),
}

/// View (plot area) width or height: pixels, or a step per discrete band.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlViewSize {
    /// Size in pixels.
    Pixels(#[schemars(extend("exclusiveMinimum" = 0))] f64),
    /// `{"step": <px>}`: size per band of a discrete scale.
    Step(VlViewStep),
    /// `"container"`: the default size, padding included, since there is no page element.
    Container(VlContainer),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlContainer {
    Container,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlViewStep {
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub step: f64,
    /// Which band the step measures. Accepted; the position band is used.
    #[serde(rename = "for", skip_serializing_if = "Option::is_none")]
    pub step_for: Option<VlStepFor>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlStepFor {
    Position,
    Offset,
}

/// Recursive composition child. Unit fields are optional where a parent may provide inherited data
/// or encoding; the frontend validates each resolved leaf against its existing mark-specific parser.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlCompositionChildSpec {
    Layer(Box<VlLayerSpec>),
    HConcat(Box<VlHConcatSpec>),
    VConcat(Box<VlVConcatSpec>),
    Concat(Box<VlConcatSpec>),
    Repeat(Box<VlRepeatSpec>),
    Facet(Box<VlFacetSpec>),
    Unit(Box<VlCompositionUnitSpec>),
    FacetedUnit(Box<VlFacetedUnitSpec>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCompositionUnitSpec {
    pub mark: VlCompositionMark,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<VlCompositionEncoding>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<VlProjection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlConfig>,
}

/// Mark union for a composition leaf. Detailed encoding validation is performed after inheritance.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlCompositionMark {
    Bar(MarkBar),
    Line(MarkLine),
    Trail(MarkTrail),
    Area(MarkArea),
    Point(MarkPoint),
    Circle(MarkCircle),
    Square(MarkSquare),
    Arc(MarkArc),
    Rect(MarkRect),
    Image(MarkImageObject),
    GeoShape(MarkGeoShape),
    ErrorBar(MarkErrorBar),
    ErrorBand(MarkErrorBand),
    Tick(MarkTick),
    Rule(MarkRule),
    Ranged(MarkRangedRect),
    RangedArea(MarkRangedArea),
    BoxPlot(MarkBoxPlot),
    Text(Box<MarkText>),
}

/// Composition data accepts the Vega-Lite data forms so unsupported URL data can be reported by
/// the frontend with a stable path instead of disappearing at schema validation.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCompositionData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<VlGeoDataFormat>,
    /// Name of the data in `datasets`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<VlSequence>,
}

/// Partial encoding accepted on a child and resolved before mark-specific parsing.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCompositionEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude2: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude2: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<serde_json::Value>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<serde_json::Value>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<serde_json::Value>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<serde_json::Value>,
    #[serde(rename = "xError", skip_serializing_if = "Option::is_none")]
    pub x_error: Option<serde_json::Value>,
    #[serde(rename = "xError2", skip_serializing_if = "Option::is_none")]
    pub x_error2: Option<serde_json::Value>,
    #[serde(rename = "yError", skip_serializing_if = "Option::is_none")]
    pub y_error: Option<serde_json::Value>,
    #[serde(rename = "yError2", skip_serializing_if = "Option::is_none")]
    pub y_error2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<serde_json::Value>,
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    pub x_offset: Option<serde_json::Value>,
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    pub y_offset: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlLayerSpec {
    #[serde(deserialize_with = "deserialize_nonempty_composition_children")]
    #[schemars(length(min = 1))]
    pub layer: Vec<VlCompositionChildSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<VlCompositionEncoding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<VlProjection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlCompositionResolve>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Only at the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlCompositionConfig")]
    pub config: Option<VlCompositionConfig>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlHConcatSpec {
    #[serde(deserialize_with = "deserialize_nonempty_composition_children")]
    #[schemars(length(min = 1))]
    pub hconcat: Vec<VlCompositionChildSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlCompositionResolve>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<VlRowCol<f64>>,
    /// How the views line up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlRowCol<VlGridAlign>>,
    /// Whether the views are centered next to each other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<VlRowCol<bool>>,
    /// Whether the views are placed with or without what is drawn around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<VlGridBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    /// Only at the top level. A concatenation always grows around its views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Only at the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlCompositionConfig")]
    pub config: Option<VlCompositionConfig>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlVConcatSpec {
    #[serde(deserialize_with = "deserialize_nonempty_composition_children")]
    #[schemars(length(min = 1))]
    pub vconcat: Vec<VlCompositionChildSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlCompositionResolve>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<VlRowCol<f64>>,
    /// How the views line up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlRowCol<VlGridAlign>>,
    /// Whether the views are centered next to each other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<VlRowCol<bool>>,
    /// Whether the views are placed with or without what is drawn around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<VlGridBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    /// Only at the top level. A concatenation always grows around its views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Only at the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlCompositionConfig")]
    pub config: Option<VlCompositionConfig>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
}

/// Views in a grid.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlConcatSpec {
    #[serde(deserialize_with = "deserialize_nonempty_composition_children")]
    #[schemars(length(min = 1))]
    pub concat: Vec<VlCompositionChildSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlCompositionResolve>,
    /// The views in one row. All of them when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<u64>,
    /// The pixels between the views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<VlRowCol<f64>>,
    /// How the views line up in rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlRowCol<VlGridAlign>>,
    /// Whether the views are centered in their rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<VlRowCol<bool>>,
    /// Whether the views are placed with or without what is drawn around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<VlGridBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    /// Only at the top level. A concatenation always grows around its views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Only at the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlCompositionConfig")]
    pub config: Option<VlCompositionConfig>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
}

/// One view for each field of a list.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRepeatSpec {
    pub repeat: VlRepeat,
    /// The view to repeat. `{"repeat": ...}` stands for a field name in it.
    pub spec: VlCompositionChildSpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlCompositionResolve>,
    /// The views in one row. All of them when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<u64>,
    /// The pixels between the views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<VlRowCol<f64>>,
    /// How the views line up in rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlRowCol<VlGridAlign>>,
    /// Whether the views are centered in their rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<VlRowCol<bool>>,
    /// Whether the views are placed with or without what is drawn around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<VlGridBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    /// Only at the top level. A grid of views always grows around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Only at the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlCompositionConfig")]
    pub config: Option<VlCompositionConfig>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
}

/// The fields that `repeat` lists.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRepeat {
    /// One view after the other: `{"repeat": "repeat"}`.
    Fields(#[schemars(length(min = 1))] Vec<String>),
    Mapping(VlRepeatMapping),
}

/// A grid of views, or their layers.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("minProperties" = 1))]
pub struct VlRepeatMapping {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>", length(min = 1))]
    pub row: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>", length(min = 1))]
    pub column: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>", length(min = 1))]
    pub layer: Option<Vec<String>>,
}

/// One view for each part of the data.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFacetSpec {
    pub facet: VlFacet,
    /// The view of each part.
    pub spec: VlFacetedView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlCompositionResolve>,
    /// The views in one row of a facet without `row` and `column`. All of them when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<u64>,
    /// The pixels between the views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<VlRowCol<f64>>,
    /// How the views line up in rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlRowCol<VlGridAlign>>,
    /// Whether the views are centered in their rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<VlRowCol<bool>>,
    /// Whether the views are placed with or without what is drawn around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<VlGridBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    /// Only at the top level. A grid of views always grows around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Only at the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlCompositionConfig")]
    pub config: Option<VlCompositionConfig>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
}

/// What a facet divides: a view without data of its own.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlFacetedView {
    Layer(Box<VlLayerSpec>),
    Unit(Box<VlCompositionUnitSpec>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlFacet {
    /// One view after the other.
    Field(Box<VlFacetDefinition>),
    Mapping(Box<VlFacetMapping>),
}

/// A grid of views.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("minProperties" = 1))]
pub struct VlFacetMapping {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlFacetDefinition")]
    pub row: Option<VlFacetDefinition>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlFacetDefinition")]
    pub column: Option<VlFacetDefinition>,
}

/// A unit view with a `row`, `column` or `facet` channel.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFacetedUnitSpec {
    pub mark: VlCompositionMark,
    #[serde(deserialize_with = "deserialize_faceted_encoding")]
    #[schemars(extend("anyOf" = [
        {"required": ["row"]},
        {"required": ["column"]},
        {"required": ["facet"]}
    ]))]
    pub encoding: VlFacetedEncoding,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<VlProjection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlCompositionData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlCompositionResolve>,
    /// The pixels between the views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<VlRowCol<f64>>,
    /// How the views line up in rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlRowCol<VlGridAlign>>,
    /// Whether the views are centered in their rows and columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<VlRowCol<bool>>,
    /// Whether the views are placed with or without what is drawn around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<VlGridBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Only at the top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    /// Only at the top level. A grid of views always grows around them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Only at the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlCompositionConfig")]
    pub config: Option<VlCompositionConfig>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
}

fn deserialize_faceted_encoding<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<VlFacetedEncoding, D::Error> {
    let encoding = VlFacetedEncoding::deserialize(deserializer)?;
    if encoding.row.is_none() && encoding.column.is_none() && encoding.facet.is_none() {
        return Err(serde::de::Error::custom("no facet channel"));
    }
    Ok(encoding)
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFacetedEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<VlFacetChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<VlFacetChannel>,
    /// One view after the other. Not used beside `row` and `column`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facet: Option<VlFacetChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude2: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude2: Option<VlMapPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<serde_json::Value>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<serde_json::Value>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<serde_json::Value>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<serde_json::Value>,
    #[serde(rename = "xError", skip_serializing_if = "Option::is_none")]
    pub x_error: Option<serde_json::Value>,
    #[serde(rename = "xError2", skip_serializing_if = "Option::is_none")]
    pub x_error2: Option<serde_json::Value>,
    #[serde(rename = "yError", skip_serializing_if = "Option::is_none")]
    pub y_error: Option<serde_json::Value>,
    #[serde(rename = "yError2", skip_serializing_if = "Option::is_none")]
    pub y_error2: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<serde_json::Value>,
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    pub x_offset: Option<serde_json::Value>,
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    pub y_offset: Option<serde_json::Value>,
}

/// The field that a facet divides the data by.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlFacetDefinition {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlFacetFieldType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<serde_json::Value>,
    /// The title of the headers. The default names the field.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<serde_json::Value>,
    /// The order of the views: a direction, the values in order, or a field to order by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlFacetSort>,
    /// `null` for no title and no names of rows and columns.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub header: Option<Option<Box<VlHeader>>>,
}

/// A facet channel of a unit view, which also places the grid.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlFacetChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlFacetFieldType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<serde_json::Value>,
    /// The title of the headers. The default names the field.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<serde_json::Value>,
    /// The order of the views: a direction, the values in order, or a field to order by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlFacetSort>,
    /// `null` for no title and no names of rows and columns.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub header: Option<Option<Box<VlHeader>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlRowCol<VlGridAlign>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<VlRowCol<bool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<VlRowCol<f64>>,
    /// Only for `facet`: the views in one row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<u64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlFacetFieldType {
    Nominal,
    Ordinal,
    Quantitative,
    Temporal,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlFacetSort {
    Order(VlSortOrder),
    Values(Vec<serde_json::Value>),
    Field(VlFacetSortField),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFacetSortField {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// How to sum up the field over a part. The default is `min`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlSortOrder>,
}

/// The names of the views of a facet and the title above them.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlHeader {
    /// A text, or `null` or `""` for none.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<serde_json::Value>,
    /// Whether rows and columns have names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<bool>,
    /// A Vega expression with `datum.label` and `datum.value`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_expr: Option<String>,
    /// A d3 format of numbers or dates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_type: Option<VlHeaderFormatType>,
    /// The side of the names and the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlHeaderOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_align: Option<VlHeaderAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_anchor: Option<VlHeaderAnchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_baseline: Option<VlHeaderBaseline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub title_font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_weight: Option<VlFontWeight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub title_limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_line_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_orient: Option<VlHeaderOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_padding: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_align: Option<VlHeaderAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_anchor: Option<VlHeaderAnchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_baseline: Option<VlHeaderBaseline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub label_font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_weight: Option<VlFontWeight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub label_limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_line_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_orient: Option<VlHeaderOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_padding: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlHeaderFormatType {
    Number,
    Time,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlHeaderOrient {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlHeaderAlign {
    Left,
    Center,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlHeaderAnchor {
    Start,
    Middle,
    End,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlHeaderBaseline {
    Top,
    Middle,
    Bottom,
    Alphabetic,
}

/// One value for the rows and columns of a grid, or one each.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRowCol<T> {
    Both(T),
    Each(VlRowColSides<T>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRowColSides<T> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<T>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlGridAlign {
    /// The views follow each other without lining up.
    None,
    /// Every row and column is as large as its largest view.
    Each,
    /// All rows, and all columns, are as large as the largest view.
    All,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlGridBounds {
    Full,
    Flush,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCompositionResolve {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlScaleResolution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<VlAxisResolution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<VlLegendResolution>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlScaleResolution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlResolveMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlResolveMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlResolveMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlResolveMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlResolveMode>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlAxisResolution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlResolveMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlResolveMode>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlLegendResolution {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlResolveMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlResolveMode>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlResolveMode {
    Shared,
    Independent,
}

fn deserialize_nonempty_composition_children<'de, D>(
    deserializer: D,
) -> Result<Vec<VlCompositionChildSpec>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let children = Vec::<VlCompositionChildSpec>::deserialize(deserializer)?;
    if children.is_empty() {
        return Err(serde::de::Error::custom(
            "composition child array must contain at least one spec",
        ));
    }
    Ok(children)
}

// ────────────────────────────────────────────────
// Common helpers
// ────────────────────────────────────────────────

/// Data of a view: its records in `values`, the name of one of the `datasets`, or a `sequence`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlData {
    /// The records. A value that is not an object, such as a number, is a record with the
    /// field `data`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<serde_json::Value>>,
    /// Name of the data in `datasets`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<VlSequence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<VlParseFormat>,
}

/// Records that count from `start` up to, but without, `stop`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlSequence {
    pub start: f64,
    pub stop: f64,
    /// 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// The field to write, `data` by default.
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub as_field: Option<String>,
}

/// How to read the fields of the records.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlParseFormat {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse: Option<VlParse>,
}

/// By field, one of `"number"`, `"string"`, `"boolean"`, `"date"`, `"date:'<format>'"`,
/// `"utc:'<format>'"` with a d3 time format, or null to keep the field as it is.
pub type VlParse = std::collections::BTreeMap<String, Option<String>>;

/// One step of `transform`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTransform {
    Filter(VlFilterTransform),
    Calculate(VlCalculateTransform),
    Aggregate(VlAggregateTransform),
    JoinAggregate(VlJoinAggregateTransform),
    Window(VlWindowTransform),
    Bin(VlBinTransform),
    TimeUnit(VlTimeUnitTransform),
    Stack(VlStackTransform),
    Fold(VlFoldTransform),
    Flatten(VlFlattenTransform),
    Pivot(VlPivotTransform),
    Impute(VlImputeTransform),
    Lookup(VlLookupTransform),
    Density(VlDensityTransform),
    Quantile(VlQuantileTransform),
    Regression(VlRegressionTransform),
    Loess(VlLoessTransform),
    Sample(VlSampleTransform),
}

/// Keeps the records that satisfy a predicate.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFilterTransform {
    pub filter: VlPredicate,
}

/// Stores the value of a Vega expression in the field `as`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCalculateTransform {
    pub calculate: String,
    #[serde(rename = "as")]
    pub field: String,
}

/// Replaces the records of each group with one of summaries.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlAggregateTransform {
    pub aggregate: Vec<VlAggregateSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
}

/// Adds summaries of its group to each record.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlJoinAggregateTransform {
    pub joinaggregate: Vec<VlTransformSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
}

/// One summary of `aggregate`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlAggregateSummary {
    pub op: VlAggregateTransformOp,
    /// Not needed by `count`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "as")]
    pub field_as: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlAggregateTransformOp {
    Op(VlTransformOp),
    Exponential(VlTransformExponential),
    ExponentialB(VlTransformExponentialB),
}

/// One summary of `joinaggregate`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTransformSummary {
    pub op: VlTransformOp,
    /// Not needed by `count`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "as")]
    pub field_as: String,
}

/// A summary of a group of records.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTransformOp {
    Aggregate(VlAggregateOp),
    Record(VlTransformRecordOp),
}

/// The record with the smallest or the largest value, or all records.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTransformRecordOp {
    Argmin,
    Argmax,
    Values,
}

/// An exponential moving average with this weight.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTransformExponential {
    pub exponential: f64,
}

/// An exponential moving average with this weight and bias correction.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTransformExponentialB {
    pub exponentialb: f64,
}

/// One key of the order of the records.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTransformSort {
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlTransformOrder>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTransformOrder {
    Ascending,
    Descending,
}

/// Adds ranks, neighbouring values and moving summaries to each record.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlWindowTransform {
    pub window: Vec<VlWindowSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<Vec<VlTransformSort>>,
    /// Records before and after the current one; null is no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<[Option<i64>; 2]>,
    /// Whether the frame ignores records with the same order (default false).
    #[serde(rename = "ignorePeers", skip_serializing_if = "Option::is_none")]
    pub ignore_peers: Option<bool>,
}

/// One value of `window`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlWindowSummary {
    pub op: VlWindowOp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Of `ntile`, `lag`, `lead` and `nth_value`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub param: Option<f64>,
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub names: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlWindowOp {
    Window(VlWindowOnlyOp),
    Summary(VlTransformOp),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VlWindowOnlyOp {
    RowNumber,
    Rank,
    DenseRank,
    PercentRank,
    CumeDist,
    Ntile,
    Lag,
    Lead,
    FirstValue,
    LastValue,
    NthValue,
    PrevValue,
    NextValue,
}

/// Adds the start and the end of the bin of a number.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBinTransform {
    pub bin: VlTransformBin,
    pub field: String,
    /// A name, or two for the start and the end.
    #[serde(rename = "as")]
    pub names: VlTransformNames,
}

/// `true` or the parameters.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTransformBin {
    #[schemars(extend("const" = true))]
    Enabled(bool),
    Params(VlTransformBinParams),
}

/// Parameters of Vega's bin transform, with `anchor`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTransformBinParams {
    /// Upper bound on the number of bins (default 10, or 6 for colors).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maxbins: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minstep: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divide: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nice: Option<bool>,
    /// A value that a bin starts at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTransformNames {
    One(String),
    Two([String; 2]),
}

/// Adds the start and, as `<as>_end`, the end of the unit of a time.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTimeUnitTransform {
    #[serde(rename = "timeUnit")]
    pub time_unit: VlTimeUnit,
    pub field: String,
    #[serde(rename = "as")]
    pub field_as: String,
}

/// Adds where each record starts and ends in the stack of its group.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlStackTransform {
    pub stack: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<VlTransformOffset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<Vec<VlTransformSort>>,
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub names: Option<VlTransformNames>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTransformOffset {
    Zero,
    Center,
    Normalize,
}

/// Makes a record of each of some fields.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFoldTransform {
    pub fold: Vec<String>,
    /// Default `["key", "value"]`.
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
}

/// Makes a record of each item of some arrays.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFlattenTransform {
    pub flatten: Vec<String>,
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
}

/// Makes a field of each value of a field.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPivotTransform {
    pub pivot: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    /// Default `sum`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<VlTransformOp>,
    /// Largest number of fields; 0 is no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// Fills in missing values and records.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlImputeTransform {
    pub impute: String,
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyvals: Option<VlImputeKeys>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<VlImputeMethod>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<serde_json::Value>,
    /// Records before and after the current one; null is no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<[Option<i64>; 2]>,
}

/// Keys every group needs a record of.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlImputeKeys {
    Values(Vec<serde_json::Value>),
    Sequence(VlImputeSequence),
}

/// The numbers from `start` to before `stop`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlImputeSequence {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    pub stop: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlImputeMethod {
    Value,
    Mean,
    Median,
    Min,
    Max,
}

/// Adds values of the record of other data that has the same key.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlLookupTransform {
    pub lookup: String,
    pub from: VlLookupData,
    /// Names for `from.fields`, or one name for the whole record without them.
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub names: Option<VlLookupNames>,
    /// For a key that is not found (default null).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub default: Option<serde_json::Value>,
}

/// The data to look up in.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlLookupData {
    pub data: VlLookupValues,
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
}

/// Inline data, looked up in as it is: Vega-Lite does not apply a `format.parse` here.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlLookupValues {
    /// Either these or the `name` of one of the `datasets`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<serde_json::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlLookupNames {
    One(String),
    Many(Vec<String>),
}

/// A kernel density estimate for each group.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlDensityTransform {
    pub density: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cumulative: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<bool>,
    /// Default 0, which estimates it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bandwidth: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minsteps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maxsteps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<f64>,
    /// Default `shared`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolve: Option<VlDensityResolve>,
    /// Default `["value", "density"]`.
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 2))]
    pub names: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlDensityResolve {
    Shared,
    Independent,
}

/// The values below which certain shares of each group are.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlQuantileTransform {
    pub quantile: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probs: Option<Vec<f64>>,
    /// Default 0.01. Not used with `probs`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// Default `["prob", "value"]`.
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 2))]
    pub names: Option<Vec<String>>,
}

/// Points of the curve that fits each group.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRegressionTransform {
    pub regression: String,
    pub on: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    /// Default `linear`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<VlRegressionMethod>,
    /// Of `poly` (default 3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 2]>,
    /// The coefficients instead of points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<bool>,
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 2))]
    pub names: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlRegressionMethod {
    Linear,
    Log,
    Exp,
    Pow,
    Quad,
    Poly,
}

/// A smoothed value for each `on` of a group.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlLoessTransform {
    pub loess: String,
    pub on: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groupby: Option<Vec<String>>,
    /// Default 0.3.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bandwidth: Option<f64>,
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 2))]
    pub names: Option<Vec<String>>,
}

/// Keeps all records when there are not more than this, or none for 0; a random choice is an
/// error.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlSampleTransform {
    pub sample: f64,
}

/// A Vega expression, a test of one field, or a combination of predicates.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPredicate {
    Expression(String),
    Not(VlPredicateNot),
    And(VlPredicateAnd),
    Or(VlPredicateOr),
    Field(Box<VlFieldPredicate>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPredicateNot {
    pub not: Box<VlPredicate>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPredicateAnd {
    pub and: Vec<VlPredicate>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPredicateOr {
    pub or: Vec<VlPredicate>,
}

const FIELD_TESTS: [&str; 8] = ["equal", "lt", "lte", "gt", "gte", "range", "oneOf", "valid"];

/// A test of one field. Give one of the tests; the compared values are numbers, strings,
/// booleans, null or date-time objects such as `{"year": 2012, "month": 3}`.
// A comparison with null is not an absent one, so null must survive as `Some`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("anyOf" = FIELD_TESTS.map(|test| serde_json::json!({"required": [test]}))))]
pub struct VlFieldPredicate {
    pub field: String,
    #[serde(rename = "timeUnit", skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlPredicateTimeUnit>,
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub equal: Option<serde_json::Value>,
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub lt: Option<serde_json::Value>,
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub lte: Option<serde_json::Value>,
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub gt: Option<serde_json::Value>,
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub gte: Option<serde_json::Value>,
    /// The two ends, both included; `null` leaves an end open.
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "[serde_json::Value; 2]")]
    pub range: Option<[serde_json::Value; 2]>,
    #[serde(
        rename = "oneOf",
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<serde_json::Value>")]
    pub one_of: Option<Vec<serde_json::Value>>,
    /// Whether the value must be neither null nor NaN (`true`) or one of them.
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub valid: Option<bool>,
}

/// The time unit both sides of a comparison are truncated to.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPredicateTimeUnit {
    Name(String),
    Params(VlPredicateTimeUnitParams),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPredicateTimeUnitParams {
    pub unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utc: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binned: Option<bool>,
}

/// GeoJSON data may be an inline record array, a Feature array, or one FeatureCollection.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlGeoData {
    /// Name of the data in `datasets`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<VlGeoDataFormat>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlGeoDataFormat {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub format_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    /// Path of the part of the data to use, such as `"features"` for the features of a
    /// FeatureCollection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub property: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse: Option<VlParse>,
}

/// An encoding channel: a data field reference with an optional type hint.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Type hint (e.g. "quantitative", "nominal"). Rendering infers types from data;
    /// point/square size additionally requires "quantitative" when this hint is present.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// Position channel of a text mark: [`VlChannel`] plus an `axis`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTextPositionChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Type hint (e.g. "quantitative", "nominal"). Rendering infers types from data;
    /// point/square size additionally requires "quantitative" when this hint is present.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Draws the labels in the middle of their bin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Puts the marks at the ends of their parts of a stack: "zero" / true or "normalize".
    /// Unlike bars, these marks do not stack unless told to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<VlPlaceStack>,
    /// Where between the start (0) and the end (1, the default) of its part a mark stands.
    #[serde(rename = "bandPosition", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub band_position: Option<f64>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
}

/// `encoding.<channel>.timeUnit`: a unit name such as `"yearmonth"`, `"month"` or
/// `"utchoursminutes"` (parts in the order year, quarter, month, dayofyear, date, day,
/// hours, minutes, seconds, milliseconds), or `{unit, utc}`. Timestamps are UTC.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTimeUnit {
    Name(String),
    Params(VlTimeUnitParams),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTimeUnitParams {
    pub unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utc: Option<bool>,
}

/// `encoding.<x|y>.sort` for a continuous scale.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlScaleSort {
    Ascending,
    Descending,
}

/// `encoding.<channel>.sort` for a discrete scale.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlSort {
    /// `null`: keep the data order.
    Null(()),
    /// "ascending", "descending", or a channel name such as "y" / "-y".
    Order(String),
    /// Explicit order; values not listed follow in data order.
    Values(Vec<VlSortValue>),
    ByEncoding(VlSortByEncoding),
    ByField(VlSortField),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlSortValue {
    Text(String),
    /// Kept as the JSON number so integers round-trip as integers (`1`, not `1.0`) and
    /// still match their category labels.
    Number(serde_json::Number),
    Bool(bool),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlSortByEncoding {
    pub encoding: String,
    #[serde(
        default,
        deserialize_with = "deserialize_sort_order",
        skip_serializing_if = "Option::is_none"
    )]
    pub order: Option<VlSortOrder>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlSortField {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// count, valid, distinct, sum, mean, average, median, min or max.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_sort_order",
        skip_serializing_if = "Option::is_none"
    )]
    pub order: Option<VlSortOrder>,
}

/// "ascending", "descending", or null (data order).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlSortOrder {
    Null(()),
    Order(String),
}

fn deserialize_sort_order<'de, D>(deserializer: D) -> Result<Option<VlSortOrder>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    VlSortOrder::deserialize(deserializer).map(Some)
}

fn deserialize_sort<'de, D>(deserializer: D) -> Result<Option<VlSort>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // An explicit `null` means "data order", so keep it instead of folding it into `None`.
    VlSort::deserialize(deserializer).map(Some)
}

/// Encoding-level aggregate operator (`encoding.<channel>.aggregate`).
///
/// Records are grouped by every non-aggregated field channel and the aggregated
/// value replaces the channel's field. Supported on bar `y` (or `x` for horizontal
/// bars), line / area / trail `y`,
/// point / circle / square `x` / `y`, and arc `theta`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlAggregateOp {
    Count,
    Valid,
    Missing,
    Distinct,
    Sum,
    Mean,
    Average,
    Median,
    Q1,
    Q3,
    Min,
    Max,
    Variance,
    Variancep,
    Stdev,
    Stdevp,
    Stderr,
    Product,
    /// Lower bound of a 95% bootstrap confidence interval of the mean.
    Ci0,
    /// Upper bound of a 95% bootstrap confidence interval of the mean.
    Ci1,
}

/// `encoding.<channel>.aggregate`: an operator name, or `{"argmin": field}` /
/// `{"argmax": field}` for the channel field of the record with the smallest /
/// largest `field`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlAggregate {
    Op(VlAggregateOp),
    Arg(VlArgAggregate),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum VlArgAggregate {
    Argmin(String),
    Argmax(String),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlCountOp {
    Count,
}

/// A quantitative measure channel: either a field channel (optionally aggregated)
/// or a field-less `{"aggregate": "count"}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlMeasure<T, C = VlCountChannel> {
    Field(T),
    Count(C),
}

/// Field-less record count (`{"aggregate": "count"}`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
}

/// Field-less count on a categorical line / trail `y` or a point / circle / square
/// position, which also accepts a quantitative `scale`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPositionCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// Field-less count on a temporal line / trail `y`, which also accepts `title`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTemporalCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlAxisTitleText>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// Field-less count on a temporal area `y`, which also accepts `title` and `stack`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTemporalAreaCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlAxisTitleText>,
    /// "zero"/true (default for areas with a color), "normalize", "center", or
    /// null/false to overlay.
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// Field-less count on a categorical area `y`, which also accepts `stack`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCategoricalAreaCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// "zero"/true (default for areas with a color), "normalize", "center", or
    /// null/false to overlay.
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// A field channel that may carry an encoding-level aggregate.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlMeasureChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Type hint. Must be "quantitative" when `aggregate` is set.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
}

/// Point / circle / square position channel: [`VlMeasureChannel`] plus a
/// quantitative `scale`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPointMeasureChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Type hint: "quantitative", "temporal", or "nominal" / "ordinal" for a point scale.
    /// Must be "quantitative" when `aggregate` or `scale` is set.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Draws the records in the middle of their bin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Puts the marks at the ends of their parts of a stack: "zero" / true or "normalize".
    /// Unlike bars, these marks do not stack unless told to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<VlPlaceStack>,
    /// Where between the start (0) and the end (1, the default) of its part a mark stands.
    #[serde(rename = "bandPosition", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub band_position: Option<f64>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Sort of a nominal / ordinal position (a point scale): "ascending" (default) /
    /// "descending", null (data order), an array of values, "x" / "-y" or
    /// `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// `stack` on the position of a point, circle, square or text mark.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPlaceStack {
    Flag(bool),
    Mode(VlPlaceStackMode),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlPlaceStackMode {
    Zero,
    Normalize,
}

/// A constant position: pixels from the left or the top of the view, or its far side.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlHorizontalPlace {
    Pixels(f64),
    End(VlWidthEnd),
}

/// See [`VlHorizontalPlace`].
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlVerticalPlace {
    Pixels(f64),
    End(VlHeightEnd),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlWidthEnd {
    Width,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlHeightEnd {
    Height,
}

/// `{"value": ...}` on a position channel, which then has no axis.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPlaceValue<P> {
    pub value: P,
}

/// The position of a point, circle, square or text mark: a field, a count of records or a
/// constant.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPlace<F, P> {
    Field(Box<F>),
    Count(Box<VlPlaceCountChannel>),
    Datum(Box<VlDatumPosition>),
    Value(VlPlaceValue<P>),
}

/// Field-less count on the position of a point, circle, square or text mark.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPlaceCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Puts the marks at the ends of their parts of a stack: "zero" / true or "normalize".
    /// Unlike bars, these marks do not stack unless told to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<VlPlaceStack>,
    /// Where between the start (0) and the end (1, the default) of its part a mark stands.
    #[serde(rename = "bandPosition", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub band_position: Option<f64>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// `encoding.<x|y>.scale` on a quantitative position channel: an explicit `domain`
/// (which includes zero only if it says so, as in Vega-Lite), one-sided `domainMin` /
/// `domainMax`, `zero`, `nice`, `padding` in pixels, `reverse`, `clamp`, and the `type`
/// (linear by default) with its parameter.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPositionScale {
    /// The first and last value; a decreasing domain turns the axis around. Numbers are
    /// kept as JSON numbers so integers round-trip as integers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<[serde_json::Number; 2]>,
    #[serde(rename = "domainMin", skip_serializing_if = "Option::is_none")]
    pub domain_min: Option<serde_json::Number>,
    #[serde(rename = "domainMax", skip_serializing_if = "Option::is_none")]
    pub domain_max: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    /// Round the domain outwards: a boolean, or for about how many ticks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nice: Option<VlScaleNice>,
    /// Pixels that the domain leaves free at both ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<serde_json::Number>,
    /// Run from the high end to the low one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlNumericScaleType>,
    /// The base of a `log` scale, 10 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<serde_json::Number>,
    /// The exponent of a `pow` scale, 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exponent: Option<serde_json::Number>,
    /// Up to about where a `symlog` scale stays linear, 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constant: Option<serde_json::Number>,
    /// Keep marks from outside the domain at its ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clamp: Option<bool>,
    /// Where the domain lies: two numbers of pixels from the left or the top of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<VlPositionRange>,
    /// In place of the first number of the range.
    #[serde(rename = "rangeMin", skip_serializing_if = "Option::is_none")]
    pub range_min: Option<serde_json::Number>,
    /// In place of the second number of the range.
    #[serde(rename = "rangeMax", skip_serializing_if = "Option::is_none")]
    pub range_max: Option<serde_json::Number>,
}

/// `range` of a continuous position scale.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPositionRange {
    Pixels([serde_json::Number; 2]),
    Side(VlRangeSide),
}

/// The whole side of the view.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlRangeSide {
    Width,
    Height,
}

/// The scale of a position channel whose type decides what it takes.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlAnyPositionScale {
    Quantitative(VlPositionScale),
    Temporal(Box<VlTimeScale>),
    Categorical(VlCategoryScale),
}

/// The scale of a channel with numbers or dates.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlContinuousScale {
    Quantitative(Box<VlPositionScale>),
    Temporal(Box<VlTimeScale>),
}

/// `encoding.<x|y>.scale` on a temporal position channel.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlTimeScale {
    /// The first and last date; a decreasing domain turns the axis around.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<[VlScaleDate; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_min: Option<VlScaleDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_max: Option<VlScaleDate>,
    /// Round the domain outwards: a boolean, for about how many ticks, or to a time interval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nice: Option<VlTimeScaleNice>,
    /// Pixels that the domain leaves free at both ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<serde_json::Number>,
    /// Run from the last date to the first one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    /// Has no effect on dates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlTimeScaleType>,
    /// Where the domain lies: two numbers of pixels from the left or the top of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<VlPositionRange>,
    /// In place of the first number of the range.
    #[serde(rename = "rangeMin", skip_serializing_if = "Option::is_none")]
    pub range_min: Option<serde_json::Number>,
    /// In place of the second number of the range.
    #[serde(rename = "rangeMax", skip_serializing_if = "Option::is_none")]
    pub range_max: Option<serde_json::Number>,
}

/// A date: milliseconds or a value of the channel's time unit, a date string, or a
/// `DateTime` object.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlScaleDate {
    Number(serde_json::Number),
    Text(String),
    Parts(serde_json::Map<String, serde_json::Value>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTimeScaleNice {
    Flag(bool),
    Count(serde_json::Number),
    Interval(String),
    Every(VlTimeScaleStep),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTimeScaleStep {
    pub interval: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<serde_json::Number>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTimeScaleType {
    Time,
    Utc,
}

/// `encoding.<x|y>.scale` on a nominal or ordinal position channel. Paddings are shares of
/// the step from one category to the next.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlCategoryScale {
    /// The categories in their order, all those of the data among them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<Vec<serde_json::Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<serde_json::Number>,
    /// Between the bands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_inner: Option<serde_json::Number>,
    /// Before the first and after the last band.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_outer: Option<serde_json::Number>,
    /// The share of the outer padding that goes before the first band.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<serde_json::Number>,
    /// Put the bands on whole pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<bool>,
    /// Run from the last category to the first one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    /// Has no effect on categories.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nice: Option<VlScaleNice>,
    /// Has no effect on categories.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlCategoryScaleType>,
    /// Where the bands lie: two numbers of pixels from the left or the top of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<VlPositionRange>,
    /// In place of the first number of the range.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_min: Option<serde_json::Number>,
    /// In place of the second number of the range.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_max: Option<serde_json::Number>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlCategoryScaleType {
    Band,
    Point,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlScaleNice {
    Flag(bool),
    Count(serde_json::Number),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlNumericScaleType {
    Linear,
    /// All numbers must be on one side of zero.
    Log,
    Pow,
    Sqrt,
    Symlog,
}

/// A property of an axis: one value, or one that depends on the tick.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTickValue<T> {
    Same(T),
    Conditional(VlConditionalTickValue<T>),
}

/// The value for the ticks that pass a test, and the one for the others.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlConditionalTickValue<T> {
    pub condition: VlTickConditions<T>,
    pub value: T,
}

/// `null` for no color or no dashes.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlValueOrNone<T> {
    Value(T),
    None(()),
}

/// One or more tests; the first that holds decides.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTickConditions<T> {
    One(VlTickCondition<T>),
    Many(#[schemars(length(max = 100))] Vec<VlTickCondition<T>>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTickCondition<T> {
    /// Tests `datum.value`, `datum.label` and `datum.index` (from 0 to 1) of a tick. The
    /// field of a predicate is one of these names.
    pub test: VlPredicate,
    pub value: T,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlTickOpacity(#[schemars(schema_with = "tick_opacity_schema")] pub serde_json::Number);

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlTickLength(
    #[schemars(schema_with = "tick_axis_length_schema")] pub serde_json::Number,
);

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlTickFontSize(
    #[schemars(schema_with = "tick_positive_font_size_schema")] pub serde_json::Number,
);

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlTickNumber(
    #[schemars(schema_with = "tick_axis_number_schema")] pub serde_json::Number,
);

/// `encoding.<x|y>.axis` on a position channel: the title (`null` for none), the axis line
/// (`domain`), the grid, the ticks and their labels, and where the axis stands.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlPositionAxis {
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// No effect on a static image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aria: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub band_position: Option<serde_json::Number>,
    /// No effect on a static image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_dash: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "opacity_schema")]
    pub domain_opacity: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub domain_width: Option<serde_json::Number>,
    /// d3-format specifier, e.g. `",.2f"`, `".0%"`, `"~s"`, or for dates a d3-time-format
    /// specifier such as `"%b %Y"`, or one for each time unit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<VlAxisFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_type: Option<VlAxisFormatType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_color: Option<VlTickValue<VlValueOrNone<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_dash: Option<VlTickValue<VlValueOrNone<Vec<f64>>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_opacity: Option<VlTickValue<VlTickOpacity>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_width: Option<VlTickValue<VlTickLength>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_align: Option<VlTickValue<VlAxisTextAlign>>,
    /// Degrees; any angle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub label_angle: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_baseline: Option<VlTickValue<VlAxisTextBaseline>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_bound: Option<VlSwitchOrNumber>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_color: Option<VlTickValue<VlValueOrNone<String>>>,
    /// Vega expression of the text of a label, from `datum.value`, `datum.label` and
    /// `datum.index`. An array writes one line each.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_expr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_flush: Option<VlSwitchOrNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub label_flush_offset: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font: Option<VlTickValue<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_font_size: Option<VlTickValue<VlTickFontSize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_style: Option<VlTickValue<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_weight: Option<VlTickValue<VlFontWeight>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub label_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_offset: Option<VlTickValue<VlTickNumber>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_opacity: Option<VlTickValue<VlTickOpacity>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_overlap: Option<VlLabelOverlap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_padding: Option<VlTickValue<VlTickNumber>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub label_separation: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub max_extent: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub min_extent: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub offset: Option<serde_json::Number>,
    /// `bottom` or `top` for x, `left` or `right` for y.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlAxisOrient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub position: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_band: Option<VlTickBand>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_color: Option<VlTickValue<VlValueOrNone<String>>>,
    /// About how many ticks a continuous axis has, or on a time scale the interval between
    /// them (`"month"`, `{"interval": "day", "step": 5}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_count: Option<VlAxisTickCount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_dash: Option<VlTickValue<VlValueOrNone<Vec<f64>>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub tick_min_step: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub tick_offset: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_opacity: Option<VlTickValue<VlTickOpacity>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_size: Option<VlTickValue<VlTickLength>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_width: Option<VlTickValue<VlTickLength>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_align: Option<VlAxisTextAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_anchor: Option<VlTitleAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_angle: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_baseline: Option<VlAxisTextBaseline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_font_size_schema")]
    pub title_font_size: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_weight: Option<VlFontWeight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub title_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "opacity_schema")]
    pub title_opacity: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_x: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_y: Option<serde_json::Number>,
    /// The ticks to draw: numbers, dates or categories.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub zindex: Option<serde_json::Number>,
}

/// A title: a string, or an array of lines.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlAxisTitleText {
    Line(String),
    Lines(Vec<String>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlAxisOrient {
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlAxisTextAlign {
    Left,
    Center,
    Right,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlAxisTextBaseline {
    Alphabetic,
    Top,
    Middle,
    Bottom,
}

/// Whether the ticks of a band scale mark the middle of the bands or their ends.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTickBand {
    Center,
    Extent,
}

/// `true` / `false`, or how many pixels are allowed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlSwitchOrNumber {
    Switch(bool),
    Pixels(serde_json::Number),
}

/// How labels that would overlap are thinned out (`true` is `"parity"`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlLabelOverlap {
    Switch(bool),
    Method(VlLabelOverlapMethod),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlLabelOverlapMethod {
    Parity,
    Greedy,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlAxisFormat {
    One(String),
    ByUnit(Box<VlTimeFormats>),
}

/// How dates are written that start such a unit but no longer one.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTimeFormats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quarter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milliseconds: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlAxisFormatType {
    Number,
    Time,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlAxisTickCount {
    Count(#[schemars(range(min = 0, max = 1_000))] f64),
    Interval(String),
    Every(VlTimeScaleStep),
}

/// `null` reads as unset in all of these, as in the renderer.
fn axis_number_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["number", "null"]})
}

fn axis_length_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["number", "null"], "minimum": 0})
}

fn opacity_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["number", "null"], "minimum": 0, "maximum": 1})
}

fn tick_opacity_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "number", "minimum": 0, "maximum": 1})
}

fn tick_axis_length_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "number", "minimum": 0})
}

fn tick_positive_font_size_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "number", "exclusiveMinimum": 0.0})
}

fn tick_axis_number_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "number"})
}

/// `encoding.color` of bar, point, circle and square marks: a field channel with an
/// optional legend.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlLegendColorChannel {
    pub field: String,
    /// One color for each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// The `legend` of a color or size channel: where it goes (`orient: "none"` puts it at
/// `legendX` and `legendY` from the top left of the view), its title
/// (`null` for none), the title and label styles, how the entries are arranged and their
/// symbols.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlLegend {
    /// The d3 format of labels that are numbers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlLegendOrient>,
    /// With `orient: "none"`: from the left of the view, `0` by default.
    #[serde(default, rename = "legendX", skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_position_schema")]
    pub legend_x: Option<serde_json::Number>,
    /// With `orient: "none"`: from the top of the view, `0` by default.
    #[serde(default, rename = "legendY", skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_position_schema")]
    pub legend_y: Option<serde_json::Number>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_color: Option<String>,
    /// Positive; kept as a JSON number so integers round-trip as integers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_font_size_schema")]
    pub title_font_size: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_color: Option<String>,
    /// Positive; kept as a JSON number so integers round-trip as integers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_font_size_schema")]
    pub label_font_size: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub title_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub title_padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub label_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub label_offset: Option<serde_json::Number>,
    /// Whether the entries (or the color bar) run across or down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<VlLegendDirection>,
    /// Entries in a row; `0` puts them all in one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_count_schema")]
    pub columns: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub row_padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub column_padding: Option<serde_json::Number>,
    /// Distance from the chart, or from the edges of the plot area in a corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub offset: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub gradient_length: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub gradient_thickness: Option<serde_json::Number>,
    /// The side of the entries (or the color bar) that the title is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_orient: Option<VlHeaderOrient>,
    /// Where the title is along that side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_anchor: Option<VlLegendTitleAnchor>,
    /// The height of every entry, to which its symbol is cut; `0` leaves them whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub clip_height: Option<serde_json::Number>,
    /// Symbol drawn for each entry instead of the mark's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_type: Option<VlSymbol>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub symbol_size: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub symbol_stroke_width: Option<serde_json::Number>,
    /// The most entries shown; `0` shows all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_count_schema")]
    pub symbol_limit: Option<serde_json::Number>,
    /// Fills symbols the color scale does not, as in a size legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_fill_color: Option<String>,
    /// Outlines symbols the color scale does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_stroke_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub symbol_opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub gradient_opacity: Option<f64>,
    /// About how many values a gradient or size legend labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub tick_count: Option<serde_json::Number>,
    /// The values shown, in this order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<VlLegendValue>>,
}

/// One of `legend.values`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlLegendValue {
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    /// A `DateTime` object, for a color field of dates.
    Parts(serde_json::Map<String, serde_json::Value>),
}

/// `legend.titleAnchor`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlLegendTitleAnchor {
    Start,
    Middle,
    End,
}

/// `config.legend`: the defaults of every legend.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlLegendConfig {
    /// Hides the legends of channels without a `legend` object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlLegendOrient>,
    /// With `orient: "none"`: from the left of the view, `0` by default.
    #[serde(default, rename = "legendX", skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_position_schema")]
    pub legend_x: Option<serde_json::Number>,
    /// With `orient: "none"`: from the top of the view, `0` by default.
    #[serde(default, rename = "legendY", skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_position_schema")]
    pub legend_y: Option<serde_json::Number>,
    /// `null` removes the titles that come from field names.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<()>>,
    /// Whether the entries or the color bar run across, on every kind of legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient_direction: Option<VlLegendDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_font_size_schema")]
    pub title_font_size: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_font_size_schema")]
    pub label_font_size: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub title_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub title_padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub label_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub label_offset: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_count_schema")]
    pub columns: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub row_padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub column_padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub offset: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub gradient_length: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub gradient_thickness: Option<serde_json::Number>,
    /// The side of the entries (or the color bar) that the title is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_orient: Option<VlHeaderOrient>,
    /// Where the title is along that side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_anchor: Option<VlLegendTitleAnchor>,
    /// The height of every entry, to which its symbol is cut; `0` leaves them whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub clip_height: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_type: Option<VlSymbol>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub symbol_size: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub symbol_stroke_width: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_count_schema")]
    pub symbol_limit: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_fill_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_stroke_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub symbol_opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub gradient_opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "legend_length_schema")]
    pub tick_count: Option<serde_json::Number>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VlLegendOrient {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    None,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlLegendDirection {
    Horizontal,
    Vertical,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlNumberFormatType {
    Number,
}

/// A length of a legend; `null` reads as unset, as in the renderer.
fn legend_length_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["number", "null"], "minimum": 0, "maximum": 10_000})
}

fn legend_position_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["number", "null"], "minimum": -10_000, "maximum": 10_000})
}

fn legend_count_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["integer", "null"], "minimum": 0, "maximum": 10_000})
}

/// A positive font size (`0` is rejected, as the renderer does).
fn positive_font_size_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    // `null` reads as unset, as in the renderer.
    schemars::json_schema!({
        "type": ["number", "null"],
        "exclusiveMinimum": 0.0
    })
}

/// Keep an explicit `null` apart from a missing key: `Some(None)` for `null`.
fn deserialize_explicit_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Vega-Lite `autosize`: how the view and the image are sized.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlAutosize {
    Type(VlAutosizeType),
    Params(VlAutosizeParams),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VlAutosizeType {
    /// The image grows around the view.
    Pad,
    /// The image has the given size and the view shrinks.
    Fit,
    FitX,
    FitY,
    /// The image has the given size and nothing makes room for axes, legends and titles.
    None,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlAutosizeParams {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub autosize_type: Option<VlAutosizeType>,
    /// Whether the given size includes the padding.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contains: Option<VlAutosizeContains>,
    /// Accepted; an image is laid out once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resize: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlAutosizeContains {
    Content,
    Padding,
}

/// Reads a member that is given: `null` is not one, as in the parser.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// `Mean of price`, `MEAN(price)` or `price`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlFieldTitle {
    Verbal,
    Functional,
    Plain,
}

/// Adds the members that every `config` takes: how default titles name the fields, and the
/// defaults of position axes (all axes, those of a channel or a side, and those of a kind
/// of scale).
macro_rules! config_with_axes {
    ($(#[$meta:meta])* pub struct $name:ident { $($members:tt)* }) => {
        $(#[$meta])*
        pub struct $name {
            $($members)*
            #[serde(skip_serializing_if = "Option::is_none")]
            pub range: Option<Box<VlRangeConfig>>,
            /// The default title of counts, "Count of Records" if absent.
            #[serde(
                rename = "countTitle",
                default,
                deserialize_with = "present",
                skip_serializing_if = "Option::is_none"
            )]
            pub count_title: Option<Option<String>>,
            /// How the default titles name fields.
            #[serde(rename = "fieldTitle", skip_serializing_if = "Option::is_none")]
            pub field_title: Option<VlFieldTitle>,
            /// The d3 format of numbers without one of their own.
            #[serde(rename = "numberFormat", skip_serializing_if = "Option::is_none")]
            pub number_format: Option<String>,
            /// That of the axes of `stack: "normalize"`, ".0%" if absent.
            #[serde(
                rename = "normalizedNumberFormat",
                default,
                deserialize_with = "present",
                skip_serializing_if = "Option::is_none"
            )]
            pub normalized_number_format: Option<Option<String>>,
            /// The d3 format of dates in texts and headers, "%b %d, %Y" if absent.
            #[serde(rename = "timeFormat", skip_serializing_if = "Option::is_none")]
            pub time_format: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub axis: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisBand", skip_serializing_if = "Option::is_none")]
            pub axis_band: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisBottom", skip_serializing_if = "Option::is_none")]
            pub axis_bottom: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisDiscrete", skip_serializing_if = "Option::is_none")]
            pub axis_discrete: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisLeft", skip_serializing_if = "Option::is_none")]
            pub axis_left: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisPoint", skip_serializing_if = "Option::is_none")]
            pub axis_point: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisQuantitative", skip_serializing_if = "Option::is_none")]
            pub axis_quantitative: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisRight", skip_serializing_if = "Option::is_none")]
            pub axis_right: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisTemporal", skip_serializing_if = "Option::is_none")]
            pub axis_temporal: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisTop", skip_serializing_if = "Option::is_none")]
            pub axis_top: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisX", skip_serializing_if = "Option::is_none")]
            pub axis_x: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisXBand", skip_serializing_if = "Option::is_none")]
            pub axis_x_band: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisXDiscrete", skip_serializing_if = "Option::is_none")]
            pub axis_x_discrete: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisXPoint", skip_serializing_if = "Option::is_none")]
            pub axis_x_point: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisXQuantitative", skip_serializing_if = "Option::is_none")]
            pub axis_x_quantitative: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisXTemporal", skip_serializing_if = "Option::is_none")]
            pub axis_x_temporal: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisY", skip_serializing_if = "Option::is_none")]
            pub axis_y: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisYBand", skip_serializing_if = "Option::is_none")]
            pub axis_y_band: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisYDiscrete", skip_serializing_if = "Option::is_none")]
            pub axis_y_discrete: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisYPoint", skip_serializing_if = "Option::is_none")]
            pub axis_y_point: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisYQuantitative", skip_serializing_if = "Option::is_none")]
            pub axis_y_quantitative: Option<Box<VlAxisConfig>>,
            #[serde(rename = "axisYTemporal", skip_serializing_if = "Option::is_none")]
            pub axis_y_temporal: Option<Box<VlAxisConfig>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub scale: Option<Box<VlScaleConfig>>,
            /// The defaults of all map projections.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub projection: Option<Box<VlProjection>>,
            /// The defaults of all marks. Those of a type and of a style count before them.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub mark: Option<Box<VlMarkDefaults<VlPaint>>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub bar: Option<Box<VlMarkDefaults<VlPaint>>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub rect: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub point: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub circle: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub square: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub line: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub trail: Option<Box<VlMarkDefaults<VlPaint>>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub area: Option<Box<VlMarkDefaults<VlPaint>>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub rule: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub tick: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub text: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub arc: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub image: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub geoshape: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub boxplot: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub errorbar: Option<Box<VlMarkDefaults>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            pub errorband: Option<Box<VlMarkDefaults>>,
            /// Looks by name, for the marks that name them in `style`. Every mark also has the
            /// style of its type.
            #[serde(skip_serializing_if = "Option::is_none")]
            pub style: Option<std::collections::BTreeMap<String, VlMarkDefaults<VlPaint>>>,
        }
    };
}

config_with_axes! {
/// The `config` members every unit mark takes.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlUnitConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlViewConfig")]
    pub view: Option<VlViewConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<Box<VlLegendConfig>>,
}
}

config_with_axes! {
/// The `config` members a layered or concatenated spec takes.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCompositionConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlViewConfig")]
    pub view: Option<VlViewConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<Box<VlLegendConfig>>,
    /// The defaults of the grids of views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concat: Option<VlConcatConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facet: Option<VlConcatConfig>,
    /// The defaults of all headers of facets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Box<VlHeader>>,
    #[serde(rename = "headerRow", skip_serializing_if = "Option::is_none")]
    pub header_row: Option<Box<VlHeader>>,
    #[serde(rename = "headerColumn", skip_serializing_if = "Option::is_none")]
    pub header_column: Option<Box<VlHeader>>,
    /// Those of a facet without `row` and `column`.
    #[serde(rename = "headerFacet", skip_serializing_if = "Option::is_none")]
    pub header_facet: Option<Box<VlHeader>>,
}
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlConcatConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    /// The views in one row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<u64>,
}

/// Vega-Lite `padding`: one number for every side, or one per side (0 when left out).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPadding {
    All(#[schemars(range(min = 0.0))] f64),
    Sides(VlPaddingSides),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPaddingSides {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub left: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub top: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub right: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub bottom: Option<f64>,
}

/// Vega-Lite title: a string, an array of lines, or a title
/// object.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlUnitTitle {
    Text(String),
    Lines(Vec<String>),
    Obj(Box<VlTitleParams>),
}

/// Text lines of a title or subtitle.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTitleText {
    Text(String),
    Lines(Vec<String>),
}

/// Title anchor along the edge of the view.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTitleAnchor {
    Start,
    Middle,
    End,
}

/// What the anchor of a title refers to: the view alone or everything drawn around it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTitleFrame {
    Group,
    Bounds,
}

/// Edge of the view a title is drawn on.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTitleOrient {
    Top,
    Bottom,
    Left,
    Right,
}

/// A channel that takes a field definition or a constant `{"value": ...}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlFieldOrValue<F, V> {
    Field(F),
    Value(V),
}

/// `{"value": <color>}`: a constant color.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlColorValueDef {
    pub value: String,
}

/// `{"value": <0 to 1>}`: a constant opacity.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlUnitValueDef {
    #[schemars(schema_with = "unit_interval_schema")]
    pub value: f64,
}

/// `{"value": <pixels>}`: a constant thickness.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlSizeValueDef {
    pub value: VlPositivePixels,
}

/// `{"value": <0 to 100>}`: a constant stroke width.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlStrokeWidthValueDef {
    #[schemars(schema_with = "stroke_width_value_schema")]
    pub value: f64,
}

fn unit_interval_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "number", "minimum": 0, "maximum": 1})
}

fn stroke_width_value_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "number", "minimum": 0, "maximum": 100})
}

/// Font weight: a keyword or a multiple of 100 from 100 to 900.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlFontWeight {
    Keyword(VlFontWeightKeyword),
    Number(#[schemars(schema_with = "font_weight_number_schema")] f64),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlFontWeightKeyword {
    Normal,
    Bold,
    Lighter,
    Bolder,
}

fn font_weight_number_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"enum": [100, 200, 300, 400, 500, 600, 700, 800, 900]})
}

fn title_size_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["number", "null"], "exclusiveMinimum": 0, "maximum": 200})
}

fn title_spacing_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["number", "null"], "minimum": 0, "maximum": 1000})
}

/// Title object of a unit spec.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct VlTitleParams {
    pub text: VlTitleText,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<VlTitleText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<VlTitleAnchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlTitleOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<VlTitleFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "title_size_schema")]
    pub font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<VlFontWeight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "title_size_schema")]
    pub subtitle_font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_font_weight: Option<VlFontWeight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_font_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "title_spacing_schema")]
    pub offset: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "title_spacing_schema")]
    pub subtitle_padding: Option<f64>,
}

// ────────────────────────────────────────────────
// Mark constant types
//
// Each mark comes in two forms: a bare string ("bar") and an object with
// a `type` key (`{"type": "bar"}`). The `Mark*Name` enums pin the accepted
// literal, and the `Mark*` untagged wrappers accept either form so the
// generated JSON Schema matches what `parse_mark` in frontend/vegalite.rs
// already accepts.
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkBarName {
    Bar,
}

/// A CSS color or a gradient.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPaint {
    Color(String),
    Gradient(VlLinearGradient),
}

/// A gradient that spans each shape: its ends go from 0 to 1 over the bounding box.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlLinearGradient {
    pub gradient: VlLinearGradientName,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// 0 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -1000.0, max = 1000.0))]
    pub x1: Option<f64>,
    /// 0 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -1000.0, max = 1000.0))]
    pub y1: Option<f64>,
    /// 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -1000.0, max = 1000.0))]
    pub x2: Option<f64>,
    /// 0 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -1000.0, max = 1000.0))]
    pub y2: Option<f64>,
    #[schemars(length(min = 1, max = 256))]
    pub stops: Vec<VlGradientStop>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlLinearGradientName {
    Linear,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlGradientStop {
    #[schemars(range(min = 0.0, max = 1.0))]
    pub offset: f64,
    pub color: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkBarObject {
    #[serde(rename = "type")]
    pub mark_type: MarkBarName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Bar orientation. Omitted: horizontal when x is quantitative and y is discrete.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlBarOrient>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<VlPaint>,
    /// Fill color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<VlPaint>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(
        rename = "fillOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Thickness of the bars in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlPositivePixels>,
    /// Thickness of vertical bars, over the `size` of a bar where bins are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlBarExtent>,
    /// Thickness of horizontal bars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlBarExtent>,
    /// Gap between the bars of bins (default 1).
    #[serde(rename = "binSpacing", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub bin_spacing: Option<f64>,
    /// `false` paints the outline by the color and leaves the inside empty.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub filled: Option<bool>,
    /// Radius of all corners in pixels.
    #[serde(rename = "cornerRadius", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius: Option<f64>,
    /// Radius of the top left corner.
    #[serde(
        rename = "cornerRadiusTopLeft",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_top_left: Option<f64>,
    /// Radius of the top right corner.
    #[serde(
        rename = "cornerRadiusTopRight",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_top_right: Option<f64>,
    /// Radius of the bottom right corner.
    #[serde(
        rename = "cornerRadiusBottomRight",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_bottom_right: Option<f64>,
    /// Radius of the bottom left corner.
    #[serde(
        rename = "cornerRadiusBottomLeft",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_bottom_left: Option<f64>,
    /// Radius of the corners at the end that shows the value.
    #[serde(rename = "cornerRadiusEnd", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_end: Option<f64>,
    /// Color of the outline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    /// Width of the outline (default 1).
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub stroke_width: Option<f64>,
    /// Opacity of the outline, 0 to 1.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Moves the start of the mark on x, in pixels.
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub x_offset: Option<f64>,
    /// Moves the start of the mark on y, in pixels.
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub y_offset: Option<f64>,
    /// Moves the end of the mark on x, in pixels.
    #[serde(rename = "x2Offset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub x2_offset: Option<f64>,
    /// Moves the end of the mark on y, in pixels.
    #[serde(rename = "y2Offset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub y2_offset: Option<f64>,
}

/// A thickness: pixels, or `{"band": <share>}` of the band.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlBarExtent {
    Pixels(VlPositivePixels),
    Band(VlBarBand),
}

/// More than 0 and at most 32768 pixels.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlPositivePixels(
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 32768.0))] pub f64,
);

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBarBand {
    #[schemars(range(min = 0.0, max = 100.0))]
    pub band: f64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlBarOrient {
    Horizontal,
    Vertical,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkBar {
    String(MarkBarName),
    Object(Box<MarkBarObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkLineName {
    Line,
}

/// Vega-Lite's `interpolate` values for line and area marks.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VlLineInterpolation {
    Linear,
    LinearClosed,
    Step,
    StepBefore,
    StepAfter,
    Basis,
    BasisOpen,
    BasisClosed,
    Bundle,
    Cardinal,
    CardinalOpen,
    CardinalClosed,
    CatmullRom,
    Monotone,
    Natural,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkLineObject {
    #[serde(rename = "type")]
    pub mark_type: MarkLineName,
    /// What the line connects its points along without an `order`: "vertical" from left to
    /// right, "horizontal" from top to bottom. The latter needs a `y` that is not quantitative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlBarOrient>,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<VlPointOverlay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<VlLineInterpolation>,
    /// Tension of the `bundle` (beta), `cardinal` and `catmull-rom` (alpha) curves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Stroke color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stroke: Option<Option<String>>,
    /// Color of the shape that the line encloses.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<String>>,
    /// Fill opacity, 0 to 1.
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Pixels the line is moved to the right.
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -10000.0, max = 10000.0))]
    pub x_offset: Option<f64>,
    /// Pixels the line is moved down.
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -10000.0, max = 10000.0))]
    pub y_offset: Option<f64>,
    /// Dash pattern in pixels for every line.
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Stroke opacity, 0 to 1.
    #[serde(
        rename = "strokeOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Stroke width in pixels.
    #[serde(
        rename = "strokeWidth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub stroke_width: Option<f64>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

// Schema-only type: the object variant is never built at runtime.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkLine {
    String(MarkLineName),
    Object(Box<MarkLineObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkTrailName {
    Trail,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkTrailObject {
    #[serde(rename = "type")]
    pub mark_type: MarkTrailName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<VlPaint>,
    /// Fill color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<VlPaint>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(
        rename = "fillOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkTrail {
    String(MarkTrailName),
    Object(Box<MarkTrailObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkCategoricalLineObject {
    #[serde(rename = "type")]
    pub mark_type: MarkLineName,
    /// What the line connects its points along without an `order`: "vertical" from left to
    /// right, "horizontal" from top to bottom. The latter needs a `y` that is not quantitative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlBarOrient>,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Overlay a point on every datum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<VlPointOverlay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<VlLineInterpolation>,
    /// Tension of the `bundle` (beta), `cardinal` and `catmull-rom` (alpha) curves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Stroke color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stroke: Option<Option<String>>,
    /// Color of the shape that the line encloses.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<String>>,
    /// Fill opacity, 0 to 1.
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Pixels the line is moved to the right.
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -10000.0, max = 10000.0))]
    pub x_offset: Option<f64>,
    /// Pixels the line is moved down.
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -10000.0, max = 10000.0))]
    pub y_offset: Option<f64>,
    /// Dash pattern in pixels for every line.
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Stroke opacity, 0 to 1.
    #[serde(
        rename = "strokeOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Stroke width in pixels.
    #[serde(
        rename = "strokeWidth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub stroke_width: Option<f64>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

// Schema-only type: the object variant is never built at runtime.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkCategoricalLine {
    String(MarkLineName),
    Object(Box<MarkCategoricalLineObject>),
}

/// Vega-Lite's modes for missing values that marks without a path draw.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VlInvalidMode {
    Filter,
    BreakPathsFilterDomains,
    BreakPathsShowPathDomains,
    Show,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkPointName {
    Point,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkPointObject {
    #[serde(rename = "type")]
    pub mark_type: MarkPointName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Fill color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<String>>,
    /// Stroke color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stroke: Option<Option<String>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(
        rename = "fillOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Stroke opacity, 0 to 1.
    #[serde(
        rename = "strokeOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Stroke width in pixels.
    #[serde(
        rename = "strokeWidth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub stroke_width: Option<f64>,
    /// `false` draws the symbol as an outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled: Option<bool>,
    /// Symbol for every point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<VlSymbol>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Area of the symbol in square pixels, 30 by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100000000.0))]
    pub size: Option<f64>,
    /// Turn of the symbol in degrees, clockwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// Where the marks stand without `encoding.x`: pixels from the left, or `"width"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlHorizontalPlace>,
    /// Where the marks stand without `encoding.y`: pixels from the top, or `"height"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlVerticalPlace>,
    /// What becomes of missing values. `null` and `"show"` put them at the zero of their axis.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub invalid: Option<Option<VlInvalidMode>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkPoint {
    String(MarkPointName),
    Object(Box<MarkPointObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkCircleName {
    Circle,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkCircleObject {
    #[serde(rename = "type")]
    pub mark_type: MarkCircleName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Fill color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<String>>,
    /// Stroke color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stroke: Option<Option<String>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(
        rename = "fillOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Stroke opacity, 0 to 1.
    #[serde(
        rename = "strokeOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Stroke width in pixels.
    #[serde(
        rename = "strokeWidth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub stroke_width: Option<f64>,
    /// `false` draws the symbol as an outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled: Option<bool>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Area of the symbol in square pixels, 30 by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100000000.0))]
    pub size: Option<f64>,
    /// Turn of the symbol in degrees, clockwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// Where the marks stand without `encoding.x`: pixels from the left, or `"width"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlHorizontalPlace>,
    /// Where the marks stand without `encoding.y`: pixels from the top, or `"height"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlVerticalPlace>,
    /// What becomes of missing values. `null` and `"show"` put them at the zero of their axis.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub invalid: Option<Option<VlInvalidMode>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkCircle {
    String(MarkCircleName),
    Object(Box<MarkCircleObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkSquareName {
    Square,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkSquareObject {
    #[serde(rename = "type")]
    pub mark_type: MarkSquareName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Fill color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<String>>,
    /// Stroke color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stroke: Option<Option<String>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(
        rename = "fillOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Stroke opacity, 0 to 1.
    #[serde(
        rename = "strokeOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Stroke width in pixels.
    #[serde(
        rename = "strokeWidth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub stroke_width: Option<f64>,
    /// `false` draws the symbol as an outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled: Option<bool>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Area of the symbol in square pixels, 30 by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100000000.0))]
    pub size: Option<f64>,
    /// Turn of the symbol in degrees, clockwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// Where the marks stand without `encoding.x`: pixels from the left, or `"width"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlHorizontalPlace>,
    /// Where the marks stand without `encoding.y`: pixels from the top, or `"height"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlVerticalPlace>,
    /// What becomes of missing values. `null` and `"show"` put them at the zero of their axis.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub invalid: Option<Option<VlInvalidMode>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkSquare {
    String(MarkSquareName),
    Object(Box<MarkSquareObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkTextName {
    Text,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkTextObject {
    #[serde(rename = "type")]
    pub mark_type: MarkTextName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// A literal label; an array draws one line per element.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<VlTextLiteral>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(rename = "fontSize", skip_serializing_if = "Option::is_none")]
    pub font_size: Option<VlTextLook<f64>>,
    #[serde(rename = "fontWeight", skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<serde_json::Value>,
    #[serde(rename = "fontStyle", skip_serializing_if = "Option::is_none")]
    pub font_style: Option<VlTextLook<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<VlTextLook<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<VlTextLook<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<VlTextLook<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dx: Option<VlTextLook<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dy: Option<VlTextLook<f64>>,
    /// Splits a label into lines wherever this string appears.
    #[serde(rename = "lineBreak", skip_serializing_if = "Option::is_none")]
    pub line_break: Option<String>,
    /// Distance between line baselines in px (default font size + 2).
    #[serde(rename = "lineHeight", skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    /// Widest a line may be in px before it is truncated; 0 or unset never truncates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// Closes a truncated line (default "…").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ellipsis: Option<String>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Where the marks stand without `encoding.x`: pixels from the left, or `"width"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlHorizontalPlace>,
    /// Where the marks stand without `encoding.y`: pixels from the top, or `"height"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlVerticalPlace>,
    /// Moves the labels by pixels, whatever their angle.
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    pub x_offset: Option<VlTextLook<f64>>,
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    pub y_offset: Option<VlTextLook<f64>>,
    /// Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aria: Option<bool>,
}

/// A property of a text mark: a value, or an expression over the record (`datum`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTextLook<T> {
    Value(T),
    Expression(VlTextExpression),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTextExpression {
    pub expr: String,
}

/// A literal text-mark label: one string, or one line per array element.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTextLiteral {
    One(String),
    Lines(Vec<String>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkText {
    String(MarkTextName),
    Object(Box<MarkTextObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkImageName {
    Image,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkImageObject {
    #[serde(rename = "type")]
    pub mark_type: MarkImageName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[schemars(schema_with = "positive_image_dimension_schema")]
    pub width: f64,
    #[schemars(schema_with = "positive_image_dimension_schema")]
    pub height: f64,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

fn positive_image_dimension_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "number",
        "exclusiveMinimum": 0.0,
        "maximum": 32_768.0
    })
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkArcName {
    Arc,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkArcObject {
    #[serde(rename = "type")]
    pub mark_type: MarkArcName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Inner radius in pixels (default 0).
    #[serde(
        rename = "innerRadius",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub inner_radius: Option<f64>,
    /// Outer radius in pixels (default `min(width, height) / 2`).
    #[serde(
        rename = "outerRadius",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub outer_radius: Option<f64>,
    /// Alias of `outerRadius` when that is not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub radius: Option<f64>,
    /// Alias of `innerRadius` when that is not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub radius2: Option<f64>,
    /// Angular padding between slices in radians, as d3-shape applies it.
    #[serde(rename = "padAngle", default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = std::f64::consts::TAU))]
    pub pad_angle: Option<f64>,
    /// Corner radius of each slice in pixels.
    #[serde(
        rename = "cornerRadius",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub corner_radius: Option<f64>,
    /// Fill color of every slice. A `color` or `fill` field takes its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Fill color, also over that of a `color` field; `null` draws none.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<String>>,
    /// Color of the outline, which slices have none of by default.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stroke: Option<Option<String>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(
        rename = "fillOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Opacity of the outline, 0 to 1.
    #[serde(
        rename = "strokeOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Width of the outline in pixels (default 1).
    #[serde(
        rename = "strokeWidth",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 100.0))]
    pub stroke_width: Option<f64>,
    /// `false` draws outlines in the colors instead of filling the slices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled: Option<bool>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkArc {
    String(MarkArcName),
    Object(Box<MarkArcObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkRectName {
    Rect,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkRectObject {
    #[serde(rename = "type")]
    pub mark_type: MarkRectName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkRect {
    String(MarkRectName),
    Object(MarkRectObject),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkGeoShapeName {
    Geoshape,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkGeoShapeObject {
    #[serde(rename = "type")]
    pub mark_type: MarkGeoShapeName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f64>,
    /// Whether colors fill the shapes (the default) or draw their outlines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filled: Option<bool>,
    /// Cuts off what lies outside the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkGeoShape {
    String(MarkGeoShapeName),
    Object(MarkGeoShapeObject),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkAreaName {
    Area,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkAreaObject {
    #[serde(rename = "type")]
    pub mark_type: MarkAreaName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Overlay points on the area's upper edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<VlPointOverlay>,
    /// Overlay a line along the area's upper edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<VlLineOverlay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<VlLineInterpolation>,
    /// Tension of the `bundle` (beta), `cardinal` and `catmull-rom` (alpha) curves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    /// Mark color (fill for filled marks, stroke for lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<VlPaint>,
    /// Fill color. `null` falls back to the default color instead of the mark `color`.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub fill: Option<Option<VlPaint>>,
    /// Overall opacity, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(
        rename = "fillOpacity",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkArea {
    String(MarkAreaName),
    Object(Box<MarkAreaObject>),
}

// ────────────────────────────────────────────────
// Error bars and bands (composite marks)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkErrorBarName {
    Errorbar,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkErrorBandName {
    Errorband,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlErrorExtent {
    Stderr,
    Stdev,
    Ci,
    Iqr,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlErrorOrient {
    Horizontal,
    Vertical,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VlErrorBandInterpolation {
    Linear,
    LinearClosed,
    Step,
    StepBefore,
    StepAfter,
    Basis,
    BasisOpen,
    BasisClosed,
    Cardinal,
    CardinalOpen,
    CardinalClosed,
    Bundle,
    Monotone,
    CatmullRom,
    Natural,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorBarPartStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub size: Option<f64>,
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorBarTicksStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub thickness: Option<f64>,
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorBandPartStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlErrorBarPart {
    Flag(bool),
    Style(VlErrorBarPartStyle),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlErrorBarTicks {
    Flag(bool),
    Style(VlErrorBarTicksStyle),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlErrorBandPart {
    Flag(bool),
    Style(VlErrorBandPartStyle),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkErrorBarObject {
    #[serde(rename = "type")]
    pub mark_type: MarkErrorBarName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<VlErrorExtent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlErrorOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<VlErrorBarPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<VlErrorBarTicks>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkErrorBar {
    String(MarkErrorBarName),
    Object(Box<MarkErrorBarObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkErrorBandObject {
    #[serde(rename = "type")]
    pub mark_type: MarkErrorBandName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<VlErrorExtent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlErrorOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<VlErrorBandPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borders: Option<VlErrorBandPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<VlErrorBandInterpolation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub tension: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkErrorBand {
    String(MarkErrorBandName),
    Object(Box<MarkErrorBandObject>),
}

// ────────────────────────────────────────────────
// Rule (primitive mark)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkRuleName {
    Rule,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkRuleObject {
    #[serde(rename = "type")]
    pub mark_type: MarkRuleName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub stroke_width: Option<f64>,
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0.0)), length(max = crate::guard::MAX_BORDER_DASH_ELEMENTS))]
    pub stroke_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    /// Direction of a rule with both `x` and `y` and no range.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlErrorOrient>,
    /// Line color, over `color` and a `color` channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    /// Line width where `strokeWidth` sets none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub size: Option<f64>,
    /// Line opacity, 0 to 1.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Moves the start of the mark on x, in pixels.
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub x_offset: Option<f64>,
    /// Moves the start of the mark on y, in pixels.
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub y_offset: Option<f64>,
    /// Moves the end of the mark on x, in pixels.
    #[serde(rename = "x2Offset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub x2_offset: Option<f64>,
    /// Moves the end of the mark on y, in pixels.
    #[serde(rename = "y2Offset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub y2_offset: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkRule {
    String(MarkRuleName),
    Object(Box<MarkRuleObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRuleSpec {
    pub mark: MarkRule,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlRuleEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRuleEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlRulePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlRulePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlRuleEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<VlRuleEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlMarkColor>,
    /// Width of the lines.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlPixelsValueDef>,
    /// Width of the lines, over `strokeWidth`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlPixelsValueDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlConditionalNumber>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlConditionalNumber>,
    /// Splits the groups of an aggregate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlRuleDetail>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRuleDetail {
    One(VlRuleDetailItem),
    Many(Vec<VlRuleDetailItem>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRuleDetailItem {
    Field(VlRuleDetailField),
    Measure(VlRuleDetailMeasure),
}

/// Asks for one rule per group, like an aggregate on any other channel.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRuleDetailMeasure {
    pub aggregate: VlAggregate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRuleDetailField {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
}

/// `{"value": <0 to 32768>}`: a constant number of pixels.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPixelsValueDef {
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub value: f64,
}

/// Where a rule stands: a field, an aggregate of the records or a constant.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRulePosition {
    Field(Box<VlSortedAxisChannel>),
    Measure(Box<VlRuleMeasureChannel>),
    Datum(Box<VlDatumPosition>),
    Empty(Box<VlEmptyPosition>),
}

/// A position that names nothing to place the mark by, which counts as left out.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlEmptyPosition {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
}

/// Where a rule ends.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRuleEnd {
    Field(VlErrorAxisChannel),
    Measure(VlRuleEndMeasure),
    Datum(VlDatumEnd),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRuleEndMeasure {
    pub aggregate: VlAggregate,
    /// Not needed to count records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRuleMeasureChannel {
    pub aggregate: VlAggregate,
    /// Not needed to count records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Axis title: a string, or `null` for none.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// A constant on the scale of the channel, the same for every record.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlDatum {
    Number(f64),
    Text(String),
    Flag(bool),
}

/// The end of a mark at a constant of the scale.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlDatumEnd {
    pub datum: VlDatum,
}

/// The name of a place in a group of bars.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlOffsetName {
    Text(String),
    Flag(bool),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlNominalType {
    Nominal,
}

/// A side by side place that all records of the view share.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlOffsetDatum {
    pub datum: VlOffsetName,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlNominalType>,
}

/// A position at a constant of the scale: `{"datum": 5}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlDatumPosition {
    pub datum: VlDatum,
    /// Quantitative for numbers and nominal for others unless given.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
    /// Axis title: a string, or `null` for none.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
}

// ────────────────────────────────────────────────
// Ranged bar / rect (mark: "bar" | "rect" with x2 / y2)
//
// Gantt charts, floating bars and arbitrary rectangles. Endpoints share the rule
// mark's typed position channels; at least one of x2 / y2 is required.
// ────────────────────────────────────────────────

/// A `rect` between two positions. Ranged bars take the options of [`MarkBarObject`].
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkRangedRectObject {
    #[serde(rename = "type")]
    pub mark_type: MarkRectName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Fill color, over `color` and a `color` channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Fill opacity, 0 to 1.
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Interactive tooltip; accepted and ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Accepted; has no effect on rects, as in Vega-Lite.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub size: Option<f64>,
    /// Thickness of a rect without a range on x.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlBarExtent>,
    /// Thickness of a rect without a range on y.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlBarExtent>,
    /// `false` paints the outline by the color and leaves the inside empty.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    pub filled: Option<bool>,
    /// Radius of all corners in pixels.
    #[serde(rename = "cornerRadius", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius: Option<f64>,
    /// Radius of the top left corner.
    #[serde(
        rename = "cornerRadiusTopLeft",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_top_left: Option<f64>,
    /// Radius of the top right corner.
    #[serde(
        rename = "cornerRadiusTopRight",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_top_right: Option<f64>,
    /// Radius of the bottom right corner.
    #[serde(
        rename = "cornerRadiusBottomRight",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_bottom_right: Option<f64>,
    /// Radius of the bottom left corner.
    #[serde(
        rename = "cornerRadiusBottomLeft",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_bottom_left: Option<f64>,
    /// Color of the outline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    /// Width of the outline (default 1).
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub stroke_width: Option<f64>,
    /// Opacity of the outline, 0 to 1.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// Moves the start of the mark on x, in pixels.
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub x_offset: Option<f64>,
    /// Moves the start of the mark on y, in pixels.
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub y_offset: Option<f64>,
    /// Moves the end of the mark on x, in pixels.
    #[serde(rename = "x2Offset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub x2_offset: Option<f64>,
    /// Moves the end of the mark on y, in pixels.
    #[serde(rename = "y2Offset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -32768.0, max = 32768.0))]
    pub y2_offset: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkRangedRect {
    String(MarkRectName),
    Object(Box<MarkRangedRectObject>),
}

/// A bar between two positions. They and the looks may be aggregates.
pub type VlRangedBarSpec = VlRangedSpec<
    MarkBar,
    VlRangedBarColorChannel,
    VlSymbolColor,
    VlRangedValueChannel,
    VlRangedBarEnd,
>;

/// A rect between two positions.
pub type VlRangedRectSpec = VlRangedSpec<
    MarkRangedRect,
    VlRangedRectColorChannel,
    VlMarkColor,
    VlRangedAxisChannel,
    VlErrorAxisChannel,
>;

/// Where a ranged bar ends: a field, or an aggregate of the records of the bar.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRangedBarEnd {
    Field(VlErrorAxisChannel),
    Measure(VlRuleEndMeasure),
}

/// A bar or rect between two positions. `M` is the mark, `C` its color, `F` its fill, `S` where
/// it starts and `E` where it ends.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRangedSpec<M, C, F, S, E> {
    pub mark: M,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlRangedEncoding<C, F, S, E>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

/// Primary channel of a ranged bar / rect: [`VlErrorAxisChannel`] plus
/// `bin: "binned"` for pre-binned start / end fields.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRangedAxisChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    /// Stacking of the value axis of a bar ranged on the other axis (a histogram):
    /// "zero"/true (default), "normalize", "center", or null/false to overlay.
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
}

/// The other axis of a ranged bar / rect: a plain or binned field, or (for a
/// histogram's value axis) an encoding-level aggregate, including a field-less count.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRangedValueChannel {
    Axis(Box<VlRangedAxisChannel>),
    Measure(VlRangedMeasureChannel),
    Count(VlRangedCountChannel),
}

/// An aggregated field on a ranged bar's value axis (`{"field", "aggregate"}`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRangedMeasureChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    pub aggregate: VlAggregate,
    /// Same as [`VlRangedAxisChannel::stack`].
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// A field-less record count on a ranged bar's value axis (`{"aggregate": "count"}`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRangedCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Same as [`VlRangedAxisChannel::stack`].
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// `encoding.<x|y|color>.bin`: `true` (Vega-Lite defaults: `maxbins` 10, or 6 for colors), `"binned"` /
/// `{"binned": true}` for data that is already binned (with `x2` / `y2`), or bin
/// parameters.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlBin {
    Flag(bool),
    Binned(VlBinnedLiteral),
    Params(VlBinParams),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlBinnedLiteral {
    Binned,
}

/// Parameters of Vega's bin transform.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBinParams {
    /// Upper bound on the number of bins (default 10, or 6 for colors).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maxbins: Option<f64>,
    /// Exact bin width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// Allowed bin widths; the smallest that fits `maxbins` is used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minstep: Option<f64>,
    /// Number base of the step search (default 10).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    /// Step divisors tried when shrinking the step (default `[5, 2]`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divide: Option<Vec<f64>>,
    /// `[min, max]` to bin instead of the data extent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 2]>,
    /// Snap the bin boundaries to multiples of the step (default true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nice: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binned: Option<bool>,
}

/// Ranged encoding: `x` + `x2` and/or `y` + `y2`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRangedEncoding<C, F, S, E> {
    XRange(VlXRangedEncoding<C, F, S, E>),
    YRange(VlYRangedEncoding<C, F, S, E>),
    /// Raw `bin` on `x` (a histogram or a 2-D binned rect): the bin end is derived.
    XBinned(VlXBinnedEncoding<C, F>),
    /// Raw `bin` on `y`, with `x` optionally binned or plain.
    YBinned(VlYBinnedEncoding<C, F>),
}

/// A position channel that bins its field (`bin` is required).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBinnedAxisChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
    pub bin: VlBin,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlXBinnedEncoding<C, F> {
    pub x: VlBinnedAxisChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlRangedValueChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<C>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<F>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    /// Thickness of the bars in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlSizeValueDef>,
    /// Color of the outline. With `filled: false` it can read a field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlMarkColor>,
    /// Width of the outline.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlPixelsValueDef>,
    /// Opacity of the outline.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Divides aggregates and stacks without a look of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlYBinnedEncoding<C, F> {
    pub y: VlBinnedAxisChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlRangedValueChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<C>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<F>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    /// Thickness of the bars in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlSizeValueDef>,
    /// Color of the outline. With `filled: false` it can read a field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlMarkColor>,
    /// Width of the outline.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlPixelsValueDef>,
    /// Opacity of the outline.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Divides aggregates and stacks without a look of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlXRangedEncoding<C, F, S, E> {
    pub x: S,
    pub x2: E,
    /// Bin-capable so a binned `y` (or a 2-D binned rect) can pair with the x range.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlRangedValueChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<VlErrorAxisChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<C>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<F>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    /// Thickness of the bars in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlSizeValueDef>,
    /// Color of the outline. With `filled: false` it can read a field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlMarkColor>,
    /// Width of the outline.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlPixelsValueDef>,
    /// Opacity of the outline.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Divides aggregates and stacks without a look of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlYRangedEncoding<C, F, S, E> {
    pub y: S,
    pub y2: E,
    /// `x2: null` means "no x2" (a non-null `x2` is the `XRange` form).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x2: Option<()>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlRangedValueChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<C>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<F>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    /// Thickness of the bars in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlSizeValueDef>,
    /// Color of the outline. With `filled: false` it can read a field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlMarkColor>,
    /// Width of the outline.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlPixelsValueDef>,
    /// Opacity of the outline.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Divides aggregates and stacks without a look of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
}

/// Range area (`mark: "area"` with `y2`): the band between `y` and `y2`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkRangedAreaObject {
    #[serde(rename = "type")]
    pub mark_type: MarkAreaName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<VlErrorBandInterpolation>,
    /// Tension of the `bundle`, `cardinal` and `catmull-rom` curves, 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub tension: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkRangedArea {
    String(MarkAreaName),
    Object(MarkRangedAreaObject),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRangedAreaSpec {
    pub mark: MarkRangedArea,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlRangedAreaEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = area_color_rules()))]
pub struct VlRangedAreaEncoding {
    pub x: VlSortedAxisChannel,
    pub y: VlRangedAreaEnd,
    pub y2: VlRangedAreaEnd,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlErrorColorChannel, VlDatumColor>>,
}

/// One side of a range area: a field, or an aggregate of the records at each x.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRangedAreaEnd {
    Field(VlErrorRangeChannel),
    Measure(VlRuleMeasureChannel),
}

// ────────────────────────────────────────────────
// Tick (strip-plot primitive mark)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkTickName {
    Tick,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTickOrient {
    Horizontal,
    Vertical,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MarkTickObject {
    #[serde(rename = "type")]
    pub mark_type: MarkTickName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlTickOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub size: Option<f64>,
    /// The short side of the ticks in pixels (default 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub thickness: Option<f64>,
    /// Cut the marks off at the edges of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkTick {
    String(MarkTickName),
    Object(MarkTickObject),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTickSpec {
    pub mark: MarkTick,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlTickEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTickEncoding {
    /// Fields that divide the records of aggregates without looks of their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlTickPosition<VlHorizontalPlace>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlTickPosition<VlVerticalPlace>>,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    /// The ends of the bins of `y` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<VlErrorAxisChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlTickColorChannel, VlDatumColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlTickStyleChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlTickStyleChannel>,
}

/// Where a tick stands: a field, a constant on the scale or a place in the view.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTickPosition<P> {
    Field(Box<VlTickPositionChannel>),
    Datum(Box<VlDatumPosition>),
    Value(VlPlaceValue<P>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTickChannelType {
    Quantitative,
    Nominal,
    Ordinal,
    Temporal,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("anyOf" = [{"required": ["field"]}, {"required": ["aggregate"]}]))]
pub struct VlTickPositionChannel {
    /// The name of the field. Only a `count` goes without.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Draws the records in the middle of their bin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlTickChannelType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlAxisTitleText>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTickStyleChannel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlTickChannelType>,
}

/// Color of a tick: a field with an optional `sort` and `legend`, or a value.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("dependentRequired" = {"legend": ["field"], "scale": ["field"]}))]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlTickColorChannel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// One color for each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlTickChannelType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlErrorAxisType {
    Quantitative,
    Nominal,
    Ordinal,
    Temporal,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorAxisChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// Primary position channel: [`VlErrorAxisChannel`] plus a discrete `sort`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlSortedAxisChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlErrorAxisType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlErrorRangeChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
#[schemars(extend("allOf" = made_bin_rules()))]
pub struct VlErrorColorFieldChannel {
    pub field: String,
    /// Only `"binned"`, for data that comes in bins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlErrorDetailChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorColorValueChannel {
    pub value: String,
}

/// Color of a ranged bar: a categorical field (optionally sorted, which orders the colors and
/// the legend), a constant, or constants for the records that pass a test.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRangedColorChannel {
    Field(VlRangedColorFieldChannel),
    TimeUnitField(VlRangedTimeUnitColorFieldChannel),
    Value(VlErrorColorValueChannel),
    Conditional(VlConditionalColor),
    Datum(VlDatumColor),
}

/// Color of a ranged bar: names, constants, a field of numbers or dates on a continuous scale, or
/// an aggregate of the records of the bar.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRangedBarColorChannel {
    Category(VlRangedColorChannel),
    Number(VlRectColorQuantitativeChannel),
    Measure(VlAggregateColor),
}

/// Color of a ranged rect: names, constants, numbers or dates.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRangedRectColorChannel {
    Category(VlRangedColorChannel),
    Number(VlRangedColorNumberChannel),
}

/// A ranged rect color on a continuous scale: a field of numbers or dates, or an aggregate of the
/// records in the rect (a 2-D histogram).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("anyOf" = [
    {"required": ["aggregate"]},
    {"required": ["field", "type"]},
    {"required": ["field", "timeUnit"]},
    {"required": ["field", "bin"], "properties": {"bin": has_bins()}}
]))]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlRangedColorNumberChannel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// One color for each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlContinuousColorType>,
    /// `"descending"` turns the color scale around.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// A ranged bar / rect color on a time unit. The color stays categorical, so `type`
/// is required: without it a time unit defaults to a temporal color, on a continuous scale.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = no_bin_scale()))]
pub struct VlRangedTimeUnitColorFieldChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit")]
    pub time_unit: VlTimeUnit,
    #[serde(rename = "type")]
    pub field_type: VlCategoricalType,
    /// Discrete sort; an explicit `null` keeps data order.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlRangedColorFieldChannel {
    pub field: String,
    /// One color for each bin of the numbers that has a record (see [`VlBin`]; `maxbins` is 6 by
    /// default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Only `null` (no time unit); a time unit goes to [`VlRangedTimeUnitColorFieldChannel`].
    #[serde(rename = "timeUnit", default, skip_serializing)]
    pub time_unit: Option<()>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
    /// Discrete sort; an explicit `null` keeps data order.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlErrorColorChannel {
    Field(VlErrorColorFieldChannel),
    Value(VlErrorColorValueChannel),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorOpacityChannel {
    #[schemars(range(min = 0.0, max = 1.0))]
    pub value: f64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorMarkEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlSortedAxisChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlSortedAxisChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorRangeChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<VlErrorRangeChannel>,
    #[serde(rename = "xError", skip_serializing_if = "Option::is_none")]
    pub x_error: Option<VlErrorRangeChannel>,
    #[serde(rename = "xError2", skip_serializing_if = "Option::is_none")]
    pub x_error2: Option<VlErrorRangeChannel>,
    #[serde(rename = "yError", skip_serializing_if = "Option::is_none")]
    pub y_error: Option<VlErrorRangeChannel>,
    #[serde(rename = "yError2", skip_serializing_if = "Option::is_none")]
    pub y_error2: Option<VlErrorRangeChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlErrorColorChannel, VlDatumColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlErrorDetailChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlErrorOpacityChannel>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorBarSpec {
    pub mark: MarkErrorBar,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlErrorMarkEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlErrorBandSpec {
    pub mark: MarkErrorBand,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlErrorMarkEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

// ────────────────────────────────────────────────
// Box plot (composite mark)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MarkBoxPlotName {
    Boxplot,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlBoxPlotOrient {
    Horizontal,
    Vertical,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VlBoxPlotExtentName {
    MinMax,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlBoxPlotExtent {
    Coefficient(f64),
    Name(VlBoxPlotExtentName),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBoxPlotPartStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_width: Option<f64>,
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub size: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlBoxPlotPart {
    Flag(bool),
    Style(VlBoxPlotPartStyle),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkBoxPlotObject {
    #[serde(rename = "type")]
    pub mark_type: MarkBoxPlotName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<VlBoxPlotExtent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlBoxPlotOrient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#box: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outliers: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<VlBoxPlotPart>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkBoxPlot {
    String(MarkBoxPlotName),
    Object(Box<MarkBoxPlotObject>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlBoxPlotPositionType {
    Quantitative,
    Nominal,
    Ordinal,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlBoxPlotPositionChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlBoxPlotPositionType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlBoxPlotCategoricalChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
}

/// Color field of a boxplot: [`VlBoxPlotCategoricalChannel`] plus a discrete
/// `sort` and a `legend`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
#[schemars(extend("allOf" = made_bin_rules()))]
pub struct VlBoxPlotColorFieldChannel {
    pub field: String,
    /// Only `"binned"`, for data that comes in bins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBoxPlotColorValueChannel {
    pub value: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlBoxPlotColorChannel {
    Field(VlBoxPlotColorFieldChannel),
    Value(VlBoxPlotColorValueChannel),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlBoxPlotSizeFieldChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBoxPlotSizeValueChannel {
    #[schemars(range(min = 0.0))]
    pub value: f64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlBoxPlotSizeChannel {
    Field(VlBoxPlotSizeFieldChannel),
    Value(VlBoxPlotSizeValueChannel),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlBoxPlotOpacityFieldChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBoxPlotOpacityValueChannel {
    #[schemars(range(min = 0.0, max = 1.0))]
    pub value: f64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlBoxPlotOpacityChannel {
    Field(VlBoxPlotOpacityFieldChannel),
    Value(VlBoxPlotOpacityValueChannel),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBoxPlotEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlBoxPlotPositionChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlBoxPlotPositionChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlBoxPlotColorChannel, VlDatumColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlBoxPlotCategoricalChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlBoxPlotSizeChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlBoxPlotOpacityChannel>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBoxPlotSpec {
    pub mark: MarkBoxPlot,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlBoxPlotEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

// ────────────────────────────────────────────────
// Bar chart (mark: "bar")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBarSpec {
    pub mark: MarkBar,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlBarEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBarEncoding {
    /// Category axis of vertical bars, or the (possibly aggregated) measure of
    /// horizontal bars. With a measure on the other axis alone, all bars share one band.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlMeasure<VlBarMeasureChannel, VlBarCountChannel>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlMeasure<VlBarMeasureChannel, VlBarCountChannel>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlSymbolColor>,
    /// Grouped bars: splits each x band by this field (vertical bars).
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    pub x_offset: Option<VlFieldOrValue<VlChannel, VlOffsetDatum>>,
    /// Grouped bars: splits each y band by this field (horizontal bars).
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    pub y_offset: Option<VlFieldOrValue<VlChannel, VlOffsetDatum>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("not" = number_bins()))]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(extend("not" = number_bins()))]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    /// Thickness of the bars in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlSizeValueDef>,
    /// Color of the outline. With `filled: false` it can read a field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlMarkColor>,
    /// Width of the outline.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlPixelsValueDef>,
    /// Opacity of the outline.
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Divides the bars of a category without a look of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// The order in which the bars of a stack stand on each other. Bars over categories take
    /// any field, others the one of the `color`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlOrderChannel>,
}

/// Bar position channel: like [`VlChannel`] plus the Vega-Lite `stack` property,
/// which applies to the value (quantitative) channel: y for vertical bars, x for
/// horizontal bars.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBarPositionChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Type hint (e.g. "quantitative").
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Stack mode: "zero"/true (default) stacks, "normalize" stacks to 0..1,
    /// "center" lines the middles of the stacks up,
    /// null/false overlays the series. An explicit null is kept as `false`
    /// so that it survives a serialize round-trip (omitted means stacked).
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
}

/// Bar value channel on `y`: [`VlBarPositionChannel`] plus an encoding-level
/// aggregate.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBarMeasureChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Type hint. Must be "quantitative" when `aggregate` is set.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Stack mode, as on [`VlBarPositionChannel`].
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Bins a quantitative field (histograms); see [`VlBin`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    /// Discrete sort of a horizontal bar's categorical `y`, as on
    /// [`VlBarPositionChannel`].
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Where the middle of a bar over a time unit stands between the start (0) and the end
    /// (1) of the unit. At 0.5, the default, the bar covers it.
    #[serde(rename = "bandPosition", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub band_position: Option<serde_json::Number>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// Field-less count on a bar `y`, which also accepts `stack`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlBarCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Stack mode, as on [`VlBarPositionChannel`].
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

fn deserialize_stack<'de, D>(deserializer: D) -> Result<Option<VlStack>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(
        Option::<VlStack>::deserialize(deserializer)?.unwrap_or(VlStack::Flag(false)),
    ))
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlStack {
    Mode(VlStackMode),
    Flag(bool),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlStackMode {
    Zero,
    Normalize,
    Center,
}

// ────────────────────────────────────────────────
// Temporal line chart (mark: "line")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTemporalLineSpec {
    pub mark: MarkLine,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlTemporalLineEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

/// `encoding.order` of stacked bars and areas: the field by which they are stacked, in
/// ascending or descending order. Areas only take the `color` field.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlOrderChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlDetailType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlOrderSort>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlOrderSort {
    Ascending,
    Descending,
}

/// `encoding.order` of lines and trails: the order in which they connect their records,
/// which is along x without it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPathOrder {
    Field(VlPathOrderField),
    Value(VlPathOrderValue),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPathOrderField {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlDetailType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlOrderSort>,
    /// Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

fn nullable_boolean(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": ["boolean", "null"]})
}

/// `{"value": null}` (or `false`) keeps the order of the data.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPathOrderValue {
    #[schemars(required, schema_with = "nullable_boolean")]
    pub value: Option<bool>,
}

/// `encoding.detail` of line, area and trail marks: groups the data like a color field,
/// without changing the color.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlDetailChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlDetailType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlDetailType {
    Nominal,
    Ordinal,
    Quantitative,
    Temporal,
}

/// A discrete `strokeDash` / `strokeWidth` field of a line: one series per value, with a
/// legend.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlDiscreteFieldChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlDiscreteChannelType>,
    /// Legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlDiscreteChannelType {
    Nominal,
    Ordinal,
}

/// A constant `encoding.strokeDash`: a dash pattern in pixels.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlStrokeDashValueDef {
    #[schemars(length(max = 64), inner(range(min = 0.0)))]
    pub value: Vec<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTemporalLineEncoding {
    pub x: VlTemporalXChannel,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    pub y: VlMeasure<VlTemporalYChannel, VlTemporalCountChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    /// Fill of the `point` overlay (a line itself has none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlColorValueDef>,
    /// Fill opacity of the `point` overlay.
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Stroke width: a discrete field spreads the lines over 1 to 4 px, with a legend.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlFieldOrValue<VlDiscreteFieldChannel, VlStrokeWidthValueDef>>,
    /// The width of the line, which wins over `strokeWidth`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlStrokeWidthValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// Dash pattern: a field gives each line a dash from the default range, with a
    /// legend; a value dashes every line.
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    pub stroke_dash: Option<VlFieldOrValue<VlDiscreteFieldChannel, VlStrokeDashValueDef>>,
    /// The order in which the records are connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlPathOrder>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlContinuousType {
    Temporal,
    Quantitative,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlCategoricalType {
    Nominal,
    Ordinal,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlQuantitativeType {
    Quantitative,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// The continuous x of a line, area or trail: dates or numbers.
// Dates take no bins yet, and numbers no `timeUnit`.
#[schemars(extend(
    "if" = {"properties": {"type": {"const": "temporal"}}},
    "then" = {"properties": {"bin": {"enum": [null, false]}}},
    "else" = {"properties": {"timeUnit": {"type": "null"}}}
))]
pub struct VlTemporalXChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type")]
    pub field_type: VlContinuousType,
    /// Draws the records in the middle of their bin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<VlBin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlAxisTitleText>,
    /// Position scale (see [`VlContinuousScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlContinuousScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlTemporalYChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlAxisTitleText>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

/// The type of a color scale: `linear` for numbers, `time` or `utc` for dates and `ordinal` for
/// the other fields, which is also the default. Numbers can also be sorted into classes of one
/// color each.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlColorScaleType {
    Linear,
    Time,
    Utc,
    Ordinal,
    /// Classes of one length each.
    Quantize,
    /// Classes with as many records each.
    Quantile,
    /// Classes that begin at the numbers in `domain`.
    Threshold,
    /// One color for each bin of a field with `bin`.
    #[serde(rename = "bin-ordinal")]
    BinOrdinal,
}

/// What a color channel with a `bin` takes: a field of numbers without another transform, and
/// for bins to make a scale without a domain. Bins are numbers, or categories with names.
fn color_bin_rules() -> serde_json::Value {
    let mut rules = color_field_rules();
    if let Some(rules) = rules.as_array_mut() {
        rules.push(color_condition_rule());
    }
    rules
}

/// The field of a condition of a color follows the rules of any color.
fn color_condition_rule() -> serde_json::Value {
    let one = || serde_json::json!({"allOf": color_field_rules()});
    serde_json::json!({"properties": {"condition": {
        "if": {"type": "array"}, "then": {"items": one()}, "else": one()
    }}})
}

fn color_field_rules() -> serde_json::Value {
    let nothing = || serde_json::json!({"type": "null"});
    serde_json::json!([
        {
            "if": {"required": ["bin"], "properties": {"bin": has_bins()}},
            "then": {
                "required": ["field"],
                "properties": {
                    "type": {"enum": ["quantitative", "ordinal", "nominal", null]},
                    "timeUnit": nothing(),
                    "aggregate": nothing(),
                    "bin": {
                        "if": {
                            "type": "object",
                            "required": ["binned"],
                            "properties": {"binned": {"const": true}}
                        },
                        "then": {"maxProperties": 1}
                    }
                }
            }
        },
        {
            "if": {"required": ["bin"], "properties": {"bin": is_binning()}},
            "then": {"properties": {"scale": {
                "type": "object",
                "properties": {
                    "domain": nothing(),
                    "domainMin": nothing(),
                    "domainMax": nothing(),
                    "domainMid": nothing(),
                    "zero": nothing(),
                    "clamp": nothing()
                }
            }}}
        },
        {
            "if": {
                "required": ["bin"],
                "properties": {"bin": is_binning(), "type": {"enum": ["quantitative", null]}}
            },
            "then": {"properties": {"scale": {"properties": {
                "type": {"enum": ["bin-ordinal", null]}
            }}}},
            "else": {
                "properties": {"scale": {"properties": {"type": {"not": {"const": "bin-ordinal"}}}}}
            }
        },
        {
            "if": {
                "required": ["bin", "type"],
                "properties": {"bin": is_binning(), "type": {"enum": ["ordinal", "nominal"]}}
            },
            "then": {"properties": {
                "sort": {"not": {"type": "array"}},
                "scale": {"properties": {"type": {"enum": ["ordinal", null]}}},
                "legend": {"properties": {"values": nothing(), "format": nothing()}}
            }}
        }
    ])
}

/// The bins that color areas are numbers.
fn area_color_rules() -> serde_json::Value {
    let color = || {
        serde_json::json!({"not": {
            "type": "object",
            "required": ["bin", "type"],
            "properties": {"bin": is_binning(), "type": {"enum": ["ordinal", "nominal"]}}
        }})
    };
    serde_json::json!([{"properties": {"color": color(), "fill": color()}}])
}

/// A `bin` other than `null` and `false`.
fn has_bins() -> serde_json::Value {
    serde_json::json!({"not": {"enum": [null, false]}})
}

/// A `bin` that sorts the values into bins, unlike `null`, `false` and that of binned data.
fn is_binning() -> serde_json::Value {
    serde_json::json!({"anyOf": [
        {"const": true},
        {"type": "object", "not": {
            "required": ["binned"], "properties": {"binned": {"const": true}}
        }}
    ]})
}

/// The rules of a channel of numbers with a condition or with bins.
fn number_channel_rules() -> serde_json::Value {
    let mut rules = number_condition_rules();
    if let (Some(rules), Some(bins)) = (rules.as_array_mut(), number_bin_rules().as_array()) {
        rules.extend(bins.iter().cloned());
    }
    rules
}

/// What a field of numbers with a `bin` takes.
fn number_bin_rules() -> serde_json::Value {
    let nothing = || serde_json::json!({"type": "null"});
    serde_json::json!([
        {
            "if": {"required": ["bin"], "properties": {"bin": is_binning()}},
            "then": {
                "required": ["field"],
                "properties": {
                    "aggregate": nothing(),
                    "timeUnit": nothing(),
                    "type": {"enum": ["quantitative", null]},
                    "scale": {
                        "type": "object",
                        "properties": {"type": {"enum": ["linear", "sqrt", "pow", null]}}
                    }
                }
            }
        },
        {"properties": {"bin": {
            "if": {
                "type": "object",
                "required": ["binned"],
                "properties": {"binned": {"const": true}}
            },
            "then": {"maxProperties": 1}
        }}}
    ])
}

/// What bars do not take: bins of numbers.
fn number_bins() -> serde_json::Value {
    let binned = || {
        serde_json::json!({
            "type": "object", "required": ["bin"], "properties": {"bin": is_binning()}
        })
    };
    serde_json::json!({"anyOf": [
        binned(),
        {"type": "object", "required": ["condition"], "properties": {"condition": {"anyOf": [
            binned(),
            {"type": "array", "contains": binned()}
        ]}}}
    ]})
}

/// A color channel without a `bin` has no scale of bins.
fn no_bin_scale() -> serde_json::Value {
    let scale = serde_json::json!({
        "properties": {"scale": {"properties": {"type": {"not": {"const": "bin-ordinal"}}}}}
    });
    serde_json::json!([scale, color_condition_rule()])
}

/// A color channel with no bins to make. Data may come in bins.
fn made_bin_rules() -> serde_json::Value {
    serde_json::json!([
        {"properties": {
            "bin": {"anyOf": [
                {"enum": [null, false, "binned"]},
                {
                    "type": "object",
                    "required": ["binned"],
                    "properties": {"binned": {"const": true}},
                    "maxProperties": 1
                }
            ]},
            "scale": {"properties": {"type": {"not": {"const": "bin-ordinal"}}}}
        }},
        {
            // Without a type, these are numbers.
            "if": {"required": ["bin"], "properties": {"bin": has_bins()}},
            "then": {
                "required": ["type"],
                "properties": {"type": {"enum": ["ordinal", "nominal"]}}
            }
        }
    ])
}

/// A condition of a channel of numbers takes numbers.
fn number_condition_rules() -> serde_json::Value {
    let one = serde_json::json!({
        "properties": {"value": {"type": "number"}},
        "not": {"required": ["value", "bin"]},
        "allOf": number_bin_rules()
    });
    serde_json::json!([{"properties": {
        "value": {"type": "number"},
        "condition": {"anyOf": [
            {"allOf": [{"type": "object"}, one]},
            {"type": "array", "items": one}
        ]}
    }}])
}

/// How the colors between two listed ones are found.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlColorInterpolate {
    Rgb,
    Hcl,
}

/// A color scheme of Vega, in any letter case.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlColorScheme {
    Name(String),
    Params(VlColorSchemeParams),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlColorSchemeParams {
    pub name: String,
    /// How many colors a discrete scale takes from a continuous scheme.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10_000))]
    pub count: Option<u32>,
    /// The part of a continuous scheme in use, from 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 2]>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlColorDomainValue {
    Text(String),
    Number(f64),
    Boolean(bool),
    /// A `DateTime` object, for a field of dates.
    Parts(serde_json::Map<String, serde_json::Value>),
}

/// The colors of a scale, or the member of `config.range` that holds them.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlColorScaleRange {
    Listed(#[schemars(length(min = 1, max = 10_000))] Vec<String>),
    Named(VlColorRangeName),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlColorRangeName {
    Category,
    Ordinal,
    Ramp,
    Heatmap,
    Diverging,
}

/// The `scale` of a color field. A field of numbers takes a `domain` of two numbers, or three
/// with a middle point, and a field of dates one of two dates; the other fields list their values. Values that a listed domain leaves
/// out are not painted. The `domain` of a `threshold` scale lists where its classes begin, and
/// that of a `quantile` scale the numbers it is made of.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlColorScale {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlColorScaleType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheme: Option<VlColorScheme>,
    /// CSS colors, which win over `scheme`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<VlColorScaleRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 10_000))]
    pub domain: Option<Vec<VlColorDomainValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_min: Option<VlScaleDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_max: Option<VlScaleDate>,
    /// The number at the middle of the colors, which are diverging ones by default then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_mid: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clamp: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<VlColorInterpolate>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlTemporalColorChannel {
    pub field: String,
    /// One color for each bin of the numbers that has a record (see [`VlBin`]; `maxbins` is 6 by
    /// default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// explicit array, another channel, or an aggregated field (see [`VlSort`]).
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlAxisTitleText>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
}

// ────────────────────────────────────────────────
// Categorical line chart (mark: "line")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCategoricalLineSpec {
    pub mark: MarkCategoricalLine,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlCategoricalLineEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCategoricalLineEncoding {
    pub x: VlCategoricalXChannel,
    pub y: VlMeasure<VlCategoricalYChannel, VlPositionCountChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color:
        Option<VlFieldOrValue<VlPathColorChannel<VlCategoricalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke:
        Option<VlFieldOrValue<VlPathColorChannel<VlCategoricalColorChannel>, VlConstantColor>>,
    /// Fill of the `point` overlay (a line itself has none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlColorValueDef>,
    /// Fill opacity of the `point` overlay.
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Stroke width: a discrete field spreads the lines over 1 to 4 px, with a legend.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlFieldOrValue<VlDiscreteFieldChannel, VlStrokeWidthValueDef>>,
    /// The width of the line, which wins over `strokeWidth`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlStrokeWidthValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// Dash pattern: a field gives each line a dash from the default range, with a
    /// legend; a value dashes every line.
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    pub stroke_dash: Option<VlFieldOrValue<VlDiscreteFieldChannel, VlStrokeDashValueDef>>,
    /// The order in which the records are connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlPathOrder>,
}

/// A line (mark: "line") on ranks, names or dates: `y` is not a measure.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFreeLineSpec {
    pub mark: MarkLine,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlFreeLineEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFreeLineEncoding {
    pub x: VlMeasure<VlPointMeasureChannel, VlPositionCountChannel>,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    pub y: VlFreeLineYChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    /// Fill of the `point` overlay (a line itself has none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlColorValueDef>,
    /// Fill opacity of the `point` overlay.
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// Stroke width: a discrete field spreads the lines over 1 to 4 px, with a legend.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlFieldOrValue<VlDiscreteFieldChannel, VlStrokeWidthValueDef>>,
    /// The width of the line, which wins over `strokeWidth`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlStrokeWidthValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// Dash pattern: a field gives each line a dash from the default range, with a
    /// legend; a value dashes every line.
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    pub stroke_dash: Option<VlFieldOrValue<VlDiscreteFieldChannel, VlStrokeDashValueDef>>,
    /// The order in which the records are connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlPathOrder>,
}

/// The y of a line that is not a measure.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFreeLineYChannel {
    pub field: String,
    #[serde(rename = "type")]
    pub field_type: VlFreeLineYType,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Scale of the channel's type (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-x" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlFreeLineYType {
    Nominal,
    Ordinal,
    Temporal,
}

// ────────────────────────────────────────────────
// Trail chart (mark: "trail")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTemporalTrailSpec {
    pub mark: MarkTrail,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlTemporalTrailEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTemporalTrailEncoding {
    pub x: VlTemporalXChannel,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    pub y: VlMeasure<VlTemporalYChannel, VlTemporalCountChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlTrailSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// The order in which the records are connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlPathOrder>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCategoricalTrailSpec {
    pub mark: MarkTrail,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlCategoricalTrailEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCategoricalTrailEncoding {
    pub x: VlCategoricalXChannel,
    pub y: VlMeasure<VlCategoricalYChannel, VlPositionCountChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color:
        Option<VlFieldOrValue<VlPathColorChannel<VlCategoricalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlTrailSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill:
        Option<VlFieldOrValue<VlPathColorChannel<VlCategoricalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// The order in which the records are connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlPathOrder>,
}

/// A trail (mark: "trail") on ranks, names or dates: `y` is not a measure.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFreeTrailSpec {
    pub mark: MarkTrail,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlFreeTrailEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlFreeTrailEncoding {
    pub x: VlMeasure<VlPointMeasureChannel, VlPositionCountChannel>,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    pub y: VlFreeLineYChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlTrailSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// The order in which the records are connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlPathOrder>,
}

/// The color of a line, an area or a trail. The records of one color make one path, also for numbers and dates.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
#[allow(clippy::large_enum_variant)] // Schema-only type: never built at runtime.
pub enum VlPathColorChannel<C> {
    Category(C),
    Number(VlPathNumericColorChannel),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("anyOf" = [{"required": ["type"]}, {"required": ["timeUnit"]},
    {"required": ["bin"], "properties": {"bin": has_bins()}}]))]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlPathNumericColorChannel {
    pub field: String,
    /// One color for each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlContinuousColorType>,
    /// Which end of the scale takes the largest number.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// Color scale (see [`VlColorScale`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// `encoding.size` of a trail: its width, from 1 to 4 px for the numbers of a field.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlTrailSize {
    Field(VlTrailSizeChannel),
    Count(VlTrailSizeCount),
    Value(VlTrailSizeValueDef),
}

/// `{"value": <pixels>}`: a constant width.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTrailSizeValueDef {
    #[schemars(range(min = 0.0, max = 65536.0))]
    pub value: f64,
}

/// The width shows the number of records.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTrailSizeCount {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Size legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// From `rangeMin` 1 to `rangeMax` 4 by default. `null` uses the numbers as widths.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<VlNumberScale>>,
    /// Legend title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// Quantitative trail size channel. Unlike point/square size, this maps to path width.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlTrailSizeChannel {
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Size legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// From `rangeMin` 1 to `rangeMax` 4 by default. `null` uses the numbers as widths.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<VlNumberScale>>,
    /// Legend title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlCategoricalXChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// Position scale (see [`VlCategoryScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlCategoryScale>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlCategoricalYChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlCategoricalColorChannel {
    pub field: String,
    /// One color for each bin of the numbers that has a record (see [`VlBin`]; `maxbins` is 6 by
    /// default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

// ────────────────────────────────────────────────
// Temporal area chart (mark: "area")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTemporalAreaSpec {
    pub mark: MarkArea,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlTemporalAreaEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<VlChartConfig>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = area_color_rules()))]
pub struct VlTemporalAreaEncoding {
    pub x: VlTemporalXChannel,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    pub y: VlMeasure<VlTemporalAreaYChannel, VlTemporalAreaCountChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlFieldOrValue<VlPathColorChannel<VlTemporalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetailChannel>,
    /// Stack order: must name the `color` field (see [`VlOrderChannel`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlOrderChannel>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlTemporalAreaYChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlAxisTitleText>,
    /// "zero"/true (default for areas with a color), "normalize", "center", or
    /// null/false to overlay.
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

// ────────────────────────────────────────────────
// Categorical area chart (mark: "area")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCategoricalAreaSpec {
    pub mark: MarkArea,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlCategoricalAreaEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = area_color_rules()))]
pub struct VlCategoricalAreaEncoding {
    pub x: VlCategoricalXChannel,
    pub y: VlMeasure<VlCategoricalAreaYChannel, VlCategoricalAreaCountChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color:
        Option<VlFieldOrValue<VlPathColorChannel<VlCategoricalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill:
        Option<VlFieldOrValue<VlPathColorChannel<VlCategoricalColorChannel>, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    /// Splits the data into one mark per value without a color or legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetailChannel>,
    /// Stack order: must name the `color` field (see [`VlOrderChannel`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlOrderChannel>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlCategoricalAreaYChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// "zero"/true (default for areas with a color), "normalize", "center", or
    /// null/false to overlay.
    #[serde(
        default,
        deserialize_with = "deserialize_stack",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<VlStack>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// `"descending"` reverses the scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<VlScaleSort>,
}

config_with_axes! {
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<VlViewConfig>,
}
}

config_with_axes! {
/// The `config` of a whole chart, which also holds the defaults of its legends.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlChartConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<VlViewConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<Box<VlLegendConfig>>,
}
}

/// The colors and symbols of scales that name none of their own.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRangeConfig {
    /// For nominal fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<VlDefaultColors>,
    /// For ordinal fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ordinal: Option<VlDefaultColors>,
    /// For numbers and dates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ramp: Option<VlDefaultColors<2>>,
    /// The same for `rect` and `geoshape` marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heatmap: Option<VlDefaultColors<2>>,
    /// For numbers on a scale with a `domainMid`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diverging: Option<VlDefaultColors<2>>,
    /// For `shape` fields: names of symbols, or SVG paths.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub symbol: Option<Vec<VlSymbol>>,
}

/// CSS colors, at least `LEAST`, or a scheme.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlDefaultColors<const LEAST: usize = 1> {
    Listed(#[schemars(length(min = LEAST, max = 10_000))] Vec<String>),
    Scheme(VlDefaultScheme),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlDefaultScheme {
    pub scheme: VlDefaultSchemeColors,
    /// How many colors a discrete scale takes from a continuous scheme.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10_000))]
    pub count: Option<u32>,
    /// The part of a continuous scheme in use, from 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 2]>,
}

/// The name of a color scheme of Vega, or the colors that a continuous one runs through.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlDefaultSchemeColors {
    Name(String),
    Listed(#[schemars(length(min = 2, max = 10_000))] Vec<String>),
}

/// Points over a line or an area.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlPointOverlay {
    Flag(bool),
    Transparent(VlTransparent),
    /// The properties of the `point` mark over the path.
    Look(Box<VlMarkDefaults>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlTransparent {
    Transparent,
}

/// A line along the upper edge of an area.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlLineOverlay {
    Flag(bool),
    /// The properties of the `line` mark over the area.
    Look(Box<VlMarkDefaults>),
}

/// Defaults of marks in `config`. A mark takes those it can draw; strict mode rejects others.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlMarkDefaults<Paint = String> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Paint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Paint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub stroke_width: Option<f64>,
    #[serde(rename = "strokeDash", skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlBarOrient>,
    /// The size of `config.mark` only counts for points, circles and squares.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlBarExtent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlBarExtent>,
    /// Of ticks (default 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub thickness: Option<f64>,
    /// Accepted and not used: Vega-Lite does not apply it to the drawn ticks either.
    #[serde(rename = "bandSize", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub band_size: Option<f64>,
    #[serde(rename = "binSpacing", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub bin_spacing: Option<f64>,
    #[serde(rename = "cornerRadius", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius: Option<f64>,
    #[serde(
        rename = "cornerRadiusTopLeft",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_top_left: Option<f64>,
    #[serde(
        rename = "cornerRadiusTopRight",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_top_right: Option<f64>,
    #[serde(
        rename = "cornerRadiusBottomRight",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_bottom_right: Option<f64>,
    #[serde(
        rename = "cornerRadiusBottomLeft",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_bottom_left: Option<f64>,
    #[serde(rename = "cornerRadiusEnd", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub corner_radius_end: Option<f64>,
    #[serde(rename = "innerRadius", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub inner_radius: Option<f64>,
    #[serde(rename = "outerRadius", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub outer_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub radius: Option<f64>,
    #[serde(rename = "padAngle", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 32768.0))]
    pub pad_angle: Option<f64>,
    #[serde(rename = "xOffset", skip_serializing_if = "Option::is_none")]
    pub x_offset: Option<serde_json::Value>,
    #[serde(rename = "yOffset", skip_serializing_if = "Option::is_none")]
    pub y_offset: Option<serde_json::Value>,
    #[serde(rename = "x2Offset", skip_serializing_if = "Option::is_none")]
    pub x2_offset: Option<f64>,
    #[serde(rename = "y2Offset", skip_serializing_if = "Option::is_none")]
    pub y2_offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    /// A number, or `{"expr": ...}` for texts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<VlPointOverlay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<VlLineOverlay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<VlLineInterpolation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<VlTextLiteral>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(rename = "fontSize", skip_serializing_if = "Option::is_none")]
    pub font_size: Option<serde_json::Value>,
    #[serde(rename = "fontWeight", skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<serde_json::Value>,
    #[serde(rename = "fontStyle", skip_serializing_if = "Option::is_none")]
    pub font_style: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dx: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dy: Option<serde_json::Value>,
    #[serde(rename = "lineBreak", skip_serializing_if = "Option::is_none")]
    pub line_break: Option<String>,
    #[serde(rename = "lineHeight", skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ellipsis: Option<String>,
    /// Of box plots, error bars and error bands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extent: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#box: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outliers: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<VlBoxPlotPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<VlErrorBarTicks>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<VlErrorBandPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borders: Option<VlErrorBandPart>,
    /// What becomes of records without a value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invalid: Option<Option<String>>,
    /// This and the next ones change nothing here: Vega-Lite reads them from the marks alone, or
    /// they are for interactive charts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aria: Option<bool>,
    #[serde(rename = "ariaRole", skip_serializing_if = "Option::is_none")]
    pub aria_role: Option<String>,
    #[serde(
        rename = "ariaRoleDescription",
        skip_serializing_if = "Option::is_none"
    )]
    pub aria_role_description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smooth: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta: Option<serde_json::Value>,
    #[serde(rename = "startAngle", skip_serializing_if = "Option::is_none")]
    pub start_angle: Option<serde_json::Value>,
    #[serde(rename = "endAngle", skip_serializing_if = "Option::is_none")]
    pub end_angle: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<serde_json::Value>,
}

/// The names of `config.style` a mark takes; the last one wins.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlMarkStyle {
    One(String),
    Many(Vec<String>),
}

/// Default size of a discrete side: pixels, or a step per discrete band.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlDefaultViewSize {
    Pixels(#[schemars(extend("exclusiveMinimum" = 0))] f64),
    Step(VlViewStep),
}

/// The `config.view` members: the default view sizes and the look of the rectangle behind the
/// views with an `x` or `y` channel.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlViewConfig {
    /// View width of a continuous x scale without a `width`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub continuous_width: Option<f64>,
    /// View height of a continuous y scale without a `height`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub continuous_height: Option<f64>,
    /// View width of a discrete x scale without a `width`: pixels or a step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discrete_width: Option<VlDefaultViewSize>,
    /// View height of a discrete y scale without a `height`: pixels or a step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discrete_height: Option<VlDefaultViewSize>,
    /// Pixels per category when `discreteWidth` / `discreteHeight` is not set.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub step: Option<f64>,
    /// Cut off everything outside the view, axes and titles included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Radius of the corners of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f64>,
    /// Accepted and not used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// The background of the view, none by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Applies to the background and the outline.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// The outline of the view: `#ddd` by default with an `x` or `y` channel, else none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_cap: Option<VlViewStrokeCap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_dash_offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_join: Option<VlViewStrokeJoin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_miter_limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_width: Option<f64>,
}

/// `view`: the rectangle behind a unit view or a layer.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlViewBackground {
    /// Cut off everything outside the view, axes and titles included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<bool>,
    /// Radius of the corners of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f64>,
    /// Accepted and not used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// The background of the view, none by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Applies to the background and the outline.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// The outline of the view: `#ddd` by default with an `x` or `y` channel, else none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_cap: Option<VlViewStrokeCap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(range(min = 0.0)))]
    pub stroke_dash: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_dash_offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_join: Option<VlViewStrokeJoin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_miter_limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    /// 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub stroke_width: Option<f64>,
    /// `cell` for the look of `config.view`, `view` for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlViewStyle>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlViewStyle {
    One(VlViewStyleName),
    Several(Vec<VlViewStyleName>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlViewStyleName {
    Cell,
    View,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlViewStrokeCap {
    Butt,
    Round,
    Square,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlViewStrokeJoin {
    Miter,
    Round,
    Bevel,
}

/// `config.scale`: the defaults of scales, which `encoding.<channel>.scale` overrides.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlScaleConfig {
    /// The gap between bands of any mark, as a share of a step.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub band_padding_inner: Option<f64>,
    /// The padding around the bands, instead of half the inner one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub band_padding_outer: Option<f64>,
    /// The gap between bars, 0.1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub bar_band_padding_inner: Option<f64>,
    /// The gap between the bands of marks other than bars and ticks, 0 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub rect_band_padding_inner: Option<f64>,
    /// The gap between ticks, 0.25 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub tick_band_padding_inner: Option<f64>,
    /// The gap between the groups of an offset channel, 0.2 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub band_with_nested_offset_padding_inner: Option<f64>,
    /// The padding around the groups of an offset channel, 0.2 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub band_with_nested_offset_padding_outer: Option<f64>,
    /// The padding around the categories of a point scale, 0.5 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub point_padding: Option<f64>,
    /// Pixels by which the domains of continuous scales are extended.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub continuous_padding: Option<f64>,
    /// Keep values outside the domain at its ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clamp: Option<bool>,
    /// Put bands on whole pixels. Continuous scales do not support it yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<bool>,
    /// Let x scales run from right to left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_reverse: Option<bool>,
    /// Whether scales include zero by default. Bars and areas always do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    /// The opacity of the smallest value, 0.3 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub min_opacity: Option<f64>,
    /// The opacity of the largest value, 0.8 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub max_opacity: Option<f64>,
    /// The area of the smallest point, 4 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub min_size: Option<f64>,
    /// The area of the largest point, which otherwise depends on the steps of the view.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub max_size: Option<f64>,
    /// The width of the thinnest stroke or trail, 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub min_stroke_width: Option<f64>,
    /// The width of the widest stroke or trail, 4 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub max_stroke_width: Option<f64>,
    /// The size of the smallest bar or tick, 2 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub min_band_size: Option<f64>,
    /// The size of the largest bar or tick.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub max_band_size: Option<f64>,
    /// The size of the smallest text, 8 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub min_font_size: Option<f64>,
    /// The size of the largest text, 40 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1000000.0))]
    pub max_font_size: Option<f64>,
}

/// `config.axis` and the like: the defaults of position axes, which `encoding.<x|y>.axis`
/// overrides.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlAxisConfig {
    /// No effect on a static image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aria: Option<bool>,
    /// No effect on a static image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Leave out the axes of channels without an `axis`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable: Option<bool>,
    /// `null` removes the titles that come from field names.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub band_position: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_dash: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "opacity_schema")]
    pub domain_opacity: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub domain_width: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_color: Option<VlTickValue<VlValueOrNone<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_dash: Option<VlTickValue<VlValueOrNone<Vec<f64>>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_opacity: Option<VlTickValue<VlTickOpacity>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_width: Option<VlTickValue<VlTickLength>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_align: Option<VlTickValue<VlAxisTextAlign>>,
    /// Degrees; any angle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub label_angle: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_baseline: Option<VlTickValue<VlAxisTextBaseline>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_bound: Option<VlSwitchOrNumber>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_color: Option<VlTickValue<VlValueOrNone<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_flush: Option<VlSwitchOrNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub label_flush_offset: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font: Option<VlTickValue<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_font_size: Option<VlTickValue<VlTickFontSize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_style: Option<VlTickValue<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_font_weight: Option<VlTickValue<VlFontWeight>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub label_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_offset: Option<VlTickValue<VlTickNumber>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_opacity: Option<VlTickValue<VlTickOpacity>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_overlap: Option<VlLabelOverlap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_padding: Option<VlTickValue<VlTickNumber>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub label_separation: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub max_extent: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub min_extent: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub offset: Option<serde_json::Number>,
    /// `bottom` or `top` for x, `left` or `right` for y.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<VlAxisOrient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub position: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_band: Option<VlTickBand>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_color: Option<VlTickValue<VlValueOrNone<String>>>,
    /// About how many ticks a continuous axis has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_count: Option<VlAxisTickCount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_dash: Option<VlTickValue<VlValueOrNone<Vec<f64>>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub tick_min_step: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub tick_offset: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_opacity: Option<VlTickValue<VlTickOpacity>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_size: Option<VlTickValue<VlTickLength>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_width: Option<VlTickValue<VlTickLength>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_align: Option<VlAxisTextAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_anchor: Option<VlTitleAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_angle: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_baseline: Option<VlAxisTextBaseline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_font_size_schema")]
    pub title_font_size: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_font_weight: Option<VlFontWeight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_length_schema")]
    pub title_limit: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "opacity_schema")]
    pub title_opacity: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_padding: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_x: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub title_y: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "axis_number_schema")]
    pub zindex: Option<serde_json::Number>,
}

// ────────────────────────────────────────────────
// Scatter plot (mark: "point")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlPointSpec {
    pub mark: MarkPoint,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlPointEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

// ────────────────────────────────────────────────
// Text mark (quantitative coordinate labels)
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTextSpec {
    pub mark: MarkText,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlTextEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTextEncoding {
    /// Without it the labels stand in the middle, or at `mark.x`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlPlace<VlTextPositionChannel, VlHorizontalPlace>>,
    /// Without it the labels stand in the middle, or at `mark.y`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlPlace<VlTextPositionChannel, VlVerticalPlace>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<VlTextTextChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlTextColorChannel, VlDatumColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlTextValueChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlTextValueChannel>,
    /// Fields that divide the records without looks of their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
}

/// One `detail` field or several.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlDetails {
    One(VlDetailChannel),
    Many(Vec<VlDetailChannel>),
}

/// `encoding.text` of a text mark: a field (with `type` and `format`) or a literal `value`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlTextTextChannel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Labels with an aggregate, `count` without a field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// d3-format specifier for a quantitative field, or d3-time-format specifier for a
    /// temporal one (default `"%b %d, %Y"`). Ignored for nominal and ordinal fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Shown nowhere but in tooltips. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<serde_json::Value>,
}

/// Color of a text mark: a field with an optional `sort` and `legend`, or a value.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("dependentRequired" = {"legend": ["field"], "scale": ["field"]}))]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlTextColorChannel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlArgAggregate>,
    /// One color for each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// explicit array, another channel, or an aggregated field (see [`VlSort`]).
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// Constants for the records that pass a test.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlConditions>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = [color_condition_rule()]))]
pub struct VlTextValueChannel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Constants for the records that pass a test.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlConditions>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// `x2` and `y2` are the ends of bins and nothing else.
#[schemars(extend("allOf" = [
    {
        "if": {"required": ["x"], "properties": {"x": {"required": ["bin"], "properties": {"bin": {"anyOf": [
            {"const": "binned"},
            {"type": "object", "required": ["binned"], "properties": {"binned": {"const": true}}}
        ]}}}}},
        "then": {"required": ["x2"]},
        "else": {"not": {"required": ["x2"]}}
    },
    {
        "if": {"required": ["y"], "properties": {"y": {"required": ["bin"], "properties": {"bin": {"anyOf": [
            {"const": "binned"},
            {"type": "object", "required": ["binned"], "properties": {"binned": {"const": true}}}
        ]}}}}},
        "then": {"required": ["y2"]},
        "else": {"not": {"required": ["y2"]}}
    }
]))]
pub struct VlPointEncoding {
    /// Without it the marks stand in the middle, or at `mark.x`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlPlace<VlPointMeasureChannel, VlHorizontalPlace>>,
    /// Without it the marks stand in the middle, or at `mark.y`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlPlace<VlPointMeasureChannel, VlVerticalPlace>>,
    /// Fields that divide the records of aggregates and stacks without looks of their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    /// The ends of the bins of `y` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<VlErrorAxisChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlNumberChannel<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlNumberChannel<VlStrokeWidthNumber>>,
    /// Point symbol: a field gives each of its values a symbol, with a legend; a value sets
    /// one symbol for every point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<VlShapeChannel>,
    /// Turn of the symbol in degrees, clockwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<VlNumberChannel<f64>>,
}

/// `encoding.shape`: a field, a constant symbol, or symbols for the records that pass a test.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "anyOf" = [{"required": ["field"]}, {"required": ["value"]}, {"required": ["condition"]}],
    "not" = {"required": ["field", "value"]},
    "dependentRequired" = {
        "type": ["field"], "scale": ["field"], "legend": ["field"], "title": ["field"]
    }
))]
pub struct VlShapeChannel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlDiscreteChannelType>,
    /// The symbols and the domain. With `null` the values name the symbols.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<VlShapeScale>>,
    /// Legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<VlSymbol>,
    /// Symbols for the records that pass a test.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlShapeConditions>,
}

/// The `scale` of a shape.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlShapeScale {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlShapeScaleType>,
    /// The values in the order of the symbols. Other values are circles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<Vec<VlShapeDomainValue>>,
    /// The symbols, repeated for further values.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub range: Option<Vec<VlSymbol>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlShapeScaleType {
    Ordinal,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlShapeDomainValue {
    Text(String),
    Number(serde_json::Number),
    Flag(bool),
}

/// A symbol: one of Vega's names (`circle`, `square`, `cross`, `diamond`, `triangle`,
/// `triangle-up`, `triangle-down`, `triangle-left`, `triangle-right`, `arrow`, `wedge`,
/// `stroke`) or an SVG path, which spans -1 to 1 for the size of the point.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlSymbol(
    #[serde(deserialize_with = "deserialize_symbol")]
    #[schemars(schema_with = "symbol_schema")]
    pub String,
);

fn deserialize_symbol<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;
    crate::frontend::vegalite::named_symbol(&name)
        .map_err(|error| serde::de::Error::custom(format!("the symbol {error}")))?;
    Ok(name)
}

fn symbol_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "string", "anyOf": [
        {"enum": [
            "circle", "square", "cross", "diamond", "triangle", "triangle-up",
            "triangle-down", "triangle-left", "triangle-right", "arrow", "wedge", "stroke"
        ]},
        {
            "pattern": "^\\s*[Mm][\\sMmLlHhVvZzCcSsQqTtAaEe0-9.,+-]*$",
            "maxLength": crate::symbol_path::MAX_PATH_BYTES
        }
    ]})
}

/// A color by its name or by its place on the scale.
pub type VlConstantColor = VlFieldOrValue<VlColorValueDef, VlDatumColor>;

/// The color of a mark: a field, a constant, or constants for the records that pass a test.
pub type VlMarkColor = VlFieldOrValue<
    VlFieldOrValue<VlLegendColorChannel, VlColorValueDef>,
    VlFieldOrValue<VlConditionalColor, VlDatumColor>,
>;

/// The color that the scale gives to a constant: `{"datum": "Average"}` names a series.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = no_bin_scale()))]
pub struct VlDatumColor {
    pub datum: VlDatum,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    /// Legend title, or `null` for none. A constant has none by default.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the value itself.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
}

/// The color of a symbol, a bar or a rule, which may also be an aggregate.
pub type VlSymbolColor = VlFieldOrValue<VlMarkColor, VlAggregateColor>;

/// A color from the aggregated records at a point, in a cell, or behind a bar or a rule.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = no_bin_scale()))]
pub struct VlAggregateColor {
    pub aggregate: VlAggregate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlContinuousColorType>,
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlConditions>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// A color with a `condition`, over a field, a constant or the color of the mark.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "not" = {"required": ["field", "value"]},
    "dependentRequired" = {"type": ["field"], "timeUnit": ["field"], "sort": ["field"], "legend": ["field"]}
))]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlConditionalColor {
    pub condition: VlConditions,
    /// `null` paints nothing.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// One color for each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// An opacity with an optional `condition`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend(
    "anyOf" = [{"required": ["value"]}, {"required": ["condition"]}],
    "allOf" = number_condition_rules()
))]
pub struct VlConditionalNumber {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlConditions>,
}

/// [`VlConditions`] of `shape`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlShapeConditions {
    One(Box<VlShapeCondition>),
    Many(Vec<VlShapeCondition>),
}

/// The symbol of the points that pass `test`, or the field that gives it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [{"required": ["value"]}, {"required": ["field"]}]))]
pub struct VlShapeCondition {
    pub test: VlPredicate,
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<VlSymbol>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlDiscreteChannelType>,
    /// See [`VlShapeChannel::scale`].
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<VlShapeScale>>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
}

/// `condition`: one or more tests; the first that holds decides.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlConditions {
    One(Box<VlCondition>),
    Many(Vec<VlCondition>),
}

/// What a channel becomes for the records that pass `test`: a constant or a field.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [
    {"required": ["value"]}, {"anyOf": [{"required": ["field"]}, {"required": ["aggregate"]}]}
]))]
pub struct VlCondition {
    pub test: VlPredicate,
    #[serde(
        default,
        deserialize_with = "super::chartjs::deserialize_optional_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// One color for each bin of the numbers (see [`VlBin`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// The scale of a channel of numbers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlNumberScale>,
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
}

/// A channel of numbers on point, circle and square marks: `size` (square pixels),
/// `opacity`, `fillOpacity`, `strokeOpacity`, `strokeWidth` (pixels) or `angle` (degrees).
/// It holds a quantitative field, an aggregate or a constant, and may have a `condition`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "anyOf" = [
        {"required": ["field"]}, {"required": ["aggregate"]},
        {"required": ["value"]}, {"required": ["condition"]}
    ],
    // A constant stands alone or with a condition.
    "not" = {"required": ["value"], "anyOf": [
        {"required": ["field"]}, {"required": ["aggregate"]}, {"required": ["timeUnit"]},
        {"required": ["bin"]}, {"required": ["sort"]},
        {"required": ["type"]}, {"required": ["scale"]}, {"required": ["legend"]},
        {"required": ["title"]}
    ]},
    "allOf" = number_channel_rules(),
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlNumberChannel<V> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// Scales the middle of each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default,
    /// and 10 for `angle`), on `point`, `circle` and `square` marks
    /// and on bars and rects between two ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// `"descending"` turns the scale around, on the same marks and for the opacity of bars.
    /// No other order means anything to a scale of numbers.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// `null` uses the numbers of the field as they are.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<VlNumberScale>>,
    /// Legend of `size`, `opacity` or `strokeWidth`: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// Legend title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<V>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlConditions>,
}

/// A constant opacity.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlUnitNumber(#[schemars(schema_with = "unit_interval_schema")] pub f64);

/// A constant width of an outline in pixels.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VlStrokeWidthNumber(#[schemars(schema_with = "stroke_width_value_schema")] pub f64);

/// The `scale` of a channel of numbers.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VlNumberScale {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlNumberScaleType>,
    /// The exponent of a `pow` scale, 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 100.0), extend("exclusiveMinimum" = 0))]
    pub exponent: Option<f64>,
    /// Two or more sorted numbers. The extent of the data (from zero for `size`) by default.
    /// A `threshold` scale lists where its classes begin, and a `quantile` scale the numbers it
    /// is made of; one is enough for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub domain: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_max: Option<f64>,
    /// Two or more numbers, or one for each class of a `quantize`, `quantile` or `threshold`
    /// scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub range: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_max: Option<f64>,
    /// Whether the domain includes zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clamp: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    /// Only the default for now.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("const" = false))]
    pub nice: Option<bool>,
    /// Only the default for now.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("const" = false))]
    pub round: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlNumberScaleType {
    Linear,
    Sqrt,
    Pow,
    /// Classes of one length each.
    Quantize,
    /// Classes with as many records each.
    Quantile,
    /// Classes that begin at the numbers in `domain`.
    Threshold,
}

// ────────────────────────────────────────────────
// Circle plot (mark: "circle")
//
// Always-filled-circle variant of the point mark. `shape` is intentionally
// omitted so that if point ever grows a shape channel, circle stays
// shape-free by structure.
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlCircleSpec {
    pub mark: MarkCircle,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlCircleEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Encoding for `mark: "circle"`. No `shape` channel — see section note.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// `x2` and `y2` are the ends of bins and nothing else.
#[schemars(extend("allOf" = [
    {
        "if": {"required": ["x"], "properties": {"x": {"required": ["bin"], "properties": {"bin": {"anyOf": [
            {"const": "binned"},
            {"type": "object", "required": ["binned"], "properties": {"binned": {"const": true}}}
        ]}}}}},
        "then": {"required": ["x2"]},
        "else": {"not": {"required": ["x2"]}}
    },
    {
        "if": {"required": ["y"], "properties": {"y": {"required": ["bin"], "properties": {"bin": {"anyOf": [
            {"const": "binned"},
            {"type": "object", "required": ["binned"], "properties": {"binned": {"const": true}}}
        ]}}}}},
        "then": {"required": ["y2"]},
        "else": {"not": {"required": ["y2"]}}
    }
]))]
pub struct VlCircleEncoding {
    /// Without it the marks stand in the middle, or at `mark.x`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlPlace<VlPointMeasureChannel, VlHorizontalPlace>>,
    /// Without it the marks stand in the middle, or at `mark.y`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlPlace<VlPointMeasureChannel, VlVerticalPlace>>,
    /// Fields that divide the records of aggregates and stacks without looks of their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    /// The ends of the bins of `y` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<VlErrorAxisChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlNumberChannel<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlNumberChannel<VlStrokeWidthNumber>>,
    /// Turn of the symbol in degrees, clockwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<VlNumberChannel<f64>>,
}

// ────────────────────────────────────────────────
// Square plot (mark: "square")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlSquareSpec {
    pub mark: MarkSquare,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlSquareEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Encoding for `mark: "square"`. The mark shape is fixed; `size` maps to pixel area.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// `x2` and `y2` are the ends of bins and nothing else.
#[schemars(extend("allOf" = [
    {
        "if": {"required": ["x"], "properties": {"x": {"required": ["bin"], "properties": {"bin": {"anyOf": [
            {"const": "binned"},
            {"type": "object", "required": ["binned"], "properties": {"binned": {"const": true}}}
        ]}}}}},
        "then": {"required": ["x2"]},
        "else": {"not": {"required": ["x2"]}}
    },
    {
        "if": {"required": ["y"], "properties": {"y": {"required": ["bin"], "properties": {"bin": {"anyOf": [
            {"const": "binned"},
            {"type": "object", "required": ["binned"], "properties": {"binned": {"const": true}}}
        ]}}}}},
        "then": {"required": ["y2"]},
        "else": {"not": {"required": ["y2"]}}
    }
]))]
pub struct VlSquareEncoding {
    /// Without it the marks stand in the middle, or at `mark.x`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlPlace<VlPointMeasureChannel, VlHorizontalPlace>>,
    /// Without it the marks stand in the middle, or at `mark.y`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlPlace<VlPointMeasureChannel, VlVerticalPlace>>,
    /// Fields that divide the records of aggregates and stacks without looks of their own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<VlDetails>,
    /// The ends of the bins of `x` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<VlErrorAxisChannel>,
    /// The ends of the bins of `y` with `bin: "binned"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<VlErrorAxisChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<VlNumberChannel<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlSymbolColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlNumberChannel<VlUnitNumber>>,
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlNumberChannel<VlStrokeWidthNumber>>,
    /// Turn of the symbol in degrees, clockwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<VlNumberChannel<f64>>,
}

// ────────────────────────────────────────────────
// Image plot (mark: "image")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlImageSpec {
    pub mark: MarkImageObject,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlImageEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlImageEncoding {
    pub x: VlImagePositionChannel,
    pub y: VlImagePositionChannel,
    pub url: VlImageUrlChannel,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlImagePositionChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Quantitative position scale (see [`VlPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlPositionScale>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlImageUrlFieldChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlCategoricalType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlImageUrlValueChannel {
    pub value: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlImageUrlChannel {
    Field(VlImageUrlFieldChannel),
    Value(VlImageUrlValueChannel),
}

// ────────────────────────────────────────────────
// Arc / pie chart (mark: "arc")
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlArcSpec {
    pub mark: MarkArc,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlArcEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlArcEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta: Option<VlMeasure<VlThetaChannel, VlThetaCountChannel>>,
    /// Outer radius of each slice (see [`VlRadiusChannel`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<VlRadiusChannel>,
    /// Inner radius of each slice, on the `radius` scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius2: Option<VlRadius2Channel>,
    /// End angle of each slice, on the `theta` scale; slices with `theta2` do not stack.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta2: Option<VlRadius2Channel>,
    /// Stack order of the slices: any field, ascending by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlOrderChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlLegendColorChannel, VlConstantColor>>,
    /// The same as `color`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlFieldOrValue<VlLegendColorChannel, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<VlChannel>,
    /// Color of the outlines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlColorValueDef>,
    /// Width of the outlines.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlStrokeWidthValueDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
}

/// Field-less count on arc `theta` (`{"aggregate": "count"}`), which also takes `stack`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlThetaCountChannel {
    pub aggregate: VlCountOp,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Stacking, as on [`VlThetaChannel`].
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<Option<VlThetaStack>>,
    /// `null` takes the values as angles in radians.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<VlThetaScale>>,
}

/// Arc `theta`: [`VlMeasureChannel`] plus `stack`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlThetaChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    /// Type hint. Must be "quantitative" when `aggregate` is set.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<VlAggregate>,
    /// `true` / `"zero"` / `"normalize"` stack the slices clockwise (the default without
    /// `radius`); `false` / `null` (the default with `radius`) start every slice at
    /// 12 o'clock.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub stack: Option<Option<VlThetaStack>>,
    /// `null` takes the values as angles in radians.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<VlThetaScale>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlThetaStack {
    Bool(bool),
    Mode(VlThetaStackMode),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlThetaStackMode {
    Zero,
    Normalize,
}

/// Arc `radius`: a quantitative field on a `linear` or `sqrt` scale.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRadiusChannel {
    /// Name of the field in each record of data.values.
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlRadiusScale>,
}

/// Arc `radius2` / `theta2`: a quantitative field on the primary channel's scale.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRadius2Channel {
    /// Name of the field in each record of data.values.
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
}

/// `encoding.radius.scale`. `zero` defaults to true unless `domain` is set; the range
/// defaults to 0 through `min(width, height) / 2`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRadiusScale {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlRadiusScaleType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<[serde_json::Number; 2]>,
    /// `[start, end]` in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "radius_range_schema")]
    pub range: Option<[f64; 2]>,
    #[serde(rename = "rangeMin", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub range_min: Option<f64>,
    #[serde(rename = "rangeMax", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub range_max: Option<f64>,
}

/// `encoding.theta.scale`. `zero` defaults to true unless `domain` is set; the range defaults
/// to one turn, 0 through 2π.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlThetaScale {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub scale_type: Option<VlRadiusScaleType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<[serde_json::Number; 2]>,
    /// `[start, end]` in radians, clockwise from 12 o'clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "theta_range_schema")]
    pub range: Option<[f64; 2]>,
    #[serde(rename = "rangeMin", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -1000.0, max = 1000.0))]
    pub range_min: Option<f64>,
    #[serde(rename = "rangeMax", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -1000.0, max = 1000.0))]
    pub range_max: Option<f64>,
}

fn theta_range_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": ["array", "null"],
        "items": {"type": "number", "minimum": -1000.0, "maximum": 1000.0},
        "minItems": 2,
        "maxItems": 2
    })
}

fn radius_range_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": ["array", "null"],
        "items": {"type": "number", "minimum": 0.0, "maximum": 100_000.0},
        "minItems": 2,
        "maxItems": 2
    })
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlRadiusScaleType {
    Linear,
    Sqrt,
}

/// A top-level `layer` of one `arc` and `text` marks: pie labels in the arc's polar frame.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlArcLayerSpec {
    /// One `arc` layer and at least one `text` layer.
    #[serde(deserialize_with = "deserialize_arc_layers")]
    #[schemars(length(min = 2))]
    pub layer: Vec<VlArcLayerChild>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<VlArcLayerEncoding>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

fn deserialize_arc_layers<'de, D>(deserializer: D) -> Result<Vec<VlArcLayerChild>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let layers = Vec::<VlArcLayerChild>::deserialize(deserializer)?;
    let arcs = layers
        .iter()
        .filter(|layer| matches!(layer, VlArcLayerChild::Arc(_)))
        .count();
    if arcs != 1 || layers.len() < 2 {
        return Err(serde::de::Error::custom(
            "an arc layer needs exactly one arc and at least one text mark",
        ));
    }
    Ok(layers)
}

/// One layer of a [`VlArcLayerSpec`]: the arc, or a text mark placed on it. Text layers
/// share the arc's data.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlArcLayerChild {
    Arc(Box<VlArcLayerArc>),
    Text(Box<VlArcLayerText>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlArcLayerArc {
    pub mark: MarkArc,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<VlArcLayerArcEncoding>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlArcLayerText {
    pub mark: MarkArcText,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<VlData>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<VlArcLayerEncoding>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MarkArcText {
    String(MarkTextName),
    Object(Box<MarkArcTextObject>),
}

/// A text mark on arcs: placed `radius` pixels (or on the arc's `radius` scale) from the
/// centre, plus `radiusOffset`, at the slice's angle.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarkArcTextObject {
    #[serde(rename = "type")]
    pub mark_type: MarkTextName,
    /// Names of `config.style` whose looks the mark takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<VlMarkStyle>,
    /// Literal text for every slice (instead of `encoding.text`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 100_000.0))]
    pub radius: Option<f64>,
    #[serde(rename = "radiusOffset", skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -100_000.0, max = 100_000.0))]
    pub radius_offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, rename = "fontSize", skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "positive_font_size_schema")]
    pub font_size: Option<f64>,
    #[serde(rename = "fontWeight", skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<serde_json::Value>,
    #[serde(rename = "fontStyle", skip_serializing_if = "Option::is_none")]
    pub font_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -100_000.0, max = 100_000.0))]
    pub dx: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -100_000.0, max = 100_000.0))]
    pub dy: Option<f64>,
}

/// Encoding of the arc layer of a [`VlArcLayerSpec`]: the shared one and the looks of the arcs.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlArcLayerArcEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta: Option<VlMeasure<VlThetaChannel, VlThetaCountChannel>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta2: Option<VlRadius2Channel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<VlRadiusChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius2: Option<VlRadius2Channel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlLegendColorChannel, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlOrderChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<VlTextValueChannel>,
    /// Color of the outlines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<VlColorValueDef>,
    /// Width of the outlines.
    #[serde(rename = "strokeWidth", skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<VlStrokeWidthValueDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<VlUnitValueDef>,
    #[serde(rename = "fillOpacity", skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<VlUnitValueDef>,
    #[serde(rename = "strokeOpacity", skip_serializing_if = "Option::is_none")]
    pub stroke_opacity: Option<VlUnitValueDef>,
    /// The same as `color`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlFieldOrValue<VlLegendColorChannel, VlConstantColor>>,
}

/// Shared and per-layer encoding of a [`VlArcLayerSpec`].
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlArcLayerEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta: Option<VlMeasure<VlThetaChannel, VlThetaCountChannel>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theta2: Option<VlRadius2Channel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<VlRadiusChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius2: Option<VlRadius2Channel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlLegendColorChannel, VlConstantColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<VlChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<VlOrderChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<VlTextValueChannel>,
}

// ────────────────────────────────────────────────
// Rect / heatmap chart (mark: "rect")
//
// x/y はカテゴリ、color は quantitative(2色補間)または nominal(パレット割当)。
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRectSpec {
    pub mark: MarkRect,
    pub data: VlData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    pub encoding: VlRectEncoding,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("anyOf" = [{"required": ["color"]}, {"required": ["fill"]}]))]
pub struct VlRectEncoding {
    pub x: VlRectAxisChannel,
    pub y: VlRectAxisChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlFieldOrValue<VlRectColorChannel, VlDatumColor>>,
    /// The same as `color`, over it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<VlFieldOrValue<VlRectColorChannel, VlDatumColor>>,
}

/// rect の x/y encoding が受理する type。quantitative は binned ヒートマップ
/// 想定で MVP 外のため、schema レベルで nominal / ordinal のみ許可する。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlRectAxisType {
    Nominal,
    Ordinal,
}

/// rect の x/y チャネル。`field` は必須、`type` は nominal/ordinal のみ受理。
/// (`VlChannel` は `type` に任意文字列を許容するが、rect の軸では quantitative
/// は runtime で reject されるため、schema でも同じ範囲に絞っておく。)
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
// A non-null `timeUnit` defaults `type` to temporal, which this channel does not take,
// so the schema asks for an explicit `type` with it.
#[schemars(extend(
    "if" = {"required": ["timeUnit"], "properties": {"timeUnit": {"not": {"type": "null"}}}},
    "then" = {"required": ["type"], "properties": {"type": {"not": {"type": "null"}}}}
))]
pub struct VlRectAxisChannel {
    pub field: String,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlRectAxisType>,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Axis title: a string, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// The axis: `null` for none (see [`VlPositionAxis`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<Option<Box<VlPositionAxis>>>,
    /// Position scale (see [`VlAnyPositionScale`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<VlAnyPositionScale>,
}

/// The type of a color on a continuous scale: numbers, or dates.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlContinuousColorType {
    Quantitative,
    Temporal,
}

/// rect の color チャネルのうち nominal / ordinal を表現する categorical variant の type。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlRectColorCategoricalType {
    Nominal,
    Ordinal,
}

/// A color field on a continuous scale. Without a `type`, a time unit makes it a date.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlRectColorQuantitativeChannel {
    pub field: String,
    /// One color for each bin of the numbers (see [`VlBin`]; `maxbins` is 6 by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlContinuousColorType>,
    /// `"descending"` turns the color scale around.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// Constant colors for the records that pass a test.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlConditions>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// rect の color チャネル (categorical variant)。
/// `type` は必須 (`nominal` / `ordinal`)。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = color_bin_rules()))]
pub struct VlRectColorCategoricalChannel {
    pub field: String,
    /// One color for each bin of the numbers that has a record (see [`VlBin`]; `maxbins` is 6 by
    /// default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bin: Option<Box<VlBin>>,
    /// Time unit that truncates a temporal field (see [`VlTimeUnit`]).
    #[serde(rename = "timeUnit", default, skip_serializing_if = "Option::is_none")]
    pub time_unit: Option<VlTimeUnit>,
    #[serde(rename = "type")]
    pub field_type: VlRectColorCategoricalType,
    /// Discrete sort: "ascending" (default) / "descending", null (data order), an
    /// array of values, "x" / "-y" (by another channel) or `{field, op, order}`.
    #[serde(
        default,
        deserialize_with = "deserialize_sort",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort: Option<VlSort>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// Constant colors for the records that pass a test.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<VlConditions>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
    /// Legend title, or `null` for none. The default names the field.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// rect の color チャネル。
///
/// - Quantitative: `type` 省略 or `quantitative`。
/// - Categorical: `type` は `nominal` / `ordinal`。
/// - Aggregate: セルのレコードの集計。
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlRectColorChannel {
    Quantitative(VlRectColorQuantitativeChannel),
    Categorical(VlRectColorCategoricalChannel),
    Aggregate(VlAggregateColor),
    Conditional(VlRectConditionalColor),
}

/// A field for the records that pass a test, and a constant color for the others.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlRectConditionalColor {
    #[schemars(extend("required" = ["test", "field"]))]
    pub condition: Box<VlCondition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

// ────────────────────────────────────────────────
// GeoJSON geoshape and projection
// ────────────────────────────────────────────────

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlGeoShapeType {
    Geojson,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlGeoShapeFieldChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlGeoShapeType>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VlGeoColorType {
    Quantitative,
    Nominal,
    Ordinal,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("allOf" = no_bin_scale()))]
pub struct VlGeoColorFieldChannel {
    pub field: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlGeoColorType>,
    /// Legend title; the field name when omitted. `null` shows no title.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
    /// Color legend: `null` hides it (see [`VlLegend`]).
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub legend: Option<Option<Box<VlLegend>>>,
    /// The colors and the domain (see [`VlColorScale`]). `null` paints the values themselves.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<Option<Box<VlColorScale>>>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlGeoColorValueChannel {
    pub value: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlGeoColorChannel {
    Field(VlGeoColorFieldChannel),
    Value(VlGeoColorValueChannel),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlGeoShapeEncoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<VlGeoShapeFieldChannel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<VlGeoColorChannel>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum VlProjectionType {
    Albers,
    AlbersUsa,
    AzimuthalEqualArea,
    AzimuthalEquidistant,
    ConicConformal,
    ConicEqualArea,
    ConicEquidistant,
    EqualEarth,
    Equirectangular,
    Gnomonic,
    Identity,
    Mercator,
    NaturalEarth1,
    Orthographic,
    Stereographic,
    TransverseMercator,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum VlProjectionRotate {
    Two([f64; 2]),
    Three([f64; 3]),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlProjection {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub projection_type: Option<VlProjectionType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate: Option<VlProjectionRotate>,
    #[serde(rename = "clipAngle", skip_serializing_if = "Option::is_none")]
    pub clip_angle: Option<f64>,
    #[serde(rename = "clipExtent", skip_serializing_if = "Option::is_none")]
    pub clip_extent: Option<[[f64; 2]; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallels: Option<[f64; 2]>,
    #[serde(rename = "pointRadius", skip_serializing_if = "Option::is_none")]
    pub point_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translate: Option<[f64; 2]>,
    #[serde(rename = "reflectX", skip_serializing_if = "Option::is_none")]
    pub reflect_x: Option<bool>,
    #[serde(rename = "reflectY", skip_serializing_if = "Option::is_none")]
    pub reflect_y: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlGeoShapeSpec {
    pub mark: MarkGeoShape,
    pub data: VlGeoData,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<VlGeoShapeEncoding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<VlProjection>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
}

/// The longitude or latitude of a mark on a map, in degrees: a `field` or a number.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("anyOf" = [
    {"required": ["field"]},
    {"required": ["datum"]},
    {"required": ["value"]}
]))]
pub struct VlMapPlace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datum: Option<f64>,
    /// The same as `datum`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub field_type: Option<VlQuantitativeType>,
    /// Accepted and not drawn: a map has no axes.
    #[serde(
        default,
        deserialize_with = "deserialize_explicit_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Option<VlAxisTitleText>>,
}

/// Points, lines, texts and other marks placed on a map by `longitude` and `latitude`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VlMapSpec {
    pub mark: VlCompositionMark,
    pub data: VlCompositionData,
    #[serde(deserialize_with = "deserialize_map_encoding")]
    #[schemars(extend("required" = ["longitude", "latitude"]))]
    pub encoding: VlCompositionEncoding,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<VlProjection>,
    /// Data that views read by `data.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<serde_json::Map<String, serde_json::Value>>,
    /// Applied to the data before everything else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<VlTransform>>,
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<VlViewSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<VlUnitTitle>,
    /// Space around everything drawn, 5 px by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<VlPadding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autosize: Option<VlAutosize>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "VlUnitConfig")]
    pub config: Option<VlUnitConfig>,
    /// Accessibility description. Accepted and not drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The rectangle behind the view, over `config.view`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Box<VlViewBackground>>,
}

fn deserialize_map_encoding<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<VlCompositionEncoding, D::Error> {
    let encoding = VlCompositionEncoding::deserialize(deserializer)?;
    if encoding.longitude.is_none() || encoding.latitude.is_none() {
        return Err(serde::de::Error::custom("no longitude and latitude"));
    }
    Ok(encoding)
}
