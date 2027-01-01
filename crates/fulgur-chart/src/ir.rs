//! IR: フロントエンド(DSL) と描画コアの安定境界。

use std::{collections::BTreeMap, sync::Arc};

/// 解決済みの色（不透明 RGB + アルファ）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32, // 0.0–1.0
}

impl Color {
    /// The color with this much of its opacity.
    pub(crate) fn faded(self, opacity: f64) -> Self {
        Self {
            a: (f64::from(self.a) * opacity) as f32,
            ..self
        }
    }
}

/// 散布図(scatter)/バブル(bubble)/square の点データ。`x`/`y` は各軸の scale で写像される数値、
/// `r` は任意のマーカー半径。square では frontend が面積から変換した半辺長を格納する。
/// カテゴリ系チャート(bar/line/pie)はこれを使わず `values` を使う。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub r: Option<f64>,
}

/// One box of a Chart.js boxplot: the statistics chartjs-chart-boxplot computes from a
/// sample array (`@sgratzl/boxplots` with its defaults). Every field is NaN for a missing box.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxPoint {
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
    /// Arithmetic mean, drawn as a dot.
    pub mean: f64,
    /// Lower whisker end: the smallest sample at or above `q1 - 1.5 IQR`.
    pub whisker_min: f64,
    /// Upper whisker end: the largest sample at or below `q3 + 1.5 IQR`.
    pub whisker_max: f64,
    /// Samples outside the whiskers, ascending, near-duplicates dropped.
    pub outliers: Vec<f64>,
    /// Entries in the input array, nulls included (data-point budget).
    pub sample_slots: usize,
}

impl BoxPoint {
    /// A box with no statistics (null row or no finite samples).
    pub fn missing(sample_slots: usize) -> Self {
        Self {
            min: f64::NAN,
            q1: f64::NAN,
            median: f64::NAN,
            q3: f64::NAN,
            max: f64::NAN,
            mean: f64::NAN,
            whisker_min: f64::NAN,
            whisker_max: f64::NAN,
            outliers: Vec::new(),
            sample_slots,
        }
    }

    /// Whether every statistic the box draws is finite.
    pub fn is_drawable(&self) -> bool {
        [
            self.min,
            self.q1,
            self.median,
            self.q3,
            self.max,
            self.whisker_min,
            self.whisker_max,
        ]
        .iter()
        .all(|value| value.is_finite())
    }
}

/// ワードクラウドの 1 単語エントリ。
#[derive(Clone, Debug, PartialEq)]
pub struct WordEntry {
    /// 表示テキスト。
    pub text: String,
    /// フォントサイズ (px)。入力 data[] の値をそのまま使う。
    pub size: f64,
    /// 塗り色。None のときは `Theme::text_color`。
    pub color: Option<Color>,
}

/// How chartjs-chart-wordcloud arranges the words.
#[derive(Clone, Debug, PartialEq)]
pub struct WordCloudLayout {
    /// 最小回転角度 (度)。
    pub min_rotation: f64,
    /// 最大回転角度 (度)。
    pub max_rotation: f64,
    /// 離散回転ステップ数。1 以下なら回転しない。
    pub rotation_steps: u32,
    /// 各単語の周囲パディング (px)。
    pub padding: f64,
    /// 乱数の種 (`randomRotationSeed`)。
    pub seed: f64,
    /// 単語全体を描画領域いっぱいに拡大・縮小する。
    pub fit: bool,
    /// 入りきらない単語があるとき領域を広げてやり直す回数 (`autoGrow.maxTries`)。
    pub max_tries: u32,
    /// やり直すたびに領域へ掛ける倍率 (`autoGrow.scalingFactor`)。
    pub scaling_factor: f64,
}

impl Default for WordCloudLayout {
    fn default() -> Self {
        Self {
            min_rotation: -90.0,
            max_rotation: 0.0,
            rotation_steps: 2,
            padding: 1.0,
            seed: 0.0,
            fit: false,
            max_tries: 3,
            scaling_factor: 1.2,
        }
    }
}

/// One rectangle of a Chart.js matrix chart.
#[derive(Clone, Debug, PartialEq)]
pub struct MatrixCell {
    /// Place of the datum in its dataset. Data without a position have no cell.
    pub index: usize,
    pub width: f64,
    pub height: f64,
    /// Share of the width left of the datum's position, and of the height above it: 0.5
    /// centers the rectangle on it.
    pub anchor: [f64; 2],
    /// Border widths, inside the rectangle: top, right, bottom, left.
    pub border: [f64; 4],
    /// Corner radii: top left, top right, bottom right, bottom left.
    pub radius: [f64; 4],
    pub fill: Color,
    /// Border color; `None` without a border.
    pub stroke: Option<Color>,
}

/// The look of a chartjs-chart-treemap dataset (`TreemapElement` options).
#[derive(Clone, Debug, PartialEq)]
pub struct TreemapStyle {
    /// `backgroundColor` of every rectangle.
    pub background: Color,
    /// `borderColor`.
    pub border: Color,
    /// `borderWidth` (default 0).
    pub border_width: f64,
    /// `spacing` between rectangles (default 0.5).
    pub spacing: f64,
    /// The dataset's own `spacing` (0 when unset), which the plugin's layout reads to inset
    /// the children of a group: the 0.5 default reaches only the drawn rectangles.
    pub layout_spacing: f64,
    /// Group captions (`captions`, shown by default).
    pub captions: TreemapText,
    /// Leaf labels (`labels`, hidden by default).
    pub labels: TreemapText,
    /// Where the chart's viewport sits on the canvas. The plugin's scales round pixels to
    /// whole canvas pixels (`alignToPixels`), so the layout needs the canvas position.
    pub canvas_offset: (f64, f64),
}

/// `captions` / `labels` options of a treemap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreemapText {
    pub display: bool,
    pub color: Color,
}

/// treemap の階層ノード。リーフは children 空・value はリーフ値。
/// グループは value=子の合算・children=サブノード。任意の深さにネストできる。
#[derive(Clone, Debug, PartialEq)]
pub struct TreeNode {
    pub label: String,
    pub value: f64,
    pub children: Vec<TreeNode>,
}

/// sankey のリンク(フロー)。ノード間のフロー量を表す。from/to はノードID(文字列)。
/// per-link 色上書き: chartjs-chart-sankey の data 要素 `color`/`colorFrom`/`colorTo` に対応。
/// None なら dataset レベル(`ChartKind::Sankey.color_from` / `color_to`)にフォールバック。
/// - `color_from`: from 側 stop 上書き
/// - `color_to`: to 側 stop 上書き
/// - `color` は parse 時に解決(color_from/color_to が個別未指定なら両方に流し込む)ため IR には持たない。
#[derive(Clone, Debug, PartialEq)]
pub struct SankeyLink {
    pub from: String,
    pub to: String,
    pub flow: f64,
    pub color_from: Option<Color>,
    pub color_to: Option<Color>,
}

/// 系列ごとの描画種別。混合チャート(bar+line)で dataset 別 type を表す。
/// 単一種別チャートでは全系列が同じ値になる(描画に影響しない既定は Bar)。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeriesType {
    Bar,
    Line,
    /// A Chart.js `scatter` dataset: points (a line only with `showLine`).
    Scatter,
    /// A Chart.js `bubble` dataset: points sized by their `r`.
    Bubble,
}

/// Geometry and optional side colors for a filled line area.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaFill {
    pub target: AreaFillTarget,
    pub above: Option<Color>,
    pub below: Option<Color>,
}

/// Destination for a line area's closed polygon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AreaFillTarget {
    Origin,
    Start,
    End,
    Value(f64),
    /// Index into `ChartSpec.series` after mixed dataset order has been applied.
    Dataset(usize),
    Stack,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum XPositions {
    #[default]
    Category,
    Temporal {
        unix_millis: Vec<i64>,
    },
    /// A quantitative position scale of Vega-Lite lines, areas and trails: the value behind
    /// each category, from left to right: in ascending order, or in descending order if the
    /// axis is reversed.
    Linear {
        values: Vec<f64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum LineInterpolation {
    #[default]
    Linear,
    CatmullRom {
        tension: f64,
    },
    /// d3-shape `curveMonotoneX`.
    Monotone,
    /// Chart.js `cubicInterpolationMode: 'monotone'` (`splineCurveMonotone`, then
    /// `capBezierPoints`).
    ChartjsMonotone,
    /// A Vega `interpolate` curve, drawn with d3-shape's algorithm.
    Vega(VegaCurve),
}

/// The d3-shape curve behind a Vega `interpolate` value, with its tension, beta or alpha
/// already resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaCurve {
    Linear,
    LinearClosed,
    /// `curveStep` (t = 0.5), `curveStepBefore` (t = 0) and `curveStepAfter` (t = 1).
    Step(f64),
    Basis,
    BasisOpen,
    BasisClosed,
    /// `curveBundle.beta(beta)`.
    Bundle(f64),
    /// `curveCardinal.tension(tension)`.
    Cardinal(f64),
    CardinalOpen(f64),
    CardinalClosed(f64),
    /// `curveCatmullRom.alpha(alpha)`.
    CatmullRom(f64),
    MonotoneX,
    MonotoneY,
    Natural,
}

/// Line segment stepping direction, independent from input-schema terminology.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepMode {
    Before,
    After,
    Middle,
}

/// Shape for a dataset's data-point marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatasetPointStyle {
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
    Hidden,
    /// Vega's filled plus-shaped `cross` symbol (arms 0.8 r wide).
    VegaCross,
    /// Vega's equilateral `triangle-up` / `-down` / `-left` / `-right` symbols: side 2 r,
    /// centered on the point.
    VegaTriangleUp,
    VegaTriangleDown,
    VegaTriangleLeft,
    VegaTriangleRight,
    /// A Vega symbol drawn from a path: an SVG path string, or one of Vega's `arrow`, `wedge`
    /// and `triangle`.
    VegaPath(std::sync::Arc<crate::symbol_path::SymbolPath>),
}

/// How a stroke ends (canvas `lineCap`, SVG `stroke-linecap`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// How stroke segments meet (canvas `lineJoin`, SVG `stroke-linejoin`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// The order in which a Vega-Lite path connects its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VegaPathOrder {
    /// As they are listed.
    Listed,
    /// From left to right.
    AlongX,
    /// From top to bottom.
    AlongY,
}

/// Chart.js line/point styling normalized for one dataset.
#[derive(Clone, Debug, PartialEq)]
pub struct DatasetLineStyle {
    pub show_line: bool,
    /// `None` retains the default circle marker; `Hidden` represents `pointStyle: false`.
    pub point_style: Option<DatasetPointStyle>,
    pub border_dash: Vec<f64>,
    pub border_dash_offset: f64,
    /// Chart.js dataset semantics: hidden points (`pointRadius: 0`) keep their geometry and
    /// undashed lines take the Chart.js fast drawing path. Other frontends that only borrow
    /// the dash leave this off and keep their visible-marker geometry.
    pub chartjs: bool,
    /// Width of the connecting line where it differs from the point outline
    /// (Chart.js: `elements.line.borderWidth` 3 vs `elements.point.borderWidth` 1).
    /// `None` draws the line with the series' `stroke_width`.
    pub line_width: Option<f64>,
    /// Categories a Chart.js dataset with object data, or a Vega-Lite series, has no datum
    /// for: its line passes over them instead of breaking there. A Vega-Lite stacked area has
    /// the value 0 there and draws no point. Empty when every category has a datum.
    pub absent_categories: Vec<bool>,
    /// Category of each entry of [`Series::values`] for a Vega-Lite path, or a Chart.js line's
    /// object data, that visits a category more than once or, with `ordered`, not in
    /// ascending order: `values`, `trail_widths` and
    /// `absent_categories` then hold one entry per vertex. Empty when `values` holds one entry per category.
    pub row_categories: Vec<usize>,
    /// `encoding.order` decides on the order of `row_categories`, not the category domain.
    pub ordered: bool,
    /// The path that each entry of `row_categories` belongs to, for a series of several paths
    /// (Vega-Lite `encoding.detail`): one after the other, and not connected. Empty for a
    /// single path. With `vega_path`, it holds one entry per [`Series::points`].
    pub path_groups: Vec<usize>,
    /// Connects the points of a Vega-Lite point chart, a line on scales of any kind.
    pub vega_path: Option<VegaPathOrder>,
    /// Chart.js point element colors and outline widths (`pointBackgroundColor`, ...).
    pub points: PointMarkerOptions,
    /// Chart.js `borderCapStyle` of the dataset line.
    pub cap: LineCap,
    /// Chart.js `borderJoinStyle` of the dataset line.
    pub join: LineJoin,
    /// Chart.js dataset `clip`, resolved with its default. `None` keeps out-of-range values
    /// clamped to the axis edge (other frontends, and chart types that do not clip yet).
    pub clip: Option<DatasetClip>,
    /// Values of a Chart.js line dataset outside a category `min`/`max` window, which
    /// shape the line where it leaves the chart area. `None` without a window.
    pub window_context: Option<Box<CategoryWindowContext>>,
    /// What fills the shape a Vega-Lite line encloses, whose ends meet.
    pub fill: Option<Color>,
    /// Pixels a Vega-Lite line, not its points, is moved to the right and down.
    pub offset: (f64, f64),
    /// What fills a Vega-Lite area, trail or bar in place of the color of the series, whose
    /// alpha fades it.
    pub gradient: Option<Arc<VegaGradient>>,
}

/// A linear gradient of a Vega-Lite mark. Each shape spans it from `(0, 0)`, the top left
/// corner of its bounding box, to `(1, 1)`.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaGradient {
    pub from: (f64, f64),
    pub to: (f64, f64),
    /// Offsets from 0 to 1 and their colors. At least one.
    pub stops: Vec<(f64, Color)>,
}

/// Values a category `min`/`max` window cut off a Chart.js line dataset, in category order.
/// Chart.js draws the line from the last point before `min` and shapes curves with the
/// neighbors past both ends (`_getStartAndCountOfVisiblePoints`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CategoryWindowContext {
    /// Values of the categories before the window.
    pub before: Vec<f64>,
    /// Values of the labelled categories after the window.
    pub after: Vec<f64>,
    /// Which of `before` have no datum at all (object data missing that category): Chart.js
    /// has no point there, so the line runs past it. Empty when every category has one.
    pub before_absent: Vec<bool>,
    /// Which of `after` have no datum at all, like `before_absent`.
    pub after_absent: Vec<bool>,
}

impl DatasetLineStyle {
    /// Points without a line, for a Vega-Lite mark whose points differ from each other.
    #[cfg_attr(not(feature = "vegalite"), allow(dead_code))]
    pub(crate) fn markers_only() -> Self {
        Self {
            show_line: false,
            point_style: None,
            border_dash: Vec::new(),
            border_dash_offset: 0.0,
            chartjs: false,
            line_width: None,
            absent_categories: Vec::new(),
            row_categories: Vec::new(),
            ordered: false,
            path_groups: Vec::new(),
            vega_path: None,
            points: PointMarkerOptions::default(),
            cap: LineCap::default(),
            join: LineJoin::default(),
            clip: None,
            window_context: None,
            fill: None,
            offset: (0.0, 0.0),
            gradient: None,
        }
    }
}

/// How far a Chart.js dataset may draw past each side of the chart area (`options.clip`).
/// With a clip, values outside the axis range are drawn at their own position and cut at the
/// clip rectangle instead of being clamped to the axis edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DatasetClip {
    pub left: ClipSide,
    pub top: ClipSide,
    pub right: ClipSide,
    pub bottom: ClipSide,
    /// The spec set `clip` itself. A default clip only shows when some geometry crosses it.
    pub explicit: bool,
}

/// One side of a [`DatasetClip`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ClipSide {
    /// Chart.js `getMaxOverflow()` of the dataset: half the widest of the line and its first
    /// and last points (the default on a scale side without a user `min`/`max`).
    #[default]
    Overflow,
    /// This many pixels past the chart area (negative values cut inside it).
    Pixels(f64),
    /// Not clipped (`false`): the dataset runs to the canvas edge.
    Off,
}

/// Chart.js point element options resolved for one dataset. Each list is indexed by data
/// index and repeats like a Chart.js indexable option (`list[index % len]`). An empty list
/// falls back to the series: `fill`/`stroke` for the colors, `stroke_width` for the width,
/// `Series::point_radius` for the radius and `DatasetLineStyle::point_style` for the shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointMarkerOptions {
    pub fill: Vec<Color>,
    pub stroke: Vec<Color>,
    pub border_width: Vec<f64>,
    /// Indexed Chart.js `pointRadius` (an array; a single radius stays in `point_radius`).
    pub radius: Vec<f64>,
    /// Indexed Chart.js `pointStyle` (an array; a single style stays in `point_style`).
    pub style: Vec<DatasetPointStyle>,
    /// Indexed Chart.js `pointRotation` in degrees (one entry for a single rotation).
    pub rotation: Vec<f64>,
}

impl PointMarkerOptions {
    /// Whether any list gives different values to different points.
    pub fn varies(&self) -> bool {
        self.fill.len() > 1
            || self.stroke.len() > 1
            || self.border_width.len() > 1
            || self.radius.len() > 1
            || self.style.len() > 1
            || self.rotation.len() > 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum SizeMode {
    #[default]
    Canvas,
    PlotArea,
    /// Vega-Lite view sizing: `width` / `height` are the size of the view (the plot area),
    /// and the canvas grows by the axes, legends and titles around it. Layout resolves it
    /// to a `Canvas` spec before drawing (`layout::resolve_vega_view`).
    VegaView,
}

/// Horizontal alignment for Chart.js title and subtitle text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartJsTitleAlign {
    Start,
    Center,
    End,
}

/// Canvas side used by a Chart.js title or subtitle box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartJsTitlePosition {
    Top,
    Left,
    Bottom,
    Right,
}

/// Resolved top and bottom padding for one Chart.js title box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartJsTitlePadding {
    pub top: f64,
    pub bottom: f64,
}

/// Chart.js title or subtitle options after frontend defaults and theme are applied.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartJsTitle {
    pub display: bool,
    pub text: Vec<String>,
    pub align: ChartJsTitleAlign,
    pub position: ChartJsTitlePosition,
    pub color: Color,
    pub font_size: f64,
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
    pub line_height: f64,
    pub padding: ChartJsTitlePadding,
    pub full_size: bool,
    /// Whether the title of a Vega-Lite view is aligned to the view alone (`frame: "group"`)
    /// or to everything drawn around it.
    pub along_view: bool,
}

/// Where a Chart.js `barThickness: "flex"` bar group sits around its datum
/// (`computeFlexCategoryTraits`), measured in categories along the pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlexSpan {
    /// The group starts `start` categories from the datum (negative: towards smaller
    /// pixels) and is `size` categories wide, before `categoryPercentage`.
    Between { start: f64, size: f64 },
    /// The only datum of its dataset: Chart.js takes the index scale's length as the
    /// distance to both neighbours, here one category per label (`offset: true`).
    Whole,
}

/// Optional Chart.js per-dataset bar geometry overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BarGeometryOptions {
    pub category_percentage: Option<f64>,
    pub bar_percentage: Option<f64>,
    pub bar_thickness: Option<BarThickness>,
    pub max_bar_thickness: Option<f64>,
    pub min_bar_length: Option<f64>,
    pub border_radius: Option<BarBorderRadius>,
    /// Chart.js `base`: the value non-floating bars start from instead of the stack start.
    pub base: Option<f64>,
    /// Chart.js `borderSkipped`: which edges stay square (and draw no border).
    pub border_skipped: Option<BarBorderSkipped>,
    /// Whether this is the first declared dataset (Chart.js dataset index 0), which
    /// `borderSkipped: "middle"` takes for a missing stack end (`stack._top || 0`).
    pub declared_first: bool,
    /// Chart.js `grouped: false`: the bar takes the whole category instead of a slot, and
    /// leaves the other bars' slots alone.
    pub ungrouped: bool,
    /// Chart.js `skipNull`: per category, slots skip datasets without a value there.
    pub skip_null: bool,
    /// Chart.js `borderWidth` of the bars (default 0), drawn inside each bar on the edges
    /// `borderSkipped` leaves.
    pub border_width: f64,
    /// Chart.js `inflateAmount` resolved: `"auto"` is 0.33 px when the bar fills its whole
    /// slot ratio (`barThickness` set, pixels or `"flex"`, or
    /// `categoryPercentage * barPercentage == 1`).
    pub inflate_amount: f64,
    /// The `"flex"` group of one category, `(start, size)` in categories
    /// ([`Series::bar_geometry_at`]); `None` centres a one-category group.
    pub flex_span: Option<(f64, f64)>,
    /// Vega-Lite's own shape of the bar. It replaces every option above but the ones that
    /// place the band.
    pub vega: Option<VegaBarLook>,
}

/// A thickness that a Vega-Lite mark gives its bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaBarSize {
    Pixels(f64),
    /// A share of the band (`{"band": 0.7}`).
    Band(f64),
}

/// How a Vega-Lite `bar`, ranged `rect` or `rule` departs from the plain mark.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaBarLook {
    /// The thickness across the bar.
    pub thickness: Option<VegaBarSize>,
    /// Pixels added to `x`, `y`, `x2` and `y2`, the ends the marks run between. The bars of
    /// a bar chart take the first two along the values.
    pub offset: [f64; 4],
    /// Pixels that a bar chart moves its bars along the categories.
    pub across: f64,
    /// Corner radii: top left, top right, bottom right, bottom left.
    pub radii: [f64; 4],
    /// The radius of the corners at the end that shows the value.
    pub end_radius: Option<f64>,
    /// The width of the outline, which is centered on the edge. Series and segments hold
    /// its color.
    pub stroke_width: Option<f64>,
    /// The color of the outline around a whole rounded stack, which `opacity` leaves alone.
    pub outline: Option<Color>,
    /// The bars of one position are one stack, which is moved and rounded as a whole.
    pub stacked: bool,
    /// Whether a bar between ends of its own shows values from zero, and along y. `None`
    /// where both of its ends are values. A bar chart tells it by its bars.
    pub upright: Option<bool>,
}

impl VegaBarLook {
    pub fn is_rounded(&self) -> bool {
        self.radii.iter().any(|radius| *radius > 0.0)
            || self.end_radius.is_some_and(|radius| radius > 0.0)
    }

    /// Whether its bars are the parts of rounded stacks.
    pub fn rounds_stacks(&self) -> bool {
        self.stacked && self.is_rounded()
    }
}

/// A chartjs-chart-financial dataset (`candlestick` / `ohlc`), drawn over the floating
/// `[low, high]` bars that place it: per category the open and close values, NaN where the
/// dataset has no datum.
#[derive(Clone, Debug, PartialEq)]
pub struct FinancialSeries {
    pub kind: FinancialKind,
    pub open: Vec<f64>,
    pub close: Vec<f64>,
    /// Per category, whether the datum lies outside the x scale's user `[min, max)`: the
    /// plugin leaves those out of the value range (they are still drawn, clipped).
    pub outside_x_bounds: Vec<bool>,
    /// Whether the dataset has fewer than two data: the plugin's `getMinMax` then gives
    /// both scales the range `0..1` in place of its data.
    pub placeholder_range: bool,
    /// `borderColors`: the wick and body outline (candlestick) or the whole mark (OHLC).
    pub border: FinancialColors,
    /// `backgroundColors`: the candlestick body. The plugin always fills an unchanged body
    /// with its default color.
    pub fill: FinancialColors,
    /// Candlestick `borderWidth`. An OHLC mark is always 2 px wide.
    pub border_width: f64,
}

/// Which chartjs-chart-financial element draws a [`FinancialSeries`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinancialKind {
    Candlestick,
    Ohlc,
}

/// A financial element's colors by direction. `up` is used where the close sits above the
/// open on screen (the plugin compares pixels, so a reversed scale swaps them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinancialColors {
    pub up: Color,
    pub down: Color,
    pub unchanged: Color,
}

/// Chart.js `borderSkipped`: the bar edge that is left square. `start` and `end` name the
/// base and head of the bar; `bottom`/`top` (vertical) and `left`/`right` (horizontal)
/// swap with them when the bar grows the other way, as in Chart.js `parseEdge`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarBorderSkipped {
    /// `false`: no edge is skipped.
    None,
    /// `true`: every edge is skipped.
    All,
    Start,
    End,
    /// Skips the edges that touch other bars of the stack.
    Middle,
    Bottom,
    Left,
    Top,
    Right,
}

/// Chart.js per-dataset bar corner radius in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarBorderRadius {
    Uniform(f64),
    Corners {
        top_left: Option<f64>,
        top_right: Option<f64>,
        bottom_left: Option<f64>,
        bottom_right: Option<f64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarThickness {
    Pixels(f64),
    Flex,
}

/// Chart.js pie/doughnut inner-radius setting. Pixel values are absolute;
/// percentage values are relative to the chart's outer radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PieCutout {
    Pixels(f64),
    Percent(f64),
}

impl PieCutout {
    /// Resolve the inner radius and clamp it to a finite range within the outer radius.
    pub fn inner_radius(self, outer_radius: f64) -> f64 {
        let outer_radius = if outer_radius.is_finite() {
            outer_radius.max(0.0)
        } else {
            0.0
        };
        let requested = match self {
            Self::Pixels(pixels) => pixels,
            Self::Percent(percent) => outer_radius * (percent / 100.0),
        };
        if requested.is_finite() {
            requested.clamp(0.0, outer_radius)
        } else if requested.is_sign_positive() {
            outer_radius
        } else {
            0.0
        }
    }

    pub fn is_doughnut(self) -> bool {
        match self {
            Self::Pixels(value) | Self::Percent(value) => value > 0.0,
        }
    }
}

/// Vega-Lite `arc` mark geometry in pixels and radians.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaArcGeometry {
    /// `mark.innerRadius` (or `radius2`).
    pub inner_radius: f64,
    /// `mark.outerRadius` (or `radius`); `None` is Vega-Lite's `min(width, height) / 2`.
    pub outer_radius: Option<f64>,
    /// `mark.padAngle`: the angular gap d3-shape keeps between adjacent slices.
    pub pad_angle: f64,
    /// `mark.cornerRadius`.
    pub corner_radius: f64,
    /// Resolved slices, one per record (`None` draws nothing).
    pub slices: Vec<Option<VegaArcSlice>>,
    /// Pixel range of the `radius` scale.
    pub radius_range: VegaRadiusRange,
    /// Text marks layered on the arcs (`layer` of `arc` and `text`).
    pub labels: Vec<VegaArcLabel>,
    /// Slice indices in the order Vega paints them (data order), which decides what
    /// overlapping unstacked arcs hide; empty paints in slice order.
    pub paint_order: Vec<usize>,
    /// The category of each slice, whose color it takes; without them each slice is the
    /// category of its own index.
    pub slice_categories: Vec<usize>,
    /// How the slices are painted; `None` fills them with the colors of their categories.
    pub look: Option<VegaArcLook>,
}

impl VegaArcGeometry {
    /// The category of the slice at `index`.
    pub fn category_of(&self, index: usize) -> usize {
        self.slice_categories.get(index).copied().unwrap_or(index)
    }
}

/// The paint of Vega-Lite arcs beside the colors of their categories.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VegaArcLook {
    /// Whether the slices are filled.
    pub is_filled: bool,
    /// The fill of every slice instead of the colors of the categories.
    pub fill: Option<Color>,
    pub fill_opacity: f64,
    /// The width of the outline, 0 for none.
    pub stroke_width: f64,
    /// The outline of every slice instead of the colors of the categories.
    pub stroke: Option<Color>,
    pub stroke_opacity: f64,
}

/// A text mark placed in the arc's polar frame, as Vega places text with `theta` and
/// `radius`: `radius` pixels from the centre along `angle` (radians clockwise from
/// 12 o'clock), then shifted by `dx` / `dy`.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaArcLabel {
    pub text: String,
    pub angle: f64,
    pub radius: VegaLabelRadius,
    /// `radiusOffset`, added to the radius.
    pub radius_offset: f64,
    pub dx: f64,
    pub dy: f64,
    pub fill: Color,
    pub size: f64,
    pub align: VegaTextAlign,
    pub baseline: TextBaseline,
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
    /// The text layer comes before the arc layer, so the slices paint over it.
    pub below_arcs: bool,
}

/// Radius of an arc label: pixels, or a position in the `radius` scale range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaLabelRadius {
    Pixels(f64),
    Scaled(f64),
}

/// One Vega-Lite arc: d3-shape angles (radians clockwise from 12 o'clock) and radii as
/// positions in the `radius` scale range (0 = range start, 1 = range end). A `None` radius
/// takes the mark's own (or default) radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VegaArcSlice {
    pub start_angle: f64,
    pub end_angle: f64,
    /// The middle of the slice's values, which only a linear scale puts in the middle of
    /// its angles.
    pub middle_angle: f64,
    /// Where the value of the slice itself is on the scale, whatever is stacked below it.
    pub value_angle: f64,
    pub inner: Option<f64>,
    pub outer: Option<f64>,
}

/// `radius` scale range in pixels. `max: None` is Vega-Lite's `min(width, height) / 2`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaRadiusRange {
    pub min: f64,
    pub max: Option<f64>,
}

/// Per-dataset Chart.js arc spacing, displacement, and corner radii.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PieGeometryOptions {
    pub spacing: f64,
    /// Scalar values are stored as a one-item vector; empty means the default zero offset.
    pub offsets: Vec<f64>,
    /// Scalar values are stored as a one-item vector; empty means square corners.
    pub border_radii: Vec<ArcBorderRadius>,
}

impl PieGeometryOptions {
    pub fn offset_at(&self, index: usize) -> f64 {
        if self.offsets.is_empty() {
            0.0
        } else {
            self.offsets[index % self.offsets.len()]
        }
    }

    pub fn border_radius_at(&self, index: usize) -> ArcBorderRadius {
        if self.border_radii.is_empty() {
            ArcBorderRadius::Uniform(0.0)
        } else {
            self.border_radii[index % self.border_radii.len()]
        }
    }
}

/// Resolved Chart.js arc corner radii in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArcBorderRadius {
    Uniform(f64),
    Corners {
        outer_start: f64,
        outer_end: f64,
        inner_start: f64,
        inner_end: f64,
    },
}

/// 色は**データ点ごと**に持てる（pie のスライス別色が標準形のため）。
/// 長さ 1 のときは全点へブロードキャストする。`fill_at`/`stroke_at` で安全に参照する。
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
    /// scatter/bubble の点データ。カテゴリ系チャートでは空。
    pub points: Vec<Point>,
    pub fill: Vec<Color>,   // len==1 でブロードキャスト、または点ごと
    pub stroke: Vec<Color>, // 同上
    pub stroke_width: f64,
    /// Chart.js legend box outline of this dataset (legend item `strokeStyle` / `lineWidth`).
    /// `None` outside Chart.js, or when the outline is 0 px wide.
    pub legend_stroke: Option<LegendBoxStroke>,
    pub area: bool, // line のとき塗りつぶすか
    /// Chart.js-specific target and colors. `None` preserves other frontends' legacy area rules.
    pub area_fill: Option<AreaFill>,
    pub interpolation: LineInterpolation,
    /// Whether a line connects across missing data points.
    pub span_gaps: bool,
    /// Optional stepped-line mode. Layout applies it in preference to interpolation.
    pub step_mode: Option<StepMode>,
    /// Chart.js-only line, dash, and point style controls for this dataset.
    pub line_style: Option<Box<DatasetLineStyle>>,
    /// 描画種別。混合チャートでのみ意味を持つ(単一種別では未使用)。
    pub series_type: SeriesType,
    /// Optional stack group id. Chart.js datasets normalize omitted ids to their type default;
    /// other frontends leave this unset to retain their historical single-stack behavior.
    pub stack: Option<String>,
    /// Chart.js bar geometry controls, when supplied by that frontend.
    pub bar_geometry: Option<BarGeometryOptions>,
    /// scatter のマーカー半径(chart.js pointRadius)。None なら既定値。
    /// bubble では point.r を優先し、欠落時のフォールバックに使う。
    pub point_radius: Option<f64>,
    /// Color of a Vega-Lite line or area `point` overlay. That overlay is its own layer: it
    /// shares the encoding but not the mark's color or opacity. `None` follows the series.
    pub point_fill: Option<Color>,
    /// Vega-Lite trail の点ごとの幅(px)。Trail 以外では None。
    pub trail_widths: Option<Box<Vec<f64>>>,
    /// violin のカテゴリごとの生サンプル。violin 種別のみ使用、他は空。None は入力 null。
    pub violin_samples: Vec<Vec<Option<f64>>>,
    /// boxplot の各箱の統計(サンプル配列から計算)。boxplot 種別のみ使用、他は空。
    pub box_points: Vec<BoxPoint>,
    /// treemap の階層データ (トップレベルノードの forest)。treemap 種別のみ使用、他は空。
    pub tree: Vec<TreeNode>,
    /// sankey のリンク(フロー)配列。sankey 種別のみ使用、他は空。
    pub links: Vec<SankeyLink>,
    /// The value axis this series is drawn against: 0 is the chart's value axis
    /// (`ChartSpec::y_axis`, or `ChartSpec::x_axis` for a horizontal bar chart), `k > 0` is
    /// `ChartSpec::value_axes.extra[k - 1]` (Chart.js `yAxisID`, or `xAxisID` for a
    /// horizontal bar chart).
    pub value_axis: usize,
    /// The bar slot group of this series' index scale (Chart.js `_getAxis`): the position of
    /// its `xAxisID` among the index scale ids the datasets name, in dataset order. 0 when
    /// every dataset uses one index scale.
    pub index_scale: usize,
    /// Data index of the first value. Chart.js keeps a point's color at its data index
    /// when an index scale's `min` drops the values before it; [`Series::point_fill_at`]
    /// and [`Series::point_stroke_at`] add this to the value index. Dataset-level colors
    /// (`fill_at(0)`: lines, areas, legend swatches) are unaffected.
    pub color_index_offset: usize,
    /// Chart.js values this dataset holds past the labels it saw when it was parsed. Such a
    /// value parses with no category (`x: null`): it is not drawn, but it still counts in
    /// the value scale's range. Filled only where `values` hides them as NaN (charts whose
    /// scatter / bubble datasets append labels); elsewhere they are `values` past the
    /// categories. Read them through [`Series::values_past_labels`].
    pub past_label_values: Vec<f64>,
    /// Per category, where a Chart.js `barThickness: "flex"` bar group sits around the
    /// datum drawn there, from its neighbours in data order. `None` (or a `None` entry):
    /// halfway to the neighbouring categories, as for data on every category.
    pub flex_spans: Option<Box<Vec<Option<FlexSpan>>>>,
    /// Chart.js arc `borderWidth` per data index, when the dataset gives an array; a
    /// scalar width stays in `stroke_width`. Read it through [`Series::arc_border_width_at`].
    pub arc_border_widths: Option<Box<Vec<f64>>>,
    /// chartjs-plugin-datalabels options resolved for this dataset; `None` draws no labels.
    /// Boxed so the rarely used options do not enlarge every series.
    pub data_label: Option<Box<DataLabelStyle>>,
    /// Chart.js floating bars (`[start, end]` data): per category, the bar's start value
    /// (`_custom.barStart`; `values` holds `barEnd`), NaN where the datum is not a range.
    /// `None` when the dataset has no floating bar.
    pub bar_starts: Option<Box<Vec<f64>>>,
    /// Candlestick / OHLC marks drawn in place of this dataset's floating bars.
    pub financial: Option<Box<FinancialSeries>>,
}

/// Where a data label sits on its element (chartjs-plugin-datalabels `anchor`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DataLabelAnchor {
    Start,
    #[default]
    Center,
    End,
}

/// Which way a data label moves from its anchor (chartjs-plugin-datalabels `align`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DataLabelAlign {
    #[default]
    Center,
    Start,
    End,
    Top,
    Bottom,
    Left,
    Right,
    /// Clockwise angle in degrees.
    Degrees(f64),
}

/// Horizontal alignment of the lines inside a label (chartjs-plugin-datalabels `textAlign`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DataLabelTextAlign {
    #[default]
    Start,
    Center,
    End,
}

/// One dataset's resolved chartjs-plugin-datalabels options. The defaults are the plugin's.
#[derive(Clone, Debug, PartialEq)]
pub struct DataLabelStyle {
    /// The dataset's index in the input, which orders overlapping labels even where the
    /// series were reordered (dataset `order`).
    pub dataset_index: usize,
    pub anchor: DataLabelAnchor,
    pub align: DataLabelAlign,
    /// Distance in pixels from the anchor, along the align direction.
    pub offset: f64,
    /// Keeps the anchor inside the chart area.
    pub clamp: bool,
    /// Clips the label to the chart area.
    pub clip: bool,
    /// Clockwise rotation in degrees.
    pub rotation: f64,
    /// Text color; `None` draws no text (a frame may still be drawn).
    pub color: Option<Color>,
    pub font_size: f64,
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
    /// Line height in pixels.
    pub line_height: f64,
    pub background_color: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: f64,
    pub border_radius: f64,
    /// Padding inside the frame: top, right, bottom, left.
    pub padding: [f64; 4],
    pub opacity: f64,
    pub text_align: DataLabelTextAlign,
    /// `display: 'auto'`: the label hides where it overlaps a label drawn above it.
    pub display_auto: bool,
    /// Text outline color (`textStrokeColor`, the text color by default); `None` draws no
    /// outline.
    pub text_stroke_color: Option<Color>,
    /// Text outline width in pixels (`textStrokeWidth`); 0 draws no outline.
    pub text_stroke_width: f64,
    /// Text shadow color (`textShadowColor`, the text color by default); `None` casts none.
    pub text_shadow_color: Option<Color>,
    /// Text shadow blur in pixels (`textShadowBlur`, canvas `shadowBlur`); 0 casts none.
    pub text_shadow_blur: f64,
    /// Label text per value, as the plugin's default formatter writes the raw datum; `None`
    /// (a null datum) draws no label.
    pub texts: Vec<Option<String>>,
    /// The plugin's draw order key of each value where it is not the value index (a
    /// chartjs-chart-financial datum's index in its own dataset, while `texts` go by time
    /// slot). Empty: the value index. Only financial charts set it, whose time index axis
    /// never takes a category window, so it is not windowed with `texts`.
    pub draw_order: Vec<usize>,
    /// Further labels of each value (the plugin's named `labels`, from the second in key
    /// order), each drawn above the ones before it. They read this style's `texts`; their
    /// own `texts` and `extra` stay empty.
    pub extra: Vec<DataLabelStyle>,
}

impl DataLabelStyle {
    /// The plugin's default options (Chart.js's default `#666` text at 12px) for `texts`.
    pub fn with_texts(texts: Vec<Option<String>>) -> Self {
        Self {
            dataset_index: 0,
            anchor: DataLabelAnchor::default(),
            align: DataLabelAlign::default(),
            offset: 4.0,
            clamp: false,
            clip: false,
            rotation: 0.0,
            color: Some(Color {
                r: 0x66,
                g: 0x66,
                b: 0x66,
                a: 1.0,
            }),
            font_size: 12.0,
            font_family: None,
            font_weight: None,
            font_style: None,
            line_height: 14.4,
            background_color: None,
            border_color: None,
            border_width: 0.0,
            border_radius: 0.0,
            padding: [4.0; 4],
            opacity: 1.0,
            text_align: DataLabelTextAlign::default(),
            display_auto: false,
            text_stroke_color: Some(Color {
                r: 0x66,
                g: 0x66,
                b: 0x66,
                a: 1.0,
            }),
            text_stroke_width: 0.0,
            text_shadow_color: Some(Color {
                r: 0x66,
                g: 0x66,
                b: 0x66,
                a: 1.0,
            }),
            text_shadow_blur: 0.0,
            texts,
            draw_order: Vec::new(),
            extra: Vec::new(),
        }
    }
}

impl Series {
    /// See [`DatasetLineStyle::row_categories`]; `None` when each category has one value.
    pub fn row_categories(&self) -> Option<&[usize]> {
        self.line_style
            .as_deref()
            .map(|style| style.row_categories.as_slice())
            .filter(|rows| !rows.is_empty())
    }

    /// The category that the value at `index` belongs to.
    pub fn category_of(&self, index: usize) -> usize {
        self.row_categories()
            .map_or(index, |rows| rows.get(index).copied().unwrap_or(usize::MAX))
    }

    /// How many values the series should have on an axis of `category_count` categories.
    pub fn expected_values(&self, category_count: usize) -> usize {
        self.row_categories().map_or(category_count, <[usize]>::len)
    }

    /// [`Series::bar_geometry`] for the bars of `category`, on an index axis of
    /// `categories` categories, with its `"flex"` group ([`Series::flex_spans`]).
    pub fn bar_geometry_at(
        &self,
        category: usize,
        categories: usize,
    ) -> Option<BarGeometryOptions> {
        let mut geometry = self.bar_geometry?;
        if geometry.ungrouped {
            // Chart.js `grouped: false` never asks for the flex traits.
            return Some(geometry);
        }
        geometry.flex_span = self
            .flex_spans
            .as_ref()
            .and_then(|spans| spans.get(category).copied().flatten())
            .map(|span| match span {
                FlexSpan::Between { start, size } => (start, size),
                FlexSpan::Whole => {
                    let length = categories.max(1) as f64;
                    (-length / 2.0, length)
                }
            });
        Some(geometry)
    }

    /// The values with no category, in data order: [`Series::past_label_values`] when the
    /// frontend kept them apart, else `values` past the `categories`.
    pub fn values_past_labels(&self, categories: usize) -> &[f64] {
        if self.past_label_values.is_empty() {
            self.values.get(categories..).unwrap_or(&[])
        } else {
            &self.past_label_values
        }
    }

    /// The values of one category, in drawing order.
    pub fn values_in(&self, category: usize) -> &[f64] {
        let (start, end) = match self.row_categories() {
            Some(rows) => (
                rows.partition_point(|&row| row < category),
                rows.partition_point(|&row| row <= category),
            ),
            None => (category, category.saturating_add(1)),
        };
        self.values.get(start..end).unwrap_or(&[])
    }

    /// Whether the value at `index` counts towards its value scale's range. A financial
    /// datum outside the x scale's user bounds does not.
    pub fn in_value_domain(&self, index: usize) -> bool {
        self.financial.as_deref().is_none_or(|financial| {
            !financial.placeholder_range
                && !financial
                    .outside_x_bounds
                    .get(index)
                    .copied()
                    .unwrap_or(false)
        })
    }

    /// Whether a financial dataset with fewer than two data widens its value scale to
    /// `0..1` (`FinancialController.getMinMax`).
    pub fn financial_placeholder_range(&self) -> bool {
        self.financial
            .as_deref()
            .is_some_and(|financial| financial.placeholder_range)
    }

    /// The start value of the floating bar at category `index`, if that datum is a range.
    pub fn bar_start(&self, index: usize) -> Option<f64> {
        self.bar_starts
            .as_deref()
            .and_then(|starts| starts.get(index).copied())
            .filter(|start| !start.is_nan())
    }

    /// 点ごとのTrail幅をsliceで返す。Trail以外は空slice。
    pub fn trail_widths_slice(&self) -> &[f64] {
        self.trail_widths.as_deref().map_or(&[], Vec::as_slice)
    }

    /// i 番目のデータ点の塗り色。空なら黒、len==1 ならブロードキャスト。
    pub fn fill_at(&self, i: usize) -> Color {
        color_at(&self.fill, i)
    }
    /// The Chart.js arc `borderWidth` of data `index` (an array cycles, as indexable
    /// options do), 0 when it is not a positive finite width.
    pub fn arc_border_width_at(&self, index: usize) -> f64 {
        let width = match self.arc_border_widths.as_deref() {
            Some(widths) if !widths.is_empty() => widths[index % widths.len()],
            _ => self.stroke_width,
        };
        if width.is_finite() && width > 0.0 {
            width
        } else {
            0.0
        }
    }

    pub fn stroke_at(&self, i: usize) -> Color {
        color_at(&self.stroke, i)
    }
    /// Fill of the value at index `i`, by its data index.
    pub fn point_fill_at(&self, i: usize) -> Color {
        color_at(&self.fill, i.saturating_add(self.color_index_offset))
    }
    /// Stroke of the value at index `i`, by its data index.
    pub fn point_stroke_at(&self, i: usize) -> Color {
        color_at(&self.stroke, i.saturating_add(self.color_index_offset))
    }
    pub(crate) fn point_markers(&self) -> Option<&PointMarkerOptions> {
        self.line_style.as_deref().map(|style| &style.points)
    }
    /// Fill of the point marker at data index `i`: Chart.js `pointBackgroundColor`, else
    /// the value's fill.
    pub fn marker_fill_at(&self, i: usize) -> Color {
        match self.point_markers() {
            Some(points) if !points.fill.is_empty() => {
                color_at(&points.fill, i.saturating_add(self.color_index_offset))
            }
            _ => self.point_fill_at(i),
        }
    }
    /// Outline of the point marker at data index `i`: Chart.js `pointBorderColor`, else
    /// the value's stroke.
    pub fn marker_stroke_at(&self, i: usize) -> Color {
        match self.point_markers() {
            Some(points) if !points.stroke.is_empty() => {
                color_at(&points.stroke, i.saturating_add(self.color_index_offset))
            }
            _ => self.point_stroke_at(i),
        }
    }
    /// Fill of the first datum's point (Chart.js `getStyle(0)`, which legends use): the
    /// first `pointBackgroundColor`, else the dataset fill. Unlike
    /// [`Series::marker_fill_at`] it ignores `color_index_offset`, so a category window
    /// that drops the first values keeps the legend color.
    pub fn legend_marker_fill(&self) -> Color {
        self.point_markers()
            .and_then(|points| points.fill.first().copied())
            .unwrap_or_else(|| self.fill_at(0))
    }
    /// Shape of the first datum's point (Chart.js legend `getStyle(0).pointStyle`); `None`
    /// is the default circle.
    pub fn legend_marker_style(&self) -> Option<DatasetPointStyle> {
        let style = self.line_style.as_deref()?;
        let first = style.points.style.first();
        first.or(style.point_style.as_ref()).cloned()
    }
    /// Rotation of the first datum's point in degrees (`getStyle(0).rotation`).
    pub fn legend_marker_rotation(&self) -> f64 {
        self.point_markers()
            .and_then(|points| points.rotation.first().copied())
            .unwrap_or(0.0)
    }
    /// Outline of the first datum's point; see [`Series::legend_marker_fill`].
    pub fn legend_marker_stroke(&self) -> Color {
        self.point_markers()
            .and_then(|points| points.stroke.first().copied())
            .unwrap_or_else(|| self.stroke_at(0))
    }
    /// Outline width of the point marker at data index `i`: Chart.js `pointBorderWidth`
    /// (or the dataset `borderWidth`), else the series' `stroke_width`.
    pub fn marker_border_width_at(&self, i: usize) -> f64 {
        match self.point_markers() {
            Some(points) if !points.border_width.is_empty() => {
                let index = i.saturating_add(self.color_index_offset);
                points.border_width[index % points.border_width.len()]
            }
            _ => self.stroke_width,
        }
    }
    /// Radius of the point marker at data index `i`: the indexed Chart.js `pointRadius`,
    /// else the series' `point_radius` (`None` when neither is set).
    pub fn marker_radius_at(&self, i: usize) -> Option<f64> {
        match self.point_markers() {
            Some(points) if !points.radius.is_empty() => {
                let index = i.saturating_add(self.color_index_offset);
                Some(points.radius[index % points.radius.len()])
            }
            _ => self.point_radius,
        }
    }
    /// Shape of the point marker at data index `i`: the indexed Chart.js `pointStyle`,
    /// else the dataset's `point_style`.
    pub fn marker_style_at(&self, i: usize) -> Option<DatasetPointStyle> {
        let style = self.line_style.as_deref()?;
        if style.points.style.is_empty() {
            return style.point_style.clone();
        }
        let index = i.saturating_add(self.color_index_offset);
        Some(style.points.style[index % style.points.style.len()].clone())
    }

    /// Chart.js `pointRotation` of the point marker at data index `i`, in degrees.
    pub fn marker_rotation_at(&self, i: usize) -> f64 {
        match self.point_markers() {
            Some(points) if !points.rotation.is_empty() => {
                let index = i.saturating_add(self.color_index_offset);
                points.rotation[index % points.rotation.len()]
            }
            _ => 0.0,
        }
    }
}

/// 要素番号 i から色を解決する共有ルール(空なら黒、len==1 ならブロードキャスト、
/// それ以外は i % len)。レンダラ(`fill_at`/`stroke_at` 経由)と意味モデル
/// (`model::colors_to_strings`)が同一経路を使い、モデルと描画の差異を防ぐ。
pub fn color_at(colors: &[Color], i: usize) -> Color {
    match colors.len() {
        0 => Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        },
        1 => colors[0],
        _ => colors[i % colors.len()],
    }
}

/// 軸タイトルの配置位置。chart.js の `title.align` に対応。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum AxisTitleAlign {
    Start,
    #[default]
    Center,
    End,
}

/// 軸タイトル。`text` は必須で、色/フォントサイズ/配置は任意。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AxisTitle {
    pub text: String,
    pub color: Option<Color>,
    pub font_size: Option<f64>,
    pub align: AxisTitleAlign,
    /// Title font family, weight and style (Chart.js `title.font.family`, `weight`,
    /// `style`), written as SVG font attributes.
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
    /// Chart.js title box metrics. `None` keeps the Vega-Lite layout (font 1.1 em of the
    /// theme font, fixed bands).
    pub chartjs: Option<ChartJsAxisTitleMetrics>,
}

/// Chart.js scale title box: `lineHeight` (px) and the vertical `padding`. The title takes
/// `line_height + padding_top + padding_bottom` across the axis (`getTitleHeight`) and is
/// drawn centred on its line, `padding_top` from the outer edge of a vertical axis and
/// `padding_bottom` from the outer edge of a bottom axis (`drawTitle`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartJsAxisTitleMetrics {
    pub line_height: f64,
    pub padding_top: f64,
    pub padding_bottom: f64,
    /// Number of lines: the title text holds them joined by `\n` when there are several
    /// (a Chart.js `text` array). A single line is drawn as is, newlines included.
    pub lines: usize,
}

impl ChartJsAxisTitleMetrics {
    /// Thickness of the title box across the axis (`getTitleHeight`: one line height per
    /// line, plus the padding).
    pub fn band(&self) -> f64 {
        self.line_height * self.lines.max(1) as f64 + self.padding_top + self.padding_bottom
    }

    /// How far the last line sits past the first (`(lines - 1) * lineHeight`).
    pub fn extra_lines(&self) -> f64 {
        self.line_height * self.lines.saturating_sub(1) as f64
    }
}

/// 軸のグリッド線設定。chart.js `scales.*.grid` に対応。
///
/// `draw_ticks` defaults to `false` here; the Chart.js front end sets Chart.js's default
/// (`true`). `draw_ticks` also reserves the tick length in the label spacing, as Chart.js
/// does even when `grid.display: false` hides the marks (`tick_marks_hidden`).
#[derive(Clone, Debug, PartialEq)]
pub struct AxisGrid {
    pub display: bool,
    pub color: Option<Color>,
    pub line_width: f64,
    pub draw_ticks: bool,
    /// Chart.js `grid.display: false`: the tick marks are not drawn, but `draw_ticks`
    /// still keeps their length in the label spacing.
    pub tick_marks_hidden: bool,
    pub tick_color: Option<Color>,
    pub tick_width: Option<f64>,
    pub tick_length: f64,
    /// Chart.js `grid.offset`: the grid lines and tick marks of a category scale sit
    /// between the categories (on by default for a bar chart's index scale).
    pub offset: bool,
}

impl AxisGrid {
    /// Whether tick marks are painted outside the plot.
    pub fn draws_tick_marks(&self) -> bool {
        self.draw_ticks && !self.tick_marks_hidden
    }

    pub fn resolved_tick_color(&self, fallback_grid_color: Color) -> Color {
        self.tick_color
            .or(self.color)
            .unwrap_or(fallback_grid_color)
    }

    pub fn resolved_tick_width(&self) -> f64 {
        self.tick_width.unwrap_or(self.line_width)
    }
}

impl Default for AxisGrid {
    fn default() -> Self {
        Self {
            display: true,
            color: None,
            line_width: 1.0,
            // fulgur の後方互換: Chart.js の既定 (true) からの意図的乖離。
            // 既存チャートに tick 短線が突然生えるのを避けるための選択。
            draw_ticks: false,
            tick_marks_hidden: false,
            tick_color: None,
            tick_width: None,
            tick_length: 8.0,
            offset: false,
        }
    }
}

/// 軸のボーダー(基線)設定。chart.js `scales.*.border` に対応。
#[derive(Clone, Debug, PartialEq)]
pub struct AxisBorder {
    pub display: bool,
    pub color: Option<Color>,
    pub width: f64,
    pub dash: Vec<f64>,
}

impl Default for AxisBorder {
    fn default() -> Self {
        Self {
            display: true,
            color: None,
            width: 1.0,
            dash: Vec::new(),
        }
    }
}

/// cartesian 軸のスケール種別。カテゴリ軸(chart種別で暗黙決定)には適用しない。
/// 数値軸(value axis)のみが Linear/Logarithmic/Time/Timeseries を切り替える。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum ScaleKind {
    #[default]
    Linear,
    Logarithmic,
    Time,
    Timeseries,
}

/// UTC temporal scale unit accepted by Chart.js `time` options.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimeUnit {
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

/// Options shared by the Chart.js `time` and `timeseries` scales.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeOptions {
    pub unit: Option<TimeUnit>,
    pub min_unit: Option<TimeUnit>,
    pub parser: Option<String>,
    pub round: Option<TimeUnit>,
    pub display_formats: BTreeMap<TimeUnit, String>,
    /// `isoWeekday`: the day weeks start on (0 Sunday) when ticks or `round` step by
    /// weeks, or `None` for date-fns' default `startOf('week')` (Sunday).
    pub week_start: Option<u8>,
}

/// Chart.js `ticks.source` of a `time` / `timeseries` scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeTickSource {
    /// Ticks every unit step (a `timeseries` scale puts them on the data).
    #[default]
    Auto,
    /// Each unit step snaps to the first data timestamp at or after it.
    Data,
    /// The label timestamps.
    Labels,
}

/// Chart.js `options.scales.{x,y}.ticks` の数値軸設定。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxisTickOptions {
    /// The label timestamps a Chart.js time scale reads on a chart without an index
    /// scale (scatter, bubble), sorted and unique: they widen the scale and are its ticks
    /// with `ticks.source: "labels"` (`getLabelTimestamps`).
    pub time_labels: Vec<i64>,
    /// Chart.js `scales.<id>.display: false`: the whole scale is hidden (it then draws
    /// nothing and is not one of the layout's visible boxes), as opposed to a scale whose
    /// labels, grid, border and title were each turned off.
    pub scale_hidden: bool,
    pub step_size: Option<f64>,
    pub max_ticks_limit: Option<usize>,
    /// The `ticks.maxTicksLimit` the spec sets (no default), which also caps Chart.js
    /// auto-skip.
    pub auto_skip_limit: Option<usize>,
    pub count: Option<usize>,
    pub precision: Option<usize>,
    pub format: Option<AxisTickFormat>,
    /// Keep a hard `min` / `max` off the tick list (Vega-Lite explicit domains, whose
    /// ticks stay on the nice step, and Chart.js `ticks.includeBounds: false`).
    pub omit_bound_ticks: bool,
    /// Chart.js `ticks.major.enabled`: on a time axis, ticks on the start of the next
    /// larger common unit take that unit's display format.
    pub major_enabled: bool,
    /// Chart.js `ticks.major.enabled: false` set explicitly: a logarithmic axis, whose
    /// major ticks are on by default, then auto-skips without favoring powers of ten.
    pub major_disabled: bool,
    /// Chart.js `ticks.source` of a time axis: where its ticks come from.
    pub time_source: TimeTickSource,
    /// Labels of a Vega-Lite point scale (a nominal, ordinal or temporal-as-discrete
    /// position on a point-like mark). When set, the axis places category `i` at value `i`
    /// on the domain `[-0.5, n - 0.5]` (padding 0.5) and labels each position.
    pub point_labels: Vec<String>,
    /// Tick label color (Chart.js `ticks.color`). `None` uses the theme text color.
    pub label_color: Option<Color>,
    /// Tick label font size (Chart.js `ticks.font.size`). `None` uses the theme font size.
    pub label_font_size: Option<f64>,
    /// Tick label font family, weight and style (Chart.js `ticks.font.family`, `weight`,
    /// `style`), written as SVG font attributes. `None` keeps the theme font.
    pub label_font_family: Option<String>,
    pub label_font_weight: Option<String>,
    pub label_font_style: Option<String>,
    /// Hide the tick labels and the room they take (Chart.js `ticks.display: false`).
    pub hide_labels: bool,
    /// Run a continuous value scale backwards: its minimum sits at the top (vertical) or
    /// right (horizontal) end (Chart.js scale `reverse`).
    pub reverse: bool,
    /// Chart.js scale `min` / `max` given at all, whatever its value (a category label
    /// bound has no numeric `AxisSpec::min`). Dataset clipping (`scaleClip`) reads them.
    pub min_set: bool,
    pub max_set: bool,
    /// Extra room added past the data range of a linear scale (Chart.js scale `grace`).
    pub grace: Option<AxisGrace>,
    /// Gap between the tick marks (or the plot edge when none are drawn) and the tick
    /// labels (Chart.js `ticks.padding`, default 3). `None` keeps the built-in label
    /// spacing of the other front ends.
    pub label_padding: Option<f64>,
    /// Chart.js tick label rotation and auto-skip (`ticks.minRotation`, `maxRotation`,
    /// `autoSkip`, `autoSkipPadding`). `None` keeps the built-in label layout of the other
    /// front ends.
    pub label_layout: Option<TickLabelLayout>,
    /// Draw the tick labels inside the plot, next to the axis line (Chart.js
    /// `ticks.mirror`). The axis band then keeps only its tick marks and padding.
    pub mirror: bool,
    /// Where the tick labels sit across their band (Chart.js `ticks.crossAlign`; on an x
    /// axis it moves flat labels only).
    pub cross_align: TickCrossAlign,
    /// Where the tick labels sit along the axis relative to their ticks (Chart.js
    /// `ticks.align`).
    pub align: TickAlign,
    /// Generate the ticks as Vega does for a continuous Vega-Lite position axis. `None`
    /// keeps the Chart.js tick generator.
    pub vega: Option<VegaTicks>,
    /// Draw the axis the way Vega does: a vertical axis of a bar or line chart also gets
    /// its axis line, and category tick marks sit at the band centres.
    pub vega_guides: bool,
    /// Vega-Lite `axis` properties without a field of their own here. `None` leaves all of
    /// them at Vega's defaults.
    pub vega_look: Option<Box<VegaAxisLook>>,
    /// The Vega-Lite `scale` properties that the spec sets, for scales that views share.
    pub vega_scale: Option<Box<VegaScaleSpec>>,
    /// How the bars or areas on this value axis stack, if not from zero.
    pub vega_stack: Option<VegaStack>,
    /// The same for a discrete position scale.
    pub vega_band: Option<Box<VegaBandSpec>>,
    /// The range of the stacks that points and texts stand in, which the scale takes in.
    pub vega_range: Option<(f64, f64)>,
    /// The place of all points and texts, whatever their values on this axis are.
    pub vega_fixed: Option<VegaFixedPosition>,
    /// The parts of a Vega axis that the layout has put aside to draw around the view.
    pub(crate) vega_parts: Option<Box<VegaAxisParts>>,
}

/// The parts of an axis that Vega draws around the view, whatever the mark is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VegaAxisParts {
    pub(crate) title: Option<AxisTitle>,
    pub(crate) grid: AxisGrid,
    pub(crate) border: AxisBorder,
    pub(crate) hide_labels: bool,
}

/// Vega-Lite `axis` properties that only the Vega axis layout reads.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaAxisLook {
    /// The view has no such channel, so no axis either.
    pub absent: bool,
    /// `axis: null`: neither grid lines nor an axis.
    pub disabled: bool,
    /// Draw the grid lines but not the axis itself.
    pub grid_only: bool,
    /// The spec sets `grid` itself. Otherwise only the first of several axes of a layer has
    /// grid lines.
    pub grid_set: bool,
    /// `orient`: `true` for the side opposite of the default (top or right). `None` lets
    /// layers with axes of their own choose a side.
    pub opposite: Option<bool>,
    /// The side that `config` asks for, which still lets layers choose.
    pub default_opposite: bool,
    /// How the axis looks if a layer moves it to the other side, where other members of
    /// `config` apply. `None` if it looks the same.
    pub other_side: Option<Box<AxisSpec>>,
    /// The axis before `config` applied. The layers of a shared axis start over from it once
    /// they know its side.
    pub plain: Option<Box<AxisSpec>>,
    /// `offset`: distance of the axis from the view.
    pub offset: f64,
    /// The offset from `config.axis`, which Vega gives the grid lines too.
    pub grid_offset: f64,
    /// `position`: shift of the axis along the view.
    pub position: f64,
    pub min_extent: f64,
    pub max_extent: f64,
    /// `zindex` of 1 or more: over the marks.
    pub above_marks: bool,
    /// `values`: the ticks to draw.
    pub values: Option<Vec<VegaAxisValue>>,
    /// `bandPosition`: where in its band the tick of a category stands (0 to 1).
    pub band_position: f64,
    /// `tickCount`, which also thins `values` out.
    pub tick_count: Option<f64>,
    /// `tickBand`: ticks on both ends of every band (`"extent"`) or in the middle. Either
    /// turns a point scale into bands.
    pub tick_extent: Option<bool>,
    /// `tickOffset`. `None` is Vega's default for the scale.
    pub tick_offset: Option<f64>,
    pub tick_dash: Vec<f64>,
    pub grid_dash: Vec<f64>,
    pub labels: VegaAxisLabels,
    pub title: VegaAxisTitleLook,
}

impl Default for VegaAxisLook {
    fn default() -> Self {
        Self {
            absent: false,
            disabled: false,
            grid_only: false,
            grid_set: false,
            opposite: None,
            default_opposite: false,
            other_side: None,
            plain: None,
            offset: 0.0,
            grid_offset: 0.0,
            position: 0.0,
            min_extent: 0.0,
            max_extent: 200.0,
            above_marks: false,
            values: None,
            band_position: 0.5,
            tick_count: None,
            tick_extent: None,
            tick_offset: None,
            tick_dash: Vec::new(),
            grid_dash: Vec::new(),
            labels: VegaAxisLabels::default(),
            title: VegaAxisTitleLook::default(),
        }
    }
}

impl VegaAxisLook {
    /// Whether the axis starts out on the side opposite of the default.
    pub(crate) fn starts_opposite(&self) -> bool {
        self.opposite.unwrap_or(self.default_opposite)
    }
}

impl VegaTickChange {
    /// The name and the value of a length in pixels.
    pub(crate) fn length(&self) -> (&'static str, Option<f64>) {
        match self {
            Self::GridWidth(value) => ("grid.lineWidth", Some(*value)),
            Self::TickWidth(value) => ("grid.tickWidth", Some(*value)),
            Self::TickSize(value) => ("grid.tickLength", Some(*value)),
            Self::LabelPadding(value) => ("ticks.padding", Some(*value)),
            Self::LabelOffset(value) => ("ticks.offset", Some(*value)),
            _ => ("", None),
        }
    }

    /// Which of the three attributes of a font this sets, its name and its value.
    pub(crate) fn font(&self) -> Option<(usize, &'static str, &str)> {
        match self {
            Self::LabelFont(value) => Some((0, "family", value)),
            Self::LabelFontWeight(value) => Some((1, "weight", value)),
            Self::LabelFontStyle(value) => Some((2, "style", value)),
            _ => None,
        }
    }
}

impl AxisSpec {
    /// Whether the values are pixels of a Vega-Lite view (`scale: null`).
    pub(crate) fn holds_pixels(&self) -> bool {
        self.range().is_some_and(|range| range.pixels)
    }

    /// Where a Vega-Lite scale lies in its view, if it does not fill it.
    pub(crate) fn range(&self) -> Option<VegaRange> {
        let continuous = self.ticks.vega.and_then(|vega| vega.range);
        continuous.or(self.band_padding.range)
    }

    /// This axis, and how it looks on the other side of a Vega-Lite view.
    pub(crate) fn sides(&self) -> impl Iterator<Item = &Self> {
        let look = self.ticks.vega_look.as_deref();
        std::iter::once(self).chain(look.and_then(|look| look.other_side.as_deref()))
    }

    /// Everything that a tick can change.
    pub(crate) fn tick_changes(&self) -> impl Iterator<Item = &VegaTickChange> {
        let look = self.ticks.vega_look.as_deref();
        let text = look.and_then(|look| look.labels.text.as_ref());
        text.into_iter()
            .flat_map(|text| &text.rules)
            .flat_map(|rule| &rule.changes)
    }

    /// Take the look that the axis has on the other side.
    pub(crate) fn change_sides(&mut self) {
        let Some(look) = self.ticks.vega_look.as_mut() else {
            return;
        };
        let Some(other) = look.other_side.take() else {
            return;
        };
        let (disabled, grid_set) = (look.disabled, look.grid_set);
        let (opposite, default_opposite) = (look.opposite, look.default_opposite);
        self.restyle(*other);
        let look = self.ticks.vega_look_mut();
        look.disabled = disabled;
        look.grid_set = grid_set;
        look.opposite = opposite;
        look.default_opposite = default_opposite;
    }

    /// Take everything from `other` that the properties of a Vega-Lite axis set, but not its
    /// scale, nor the text of its title.
    pub(crate) fn restyle(&mut self, other: AxisSpec) {
        // The layouts of the marks have the drawn parts put aside.
        let (title, grid, border, hide_labels) = match self.ticks.vega_parts.as_deref_mut() {
            Some(parts) => (
                &mut parts.title,
                &mut parts.grid,
                &mut parts.border,
                &mut parts.hide_labels,
            ),
            None => (
                &mut self.title,
                &mut self.grid,
                &mut self.border,
                &mut self.ticks.hide_labels,
            ),
        };
        *grid = other.grid;
        *border = other.border;
        *hide_labels = other.ticks.hide_labels;
        if let (Some(title), Some(styled)) = (title, other.title) {
            let text = std::mem::take(&mut title.text);
            *title = AxisTitle { text, ..styled };
        }
        self.ticks.label_color = other.ticks.label_color;
        self.ticks.label_font_size = other.ticks.label_font_size;
        self.ticks.label_font_family = other.ticks.label_font_family;
        self.ticks.label_font_weight = other.ticks.label_font_weight;
        self.ticks.label_font_style = other.ticks.label_font_style;
        self.ticks.label_padding = other.ticks.label_padding;
        if let (Some(ticks), Some(styled)) = (&mut self.ticks.vega, other.ticks.vega) {
            ticks.count = styled.count;
            ticks.min_step = styled.min_step;
        }
        let look = self.ticks.vega_look_mut();
        *look = VegaAxisLook {
            absent: look.absent,
            grid_only: look.grid_only,
            ..other.ticks.vega_look.map(|look| *look).unwrap_or_default()
        };
    }
}

/// One of the `values` of a Vega-Lite axis.
#[derive(Clone, Debug, PartialEq)]
pub enum VegaAxisValue {
    /// A number, or a date in Unix milliseconds.
    Number(f64),
    Category(String),
}

/// How a Vega axis writes its labels.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaAxisLabels {
    /// The side that turned labels are aligned for, if it is not the one the axis starts on:
    /// `true` for the opposite of the default.
    pub opposite: Option<bool>,
    /// `labelAngle` in degrees, from 0 up to 360. `None` writes them horizontally.
    pub angle: Option<f64>,
    pub align: Option<VegaTextAlign>,
    pub baseline: Option<TextBaseline>,
    /// `labelOffset`: shift along the axis.
    pub offset: f64,
    /// `labelLimit` in px; 0 is no limit.
    pub limit: f64,
    /// `labelFlush`. `None` is the default of the scale.
    pub flush: Option<VegaLabelFlush>,
    pub flush_offset: f64,
    /// `labelOverlap`. `None` is the default of the scale.
    pub overlap: Option<VegaLabelOverlap>,
    /// `labelSeparation`.
    pub separation: f64,
    /// `labelBound`: how far a label may reach past the ends of the axis.
    pub bound: Option<f64>,
    /// What the labels say, if it is not what the scale says.
    pub text: Option<Arc<VegaLabelText>>,
}

/// The `format` of dates and categories, and `labelExpr`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaLabelText {
    pub time: Option<crate::d3time::VegaTimeFormat>,
    /// The format of categories that are numbers.
    pub number: Option<crate::d3format::NumberFormat>,
    pub expr: Option<VegaLabelExpr>,
    /// What the categories stand for that are no strings in the data, where that is not
    /// what `values` say.
    pub own_values: Arc<BTreeMap<String, VegaLabelValue>>,
    /// The same for the whole spec, which its views share: first what the field of the axis
    /// says, then the other ones.
    pub values: Vec<Arc<BTreeMap<String, VegaLabelValue>>>,
    /// The properties of the axis that depend on the tick. They look at the same values.
    pub rules: Vec<VegaTickRule>,
    /// How much the tests of `rules` may cost for one tick.
    pub rule_work: u64,
}

/// A property of an axis that depends on the tick.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaTickRule {
    /// Vega expressions or Vega-Lite predicates. The first that holds decides.
    pub tests: Vec<serde_json::Value>,
    /// What each test asks for, and at the end what applies if none holds.
    pub changes: Vec<VegaTickChange>,
}

/// How one tick differs from what the axis says.
#[derive(Clone, Debug, PartialEq)]
pub enum VegaTickChange {
    /// None draws no line.
    GridColor(Option<Color>),
    /// Works on the color, like the other opacities.
    GridOpacity(f64),
    GridDash(Vec<f64>),
    GridWidth(f64),
    TickColor(Option<Color>),
    TickOpacity(f64),
    TickDash(Vec<f64>),
    TickSize(f64),
    TickWidth(f64),
    LabelColor(Color),
    LabelOpacity(f64),
    LabelAlign(VegaTextAlign),
    LabelBaseline(TextBaseline),
    LabelFont(String),
    LabelFontSize(f64),
    LabelFontStyle(String),
    LabelFontWeight(String),
    LabelOffset(f64),
    LabelPadding(f64),
}

/// A `labelExpr`, which has been tried on the data.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaLabelExpr {
    pub source: String,
    /// How much a label may cost.
    pub work: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaLabelValue {
    Number(f64),
    /// Unix milliseconds.
    Date(i64),
    Bool(bool),
    Null,
    /// The record has no such field.
    Undefined,
}

impl Default for VegaAxisLabels {
    fn default() -> Self {
        Self {
            opposite: None,
            angle: None,
            align: None,
            baseline: None,
            offset: 0.0,
            limit: 180.0,
            flush: None,
            flush_offset: 0.0,
            overlap: None,
            separation: 0.0,
            bound: None,
            text: None,
        }
    }
}

/// `labelFlush`: whether the labels at the ends of an axis stay inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaLabelFlush {
    Off,
    /// Those of ticks at most this many px from an end do.
    Within(f64),
}

/// `labelOverlap`: which labels give way when some overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VegaLabelOverlap {
    /// None do.
    Off,
    /// Every other one, until the rest fits.
    Parity,
    /// Each that overlaps the last one shown.
    Greedy,
}

/// Where a Vega axis puts its title.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaAxisTitleLook {
    /// `titlePadding`: distance from the labels.
    pub padding: f64,
    pub angle: Option<f64>,
    pub align: Option<VegaTextAlign>,
    pub baseline: Option<TextBaseline>,
    /// `titleX` and `titleY`, from the corner where the axis starts.
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub limit: Option<f64>,
}

impl Default for VegaAxisTitleLook {
    fn default() -> Self {
        Self {
            padding: 4.0,
            angle: None,
            align: None,
            baseline: None,
            x: None,
            y: None,
            limit: None,
        }
    }
}

impl AxisTickOptions {
    /// Take the view sides that `other`, the same axis, is settled for.
    pub(crate) fn copy_vega_extents(&mut self, other: &Self) {
        self.vega = other.vega;
    }

    /// The Vega-Lite `axis` properties, to change them.
    pub(crate) fn vega_look_mut(&mut self) -> &mut VegaAxisLook {
        self.vega_look.get_or_insert_default()
    }

    /// Set the view side Vega's tick count reads, on an axis with Vega ticks.
    pub(crate) fn set_vega_extent(&mut self, extent: Option<f64>) {
        if let Some(vega) = self.vega.as_mut() {
            vega.extent = extent;
        }
    }
}

/// The properties of a Vega-Lite position scale that a spec sets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaScaleSpec {
    /// `domain`; the first number of a reversed one is the larger.
    pub domain: Option<(f64, f64)>,
    /// Where marks start on the explicit `domain`: what the domains that views share say
    /// together. `Lower` stands for its first value.
    pub domain_base: VegaBase,
    pub domain_min: Option<f64>,
    pub domain_max: Option<f64>,
    pub zero: Option<bool>,
    pub nice: Option<VegaNice>,
    /// `padding` of a continuous scale, in pixels.
    pub padding: Option<f64>,
    pub reverse: Option<bool>,
    /// `nice` of a time scale.
    pub time_nice: Option<VegaTimeNice>,
    /// Whether a time scale has the type `utc`, not `time`.
    pub utc: Option<bool>,
    /// Whether the domain runs downwards once the bounds are in place.
    pub descending: bool,
    /// `type` of a numeric scale.
    pub numeric_type: Option<VegaNumericType>,
    /// `base` of a log scale.
    pub base: Option<f64>,
    /// `exponent` of a power scale.
    pub exponent: Option<f64>,
    /// `constant` of a symlog scale.
    pub constant: Option<f64>,
    pub clamp: Option<bool>,
    /// `range`, in pixels from the left or the top of the view.
    pub range: Option<VegaScaleRange>,
    /// `scale: null`: the values are pixels already.
    pub pixels: bool,
    /// The map that the pixels are places on.
    pub map: Option<VegaMapView>,
    /// What the scale uses for the properties above that no view sets.
    pub implicit: VegaImplicitScale,
}

/// Properties of a continuous scale that Vega-Lite takes from `config.scale` and `sort`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaImplicitScale {
    pub padding: Option<f64>,
    pub clamp: Option<bool>,
    pub reverse: Option<bool>,
}

impl VegaScaleSpec {
    /// The places of both ends of the domain on a `vertical` axis or on a horizontal one.
    pub fn placed(&self, vertical: bool) -> Option<VegaRange> {
        let range = placed(self.range, vertical)?;
        Some(VegaRange {
            pixels: self.pixels,
            map: self.map,
            ..range
        })
    }

    pub fn padding(&self) -> Option<f64> {
        self.padding.or(self.implicit.padding)
    }

    pub fn clamps(&self) -> bool {
        self.clamp.or(self.implicit.clamp) == Some(true)
    }

    pub fn reverses(&self) -> bool {
        self.reverse.or(self.implicit.reverse) == Some(true)
    }

    /// The curve of a numeric scale. Vega-Lite drops parameters of other types.
    pub fn curve(&self) -> VegaScaleCurve {
        match self.numeric_type {
            None | Some(VegaNumericType::Linear) => VegaScaleCurve::Linear,
            Some(VegaNumericType::Log) => VegaScaleCurve::Log {
                base: self.base.unwrap_or(10.0),
                negative: false,
            },
            Some(VegaNumericType::Pow) => match self.exponent {
                Some(exponent) if exponent != 1.0 => VegaScaleCurve::Pow(exponent),
                _ => VegaScaleCurve::Linear,
            },
            Some(VegaNumericType::Sqrt) => VegaScaleCurve::Pow(0.5),
            Some(VegaNumericType::Symlog) => VegaScaleCurve::Symlog(self.constant.unwrap_or(1.0)),
        }
    }
}

/// Vega-Lite `scale.nice` on a time scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaTimeNice {
    Off,
    /// Round the domain to the intervals of about this many ticks.
    Count(f64),
    /// Round it to every `step`th interval.
    Every {
        unit: TimeUnit,
        step: i32,
    },
}

/// Vega-Lite `scale.nice`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaNice {
    Off,
    /// Round the domain to the steps of about this many ticks.
    Count(f64),
}

/// Where a mark without a range starts on a linear Vega-Lite scale. The properties of the
/// scale decide it, not its final domain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VegaBase {
    /// At zero if the domain holds it, else at the lower end.
    #[default]
    ZeroOrLower,
    /// At zero, wherever that is.
    Zero,
    /// At the lower end of the domain.
    Lower,
    /// At the upper end of the domain: the first value of a descending one.
    Upper,
}

/// Vega-Lite `stack`, for values that the front end has made positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaStack {
    /// `"normalize"`: the values of each stack are shares that add up to 1.
    Shares,
    /// `"center"`: all stacks share the middle of the one with this total, the largest.
    Center { total: f64 },
}

impl VegaStack {
    /// Where a stack whose values add up to `sum` starts on a `vertical` or horizontal axis.
    pub(crate) fn start(self, sum: f64, vertical: bool) -> f64 {
        match self {
            // An empty stack has no shares: Vega draws it on the first pixel of the view.
            Self::Shares if sum == 0.0 && vertical => 1.0,
            Self::Shares => 0.0,
            Self::Center { total } => total / 2.0 - sum / 2.0,
        }
    }

    /// Where a stack whose values add up to `sum` ends.
    pub(crate) fn end(self, sum: f64) -> f64 {
        match self {
            // The shares are rounded.
            Self::Shares if (sum - 1.0).abs() < 1e-9 => 1.0,
            Self::Shares => sum,
            Self::Center { total } => total / 2.0 + sum / 2.0,
        }
    }
}

/// Where Vega-Lite puts marks whose channel has no scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaFixedPosition {
    /// In the middle of the view, for want of a position.
    Middle,
    /// This many pixels from the left or the top of the view.
    Pixels(f64),
    /// On the right or the bottom edge of the view: `"width"` or `"height"`.
    End,
}

impl VegaFixedPosition {
    /// The pixel in a view that runs from `start` to `end`.
    pub(crate) fn between(self, start: f64, end: f64) -> f64 {
        match self {
            Self::Middle => start / 2.0 + end / 2.0,
            Self::Pixels(pixels) => start + pixels,
            Self::End => end,
        }
    }
}

/// How a numeric Vega scale spreads its domain.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum VegaScaleCurve {
    #[default]
    Linear,
    /// The logarithm. `base` only decides on its ticks; a domain is all positive or all
    /// `negative`.
    Log { base: f64, negative: bool },
    /// Powers with this exponent, mirrored below zero.
    Pow(f64),
    /// The logarithm of one more than the value over this constant, mirrored below zero.
    Symlog(f64),
}

/// The `type` of a numeric Vega-Lite scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VegaNumericType {
    Linear,
    Log,
    Pow,
    Sqrt,
    Symlog,
}

/// Vega's linear scale and axis ticks: d3's `nice` (about ten steps) rounds the domain,
/// and the axis asks d3 for one tick per 40 px of the view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaTicks {
    /// Vega-Lite `scale.nice`: round an automatic domain outwards to tick steps.
    pub nice: bool,
    /// The number of ticks that `nice` rounds for, in place of ten.
    pub nice_count: Option<f64>,
    /// The marks stack from zero, so their data always includes it.
    pub from_zero: bool,
    /// Where bars, areas and rules that do not stack start.
    pub base: VegaBase,
    /// Pixels that the domain leaves free at both ends, before it is rounded.
    pub padding: f64,
    /// The view's side along the axis in px, which Vega-Lite's default tick count
    /// (`ceil(side / 40)`) reads. `None` until the layout has resolved the plot area.
    pub extent: Option<f64>,
    /// The channel bins its field, which makes the labels as precise as a denser axis.
    pub binned: bool,
    /// The first and last bin boundary, outside which the axis has no ticks.
    pub bins: Option<(f64, f64)>,
    /// The step of bins that start where the domain does, and have a tick each
    /// (`bin: {"binned": true, "step": 5}`).
    pub given_step: Option<f64>,
    /// Vega-Lite `axis.tickCount`, in place of the count that the side asks for.
    pub count: Option<f64>,
    /// The ticks of a time axis stand at every `step`th of these units (`axis.tickCount`).
    pub every: Option<(TimeUnit, i32)>,
    /// Vega-Lite `axis.tickMinStep`: ticks are at least this far apart. In milliseconds on
    /// a time axis.
    pub min_step: Option<f64>,
    pub curve: VegaScaleCurve,
    /// Marks outside the domain sit on its ends.
    pub clamp: bool,
    /// Where the domain lies in the view, if it does not fill it.
    pub range: Option<VegaRange>,
}

impl VegaTicks {
    /// The number of pixels that the domain covers, once the plot area is resolved.
    pub(crate) fn span(&self) -> Option<f64> {
        let extent = self.extent?;
        Some(self.range.map_or(extent, |range| {
            let (first, last) = range.ends(extent);
            (last - first).abs()
        }))
    }
}

/// Vega-Lite `range` of a continuous position scale: the pixels, from the left or the top
/// of the view, that the smallest and the largest value have. An end that is not given is
/// that of the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VegaRange {
    pub first: Option<f64>,
    pub last: Option<f64>,
    /// Values grow from the bottom to the top.
    pub vertical: bool,
    /// The length of the view, where a layer draws its marks for another one and stretches
    /// them afterwards.
    pub view: Option<f64>,
    /// There is no scale: the values are pixels.
    pub pixels: bool,
    /// The pixels are places on this map.
    pub map: Option<VegaMapView>,
}

/// What the range properties of a position scale say together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaScaleRange {
    /// `range: "width"` or `"height"`: the whole side of the view.
    Side,
    /// `range`: the pixels of both ends.
    Both(f64, f64),
    /// `rangeMin` and `rangeMax`, which Vega-Lite reads only without a `range`.
    Ends(Option<f64>, Option<f64>),
}

/// Where a scale with this range lies, if that is not the whole side of the view.
fn placed(range: Option<VegaScaleRange>, vertical: bool) -> Option<VegaRange> {
    let (first, last) = match range? {
        VegaScaleRange::Side => return None,
        VegaScaleRange::Both(first, last) => (Some(first), Some(last)),
        VegaScaleRange::Ends(first, last) => (first, last),
    };
    Some(VegaRange {
        first,
        last,
        vertical,
        view: None,
        pixels: false,
        map: None,
    })
}

impl VegaRange {
    /// Both ends in a view of this side.
    pub(crate) fn ends(self, extent: f64) -> (f64, f64) {
        let (first, last) = if self.vertical {
            (extent, 0.0)
        } else {
            (0.0, extent)
        };
        let scale = match self.view {
            Some(view) if view > 0.0 => extent / view,
            _ => 1.0,
        };
        let end = |end: Option<f64>, side| end.map_or(side, |end| end * scale);
        (end(self.first, first), end(self.last, last))
    }
}

/// Chart.js `ticks.align`: how tick labels line up with their ticks along the axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TickAlign {
    /// Centred on the tick (the default).
    #[default]
    Center,
    /// Starting at the tick: left-aligned on a horizontal axis, below it on a vertical one.
    Start,
    /// Ending at the tick: right-aligned on a horizontal axis, above it on a vertical one.
    End,
    /// Horizontal axes only: the first label starts and the last label ends at its tick,
    /// so both stay inside the axis; the others are centred.
    Inner,
}

/// Chart.js `ticks.crossAlign`: how an axis's tick labels line up across the label band.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TickCrossAlign {
    /// Against the axis line (the default).
    #[default]
    Near,
    /// Centred in the room of the widest label.
    Center,
    /// Against the far edge of the axis band.
    Far,
}

/// How Chart.js fits the tick labels of a horizontal (x) axis: it rotates them, between
/// `min_rotation` and `max_rotation` degrees, until they fit their tick spacing, then
/// drops labels that still overlap when `auto_skip` is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickLabelLayout {
    pub min_rotation: f64,
    pub max_rotation: f64,
    pub auto_skip: bool,
    /// Extra room in pixels kept between labels when auto-skipping.
    pub auto_skip_padding: f64,
    /// Chart.js `ticks.sampleSize`: how many evenly spaced labels are measured to size
    /// the labels (`None` measures them all).
    pub sample_size: Option<usize>,
}

impl Default for TickLabelLayout {
    /// The Chart.js defaults: 0° to 50°, auto-skip with 3px of padding.
    fn default() -> Self {
        Self {
            min_rotation: 0.0,
            max_rotation: 50.0,
            auto_skip: true,
            auto_skip_padding: 3.0,
            sample_size: None,
        }
    }
}

/// Chart.js scale `grace`: room added to both ends of a linear scale's data range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisGrace {
    /// A value in data units.
    Value(f64),
    /// A percentage of half the range (`"5%"` is `Percent(5.0)`).
    Percent(f64),
}

/// Chart.js `ticks.format` の対応する Intl.NumberFormat 項目。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxisTickFormat {
    pub minimum_fraction_digits: Option<u8>,
    pub maximum_fraction_digits: Option<u8>,
    pub notation: Option<AxisTickNotation>,
    /// A d3-format specifier (Vega-Lite `axis.format`). Takes precedence over the
    /// Intl.NumberFormat options above.
    pub d3: Option<crate::d3format::NumberFormat>,
}

/// Chart.js Intl.NumberFormat `notation` の対応値。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AxisTickNotation {
    #[default]
    Standard,
    Scientific,
    Engineering,
    Compact,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AxisSpec {
    pub title: Option<AxisTitle>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub suggested_min: Option<f64>,
    pub suggested_max: Option<f64>,
    pub begin_at_zero: bool,
    /// chart.js category スケールの offset。true でカテゴリを band 中心へ寄せる
    /// (bar の既定挙動)。false は edge-to-edge(line の既定)。現状 line レイアウトの
    /// x 軸のみが消費する(y は line の値軸なので無描画)。
    pub offset: bool,
    /// Padding of an offset category scale; the default leaves no padding, so each of the
    /// `n` categories takes `1 / n` of the axis.
    pub band_padding: BandPadding,
    pub grid: AxisGrid,
    pub border: AxisBorder,
    /// 数値軸の目盛スケール種別。カテゴリ軸(XPositions::Category が支配する軸)では
    /// 意味を持たないが、AxisSpec は x/y 共通型のため常に存在する。`Bar{..}` / `Line`
    /// の値軸と `Scatter` / `Bubble` の数値軸が Logarithmic を消費する。
    pub scale_kind: ScaleKind,
    /// `time` / `timeseries` 軸の parsing, rounding, ticks, and label options.
    pub time: Option<TimeOptions>,
    /// 線形数値軸の目盛生成とラベル書式。
    pub ticks: AxisTickOptions,
    /// The horizontal axis sits above the plot (Chart.js `position: "top"`). Only the x
    /// axis of a bar (either orientation), line or vertical mixed chart reads it.
    pub top: bool,
}

/// Space around a Vega-Lite chart, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewPadding {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// How the image and the view of a Vega-Lite chart relate along one side (`autosize`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ViewSide {
    /// The view keeps its size and the image grows around it.
    #[default]
    Pad,
    /// The image has this size, padding included, and the view takes what is left.
    Fit(f64),
    /// The image has this size, padding included, and nothing makes room for what is drawn
    /// around the view.
    Fixed(f64),
}

/// The image around a Vega-Lite unit view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFrame {
    pub padding: ViewPadding,
    pub width: ViewSide,
    pub height: ViewSide,
}

/// The rectangle behind a Vega-Lite view, with its axes and marks in front.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaViewBox {
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub stroke_width: f64,
    pub dash: Vec<f64>,
    pub dash_offset: f64,
    pub cap: LineCap,
    pub join: LineJoin,
    pub corner_radius: f64,
    /// How far right and down of the view it is drawn, to put thin outlines on whole pixels.
    pub offset: f64,
    /// The room the outline takes around the view and what is drawn for it, also when it is
    /// transparent. Vega counts it only for views inside others.
    pub reach: f64,
    /// Whether everything outside the view is cut off, axes and titles included.
    pub clip: bool,
}

/// d3 `scaleBand` paddings, as fractions of the step between two categories.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandPadding {
    /// Space between two bands.
    pub inner: f64,
    /// Space before the first and after the last band.
    pub outer: f64,
    /// The share of the unused space that comes before the first band.
    pub align: f64,
    /// Whether steps, bands and the start of the first band are whole pixels.
    pub round: bool,
    /// Whether the first category comes last.
    pub reverse: bool,
    /// The length of the axis whose pixels `round` is about, where the canvas is stretched to
    /// it afterwards.
    pub length: Option<f64>,
    /// Where the bands lie, if they do not fill the axis.
    pub range: Option<VegaRange>,
}

impl Default for BandPadding {
    fn default() -> Self {
        Self::new(0.0, 0.0)
    }
}

impl BandPadding {
    /// Vega-Lite's point scale: d3 `scalePoint` with a padding of half a step. The points
    /// stand where the bands of `BandPadding::default()` have their centers.
    pub const POINT: Self = Self::new(1.0, 0.5);
    /// Vega-Lite `config.scale.barBandPaddingInner`, and half of it outside.
    pub const BAR: Self = Self::new(0.1, 0.05);
    /// Vega-Lite `config.scale.tickBandPaddingInner`, and half of it outside.
    pub const TICK: Self = Self::new(0.25, 0.125);
    /// The padding of a scale whose bands an offset channel splits.
    pub const OFFSET: Self = Self::new(0.2, 0.2);

    pub const fn new(inner: f64, outer: f64) -> Self {
        Self {
            inner,
            outer,
            align: 0.5,
            round: false,
            reverse: false,
            length: None,
            range: None,
        }
    }

    /// The number of steps `count` categories span (Vega's `bandspace`).
    pub(crate) fn span(self, count: usize) -> f64 {
        let span = count as f64 - self.inner + 2.0 * self.outer;
        if span.is_finite() && span > 0.0 {
            span
        } else {
            1.0
        }
    }

    /// The step, the center of the first band and the size of a band on an axis of `length`
    /// pixels, before `reverse`.
    pub(crate) fn bands(self, count: usize, length: f64) -> (f64, f64, f64) {
        if let Some(final_length) = self.length.filter(|&value| self.round && value > 0.0) {
            let (step, center, band) = Self {
                length: None,
                ..self
            }
            .bands(count, final_length);
            let stretch = length / final_length;
            return (step * stretch, center * stretch, band * stretch);
        }
        let count = count.max(1);
        let steps = self.span(count);
        let step = length / steps;
        if !self.round && self.align == 0.5 && count as f64 - self.inner + 2.0 * self.outer > 0.0 {
            let center = self.outer + (1.0 - self.inner) / 2.0;
            return (step, center * step, step * (1.0 - self.inner));
        }
        let step = if self.round {
            // The length may miss a whole number of steps by a rounding error.
            (step + 1e-9).floor()
        } else {
            step
        };
        let start = (length - step * (count as f64 - self.inner)) * self.align;
        let band = step * (1.0 - self.inner);
        if self.round {
            let band = band.round();
            (step, start.round() + band / 2.0, band)
        } else {
            (step, start + band / 2.0, band)
        }
    }

    /// The `(center, step)` of category `index` of `count` on an axis from `start` to `end`.
    /// With rounded bands the step is the one that `1 - inner` gives the size of a band for.
    pub(crate) fn position(self, index: usize, count: usize, start: f64, end: f64) -> (f64, f64) {
        if let Some(range) = self.range {
            let (first, last) = range.ends(end - start);
            let plain = Self {
                range: None,
                length: None,
                reverse: self.reverse != (last < first),
                ..self
            };
            let (first, last) = (first.min(last), first.max(last));
            return plain.position(index, count, start + first, start + last);
        }
        let (step, first, band) = self.bands(count, end - start);
        let index = if self.reverse {
            count.max(1) as f64 - 1.0 - index as f64
        } else {
            index as f64
        };
        let spans = count.max(1) as f64 - self.inner + 2.0 * self.outer > 0.0;
        let center = if spans && self == Self::new(self.inner, self.outer) {
            start + (index + self.outer + (1.0 - self.inner) / 2.0) * step
        } else {
            start + first + index * step
        };
        let spacing = if self.round && self.inner < 1.0 {
            band / (1.0 - self.inner)
        } else {
            step
        };
        (center, spacing)
    }
}

/// The type of a discrete Vega-Lite position scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandKind {
    Band,
    Point,
}

/// The members of `config.scale` that set up discrete position scales.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaBandConfig {
    pub inner: Option<f64>,
    pub outer: Option<f64>,
    pub bar_inner: Option<f64>,
    pub rect_inner: Option<f64>,
    pub tick_inner: Option<f64>,
    pub nested_inner: Option<f64>,
    pub nested_outer: Option<f64>,
    pub point: Option<f64>,
    pub round: Option<bool>,
    pub reverse: Option<bool>,
}

impl VegaBandConfig {
    /// The inner padding of a band scale, and the outer one if the inner does not decide it.
    #[cfg_attr(not(feature = "vegalite"), allow(dead_code))]
    fn band(&self, default: BandPadding) -> (f64, Option<f64>) {
        if default == BandPadding::OFFSET {
            let outer = self.nested_outer.unwrap_or(default.outer);
            return (self.nested_inner.unwrap_or(default.inner), Some(outer));
        }
        let (own, inner) = match default {
            BandPadding::BAR => (self.bar_inner, default.inner),
            BandPadding::TICK => (self.tick_inner, default.inner),
            _ => (self.rect_inner, 0.0),
        };
        (self.inner.or(own).unwrap_or(inner), self.outer)
    }
}

/// The properties of a discrete Vega-Lite position scale that a spec sets, and what the
/// scale has without them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaBandOptions {
    /// The padding Vega-Lite has for the mark, which `config` can change.
    pub default: BandPadding,
    pub config: VegaBandConfig,
    pub kind: Option<BandKind>,
    pub padding: Option<f64>,
    pub padding_inner: Option<f64>,
    pub padding_outer: Option<f64>,
    pub align: Option<f64>,
    pub round: Option<bool>,
    pub reverse: Option<bool>,
    /// `range`, in pixels from the left or the top of the view.
    pub range: Option<VegaScaleRange>,
}

#[cfg_attr(not(feature = "vegalite"), allow(dead_code))]
impl VegaBandOptions {
    pub fn is_point(&self) -> bool {
        match self.kind {
            Some(kind) => kind == BandKind::Point,
            None => self.default == BandPadding::POINT,
        }
    }

    /// The inner and outer padding that size a view by steps: as written, like Vega does.
    pub(crate) fn sizing(&self) -> BandPadding {
        if self.is_point() {
            let outer = self.padding_outer.or(self.padding);
            let outer = outer.unwrap_or(self.point_padding());
            return BandPadding::new(1.0, outer);
        }
        if let Some(padding) = self.padding {
            return BandPadding::new(
                self.padding_inner.unwrap_or(padding),
                self.padding_outer.unwrap_or(padding),
            );
        }
        // Vega-Lite derives the outer padding from the inner one, except on a scale whose
        // bands an offset channel splits.
        let (inner, outer) = self.config.band(self.default);
        let inner = self.padding_inner.unwrap_or(inner);
        let outer = self.padding_outer.or(outer).unwrap_or(inner / 2.0);
        BandPadding::new(inner, outer)
    }

    fn point_padding(&self) -> f64 {
        self.config.point.unwrap_or(BandPadding::POINT.outer)
    }

    /// The paddings of the scale. Vega keeps them within a step.
    pub(crate) fn resolve(&self) -> BandPadding {
        let mut padding = self.sizing();
        if self.is_point() && self.padding.is_none() {
            // The default `padding` of a point scale overrides a `paddingOuter`, which then
            // only sizes the view.
            padding.outer = self.point_padding();
        }
        BandPadding {
            inner: padding.inner.clamp(0.0, 1.0),
            outer: padding.outer.clamp(0.0, 1.0),
            align: self.align.unwrap_or(0.5).clamp(0.0, 1.0),
            round: self.round.or(self.config.round).unwrap_or(false),
            reverse: self.reverse.or(self.config.reverse).unwrap_or(false),
            length: None,
            range: placed(self.range, false),
        }
    }
}

/// What a spec sets on a discrete position scale.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaBandSpec {
    pub options: VegaBandOptions,
    /// `domain`: all categories of the scale, in order.
    pub domain: Option<Vec<String>>,
    /// The width of bars that stand on a point scale, which has no bands to fill.
    pub point_bar_size: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LegendPos {
    Top,
    Bottom,
    Left,
    Right,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LegendAlign {
    Start,
    #[default]
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

impl From<LegendPointStyle> for DatasetPointStyle {
    fn from(style: LegendPointStyle) -> Self {
        match style {
            LegendPointStyle::Circle => DatasetPointStyle::Circle,
            LegendPointStyle::Cross => DatasetPointStyle::Cross,
            LegendPointStyle::CrossRot => DatasetPointStyle::CrossRot,
            LegendPointStyle::Dash => DatasetPointStyle::Dash,
            LegendPointStyle::Line => DatasetPointStyle::Line,
            LegendPointStyle::Rect => DatasetPointStyle::Rect,
            LegendPointStyle::RectRounded => DatasetPointStyle::RectRounded,
            LegendPointStyle::RectRot => DatasetPointStyle::RectRot,
            LegendPointStyle::Star => DatasetPointStyle::Star,
            LegendPointStyle::Triangle => DatasetPointStyle::Triangle,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LegendTitlePadding {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// One stroke legend entry (see [`LegendOptions::legend_strokes`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LegendStroke {
    /// Dash pattern; empty is solid.
    pub dash: Vec<f64>,
    pub width: f64,
}

/// Resolved Chart.js legend styling. `None` values retain the renderer defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegendOptions {
    pub align: LegendAlign,
    pub reverse: bool,
    /// Display order of the legend entries as indices into the series, applied
    /// before `reverse`. `None` (or a list that is not a permutation of the
    /// series) keeps the series order. Vega-Lite stacks series in an order that
    /// can differ from the color domain order the legend shows.
    pub order: Option<Vec<usize>>,
    /// Vega-Lite `strokeDash` / `strokeWidth` legends: draw each entry as a short stroke
    /// (indexed like the series) instead of a swatch. `None` keeps the swatches.
    pub legend_strokes: Option<Vec<LegendStroke>>,
    pub labels_color: Option<Color>,
    pub labels_font_size: Option<f64>,
    pub labels_font_family: Option<String>,
    pub labels_font_weight: Option<String>,
    pub labels_font_style: Option<String>,
    pub labels_padding: Option<f64>,
    pub labels_box_width: Option<f64>,
    pub labels_box_height: Option<f64>,
    pub labels_use_point_style: bool,
    pub labels_point_style: Option<LegendPointStyle>,
    pub title_display: bool,
    pub title_color: Option<Color>,
    pub title_font_size: Option<f64>,
    pub title_font_family: Option<String>,
    pub title_font_weight: Option<String>,
    pub title_font_style: Option<String>,
    pub title_padding: LegendTitlePadding,
    /// Chart.js legends are fitted and drawn like Chart.js's legend box. `None` keeps the
    /// fulgur legend (Vega-Lite and the other frontends).
    pub chartjs: Option<Box<ChartJsLegend>>,
    /// Chart.js legend entries of hidden datasets, which are not in `ChartSpec.series`.
    /// Each is drawn struck through at its place among the series entries.
    pub hidden_entries: Vec<HiddenLegendEntry>,
    /// Chart.js datasets left out by `hidden`, whether or not they keep a legend entry
    /// (pie-like rings keep none). Counted against the series limit.
    pub hidden_dataset_count: usize,
    /// Chart.js pie-like legends color their labels from dataset 0, even when it is hidden.
    /// Holds that ring's fills when it was left out of `ChartSpec.series`.
    pub hidden_first_fills: Option<Vec<Color>>,
    /// Legends of a Vega-Lite unit chart, drawn around the chart instead of the legend
    /// described by the fields above.
    pub vega_legends: Vec<VegaLegend>,
    /// The color scale of a Vega-Lite text mark, which has no series to name its values.
    pub vega_color_domain: Vec<(String, Color)>,
    /// The color scale of a Vega-Lite field of numbers.
    pub vega_color_ramp: Option<VegaColorRamp>,
    /// The scale of a Vega-Lite `size` field.
    pub vega_size_scale: Option<VegaNumberScale>,
    /// The scale of a Vega-Lite `strokeWidth` field of numbers.
    pub vega_stroke_width_scale: Option<VegaNumberScale>,
    /// The scale of a Vega-Lite `opacity` field.
    pub vega_opacity_scale: Option<VegaNumberScale>,
    /// The canvas the chart takes without `vega_legends`, for the sides fitted to a
    /// Vega-Lite view size. `None` shrinks the chart until the legends fit the canvas.
    pub vega_inner_size: (Option<f64>, Option<f64>),
}

/// How a [`VegaNumberScale`] bends its domain.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum VegaNumberScaleKind {
    #[default]
    Linear,
    /// `pow`, with its exponent; `sqrt` has 0.5.
    Pow(f64),
}

/// The bins whose middles a scale takes.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaNumberBins {
    /// Where the bins within the domain begin, and the end of the last one.
    pub edges: Vec<f64>,
    /// The first and the last number of the domain, which the labels are as precise as.
    pub ends: (f64, f64),
}

/// A Vega scale from numbers to numbers: the sizes, opacities, widths and angles of marks.
/// The ends of `domain` and `range` belong together, and so do the points between them.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaNumberScale {
    pub domain: Vec<f64>,
    pub range: Vec<f64>,
    pub kind: VegaNumberScaleKind,
    pub clamp: bool,
    /// The classes that have one value of `range` each. `domain` is not in use then.
    pub classes: Option<VegaClasses>,
    /// The bins that a legend lists, when the numbers are the middles of them.
    pub bins: Option<VegaNumberBins>,
}

impl VegaNumberScale {
    pub fn linear(domain: (f64, f64), range: (f64, f64)) -> Self {
        Self {
            domain: vec![domain.0, domain.1],
            range: vec![range.0, range.1],
            kind: VegaNumberScaleKind::Linear,
            clamp: false,
            classes: None,
            bins: None,
        }
    }

    /// The first and the last value of the domain, the smaller one first.
    pub fn extent(&self) -> (f64, f64) {
        let first = self.domain.first().copied().unwrap_or_default();
        let last = self.domain.last().copied().unwrap_or_default();
        (first.min(last), first.max(last))
    }

    fn bend(&self, value: f64) -> f64 {
        match self.kind {
            VegaNumberScaleKind::Linear => value,
            VegaNumberScaleKind::Pow(exponent) => value.abs().powf(exponent).copysign(value),
        }
    }

    /// The value of the range for `value`, like d3's continuous scales: values outside the
    /// domain go on along its first or last piece unless the scale clamps, and a domain of a
    /// single value gives the middle of the range.
    pub fn map(&self, value: f64) -> f64 {
        if let Some(classes) = &self.classes {
            let place = classes.place(value, self.range.len());
            let value = (!value.is_nan()).then(|| self.range.get(place?));
            return value.flatten().copied().unwrap_or(f64::NAN);
        }
        let pieces = self.domain.len().min(self.range.len());
        if value.is_nan() || pieces < 2 {
            return f64::NAN;
        }
        let descending = self.domain[pieces - 1] < self.domain[0];
        // The piece whose end is the first one past the value.
        let inner = &self.domain[1..pieces - 1];
        let piece = 1 + inner.partition_point(|&end| {
            if descending {
                value <= end
            } else {
                value >= end
            }
        });
        let [start, end, value] =
            [self.domain[piece - 1], self.domain[piece], value].map(|value| self.bend(value));
        // Scaling before the subtraction keeps large finite domains from overflowing.
        let unit = start.abs().max(end.abs()).max(1.0);
        let span = end / unit - start / unit;
        let mut position = if span == 0.0 {
            0.5
        } else {
            (value / unit - start / unit) / span
        };
        if self.clamp {
            position = position.clamp(0.0, 1.0);
        }
        let [low, high] = [self.range[piece - 1], self.range[piece]];
        low * (1.0 - position) + high * position
    }
}

/// The legends around one node of a Vega-Lite composition.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaNodeLegends {
    pub legends: Vec<VegaLegend>,
}

/// The title above, below or beside a Vega-Lite view, in the order they are stacked from
/// the image edge inwards.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaTitle {
    pub title: ChartJsTitle,
    pub subtitle: Option<ChartJsTitle>,
}

impl VegaTitle {
    /// The boxes that are drawn.
    pub(crate) fn visible(&self) -> impl Iterator<Item = &ChartJsTitle> {
        ChartJsTitle::visible(Some(&self.title), self.subtitle.as_ref())
    }
}

impl ChartJsTitle {
    /// Those of a title and a subtitle that are drawn.
    pub(crate) fn visible<'a>(
        title: Option<&'a Self>,
        subtitle: Option<&'a Self>,
    ) -> impl Iterator<Item = &'a Self> {
        [title, subtitle]
            .into_iter()
            .flatten()
            .filter(|title| title.display && !title.text.is_empty())
    }
}

/// One legend of a Vega-Lite chart.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaLegend {
    pub orient: VegaLegendOrient,
    pub title: Option<String>,
    pub style: VegaLegendStyle,
    pub entries: Vec<VegaLegendEntry>,
    /// The bar of a continuous color scale, drawn in place of entries.
    pub gradient: Option<VegaLegendGradient>,
    /// The view that the bar is as long as: its place among the concatenated views around
    /// which the legend stands.
    pub view: usize,
    /// The side and the `direction` that the legend of that view has by itself, if the other
    /// views can change them. The length of the bar goes by these.
    pub own_side: Option<(VegaLegendOrient, Option<bool>)>,
}

/// Where a Vega-Lite legend goes: on a side of the chart, in a corner of its plot area, or at
/// a position of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VegaLegendOrient {
    Top,
    Bottom,
    Left,
    #[default]
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// `"none"`: at the `position` of its style, from the top left of the plot area.
    Free,
}

impl VegaLegendOrient {
    /// Whether the legend lies on the plot area instead of beside the chart.
    pub fn is_inside(self) -> bool {
        self.is_corner() || self == Self::Free
    }

    pub fn is_corner(self) -> bool {
        matches!(
            self,
            Self::TopLeft | Self::TopRight | Self::BottomLeft | Self::BottomRight
        )
    }
}

/// The look of a Vega-Lite legend; `None` is Vega-Lite's default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaLegendStyle {
    pub title_color: Option<Color>,
    pub title_font_size: Option<f64>,
    pub title_limit: Option<f64>,
    pub title_padding: Option<f64>,
    /// `titleOrient`: the side of the entries that the title is on, the top by default.
    pub title_orient: Option<VegaHeaderOrient>,
    /// `titleAnchor`.
    pub title_anchor: Option<ChartJsTitleAlign>,
    pub label_color: Option<Color>,
    pub label_font_size: Option<f64>,
    pub label_limit: Option<f64>,
    pub label_offset: Option<f64>,
    /// `direction`: whether the entries (or the color bar) run horizontally.
    pub horizontal: Option<bool>,
    /// Entries in a row; zero puts them all in one.
    pub columns: Option<usize>,
    pub row_padding: Option<f64>,
    pub column_padding: Option<f64>,
    /// Distance from the chart, or from the edges of the plot area in a corner.
    pub offset: Option<f64>,
    pub padding: Option<f64>,
    pub gradient_length: Option<f64>,
    pub gradient_thickness: Option<f64>,
    /// The height of every entry, to which the symbols are cut; zero leaves them whole.
    pub clip_height: Option<f64>,
    /// `legendX` and `legendY`, which only count with `orient: "none"`.
    pub position: (Option<f64>, Option<f64>),
}

impl VegaLegendStyle {
    /// Take what is not set from `other`.
    pub fn or(self, other: Self) -> Self {
        Self {
            title_color: self.title_color.or(other.title_color),
            title_font_size: self.title_font_size.or(other.title_font_size),
            title_limit: self.title_limit.or(other.title_limit),
            title_padding: self.title_padding.or(other.title_padding),
            title_orient: self.title_orient.or(other.title_orient),
            title_anchor: self.title_anchor.or(other.title_anchor),
            label_color: self.label_color.or(other.label_color),
            label_font_size: self.label_font_size.or(other.label_font_size),
            label_limit: self.label_limit.or(other.label_limit),
            label_offset: self.label_offset.or(other.label_offset),
            horizontal: self.horizontal.or(other.horizontal),
            columns: self.columns.or(other.columns),
            row_padding: self.row_padding.or(other.row_padding),
            column_padding: self.column_padding.or(other.column_padding),
            offset: self.offset.or(other.offset),
            padding: self.padding.or(other.padding),
            gradient_length: self.gradient_length.or(other.gradient_length),
            gradient_thickness: self.gradient_thickness.or(other.gradient_thickness),
            clip_height: self.clip_height.or(other.clip_height),
            position: (
                self.position.0.or(other.position.0),
                self.position.1.or(other.position.1),
            ),
        }
    }
}

/// A continuous Vega-Lite color scale: evenly spaced colors from `min` to `max`.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaColorRamp {
    pub min: f64,
    pub max: f64,
    pub colors: Vec<Color>,
    /// Whether the domain goes from `max` to `min`, as its legend then does.
    pub descending: bool,
    /// The classes that have one color each, instead of colors between them.
    pub classes: Option<VegaClasses>,
    /// Set when the numbers are dates in milliseconds.
    pub dates: Option<VegaRampDates>,
}

impl VegaColorRamp {
    /// Whether its legend is a color bar unless something else asks for symbols.
    pub fn has_bar(&self) -> bool {
        self.classes.is_none() && !self.dates.as_ref().is_some_and(|dates| dates.has_symbols)
    }
}

/// How the legend of a scale of dates shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaRampDates {
    /// The format of their time unit.
    pub format: Option<String>,
    /// Whether the legend has symbols and no color bar.
    pub has_symbols: bool,
}

/// The classes of numbers of a `quantize`, `quantile` or `threshold` scale.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaClasses {
    /// The numbers where a class begins, except for the first one, in ascending order.
    pub bounds: Vec<f64>,
    /// The numbers at the ends of the bar in the legend.
    pub span: (f64, f64),
    /// The length whose thirtieth part the labels tell apart. `None` writes the numbers in full.
    pub distance: Option<f64>,
    /// Whether labels of the bar make way one by one, and not every other one.
    pub drops_single_labels: bool,
    /// Whether the classes are bins from one end of the span to the other. Their colors start
    /// over when there are too few.
    pub is_binned: bool,
}

impl VegaClasses {
    /// The place of the class that holds `value` among `count` colors.
    pub fn place(&self, value: f64, count: usize) -> Option<usize> {
        let index = self.bounds.partition_point(|bound| *bound <= value);
        if !self.is_binned {
            return Some(index.min(count.checked_sub(1)?));
        }
        // What the last bin leaves counts as one more.
        let index = index + usize::from(value >= self.span.1);
        (value >= self.span.0 && count > 0).then(|| index % count)
    }

    /// The number that the first class begins with.
    pub(crate) fn start(&self) -> f64 {
        match self.is_binned {
            true => self.span.0,
            false => f64::NEG_INFINITY,
        }
    }

    /// What labels the bounds. `tick_count` is that of the legend.
    pub(crate) fn labels(
        &self,
        format: Option<&crate::d3format::NumberFormat>,
        tick_count: Option<f64>,
    ) -> impl Fn(f64) -> String {
        let ticks = if self.is_binned {
            let count = tick_count.unwrap_or(5.0);
            let count = count.max(self.bounds.len() as f64 + 2.0);
            Some((self.span.0, self.span.1, count))
        } else {
            let distance = self.distance.filter(|distance| *distance > 0.0);
            distance.map(|distance| (0.0, distance, 30.0))
        };
        let ticks = ticks.map(|(first, last, count)| {
            crate::scale::D3Ticks::new(first, last, count).with_format(format)
        });
        let format = format.cloned();
        let has_distance = self.distance.is_some();
        move |value| match (&ticks, format.as_ref()) {
            (Some(ticks), _) => ticks.label(value),
            (None, format) if has_distance => {
                crate::layout::vega_legend::single_value_label(value, format)
            }
            (None, Some(format)) => format.format(value),
            (None, None) => crate::d3format::js_to_string(value),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VegaLegendGradient {
    pub ramp: VegaColorRamp,
    pub opacity: f64,
    /// About how many labels the bar gets; `None` goes by its length.
    pub tick_count: Option<f64>,
    /// The labeled values instead.
    pub values: Option<Vec<f64>>,
    /// How the labels are written.
    pub format: Option<crate::d3format::NumberFormat>,
    /// The same for a scale of dates, which has this instead.
    pub time_format: Option<crate::d3time::TimeFormat>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VegaLegendEntry {
    pub label: String,
    pub symbol: VegaLegendSymbol,
    /// Whether the entry stands for all that `symbolLimit` hides.
    pub is_rest: bool,
}

/// The symbol of a Vega-Lite legend entry.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaLegendSymbol {
    pub shape: VegaLegendShape,
    /// Half the symbol's side: half the square root of its Vega `size`.
    pub radius: f64,
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub stroke_width: f64,
    /// Dash pattern of the stroke; empty is solid.
    pub dash: Vec<f64>,
    /// Whether rows leave room for an outline. Vega spaces the symbols of a legend without
    /// a color scale by its base stroke, even when the symbols are drawn without one.
    pub outline_room: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VegaLegendShape {
    /// A horizontal line (Vega's `stroke` symbol).
    Stroke,
    Point(DatasetPointStyle),
}

/// A hidden Chart.js dataset's legend entry.
#[derive(Clone, Debug, PartialEq)]
pub struct HiddenLegendEntry {
    /// Position among all legend entries, hidden ones included.
    pub position: usize,
    pub name: String,
    pub color: Color,
    pub stroke: Option<LegendBoxStroke>,
    /// The first point's shape and rotation, for a point-style legend
    /// ([`Series::legend_marker_style`]).
    pub point_style: Option<DatasetPointStyle>,
    pub rotation: f64,
}

/// The outline of a Chart.js legend box.
#[derive(Clone, Debug, PartialEq)]
pub struct LegendBoxStroke {
    pub color: Color,
    pub width: f64,
    /// The dataset's `borderDash` / `borderDashOffset` (Chart.js `lineDash`,
    /// `lineDashOffset`); empty for a solid outline.
    pub dash: Vec<f64>,
    pub dash_offset: f64,
    /// `borderCapStyle` / `borderJoinStyle` (Chart.js `lineCap`, `lineJoin`).
    pub cap: LineCap,
    pub join: LineJoin,
}

impl LegendBoxStroke {
    /// A solid outline with butt caps and miter joins.
    pub fn solid(color: Color, width: f64) -> Self {
        Self {
            color,
            width,
            dash: Vec::new(),
            dash_offset: 0.0,
            cap: LineCap::default(),
            join: LineJoin::default(),
        }
    }
}

/// Chart.js `labels.textAlign`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LegendTextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Chart.js legend layout: the legend box is fitted and drawn like Chart.js's `Legend`
/// element (`_fitRows` / `_fitCols` / `_draw`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChartJsLegend {
    /// `maxWidth` / `maxHeight`: the most the box may take. Chart.js's layout keeps a top or
    /// bottom legend as wide as its stack and a left or right one as tall, so only the
    /// other side is clipped.
    pub max_width: Option<f64>,
    pub max_height: Option<f64>,
    /// `fullSize` (default `true`): the box spans the canvas instead of the chart area.
    pub full_size: bool,
    pub text_align: LegendTextAlign,
    /// `labels.pointStyleWidth`: the point-style box width.
    pub point_style_width: Option<f64>,
    /// `rtl`: entries run right to left.
    pub rtl: bool,
    /// Pie-like charts: the outline of each category's box (dataset 0's arcs).
    pub category_strokes: Vec<Option<LegendBoxStroke>>,
    /// How far the canvas reaches past this view on the left, top, right and bottom. A
    /// Chart.js title is laid out around the chart's view, and a full-size legend still
    /// spans the whole canvas, title included.
    pub canvas_inset: (f64, f64, f64, f64),
    /// Displayed Chart.js titles and subtitles at the left or right, laid out around this
    /// view: they count among the left and right boxes that share `vBoxMaxWidth`.
    pub side_titles: usize,
    /// A legend that is not `fullSize`: the chart area's side it spans, once known. Chart.js
    /// refits such a box against the final chart area (the `fitBoxes` refit loop); the
    /// layout draws the chart once to learn that side and sets this for the final drawing.
    pub refit_extent: Option<f64>,
}

impl Default for ChartJsLegend {
    fn default() -> Self {
        Self {
            max_width: None,
            max_height: None,
            full_size: true,
            text_align: LegendTextAlign::Left,
            point_style_width: None,
            rtl: false,
            category_strokes: Vec::new(),
            canvas_inset: (0.0, 0.0, 0.0, 0.0),
            side_titles: 0,
            refit_extent: None,
        }
    }
}

/// Radar / polarArea の r スケール。既存の `AxisSpec` は cartesian 向けに
/// title/offset/grid を含むため再利用しない。cartesian の
/// `suggestedMin/suggestedMax/beginAtZero` と同じセマンティクス:
/// - `min` / `max`: hard override (データ範囲外でも従う)
/// - `suggested_min` / `suggested_max`: expand-only (データ範囲を広げる方向のみ)
/// - `begin_at_zero`: true でドメインに 0 を含める
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadialAxis {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub suggested_min: Option<f64>,
    pub suggested_max: Option<f64>,
    pub begin_at_zero: bool,
    /// Chart.js `grace`: room added past the resolved range before ticks are built.
    pub grace: Option<AxisGrace>,
}

/// Look of the grid rings or angle lines.
#[derive(Clone, Debug, PartialEq)]
pub struct RadialLines {
    pub display: bool,
    /// `None` uses the theme grid color (Chart.js `borderColor`, `rgba(0,0,0,0.1)`).
    pub color: Option<Color>,
    pub line_width: f64,
}

/// `scales.r.pointLabels`: the category labels around the scale.
#[derive(Clone, Debug, PartialEq)]
pub struct RadialPointLabels {
    pub display: bool,
    /// `None` uses the theme text color (Chart.js `color`, `#666`).
    pub color: Option<Color>,
    pub font_size: f64,
    /// `font.family` / `weight` / `style`, written as SVG font attributes.
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
    pub padding: f64,
    /// `centerPointLabels`: labels sit between the angle lines.
    pub centered: bool,
    pub backdrop: Option<Color>,
    pub backdrop_padding: f64,
}

/// Resolved Chart.js `radialLinear` options (`options.scales.r` of radar / polarArea).
#[derive(Clone, Debug, PartialEq)]
pub struct RadialScaleStyle {
    pub display: bool,
    /// `startAngle`, in degrees clockwise from the top.
    pub start_angle: f64,
    pub reverse: bool,
    /// `ticks`: tick generation (`stepSize`, `count`, `maxTicksLimit`, `precision`,
    /// `format`) and the label look (`display`, `color`, `font.size`).
    pub ticks: AxisTickOptions,
    /// `ticks.backdropColor` when `ticks.showLabelBackdrop` is on.
    pub tick_backdrop: Option<Color>,
    pub tick_backdrop_padding: f64,
    pub point_labels: RadialPointLabels,
    pub grid: RadialLines,
    /// `grid.circular`: rings are circles instead of polygons.
    pub circular: bool,
    pub angle_lines: RadialLines,
}

impl RadialScaleStyle {
    /// Chart.js defaults of the radar chart's `r` scale (the scale defaults).
    pub fn chartjs_radar() -> Self {
        RadialScaleStyle {
            display: true,
            start_angle: 0.0,
            reverse: false,
            ticks: AxisTickOptions::default(),
            tick_backdrop: Some(Color {
                r: 255,
                g: 255,
                b: 255,
                a: 0.75,
            }),
            tick_backdrop_padding: 2.0,
            point_labels: RadialPointLabels {
                display: true,
                color: None,
                font_size: 10.0,
                font_family: None,
                font_weight: None,
                font_style: None,
                padding: 5.0,
                centered: false,
                backdrop: None,
                backdrop_padding: 2.0,
            },
            grid: RadialLines {
                display: true,
                color: None,
                line_width: 1.0,
            },
            circular: false,
            angle_lines: RadialLines {
                display: true,
                color: None,
                line_width: 1.0,
            },
        }
    }

    /// Chart.js polarArea overrides: no angle lines or point labels, circular grid.
    pub fn chartjs_polar_area() -> Self {
        let mut style = Self::chartjs_radar();
        style.angle_lines.display = false;
        style.point_labels.display = false;
        style.circular = true;
        style
    }

    /// The defaults of a chart kind.
    pub fn for_kind(kind: &ChartKind) -> Self {
        if matches!(kind, ChartKind::PolarArea) {
            Self::chartjs_polar_area()
        } else {
            Self::chartjs_radar()
        }
    }
}

/// outlabeledPie / outlabeledDoughnut の引き出しラベル設定。
#[derive(Clone, Debug, PartialEq)]
pub struct OutlabelConfig {
    /// ラベルテキストテンプレート。%l=カテゴリ名, %v=値, %p=パーセント。
    pub text: String,
    /// ラベル文字色。
    pub color: Color,
    /// ラベル背景色。None = スライス色を使用。
    pub background: Option<Color>,
    /// 引き出し線の長さ(px)。外周からこの距離だけ外側へ伸びる。
    pub stretch: f64,
}

impl Default for OutlabelConfig {
    fn default() -> Self {
        OutlabelConfig {
            text: "%l\n%p%".to_string(),
            color: Color {
                r: 255,
                g: 255,
                b: 255,
                a: 1.0,
            },
            background: None,
            stretch: 40.0,
        }
    }
}

/// sankey リンクの配色モード。chartjs-chart-sankey の colorMode に対応。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SankeyColorMode {
    From,
    To,
    Gradient,
}

/// sankey の x 方向レイアウトモード。chartjs の modeX に対応。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SankeyModeX {
    Edge,
    Even,
}

/// sankey のノードサイズ算出方式。chartjs の size に対応(max=既定)。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SankeySize {
    Min,
    Max,
}

/// GeoJSON geometry retained in the chart IR until projection/layout.
#[derive(Clone, Debug, PartialEq)]
pub enum GeoGeometry {
    Point([f64; 2]),
    MultiPoint(Vec<[f64; 2]>),
    LineString(Vec<[f64; 2]>),
    MultiLineString(Vec<Vec<[f64; 2]>>),
    Polygon(Vec<Vec<[f64; 2]>>),
    MultiPolygon(Vec<Vec<Vec<[f64; 2]>>>),
    GeometryCollection(Vec<GeoGeometry>),
}

impl GeoGeometry {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Point(_) => "Point",
            Self::MultiPoint(_) => "MultiPoint",
            Self::LineString(_) => "LineString",
            Self::MultiLineString(_) => "MultiLineString",
            Self::Polygon(_) => "Polygon",
            Self::MultiPolygon(_) => "MultiPolygon",
            Self::GeometryCollection(_) => "GeometryCollection",
        }
    }
}

/// A validated GeoJSON feature and its resolved choropleth fill.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoFeature {
    pub geometry: Option<GeoGeometry>,
    pub fill: Option<Color>,
}

/// One of the projection types accepted by the Vega-Lite v6 schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeoProjectionType {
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

/// Projection settings shared by the native and WASM render paths.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoProjection {
    pub projection_type: GeoProjectionType,
    pub center: Option<[f64; 2]>,
    pub rotate: Option<[f64; 3]>,
    pub clip_angle: Option<f64>,
    pub clip_extent: Option<[[f64; 2]; 2]>,
    pub parallels: Option<[f64; 2]>,
    pub point_radius: f64,
    pub precision: Option<f64>,
    pub scale: Option<f64>,
    pub translate: Option<[f64; 2]>,
    pub reflect_x: bool,
    pub reflect_y: bool,
    /// Set where `scale` and `translate` place a map that other marks share.
    pub view: Option<VegaMapView>,
}

/// The view that a map and the marks on it were placed in. A view of another size moves and
/// scales all of them together, as if the map had been fitted to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VegaMapView {
    pub size: [f64; 2],
    pub place: VegaMapPlace,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaMapPlace {
    /// Fills one side of the view at least. Holds the size of what the map has to show.
    Fitted([f64; 2]),
    /// In the middle of these sides, whatever the size of the view.
    Centered([bool; 2]),
    /// Where the spec says.
    Fixed,
}

impl VegaMapView {
    /// The scale and the move that turn a pixel of the view the map was placed in into one of
    /// a view of this `size`.
    pub(crate) fn placed_in(self, size: [f64; 2]) -> (f64, [f64; 2]) {
        let (scale, moves) = match self.place {
            VegaMapPlace::Fixed => return (1.0, [0.0, 0.0]),
            VegaMapPlace::Centered(sides) => (1.0, sides),
            VegaMapPlace::Fitted(content) => {
                let scale = (size[0] / content[0]).min(size[1] / content[1]);
                (if scale.is_finite() { scale } else { 1.0 }, [true; 2])
            }
        };
        let offset = [0, 1].map(|side| {
            if moves[side] {
                size[side] / 2.0 - self.size[side] / 2.0 * scale
            } else {
                0.0
            }
        });
        (scale, offset)
    }
}

impl Default for GeoProjection {
    fn default() -> Self {
        Self {
            projection_type: GeoProjectionType::EqualEarth,
            center: None,
            rotate: None,
            clip_angle: None,
            clip_extent: None,
            parallels: None,
            point_radius: 4.5,
            precision: None,
            scale: None,
            translate: None,
            reflect_x: false,
            reflect_y: false,
            view: None,
        }
    }
}

/// Constant styling shared by all GeoJSON features.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GeoShapeStyle {
    /// The color of the features fills only the points and polygons if they are `filled`, and
    /// is that of the outlines otherwise.
    pub outlined: bool,
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub stroke_width: f64,
}

impl GeoShapeStyle {
    /// The color that `encoding.color` sets.
    #[cfg_attr(not(feature = "vegalite"), allow(dead_code))]
    pub(crate) fn painted(&mut self) -> &mut Option<Color> {
        if self.outlined {
            &mut self.stroke
        } else {
            &mut self.fill
        }
    }
}

/// GeoJSON data and projection settings for a Vega-Lite geoshape mark.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoShape {
    pub features: Vec<GeoFeature>,
    pub projection: GeoProjection,
    pub style: GeoShapeStyle,
}

/// Image URLs may be shared by every record (`encoding.url.value`) or vary per record.
#[derive(Clone, Debug, PartialEq)]
pub enum VegaImageUrls {
    Constant(Arc<str>),
    PerPoint(Vec<Arc<str>>),
}

impl VegaImageUrls {
    /// Return the retained URL for a point without copying its contents.
    pub fn get(&self, index: usize) -> Option<Arc<str>> {
        match self {
            Self::Constant(href) => Some(Arc::clone(href)),
            Self::PerPoint(hrefs) => hrefs.get(index).cloned(),
        }
    }
}

/// Vega-Lite image references retained for SVG output. URLs are never fetched by the core.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaImageData {
    pub urls: VegaImageUrls,
    pub width: f64,
    pub height: f64,
}

/// Horizontal alignment for Vega-Lite text marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VegaTextAlign {
    Left,
    Center,
    Right,
}

/// Vertical text baseline used by Scene and renderer backends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextBaseline {
    Alphabetic,
    Top,
    #[default]
    Middle,
    Bottom,
}

/// One resolved Vega-Lite text label.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaTextMark {
    pub point: Point,
    /// The label; `\n` separates lines (from `mark.lineBreak` or an array value).
    pub text: String,
    /// Distance between line baselines (`mark.lineHeight`, Vega's default `size + 2`).
    pub line_height: f64,
    /// `mark.limit`: the widest a line may be, in px, before it is truncated.
    pub limit: Option<f64>,
    /// `mark.ellipsis` closing a truncated line; `…` when unset.
    pub ellipsis: Option<String>,
    pub fill: Color,
    pub size: f64,
    pub align: VegaTextAlign,
    pub baseline: TextBaseline,
    pub angle: Option<f64>,
    pub dx: f64,
    pub dy: f64,
    /// `mark.xOffset` and `mark.yOffset`, which move the text without turning with it.
    pub offset: [f64; 2],
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
}

/// Resolved labels for a Vega-Lite `mark: "text"` unit.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaTextData {
    pub marks: Vec<VegaTextMark>,
}

/// Whisker extent rule for a Vega-Lite boxplot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaBoxPlotExtent {
    Tukey { coefficient: f64 },
    MinMax,
}

/// Resolved quartiles, observed whisker endpoints, and raw outliers for one group.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaBoxPlotSummary {
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub whisker_low: Option<f64>,
    pub whisker_high: Option<f64>,
    pub data_min: f64,
    pub data_max: f64,
    pub outliers: Vec<f64>,
}

/// Measurement direction resolved from Vega-Lite's quantitative position channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VegaBoxPlotOrient {
    Horizontal,
    Vertical,
}

/// One first-seen position/color/detail combination in a Vega-Lite boxplot.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaBoxPlotGroup {
    pub category_index: Option<usize>,
    pub color_label: Option<String>,
    pub detail_label: Option<String>,
    pub color: Color,
    /// Encoded box and median length, which overrides the component sizes.
    pub size: Option<f64>,
    /// Encoded opacity, which overrides the component opacities.
    pub opacity: Option<f64>,
    pub point_count: usize,
    pub summary: VegaBoxPlotSummary,
}

/// Resolved data and style for the Vega-Lite `boxplot` composite mark.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaBoxPlotData {
    pub orient: VegaBoxPlotOrient,
    pub categories: Vec<String>,
    /// Color domain in scale order; empty without a color field.
    pub color_categories: Vec<String>,
    /// Colors of `color_categories`; the default palette when empty.
    pub category_colors: Vec<Color>,
    pub groups: Vec<VegaBoxPlotGroup>,
    pub has_category: bool,
    pub extent: VegaBoxPlotExtent,
    pub style: VegaBoxPlotStyle,
}

/// Resolved component styles for a Vega-Lite boxplot.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaBoxPlotStyle {
    pub clip: bool,
    /// Median fill when the box has no height. `None` uses the group color.
    pub flat_median_fill: Option<Color>,
    pub box_part: VegaBoxPlotPartStyle,
    pub median_part: VegaBoxPlotPartStyle,
    pub outliers_part: VegaBoxPlotPartStyle,
    pub rule_part: VegaBoxPlotPartStyle,
    pub ticks_part: VegaBoxPlotPartStyle,
}

/// Resolved style of one Vega-Lite boxplot component.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaBoxPlotPartStyle {
    pub visible: bool,
    /// `None` uses the group color for the box and draws no fill for the other components.
    pub fill: Option<Color>,
    /// `None` uses the group color for outliers and draws no outline for the other components.
    pub stroke: Option<Color>,
    pub stroke_width: f64,
    pub stroke_dash: Vec<f64>,
    /// Opacity of a group without an opacity encoding.
    pub opacity: f64,
    /// Box, median, or end tick length, or outlier area. `None` lets end ticks span the band.
    pub size: Option<f64>,
}

/// Vega-Lite composite mark kind represented by `ChartKind::ErrorMark`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ErrorMarkKind {
    ErrorBar,
    ErrorBand,
}

/// Axis direction along which the measured range is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ErrorMarkOrient {
    Horizontal,
    Vertical,
}

/// Independent coordinate for one error range. Category stores its first-seen index,
/// temporal stores Unix milliseconds, and quantitative stores the numeric value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ErrorPosition {
    FullAxis,
    Category(usize),
    Quantitative(f64),
    Temporal(i64),
}

/// One normalized range point; `series_index` indexes `ChartSpec.series`.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorRangePoint {
    pub series_index: usize,
    pub detail: Option<String>,
    pub position: ErrorPosition,
    pub center: f64,
    pub lower: f64,
    pub upper: f64,
}

/// Resolved error-mark data and component styling stored outside generic `Series`.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorMarkData {
    pub kind: ErrorMarkKind,
    pub orient: ErrorMarkOrient,
    pub ranges: Vec<ErrorRangePoint>,
    pub style: ErrorMarkStyle,
}

/// Mark-wide properties and resolved styles for each composite component.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorMarkStyle {
    pub opacity: f64,
    pub clip: bool,
    pub rule: ErrorPartStyle,
    pub ticks: ErrorPartStyle,
    pub band: ErrorPartStyle,
    pub borders: ErrorPartStyle,
    pub interpolation: ErrorBandInterpolation,
    pub tension: f64,
}

/// One coordinate used by a Vega-Lite `rule` endpoint. Full-axis edges are used only by
/// width/height-spanning rules; data coordinates retain their axis type for layout mapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaRulePosition {
    /// Where the scale puts the first value of its domain: the start of a band, or one side
    /// of a time scale. Both ends of the rule have a field on this axis.
    DomainStart,
    FullAxisStart,
    /// The center of the plot area on an axis without an explicit position channel.
    FullAxisCenter,
    FullAxisEnd,
    /// Zero on a quantitative axis, or the first value of a domain without it. It does not
    /// count as data.
    Baseline,
    Category(usize),
    Quantitative(f64),
    Temporal(i64),
}

/// One resolved Vega-Lite rule segment.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaRuleSegment {
    pub x1: VegaRulePosition,
    pub y1: VegaRulePosition,
    pub x2: VegaRulePosition,
    pub y2: VegaRulePosition,
    pub color: Color,
    /// The color of the outline of a rectangle that has one ([`VegaBarLook::stroke_width`]).
    pub stroke: Color,
}

/// How a [`VegaRuleData`] segment is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum VegaRuleShape {
    /// `mark: "rule"`: a stroked line from `(x1, y1)` to `(x2, y2)`.
    #[default]
    Line,
    /// Ranged `bar` / `rect` (`x2` / `y2`): a filled rectangle spanning both endpoints.
    /// A category endpoint covers its band (`AxisSpec::band_padding`), and a missing channel
    /// spans `whole_share` of the axis. A quantitative or temporal axis without its secondary
    /// channel (`x_ranged` / `y_ranged` false) is `continuous_size` pixels thick.
    Rect {
        continuous_size: f64,
        /// The part of the axis that a missing channel spans: bars leave a tenth free.
        whole_share: f64,
        x_ranged: bool,
        y_ranged: bool,
        /// Gap in pixels between adjacent binned (`bin: "binned"`) x / y ranges:
        /// Vega-Lite's `binSpacing`. `None` on an axis without bins.
        x_spacing: Option<f64>,
        y_spacing: Option<f64>,
    },
}

/// Resolved coordinates and styles for a Vega-Lite `mark: "rule"` unit, or a ranged
/// `bar` / `rect` unit drawn with [`VegaRuleShape::Rect`].
#[derive(Clone, Debug, PartialEq)]
pub struct VegaRuleData {
    pub x_categories: Vec<String>,
    pub y_categories: Vec<String>,
    pub segments: Vec<VegaRuleSegment>,
    pub stroke_width: f64,
    pub stroke_dash: Vec<f64>,
    pub clip: bool,
    pub shape: VegaRuleShape,
    pub look: VegaBarLook,
    /// Bars side by side over a unit of time.
    pub slots: Option<VegaRuleSlots>,
    /// The segments in the order they are painted in. Empty for their own order.
    pub paint_order: Vec<usize>,
}

/// The places of bars that share a unit of time or a category, across their values.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaRuleSlots {
    /// The place of each segment.
    pub places: Vec<usize>,
    pub count: usize,
    /// How long the unit lasts in milliseconds. `None` where the bars share the band of a
    /// category.
    pub length: Option<f64>,
}

impl VegaRuleSlots {
    /// The way from the start of the unit to both sides of a segment: milliseconds of a time,
    /// of which a tenth stays free on both sides, or parts of a band.
    pub fn sides(&self, segment: usize) -> (f64, f64) {
        let place = self.places.get(segment).copied().unwrap_or(0) as f64;
        let count = self.count.max(1) as f64;
        let side = |place: f64| match self.length {
            Some(length) => (0.1 + place * 0.8 / count) * length,
            None => place / count,
        };
        (side(place), side(place + 1.0))
    }
}

/// Orientation of a Vega-Lite `tick` mark. Horizontal ticks use width for their length;
/// vertical ticks use height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VegaTickOrient {
    #[default]
    Horizontal,
    Vertical,
}

/// One resolved position for a Vega-Lite tick mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaTickPosition {
    /// Position channel omitted; use the center of the orthogonal plot dimension.
    Center,
    /// A constant place in the view, without a scale.
    Fixed(VegaFixedPosition),
    Category(usize),
    Quantitative(f64),
    Temporal(i64),
    /// The middle of a time unit, from its start to its end.
    Unit(i64, i64),
    /// The middle of a bin, from its start to its end.
    Bin(f64, f64),
}

impl VegaTickPosition {
    /// The places on the scale that the tick takes up.
    pub(crate) fn on_scale(self) -> impl Iterator<Item = ErrorPosition> {
        let (start, end) = match self {
            Self::Center | Self::Fixed(_) => (ErrorPosition::FullAxis, None),
            Self::Category(index) => (ErrorPosition::Category(index), None),
            Self::Quantitative(value) => (ErrorPosition::Quantitative(value), None),
            Self::Temporal(value) => (ErrorPosition::Temporal(value), None),
            Self::Unit(start, end) => (
                ErrorPosition::Temporal(start),
                Some(ErrorPosition::Temporal(end)),
            ),
            Self::Bin(start, end) => (
                ErrorPosition::Quantitative(start),
                Some(ErrorPosition::Quantitative(end)),
            ),
        };
        std::iter::once(start).chain(end)
    }
}

/// Length of one tick. A scaled fraction is mapped to the plot's tick-size range at layout time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VegaTickSize {
    Default,
    Pixels(f64),
    Scaled(f64),
}

/// One resolved Vega-Lite tick record.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaTickMark {
    pub x: VegaTickPosition,
    pub y: VegaTickPosition,
    pub size: VegaTickSize,
    pub fill: Color,
}

/// Resolved data and styles for a Vega-Lite `mark: "tick"` unit.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaTickData {
    pub x_categories: Vec<String>,
    pub y_categories: Vec<String>,
    pub marks: Vec<VegaTickMark>,
    pub orient: VegaTickOrient,
    /// Vega-Lite finds no orientation for a single discrete channel: the ticks then run
    /// across the whole view.
    pub spans_view: bool,
    /// Whether ticks along bins that the data lists can be shorter than the shortest band.
    pub keeps_short_bins: bool,
    /// The share of the view that ticks without a channel along them take.
    pub view_share: f64,
    pub thickness: f64,
}

/// Resolved style for one rule, cap, band, or boundary component.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorPartStyle {
    pub visible: bool,
    /// How thick the ticks are across their length.
    pub thickness: Option<f64>,
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub stroke_width: Option<f64>,
    pub opacity: Option<f64>,
    pub size: Option<f64>,
    pub stroke_dash: Vec<f64>,
}

/// Vega-Lite v6 interpolation methods for errorband paths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ErrorBandInterpolation {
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
    /// d3 `curveCatmullRom` with `tension` as its alpha.
    CatmullRom,
    Natural,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChartKind {
    Bar {
        horizontal: bool,
        /// index 軸 stacked: 配置(同スロット vs dodge)
        placement_stacked: bool,
        /// Chart.js slot rules (`_getStacks`; index scale `stacked` not `false`): bars naming
        /// the same `stack` id share a slot, and bars without one keep their own unless
        /// `placement_stacked` groups every raw id. Overlapping bars paint last to first.
        group_explicit_stacks: bool,
        /// Chart.js value scale `stacked` left unset (`isStacked`): only series that name a
        /// `stack` id stack their values; a series without one stands alone from zero.
        /// Only meaningful with `value_stacked`.
        implicit_value_stacks: bool,
        /// 値軸 stacked: 値累積・値域計算
        value_stacked: bool,
    },
    Line {
        /// 積み上げ area。Vega-Lite の mark:"area" + color channel で既定 true
        /// (encoding.y.stack: null で false)。Chart.js フロントエンドでは値軸の
        /// `scales.<axis>.stacked` がこのフラグを制御する。
        stacked: bool,
        /// 積み上げ時に欠損データをその系列の line geometry で gap として扱う。
        /// Chart.js は true、欠損を0値として帯を保つ Vega-Lite stacked area は false。
        stacked_missing_values_are_gaps: bool,
        /// Draw every series' area, then every line, then every point (Vega-Lite's
        /// `point` / `line` overlays are layers). Off, each series draws its own area, line
        /// and points before the next (Chart.js datasets).
        layered_overlays: bool,
        /// Chart.js `isStacked` with the value scale's `stacked` unset: only the datasets
        /// that name a `stack` id stack ([`ChartSpec::series_value_stacked`]).
        implicit_stacks: bool,
    }, // area/tension は Series 側
    /// Vega-Lite `trail` mark。点ごとの幅は `Series.trail_widths`。
    Trail,
    Pie {
        cutout: PieCutout,
        dataset_options: Vec<PieGeometryOptions>,
        /// Resolved starting angle in radians. Zero begins at 12 o'clock.
        rotation_rad: f64,
        /// Resolved clockwise sweep in radians.
        circumference_rad: f64,
        /// Vega-Lite `arc` geometry. `Some` draws the slices as Vega does (radius
        /// `min(width, height) / 2`, no slice outline, d3-shape arc paths) and ignores the
        /// Chart.js `cutout`, `dataset_options`, rotation and circumference.
        vega: Option<VegaArcGeometry>,
    }, // zero cutout = pie, positive cutout = doughnut
    Scatter, // 線形 x × 線形 y。点データ(Series.points)を使う
    Bubble,  // scatter と同じ枠組み。半径は point.r(第3次元)を使う
    Square,  // Vega-Lite square mark。scatter と同じ軸で正方形マーカーを描く
    Radar,   // 極座標。カテゴリ=スポーク、系列ごとに多角形を重ねる
    /// 共有カテゴリ x・線形 y に bar+line を重ねる。種別は Series.series_type。
    Mixed {
        /// Chart.js `indexAxis: "y"`: categories run down the y axis and values along x.
        horizontal: bool,
        /// Bars with one stack id share a slot (Chart.js index-scale `stacked`).
        placement_stacked: bool,
        /// Chart.js slot rules (`_getStacks`; index scale `stacked` not `false`): bars naming
        /// the same `stack` id share a slot, and bars without one keep their own unless
        /// `placement_stacked` groups every raw id. Overlapping bars paint last to first.
        group_explicit_stacks: bool,
        /// Chart.js value scale `stacked` left unset (`isStacked`): only series that name a
        /// `stack` id stack their values; a series without one stands alone from zero.
        /// Only meaningful with `value_stacked`.
        implicit_value_stacks: bool,
        /// Datasets with one stack id on one value axis accumulate (value-scale `stacked`).
        value_stacked: bool,
    },
    /// chartjs-chart-matrix の matrix。scatter と同じ 2 軸の上に、データごとの矩形を描く。
    /// `cells[s][i]` が `series[s].points[i]` の矩形。
    MatrixCells(Vec<Vec<MatrixCell>>),
    Matrix {
        color_lo: Color, // min 値のセル色（白固定）
        color_hi: Color, // max 値のセル色（backgroundColor 由来）
    },
    /// Vega-Lite `mark: "rect"` (ヒートマップ)。
    /// scale 解決済み色を per-cell で持つ純粋 grid。`None` セルは描画スキップ(透過)。
    /// x_labels/y_labels は categories/series 経由ではなくここに直接持ち、layout 側は
    /// この variant の情報だけで描画する(既存 ChartKind::Matrix パスを触らないため)。
    VegaRect {
        /// 列ラベル(横軸カテゴリ)、first-seen 順。
        x_labels: Vec<String>,
        /// 行ラベル(縦軸カテゴリ)、first-seen 順。
        y_labels: Vec<String>,
        /// cells[row][col] = 解決済み Color または None(欠損/skip)。
        /// row: y_labels の index、col: x_labels の index。
        cells: Vec<Vec<Option<Color>>>,
    },
    /// Vega-Lite `mark: "geoshape"` with inline GeoJSON features.
    GeoShape {
        data: Box<GeoShape>,
    },
    /// Vega-Lite `mark: "image"`; external resources remain SVG references.
    VegaImage(Box<VegaImageData>),
    /// Vega-Lite `mark: "text"` positioned at quantitative x/y coordinates.
    VegaText(Box<VegaTextData>),
    /// Vega-Lite `errorbar` / `errorband` normalized range mark.
    ErrorMark(Box<ErrorMarkData>),
    /// Vega-Lite `rule` primitive mark with typed Cartesian endpoints.
    VegaRule(Box<VegaRuleData>),
    /// Vega-Lite `tick` primitive mark for strip plots.
    VegaTick(Box<VegaTickData>),
    /// Vega-Lite `boxplot` composite mark with dedicated statistics and layout.
    VegaBoxPlot(Box<VegaBoxPlotData>),
    /// Recursive Vega-Lite `layer` / `concat` composition root.
    VegaComposition(Box<VegaCompositionNode>),
    /// QuickChart 互換の progress バー。軸なし水平バー。
    /// series[0].values=各バーの値、series.get(1).values=per-bar max(省略時100)。
    Progress,
    /// QuickChart 互換の violin。カテゴリごとの生サンプルからKDEを計算する。
    Violin {
        horizontal: bool,
    },
    /// chartjs-chart-boxplot 互換の boxplot。カテゴリごとのサンプル配列から統計を計算する。
    BoxPlot,
    /// QuickChart 互換のスパークライン。軸・ラベル・凡例なしのミニマル折れ線。
    Sparkline,
    /// Chart.js v4 polarArea: 角度等分・半径が値に比例する極座標チャート。
    PolarArea,
    /// QuickChart radialGauge: 全円。値まで塗りつぶす弧 + トラック + 中央値テキスト。
    /// series[0].values[0]=値、series[0].fill[0]=塗り色。スカラ構造値はここに持つ。
    RadialGauge {
        min: f64,
        max: f64,
        track: Color,
        inner_ratio: f64, // centerPercentage/100
        rounded: bool,
        display_text: bool,
        /// centerArea.fontSize の上書き(px)。None なら内径比で自動算出。
        center_font_size: Option<f64>,
    },
    /// QuickChart gauge: 半円。color zone(series[0].values=累積閾値, series[0].fill=ゾーン色)
    /// + 針 + 値ラベル。value=針値、min=下端(max は閾値末尾)。
    Gauge {
        value: f64,
        min: f64,
        needle: Color,
        label: bool,        // valueLabel.display
        label_color: Color, // valueLabel.color
        label_bg: Color,    // valueLabel.backgroundColor
    },
    /// QuickChart 互換の outlabeledPie / outlabeledDoughnut。
    /// 各スライスから円外側へ引き出し線を描き、ラベルを外に配置する。
    OutlabeledPie {
        donut_ratio: f64,
        outlabel: OutlabelConfig,
    },
    /// chartjs-chart-treemap 5 の treemap。階層データ(series[0].tree)を plugin と同じ
    /// squarify で分割して描く。
    Treemap(Box<TreemapStyle>),
    /// QuickChart / chartjs-chart-wordcloud 互換のワードクラウド。
    /// 単語の重要度をフォントサイズで表現し、d3-cloud の手順で重ならないように置く。
    WordCloud {
        entries: Vec<WordEntry>,
        layout: WordCloudLayout,
    },
    /// QuickChart / chartjs-chart-sankey 互換の sankey。ノード間フロー量を帯幅で表す。
    /// データは series[0].links に持つ。設定値は kind に保持(Gauge 同様)。
    Sankey {
        color_from: Color,
        color_to: Color,
        color_mode: SankeyColorMode,
        /// リンク塗りの不透明度(0.0–1.0)。chartjs default 0.5。
        alpha: f32,
        node_width: f64,
        node_padding: f64,
        mode_x: SankeyModeX,
        size: SankeySize,
        border: Color,
        border_width: f64,
        label_color: Color,
        /// ノードID→表示ラベル上書き。未登録は ID をそのまま表示。
        labels: std::collections::HashMap<String, String>,
        /// ノードID→priority(列内ソートキー)。空なら priority レイアウト無効。
        priority: std::collections::HashMap<String, f64>,
        /// ノードID→列番号(手動 x 指定)。
        columns: std::collections::HashMap<String, usize>,
    },
}

/// 視覚トークンのテーマ。`options.theme` で上書きできる解決済みの値。
/// `Default` は現行の描画定数と**完全一致**する（テーマ未指定時の byte 一致を保証）。
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// 系列/スライスの自動配色に使う巡回パレット。
    pub palette: Vec<Color>,
    /// カスタムパレットが指定されているかどうか。
    pub is_custom_palette: bool,
    /// グリッド線の色。
    pub grid_color: Color,
    /// テキスト/インクの色。
    pub text_color: Color,
    /// キャンバス背景色。None は背景なし(現行挙動)。
    pub background: Option<Color>,
    /// ラベル基準フォントサイズ(px)。タイトルは固定。
    pub font_size: f64,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            palette: crate::palette::PALETTE.to_vec(),
            is_custom_palette: false,
            grid_color: Color {
                r: 224,
                g: 224,
                b: 224,
                a: 1.0,
            },
            text_color: Color {
                r: 102,
                g: 102,
                b: 102,
                a: 1.0,
            },
            background: None,
            font_size: 12.0,
        }
    }
}

/// デシメーションアルゴリズム（Chart.js 互換）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimationAlgorithm {
    MinMax,
    Lttb,
}

/// options.plugins.decimation の解決済み設定。
/// 内部拡張の既定は自動オン。Chart.js frontend は line の適用条件を確認し、
/// 現行の parsed 入力では enabled=false へ解決する。sparkline/他 DSL は従来どおり。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Decimation {
    pub enabled: bool,
    pub algorithm: DecimationAlgorithm,
    /// lttb の目標サンプル数。None なら論理プロット幅px。
    pub samples: Option<f64>,
    /// 間引き発動の点数しきい値。None なら論理プロット幅px × 4。
    pub threshold: Option<f64>,
}

impl Default for Decimation {
    fn default() -> Self {
        Decimation {
            enabled: true,
            algorithm: DecimationAlgorithm::MinMax,
            samples: None,
            threshold: None,
        }
    }
}

/// Effective Vega-Lite scale resolution on one composition node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VegaResolutionMode {
    Shared,
    Independent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VegaCompositionResolve {
    pub x_scale: VegaResolutionMode,
    pub y_scale: VegaResolutionMode,
    pub color_scale: VegaResolutionMode,
    pub size_scale: VegaResolutionMode,
    pub opacity_scale: VegaResolutionMode,
    pub x_axis: VegaResolutionMode,
    pub y_axis: VegaResolutionMode,
    pub color_legend: VegaResolutionMode,
    pub size_legend: VegaResolutionMode,
}

/// Resolved Vega-Lite scale domain. Category order is significant and remains first-seen.
#[derive(Clone, Debug, PartialEq)]
pub enum VegaScaleDomain {
    Categories(Vec<String>),
    Numeric { min: f64, max: f64 },
    Temporal { min_millis: i64, max_millis: i64 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaLeafScaleDomains {
    pub x: Option<VegaScaleDomain>,
    pub y: Option<VegaScaleDomain>,
    pub color: Option<VegaScaleDomain>,
    pub size: Option<VegaScaleDomain>,
    pub opacity: Option<VegaScaleDomain>,
}

/// Fully parsed unit chart plus the scale context inherited from its composition ancestors.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaCompositionLeaf {
    pub path: String,
    /// The chart of the leaf, without a title and legends of its own.
    pub spec: Box<ChartSpec>,
    pub title: Option<Box<VegaTitle>>,
    pub scales: VegaLeafScaleDomains,
    pub legends: VegaNodeLegends,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VegaLayerNode {
    pub path: String,
    pub children: Vec<VegaCompositionNode>,
    /// The size of the view that all children share.
    pub width: f64,
    pub height: f64,
    pub title: Option<Box<VegaTitle>>,
    pub background: Option<Color>,
    pub view_box: Option<Box<VegaViewBox>>,
    pub resolve: VegaCompositionResolve,
    pub legends: VegaNodeLegends,
}

/// A setting for the rows and one for the columns of a grid of views.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaRowCol<T> {
    pub row: T,
    pub column: T,
}

/// How the views of a grid line up along one direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VegaGridAlign {
    /// Like `Each`, but the room for what is drawn before a view is its own.
    None,
    /// Every row or column is as large as its largest view.
    #[default]
    Each,
    /// All rows or columns are as large as the largest view.
    All,
}

/// How a concatenation places its views: the `layout` of a Vega group.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VegaGridLayout {
    /// The views in a row before the next one starts. `None` is a single row.
    pub columns: Option<std::num::NonZeroUsize>,
    pub align: VegaRowCol<VegaGridAlign>,
    pub spacing: VegaRowCol<f64>,
    pub center: VegaRowCol<bool>,
    /// Whether the views are placed by their own size, without what is drawn around them.
    pub flush: bool,
}

impl VegaGridLayout {
    /// The views per row when there are `views` in all: at most `views`, however many
    /// columns the spec asks for.
    pub fn columns_of(&self, views: usize) -> usize {
        self.columns
            .map_or(views, |columns| columns.get().min(views))
            .max(1)
    }

    pub fn is_row(&self) -> bool {
        self.columns.is_none()
    }

    pub fn is_column(&self) -> bool {
        self.columns.is_some_and(|columns| columns.get() == 1)
    }

    /// The width and height of views of the given sizes side by side, without the spacing.
    /// The last row and column end where their views do.
    pub fn span(&self, sizes: &[(f64, f64)]) -> (f64, f64) {
        let columns = self.columns_of(sizes.len());
        let mut widths = vec![0.0_f64; columns.min(sizes.len())];
        let mut heights = vec![0.0_f64; sizes.len().div_ceil(columns)];
        for (view, &(width, height)) in sizes.iter().enumerate() {
            let (row, column) = (view / columns, view % columns);
            widths[column] = widths[column].max(width);
            heights[row] = heights[row].max(height);
        }
        let total = |align, center, lengths: &[f64]| match align {
            VegaGridAlign::All => {
                let largest = lengths.iter().copied().fold(0.0, f64::max);
                let last = lengths.last().copied().unwrap_or(0.0);
                let before = if center { (largest - last) / 2.0 } else { 0.0 };
                lengths.len().saturating_sub(1) as f64 * largest + before + last
            }
            VegaGridAlign::None | VegaGridAlign::Each => lengths.iter().sum(),
        };
        (
            total(self.align.column, self.center.column, &widths),
            total(self.align.row, self.center.row, &heights),
        )
    }

    /// The spacing between all columns and between all rows of `views` views.
    pub fn gaps(&self, views: usize) -> (f64, f64) {
        let columns = self.columns_of(views);
        let gaps = |count: usize| count.saturating_sub(1) as f64;
        (
            self.spacing.column * gaps(columns.min(views)),
            self.spacing.row * gaps(views.div_ceil(columns)),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VegaConcatNode {
    pub path: String,
    pub children: Vec<VegaCompositionNode>,
    pub width: f64,
    pub height: f64,
    /// Whether the views of a single row or column have one common length across it, which
    /// Vega-Lite gives the concatenation too. Legends in a corner stand in a view of that
    /// length.
    pub has_common_side: bool,
    pub layout: VegaGridLayout,
    pub facet: Option<Box<VegaFacet>>,
    pub title: Option<Box<VegaTitle>>,
    pub background: Option<Color>,
    pub resolve: VegaCompositionResolve,
    pub legends: VegaNodeLegends,
}

/// A row and column of views that differ only in their data (Vega-Lite's `facet`), with the
/// headers around them. The node's children are the views that have data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegaFacet {
    /// The child in each cell of the grid, row by row. A cell without data stays empty.
    pub cells: Vec<Option<usize>>,
    /// One header for each row of views.
    pub row: Option<VegaFacetHeader>,
    /// One header for each column of views.
    pub column: Option<VegaFacetHeader>,
    /// One header for each view.
    pub facet: Option<VegaFacetHeader>,
}

/// The names of the rows, columns or views of a facet.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaFacetHeader {
    pub title: Option<VegaHeaderText>,
    pub label: VegaHeaderText,
    /// Whether rows and columns show their labels beside the grid.
    pub has_labels: bool,
}

/// The texts of a facet header and how they look.
#[derive(Clone, Debug, PartialEq)]
pub struct VegaHeaderText {
    /// The title, or one label for each row, column or view. Line breaks start new lines.
    pub texts: Vec<String>,
    /// From one line to the next. `None` is 2 pixels more than the font size.
    pub line_height: Option<f64>,
    pub orient: Option<VegaHeaderOrient>,
    pub anchor: ChartJsTitleAlign,
    /// In degrees. `None` runs the text along the views.
    pub angle: Option<f64>,
    pub align: Option<VegaTextAlign>,
    pub baseline: Option<TextBaseline>,
    pub color: Color,
    pub font_size: f64,
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
    /// The most pixels a text may take. 0 is no limit.
    pub limit: f64,
    /// Distance from what the text stands beside.
    pub padding: f64,
}

/// The side of the views that a header stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VegaHeaderOrient {
    Top,
    Bottom,
    Left,
    Right,
}

/// Recursive Vega-Lite composition tree. Unit marks retain their existing chart IR.
#[derive(Clone, Debug, PartialEq)]
pub enum VegaCompositionNode {
    Unit(Box<VegaCompositionLeaf>),
    Layer(Box<VegaLayerNode>),
    Concat(Box<VegaConcatNode>),
}

impl VegaCompositionNode {
    /// The title of this node. A layer without one shows the first of its children's.
    pub fn title(&self) -> Option<&VegaTitle> {
        match self {
            Self::Unit(leaf) => leaf.title.as_deref(),
            Self::Layer(layer) => layer
                .title
                .as_deref()
                .or_else(|| layer.children.iter().find_map(Self::title)),
            Self::Concat(concat) => concat.title.as_deref(),
        }
    }

    /// The legends drawn around this node.
    pub fn legends(&self) -> &VegaNodeLegends {
        match self {
            Self::Unit(leaf) => &leaf.legends,
            Self::Layer(layer) => &layer.legends,
            Self::Concat(concat) => &concat.legends,
        }
    }

    pub fn legends_mut(&mut self) -> &mut VegaNodeLegends {
        match self {
            Self::Unit(leaf) => &mut leaf.legends,
            Self::Layer(layer) => &mut layer.legends,
            Self::Concat(concat) => &mut concat.legends,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartSpec {
    pub kind: ChartKind,
    pub series: Vec<Series>,
    pub categories: Vec<String>,
    pub x_positions: XPositions,
    pub y_positions: XPositions,
    pub x_axis: AxisSpec,
    pub y_axis: AxisSpec,
    pub legend: LegendPos,
    pub legend_options: LegendOptions,
    pub legend_title: Option<String>,
    /// Legacy shared title channel used by Vega-Lite and native `ChartSpec` callers.
    pub title: Option<String>,
    /// Independent Chart.js title plugin configuration.
    pub chartjs_title: Option<ChartJsTitle>,
    /// Independent Chart.js subtitle plugin configuration.
    pub chartjs_subtitle: Option<ChartJsTitle>,
    pub width: f64,
    pub height: f64,
    pub size_mode: SizeMode,
    /// The image around a Vega-Lite unit view: the canvas is fitted to everything drawn and
    /// `padding` is added. `None` keeps the margins of the chart's own layout.
    pub view_frame: Option<ViewFrame>,
    /// The rectangle behind a Vega-Lite view (`config.view`, `view`).
    pub view_box: Option<Box<VegaViewBox>>,
    /// Vega-Lite `mark.clip`: cut the marks off at the edges of the view.
    pub clip_marks: bool,
    /// データラベルを描画するか(frontend で解決済み)。
    pub data_labels: bool,
    /// 視覚トークンのテーマ(frontend で解決済み)。
    pub theme: Theme,
    /// line/area 用デシメーション設定(frontend で解決済み)。
    pub decimation: Decimation,
    /// Radar / polarArea 専用の r スケール。他 kind では常に None。
    pub radial_axis: Option<RadialAxis>,
    /// Chart.js `scales.r` look and tick options. `None` uses the chart kind's defaults.
    pub radial_scale: Option<RadialScaleStyle>,
    /// Chart.js value (y) scales beyond `y_axis`, and the side each is drawn on. `None` is a
    /// single value axis on the left.
    pub value_axes: Option<Box<ValueAxes>>,
    /// Chart.js index (x) scales beyond `x_axis`. `None` is a single index scale.
    pub index_axes: Option<Box<IndexAxes>>,
    /// Chart.js `options.layout.padding`: space kept free around everything the chart
    /// draws, titles and legend included. `None` keeps no space.
    pub layout_padding: Option<LayoutPadding>,
    /// Chart.js `options.layout.autoPadding`: the chart area keeps at least the widest
    /// dataset overflow (`getMaxOverflow`) from each edge of the chart. `None` keeps no
    /// such room.
    pub chartjs_auto_padding: Option<ChartJsAutoPadding>,
    /// The place in the data of each bar, by series and category, where the bars of a
    /// category lie over each other (Vega-Lite `stack: null`): Vega paints them in this
    /// order. Empty for other charts.
    pub vega_bar_rows: Vec<Vec<usize>>,
    /// Each series' index in Chart.js `data.datasets`, where dataset `order` sorted the
    /// series. Empty when the series keep their declaration order. Chart.js updates
    /// controllers in declaration order, so a stacked dataset sees the `minBarLength`
    /// visual value only of bars declared before it ([`ChartSpec::declared_before`]).
    pub chartjs_declaration_indices: Vec<usize>,
    /// Chart.js `maintainAspectRatio` sizing: the container the chart is fitted into.
    /// `None` uses `width` / `height` as they are.
    pub chartjs_canvas_fit: Option<ChartJsCanvasFit>,
    /// chartjs-plugin-annotation annotations, in drawing order before `z` sorting. Empty
    /// for other front ends.
    pub chartjs_annotations: Vec<ChartJsAnnotation>,
}

/// A Chart.js scale an annotation is placed on, resolved from its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotationAxis {
    /// The index (category or time) scale: x, or y with `indexAxis: "y"`.
    Index,
    /// Value scale `n`: 0 is the primary one, then `ValueAxes::extra` in order.
    Value(usize),
}

/// When an annotation is drawn (`drawTime`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnnotationDrawTime {
    /// Under everything, grid included.
    BeforeDraw,
    /// Over the grid and axes, under the datasets.
    BeforeDatasetsDraw,
    /// Over the datasets (the default).
    #[default]
    AfterDatasetsDraw,
    /// Over everything the chart draws.
    AfterDraw,
}

/// One end or the middle of a label's side (`position`): `start`, `center`, `end` or a
/// fraction (`"25%"`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AnnotationPosition {
    Start,
    #[default]
    Center,
    End,
    /// A percentage, as a fraction (`"25%"` is 0.25).
    Fraction(f64),
}

impl AnnotationPosition {
    /// `getRelativePosition` for a size of 1.
    pub fn fraction(self) -> f64 {
        match self {
            AnnotationPosition::Start => 0.0,
            AnnotationPosition::Center => 0.5,
            AnnotationPosition::End => 1.0,
            AnnotationPosition::Fraction(f) => f,
        }
    }
}

/// A chartjs-plugin-annotation label: the `label` of a line or box, or a label annotation.
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotationLabel {
    pub content: Vec<String>,
    /// One color per line; lines past the end take the last (`color` given as an array).
    pub colors: Vec<Color>,
    pub background_color: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: f64,
    pub border_radius: f64,
    pub border_dash: Vec<f64>,
    /// One font per line, never empty; lines past the end take the last (`font` given as
    /// an array).
    pub fonts: Vec<AnnotationFont>,
    /// `textStrokeColor` and `textStrokeWidth` (> 0): an outline under each line.
    pub text_stroke: Option<(Color, f64)>,
    /// Padding: top, right, bottom, left.
    pub padding: [f64; 4],
    /// `position` along x and y.
    pub position: (AnnotationPosition, AnnotationPosition),
    pub text_align: LegendTextAlign,
    pub x_adjust: f64,
    pub y_adjust: f64,
    /// Clockwise rotation in degrees; `None` is `"auto"` (along a line).
    pub rotation: Option<f64>,
    pub draw_time: AnnotationDrawTime,
    pub z: f64,
    /// A label annotation's `callout` (`display: true`); line and box labels have none.
    pub callout: Option<AnnotationCallout>,
    /// The shadows of a line or box label's box (a label annotation uses its own
    /// annotation's).
    pub shadow: AnnotationShadow,
}

/// A label annotation's callout: a separator along one side of the box, a short side
/// line out of it, then a line to the annotation's point.
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotationCallout {
    pub border_color: Color,
    pub border_width: f64,
    pub border_dash: Vec<f64>,
    pub border_dash_offset: f64,
    pub border_cap: LineCap,
    pub border_join: LineJoin,
    /// Gap between the box and the separator.
    pub margin: f64,
    /// The side the callout leaves from; `None` is `"auto"` (the side nearest the point).
    pub position: Option<CalloutSide>,
    /// Length of the side line.
    pub side: f64,
    /// Where the side line leaves the separator, from the box's top or left edge
    /// (`getSize`: a percentage is clamped to 0–100).
    pub start: AnnotationSize,
}

/// A callout's side of the label box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutSide {
    Left,
    Bottom,
    Top,
    Right,
}

/// One font of an annotation label.
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotationFont {
    pub size: f64,
    pub family: Option<String>,
    pub weight: Option<String>,
    pub style: Option<String>,
    /// Line height in pixels.
    pub line_height: f64,
}

/// A line annotation's arrow heads (`arrowHeads.start` / `end`), each `None` when not
/// displayed.
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotationArrows {
    pub start: Option<AnnotationArrowHead>,
    pub end: Option<AnnotationArrowHead>,
}

/// One arrow head: two sides `length` back along the line and `width` out from it. Unset
/// border options fall back to the line's (the plugin's option `_fallback`).
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotationArrowHead {
    pub length: f64,
    pub width: f64,
    /// `fill: true` closes and fills the head.
    pub fill: bool,
    pub background_color: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: Option<f64>,
    pub border_dash: Option<Vec<f64>>,
    pub border_dash_offset: Option<f64>,
    /// Resolved over the line's.
    pub shadow: AnnotationShadow,
}

/// A size given in pixels or as a share of a length (`getSize` with negative percents
/// allowed); anything else is the whole length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnnotationSize {
    Pixels(f64),
    Percent(f64),
    Whole,
}

impl AnnotationSize {
    /// The size against `length`.
    pub fn of(self, length: f64) -> f64 {
        match self {
            AnnotationSize::Pixels(pixels) => pixels,
            AnnotationSize::Percent(percent) => percent / 100.0 * length,
            AnnotationSize::Whole => length,
        }
    }
}

/// What a chartjs-plugin-annotation annotation draws.
#[derive(Clone, Debug, PartialEq)]
pub enum AnnotationShape {
    /// `type: "line"`: across the chart area at `value` of `scale_id`, or from (`xMin`,
    /// `yMin`) to (`xMax`, `yMax`).
    Line {
        /// The scale of `scaleID`; `None` (unset or unknown) draws from the min/max values.
        scale: Option<AnnotationAxis>,
        value: Option<f64>,
        end_value: Option<f64>,
        label: Option<Box<AnnotationLabel>>,
        /// `arrowHeads`: the heads drawn at the start and end (`None`: neither).
        arrows: Option<Box<AnnotationArrows>>,
        /// `curve` with its `controlPoint`: a quadratic curve instead of a straight line.
        curve: Option<(AnnotationSize, AnnotationSize)>,
    },
    /// `type: "box"`, turned by `rotation` degrees around its centre.
    Box {
        label: Option<Box<AnnotationLabel>>,
        rotation: f64,
    },
    /// `type: "label"`: the label is the annotation.
    Label(Box<AnnotationLabel>),
    /// `type: "point"`: a Chart.js point style of `radius`, at (`xValue`, `yValue`) or
    /// centred in the box of the min / max values. Away from a value point, a `radius` of
    /// 0 takes half the box's shorter side (`resolvePointProperties`).
    Point {
        style: DatasetPointStyle,
        radius: f64,
        /// Degrees, clockwise.
        rotation: f64,
        /// `xAdjust`, `yAdjust`.
        adjust: (f64, f64),
    },
    /// `type: "ellipse"`: the ellipse inscribed in the box of the min / max values, turned
    /// by `rotation` degrees around its centre.
    Ellipse {
        rotation: f64,
        label: Option<Box<AnnotationLabel>>,
    },
    /// `type: "polygon"`: a regular polygon of `sides` corners on the circle a point
    /// annotation would take, the first corner `rotation` degrees clockwise from the top.
    Polygon {
        sides: f64,
        radius: f64,
        rotation: f64,
        adjust: (f64, f64),
    },
}

/// One chartjs-plugin-annotation annotation, resolved against the plugin's defaults.
///
/// Coordinates are values of their scale, already parsed by it (a category label is its
/// index, a date its epoch milliseconds); `None` is unset or unparsable, which falls back
/// to the scale's edge or middle like the plugin.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartJsAnnotation {
    pub shape: AnnotationShape,
    /// The x scale (`xScaleID`, else the first x scale); `None` if there is no such scale.
    pub x_scale: Option<AnnotationAxis>,
    /// The y scale (`yScaleID`, else the first y scale); `None` if there is no such scale.
    pub y_scale: Option<AnnotationAxis>,
    pub x_min: Option<f64>,
    pub x_max: Option<f64>,
    pub y_min: Option<f64>,
    pub y_max: Option<f64>,
    pub x_value: Option<f64>,
    pub y_value: Option<f64>,
    pub border_color: Option<Color>,
    pub background_color: Option<Color>,
    pub border_width: f64,
    pub border_dash: Vec<f64>,
    pub border_dash_offset: f64,
    pub border_radius: f64,
    /// `borderCapStyle` / `borderJoinStyle` of the annotation's own border.
    pub border_cap: LineCap,
    pub border_join: LineJoin,
    pub draw_time: AnnotationDrawTime,
    pub z: f64,
    /// Clipped to the chart area: the plugin's `clip`, the same on every annotation of a
    /// chart (the layout reads the first one).
    pub clip: bool,
    pub shadow: AnnotationShadow,
}

/// An annotation's shadows (`setShadowStyle`): its fill casts one in
/// `backgroundShadowColor`, its border one in `borderShadowColor` (`None`: transparent),
/// both blurred by `shadowBlur` and moved by `shadowOffsetX` / `shadowOffsetY`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnnotationShadow {
    pub background: Option<Color>,
    pub border: Option<Color>,
    pub blur: f64,
    pub offset: (f64, f64),
}

impl AnnotationShadow {
    /// Whether any shadow is drawn: a visible color, and a blur or an offset (canvas
    /// draws no shadow without either).
    pub fn is_drawn(&self) -> bool {
        (self.background.is_some_and(|c| c.a > 0.0) || self.border.is_some_and(|c| c.a > 0.0))
            && (self.blur > 0.0 || self.offset != (0.0, 0.0))
    }
}

/// How a Chart.js chart sizes its canvas inside its container (`getMaximumSize`): the
/// canvas takes the container width and `width / aspect_ratio` as its height, and both
/// shrink to keep the ratio where the container is not that high. `width` / `height` of
/// the spec are the fitted canvas; this keeps the container, so a later size override
/// refits it ([`crate::layout::override_output_size`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartJsCanvasFit {
    pub container_width: f64,
    pub container_height: f64,
    /// `options.aspectRatio`, or the chart type's default (1 for radial charts, else 2).
    pub aspect_ratio: f64,
}

/// Chart.js `layout.autoPadding` state of a chart.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChartJsAutoPadding {
    /// Room already kept outside this chart from each canvas edge (a padded parent's
    /// `layout.padding`, title bands), which counts toward the overflow room.
    pub outside: LayoutPadding,
    /// The widest overflow of the hidden datasets, which the series no longer hold:
    /// Chart.js counts every dataset, hidden or not.
    pub hidden_overflow: f64,
    /// Whether `autoPadding` is on. The outside room is kept either way, since the axes'
    /// end labels also count it.
    pub enabled: bool,
}

/// Padding on each side of a chart, in pixels (Chart.js `toPadding`). A side may be
/// negative, which moves the chart past the edge of the image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutPadding {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl LayoutPadding {
    pub fn width(&self) -> f64 {
        self.left + self.right
    }

    pub fn height(&self) -> f64 {
        self.top + self.bottom
    }
}

/// Which side of the plot a value axis is drawn on: left or right for the vertical value
/// axes of a vertical chart, bottom or top for the horizontal ones of a horizontal bar
/// chart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AxisSide {
    #[default]
    Left,
    Right,
    Bottom,
    Top,
}

/// A value scale beyond the first, such as Chart.js `scales.y1` (or `scales.x2` of a
/// horizontal bar chart).
#[derive(Clone, Debug, PartialEq)]
pub struct ExtraValueAxis {
    /// The scale id, as datasets name it in `yAxisID`.
    pub id: String,
    pub axis: AxisSpec,
    pub side: AxisSide,
}

/// An index (x) scale beyond `ChartSpec::x_axis`, such as Chart.js `scales.x2` on a vertical
/// bar, line or mixed chart. It is drawn as an axis box of its own over the same plot
/// width; its categories sit where `x_axis` puts the same index.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtraIndexAxis {
    /// The scale id, as datasets name it in `xAxisID`.
    pub id: String,
    pub axis: AxisSpec,
    /// The scale's category labels (its own `labels`, else the data's).
    pub labels: Vec<String>,
}

/// Every index scale of a chart with more than one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexAxes {
    /// The other index scales, in declaration order.
    pub extra: Vec<ExtraIndexAxis>,
    /// How many of `extra` are declared before `x_axis`. Chart.js stacks the axis boxes of
    /// one side in declaration order, from the plot outwards.
    pub primary_rank: usize,
    /// How many index scale ids the datasets name (Chart.js `_getAxisCount`): every bar
    /// category is split into that many times its stack count.
    pub dataset_scale_count: usize,
    /// The `stacked` option of the scale of each bar slot group ([`Series::index_scale`]):
    /// Chart.js `_getStacks` groups a bar by the option of its own index scale.
    pub slot_stacked: Vec<Option<bool>>,
}

/// Every value scale of a chart with more than one, or with its only one on the right.
///
/// Chart.js places the axes of one side in declaration order, from the plot outwards.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValueAxes {
    /// Side of `ChartSpec::y_axis`.
    pub primary_side: AxisSide,
    pub extra: Vec<ExtraValueAxis>,
    /// Chart.js `stacked` of each value scale, by value axis index (0 is `y_axis`). Chart.js
    /// stacks per scale (`isStacked`): `Some(flag)` decides for the datasets drawn on the
    /// scale, and `None` stacks only datasets that name a `stack` id. Empty when every scale
    /// follows the chart-wide stacking flag.
    pub stacked: Vec<Option<bool>>,
}

impl ChartSpec {
    /// The axis spec of value axis `index` (see [`Series::value_axis`]).
    pub fn value_axis(&self, index: usize) -> &AxisSpec {
        match (index, &self.value_axes) {
            (0, _) | (_, None) => &self.y_axis,
            (k, Some(axes)) => axes
                .extra
                .get(k - 1)
                .map_or(&self.y_axis, |extra| &extra.axis),
        }
    }

    /// Whether Chart.js declared series `earlier` before series `later` in `data.datasets`
    /// (see [`ChartSpec::chartjs_declaration_indices`]).
    pub fn declared_before(&self, earlier: usize, later: usize) -> bool {
        let index = |series: usize| {
            self.chartjs_declaration_indices
                .get(series)
                .copied()
                .unwrap_or(series)
        };
        index(earlier) < index(later)
    }

    /// Whether `series` accumulates onto the other series of its stack: the chart-wide
    /// stacking flag, refined per value scale when [`ValueAxes::stacked`] is given, and by
    /// the stack id when the value scale leaves `stacked` unset (`implicit_value_stacks`).
    pub fn series_value_stacked(&self, series: &Series) -> bool {
        let (stacked, implicit) = match self.kind {
            ChartKind::Bar {
                value_stacked,
                implicit_value_stacks,
                ..
            }
            | ChartKind::Mixed {
                value_stacked,
                implicit_value_stacks,
                ..
            } => (value_stacked, implicit_value_stacks),
            ChartKind::Line {
                stacked,
                implicit_stacks,
                ..
            } => (stacked, implicit_stacks),
            _ => (false, false),
        };
        if !stacked {
            return false;
        }
        let per_scale = self
            .value_axes
            .as_ref()
            .and_then(|axes| axes.stacked.get(series.value_axis).copied());
        match per_scale {
            Some(Some(flag)) => flag,
            Some(None) => series.stack.is_some(),
            None => !(implicit && series.stack.is_none()),
        }
    }

    /// How many value axes the chart has (at least one).
    pub fn value_axis_count(&self) -> usize {
        1 + self.value_axes.as_ref().map_or(0, |axes| axes.extra.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    #[test]
    fn new_line_contracts_have_backward_compatible_defaults() {
        assert_eq!(XPositions::default(), XPositions::Category);
        assert_eq!(LineInterpolation::default(), LineInterpolation::Linear);
        assert_eq!(SizeMode::default(), SizeMode::Canvas);
    }

    #[test]
    fn fill_at_broadcasts_single_color() {
        let s = Series {
            legend_stroke: None,
            name: "x".into(),
            values: vec![1.0, 2.0, 3.0],
            points: vec![],
            fill: vec![c(1, 2, 3)],
            stroke: vec![],
            stroke_width: 1.0,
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
        };
        assert_eq!(s.fill_at(0), c(1, 2, 3));
        assert_eq!(s.fill_at(2), c(1, 2, 3)); // ブロードキャスト
    }

    #[test]
    fn fill_at_indexes_per_point_colors() {
        let s = Series {
            legend_stroke: None,
            name: "x".into(),
            values: vec![1.0, 2.0],
            points: vec![],
            fill: vec![c(10, 0, 0), c(0, 20, 0)],
            stroke: vec![],
            stroke_width: 1.0,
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
        };
        assert_eq!(s.fill_at(0), c(10, 0, 0));
        assert_eq!(s.fill_at(1), c(0, 20, 0));
        assert_eq!(s.fill_at(2), c(10, 0, 0)); // 巡回
    }

    #[test]
    fn pie_cutout_inner_radius_uses_units_and_clamps() {
        assert_eq!(PieCutout::Pixels(12.0).inner_radius(100.0), 12.0);
        assert_eq!(PieCutout::Percent(25.0).inner_radius(100.0), 25.0);
        assert_eq!(PieCutout::Pixels(-12.0).inner_radius(100.0), 0.0);
        assert_eq!(PieCutout::Pixels(120.0).inner_radius(100.0), 100.0);
        assert_eq!(PieCutout::Pixels(f64::INFINITY).inner_radius(100.0), 100.0);
        assert_eq!(
            PieCutout::Pixels(f64::NEG_INFINITY).inner_radius(100.0),
            0.0
        );
        assert_eq!(PieCutout::Percent(50.0).inner_radius(f64::NAN), 0.0);
    }

    #[test]
    fn stroke_at_empty_is_black() {
        let s = Series {
            legend_stroke: None,
            name: "x".into(),
            values: vec![1.0],
            points: vec![],
            fill: vec![],
            stroke: vec![],
            stroke_width: 1.0,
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
        };
        assert_eq!(s.stroke_at(0), c(0, 0, 0));
    }

    #[test]
    fn theme_default_palette_is_not_custom() {
        let t = Theme::default();
        assert!(!t.is_custom_palette);
    }

    #[test]
    fn box_point_fields_accessible() {
        let bp = BoxPoint {
            min: 1.0,
            q1: 2.0,
            median: 3.0,
            q3: 4.0,
            max: 5.0,
            ..BoxPoint::missing(5)
        };
        assert_eq!(bp.median, 3.0);
        assert_eq!(bp.max - bp.min, 4.0);
    }

    #[test]
    fn outlabel_config_default_values() {
        let c = OutlabelConfig::default();
        assert_eq!(c.text, "%l\n%p%");
        assert!((c.stretch - 40.0).abs() < 1e-9);
        assert!(c.background.is_none());
        assert_eq!(c.color.r, 255);
        assert_eq!(c.color.a, 1.0);
    }

    #[test]
    fn tree_node_is_recursive() {
        let leaf = TreeNode {
            label: "a".into(),
            value: 3.0,
            children: vec![],
        };
        let group = TreeNode {
            label: "g".into(),
            value: 3.0,
            children: vec![leaf.clone()],
        };
        assert_eq!(group.children.len(), 1);
        assert_eq!(group.children[0].value, 3.0);
        assert!(leaf.children.is_empty());
    }

    #[test]
    fn axis_grid_default_matches_fulgur_backward_compat() {
        // fulgur の既定は Chart.js と一部乖離: draw_ticks=false。
        // v0 以来 tick 短線を描いてこなかったため、既存スナップショットを保護する
        // 選択的な既定値の反転。ユーザは drawTicks:true で明示オプトインする。
        let g = AxisGrid::default();
        assert!(g.display);
        assert!((g.line_width - 1.0).abs() < 1e-9);
        assert!(!g.draw_ticks);
        assert!(g.color.is_none());
        assert!(g.tick_color.is_none());
        assert!(g.tick_width.is_none());
        assert!((g.tick_length - 8.0).abs() < 1e-9);
    }

    #[test]
    fn axis_grid_tick_style_resolves_override_then_grid_fallback() {
        let grid = Color {
            r: 1,
            g: 2,
            b: 3,
            a: 1.0,
        };
        let theme = Color {
            r: 4,
            g: 5,
            b: 6,
            a: 1.0,
        };
        let tick = Color {
            r: 7,
            g: 8,
            b: 9,
            a: 1.0,
        };
        let mut g = AxisGrid {
            color: Some(grid),
            line_width: 2.5,
            ..Default::default()
        };

        assert_eq!(g.resolved_tick_color(theme), grid);
        assert!((g.resolved_tick_width() - 2.5).abs() < 1e-9);

        g.tick_color = Some(tick);
        g.tick_width = Some(3.5);
        assert_eq!(g.resolved_tick_color(theme), tick);
        assert!((g.resolved_tick_width() - 3.5).abs() < 1e-9);
    }

    #[test]
    fn axis_border_default_is_chartjs_shape() {
        let b = AxisBorder::default();
        assert!(b.display);
        assert!((b.width - 1.0).abs() < 1e-9);
        assert!(b.color.is_none());
        assert!(b.dash.is_empty());
    }

    #[test]
    fn axis_title_align_default_is_center() {
        let a: AxisTitleAlign = Default::default();
        assert_eq!(a, AxisTitleAlign::Center);
    }
}

#[cfg(test)]
mod radial_axis_tests {
    use super::*;

    /// ChartSpec を最小構成で組んで `radial_axis` フィールドの既定を検証する。
    /// `ChartSpec` は `Default` を実装していないので、リテラル構築し `radial_axis: None`
    /// を明示せずに初期化パスをすべて通ることを確認する。
    fn minimal_spec() -> ChartSpec {
        ChartSpec {
            kind: ChartKind::Line {
                stacked: false,
                stacked_missing_values_are_gaps: false,
                layered_overlays: false,
                implicit_stacks: false,
            },
            series: vec![],
            categories: vec![],
            x_positions: XPositions::default(),
            y_positions: XPositions::default(),
            x_axis: AxisSpec {
                title: None,
                min: None,
                max: None,
                suggested_min: None,
                suggested_max: None,
                begin_at_zero: false,
                offset: false,
                band_padding: crate::ir::BandPadding::default(),
                grid: AxisGrid::default(),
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
                grid: AxisGrid::default(),
                border: AxisBorder::default(),
                scale_kind: ScaleKind::Linear,
                time: None,
                ticks: AxisTickOptions::default(),
                top: false,
            },
            legend: LegendPos::None,
            legend_options: LegendOptions::default(),
            legend_title: None,
            title: None,
            chartjs_title: None,
            chartjs_subtitle: None,
            width: 600.0,
            height: 400.0,
            size_mode: SizeMode::default(),
            view_frame: None,
            view_box: None,
            clip_marks: false,
            data_labels: false,
            theme: Theme::default(),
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
        }
    }

    #[test]
    fn radial_axis_default_is_none_on_chart_spec() {
        let spec = minimal_spec();
        assert!(spec.radial_axis.is_none());
    }

    #[test]
    fn radial_axis_stores_all_five_knobs() {
        let a = RadialAxis {
            min: Some(0.0),
            max: Some(100.0),
            suggested_min: Some(-5.0),
            suggested_max: Some(120.0),
            begin_at_zero: true,
            grace: None,
        };
        assert_eq!(a.min, Some(0.0));
        assert_eq!(a.max, Some(100.0));
        assert_eq!(a.suggested_min, Some(-5.0));
        assert_eq!(a.suggested_max, Some(120.0));
        assert!(a.begin_at_zero);
    }
}
