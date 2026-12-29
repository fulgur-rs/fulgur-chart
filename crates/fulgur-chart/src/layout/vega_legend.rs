//! Vega-Lite legends of a chart or of a composition node, drawn beside the chart as Vega's layout does.
//!
//! The chart is laid out without its legends (`LegendFrame::inner`) and the legends go
//! around it: `orient: "right"` starts 18 px right of the plot area at its top edge,
//! `"left"` 18 px left of the axes, `"top"` and `"bottom"` 18 px above and below. The
//! spacing constants are Vega 6's `config.legend`, and the entry geometry follows
//! `legend-symbol-groups.js` and the grid layout of `vega-view-transforms`.

use super::vega_composition::PlotRect;
use super::vega_title_room::Overhang;
use super::{ChartSize, common, vega_text, vega_view};
use crate::ir::{
    ChartSpec, Color, DatasetPointStyle, LegendPos, SizeMode, TextBaseline, VegaColorRamp,
    VegaLegend, VegaLegendGradient, VegaLegendShape, VegaLegendSymbol,
};
use crate::scale::D3Ticks;
use crate::scene::{Anchor, GradientRect, Prim, Scene, StyledText};
use crate::text::TextMeasurer;

/// Distance between the chart and a legend (`config.legend.layout.offset`).
const OFFSET: f64 = 18.0;
/// Space between legends that share a side (`config.legend.layout.margin`).
const MARGIN: f64 = 8.0;
const TITLE_PADDING: f64 = 5.0;
const ROW_PADDING: f64 = 2.0;
const COLUMN_PADDING: f64 = 10.0;
const LABEL_OFFSET: f64 = 4.0;
const LABEL_LIMIT: f64 = 160.0;
const TITLE_LIMIT: f64 = 180.0;
/// `config.legend.gradientThickness`.
const GRADIENT_THICKNESS: f64 = 16.0;
const GRADIENT_LABEL_OFFSET: f64 = 2.0;
/// The bar is as long as the view within these limits (`config.legend.gradient*Length`).
const GRADIENT_MIN_HEIGHT: f64 = 64.0;
const GRADIENT_MIN_WIDTH: f64 = 100.0;
const GRADIENT_MAX_LENGTH: f64 = 200.0;
const LABEL_FONT: f64 = 10.0;
const TITLE_FONT: f64 = 11.0;
/// Rounds spent finding the chart size that leaves room for the legends in a canvas.
const SOLVE_ROUNDS: usize = 8;
const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

/// One legend entry, positioned inside its legend.
struct EntryBox<'a> {
    x: f64,
    y: f64,
    symbol: &'a VegaLegendSymbol,
    symbol_x: f64,
    symbol_y: f64,
    label: String,
    label_x: f64,
    label_y: f64,
}

/// The bar of a continuous color scale, positioned inside its legend.
struct GradientBox<'a> {
    gradient: &'a VegaLegendGradient,
    vertical: bool,
    y: f64,
    length: f64,
    /// Position, anchor and text of the labels.
    labels: Vec<(f64, f64, Anchor, String)>,
}

/// A measured legend.
struct LegendBox<'a> {
    legend: &'a VegaLegend,
    title: Option<String>,
    entries: Vec<EntryBox<'a>>,
    gradient: Option<GradientBox<'a>>,
    width: f64,
    height: f64,
}

/// A chart and the legends placed around it.
pub(crate) struct LegendFrame<'a> {
    /// The chart without its legends.
    pub(crate) inner: ChartSpec,
    pub(crate) placement: Placement<'a>,
}

/// Where the chart and its legends go in the whole image.
pub(crate) struct Placement<'a> {
    /// Where the inner chart starts in the whole image.
    pub(crate) dx: f64,
    pub(crate) dy: f64,
    pub(crate) size: ChartSize,
    /// The part of `size` that shrinks with the chart: a legend taller (or wider) than the
    /// chart beside it is left out.
    pub(crate) chart: ChartSize,
    placed: Vec<(f64, f64, LegendBox<'a>)>,
}

fn label_font(legend: &VegaLegend) -> f64 {
    legend.label_font_size.unwrap_or(LABEL_FONT)
}

fn title_font(legend: &VegaLegend) -> f64 {
    legend.title_font_size.unwrap_or(TITLE_FONT)
}

/// Vega's `size` of an entry: the symbol with its outline, at least one label line.
fn entry_size(symbol: &VegaLegendSymbol, font: f64) -> f64 {
    (2.0 * symbol.radius + symbol.stroke_width).ceil().max(font)
}

/// Half the height of a symbol's bounds. Vega adds twice the stroke width around stroked
/// symbols, the longest miter tip its default limit allows.
fn symbol_half_height(symbol: &VegaLegendSymbol) -> f64 {
    let half = match symbol.shape {
        VegaLegendShape::Stroke => 0.0,
        VegaLegendShape::Point(
            DatasetPointStyle::VegaTriangleUp | DatasetPointStyle::VegaTriangleDown,
        ) => symbol.radius * 3.0_f64.sqrt() / 2.0,
        VegaLegendShape::Point(_) => symbol.radius,
    };
    half + if symbol.outline_room {
        2.0 * symbol.stroke_width
    } else {
        0.0
    }
}

/// The bar with its labels, below a title of height `top`, and their size. `view` is the
/// size of the view whose colors it shows.
fn measure_gradient<'a>(
    gradient: &'a VegaLegendGradient,
    vertical: bool,
    top: f64,
    view: (f64, f64),
    font: f64,
    m: &TextMeasurer,
) -> (GradientBox<'a>, f64, f64) {
    let VegaColorRamp { min, max, .. } = gradient.ramp;
    let length = if vertical {
        view.1.clamp(GRADIENT_MIN_HEIGHT, GRADIENT_MAX_LENGTH)
    } else {
        view.0.clamp(GRADIENT_MIN_WIDTH, GRADIENT_MAX_LENGTH)
    };
    let ticks = D3Ticks::new(min, max, (2.0 * (length / 100.0).floor()).max(2.0));
    let values = if min == max {
        vec![(0.5, single_value_label(min))]
    } else {
        // With fewer than three ticks Vega labels the ends of the scale.
        let ends = [min, max];
        let values = if ticks.values.len() < 3 {
            &ends[..]
        } else {
            &ticks.values
        };
        values
            .iter()
            .map(|&value| (fraction(value, min, max), ticks.label(value)))
            .collect()
    };
    // Vega's `top`, `middle` and `bottom` baselines, and the top of its text bounds.
    let (above, middle, below) = (
        (0.79 * font).round(),
        (0.3 * font).round(),
        -(0.21 * font).round(),
    );
    let ascent = (0.8 * font).round();
    let mut labels: Vec<_> = values
        .into_iter()
        .map(|(position, label)| {
            let width = f64::from(m.width(&label, font as f32));
            if vertical {
                let baseline = match position {
                    p if p <= 0.0 => below,
                    p if p >= 1.0 => above,
                    _ => middle,
                };
                let x = GRADIENT_THICKNESS + GRADIENT_LABEL_OFFSET;
                let y = (1.0 - position) * length + baseline;
                let span = (y - ascent, y - ascent + font);
                (span, x + width, (x, top + y, Anchor::Start, label))
            } else {
                let (anchor, before) = match position {
                    p if p <= 0.0 => (Anchor::Start, 0.0),
                    p if p >= 1.0 => (Anchor::End, width),
                    _ => (Anchor::Middle, width / 2.0),
                };
                let x = position * length;
                let y = GRADIENT_THICKNESS + GRADIENT_LABEL_OFFSET + above;
                let span = (x - before, x - before + width);
                (span, span.1, (x, top + y, anchor, label))
            }
        })
        .collect();
    // `labelOverlap: "parity"`: drop every other label until none overlap.
    while labels.len() > 1
        && labels.windows(2).any(|pair| {
            let (a, b) = (pair[0].0, pair[1].0);
            a.0 < b.1 && b.0 < a.1
        })
    {
        let mut index = 0;
        labels.retain(|_| {
            index += 1;
            index % 2 == 1
        });
    }
    let right = labels.iter().map(|label| label.1).fold(0.0, f64::max);
    let (width, height) = if vertical {
        let bottom = labels.iter().map(|label| label.0.1).fold(length, f64::max);
        (right.max(GRADIENT_THICKNESS), bottom)
    } else {
        let bottom = GRADIENT_THICKNESS + GRADIENT_LABEL_OFFSET + above - ascent + font;
        (right.max(length), bottom)
    };
    let gradient = GradientBox {
        gradient,
        vertical,
        y: top,
        length,
        labels: labels.into_iter().map(|(_, _, label)| label).collect(),
    };
    (gradient, width, top + height)
}

/// The place of `value` between `min` and `max`, which may be too far apart to subtract.
fn fraction(value: f64, min: f64, max: f64) -> f64 {
    let half = max / 2.0 - min / 2.0;
    if half > 0.0 && half.is_finite() {
        (value / 2.0 - min / 2.0) / half
    } else {
        0.5
    }
}

/// d3 has no step to round the only value of a scale by and keeps six digits.
pub(crate) fn single_value_label(value: f64) -> String {
    crate::d3format::NumberFormat::parse(",.6f").map_or_else(
        |_| crate::d3format::js_to_string(value),
        |format| format.format(value),
    )
}

/// Measure a legend beside a view of the given size.
fn measure<'a>(legend: &'a VegaLegend, view: (f64, f64), m: &TextMeasurer) -> LegendBox<'a> {
    let font = label_font(legend);
    let title_size = title_font(legend);
    let horizontal = matches!(legend.orient, LegendPos::Top | LegendPos::Bottom);
    let title = legend
        .title
        .as_deref()
        .map(|title| vega_text::truncate_to(title, TITLE_LIMIT, None, title_size, m));
    if let Some(gradient) = &legend.gradient {
        let (top, title_width) = title.as_deref().map_or((0.0, 0.0), |title| {
            (
                title_size + TITLE_PADDING,
                f64::from(m.width(title, title_size as f32)),
            )
        });
        let (gradient, width, height) = measure_gradient(gradient, !horizontal, top, view, font, m);
        return LegendBox {
            legend,
            title,
            entries: Vec::new(),
            gradient: Some(gradient),
            width: width.max(title_width).ceil(),
            height: height.ceil(),
        };
    }
    let widest = legend
        .entries
        .iter()
        .map(|entry| entry_size(&entry.symbol, font))
        .fold(0.0, f64::max);
    let mut entries = Vec::with_capacity(legend.entries.len());
    // Vega's `middle` baseline and text bounds.
    let baseline = (0.3 * font).round();
    let text_top = baseline - (0.8 * font).round();
    let (mut width, mut height) = (0.0_f64, 0.0_f64);
    let mut cursor = 0.0;
    let mut bottoms = Vec::with_capacity(legend.entries.len());
    for (index, entry) in legend.entries.iter().enumerate() {
        let size = entry_size(&entry.symbol, font);
        let half = symbol_half_height(&entry.symbol);
        let center = size / 2.0;
        // A column shares its widest symbol; a row gives every entry its own width.
        let column = if horizontal { size } else { widest };
        let label = vega_text::truncate_to(&entry.label, LABEL_LIMIT, None, font, m);
        let label_x = column + LABEL_OFFSET;
        let right = label_x + f64::from(m.width(&label, font as f32));
        let top = (center - half).min(center + text_top);
        let bottom = (center + half).max(center + text_top + font);
        let overhang = |low: f64| if low < 0.0 { (-low).ceil() } else { 0.0 };
        let (x, y);
        if horizontal {
            let outline = if entry.symbol.outline_room {
                2.0 * entry.symbol.stroke_width
            } else {
                0.0
            };
            if index > 0 {
                cursor += COLUMN_PADDING + overhang(center - entry.symbol.radius - outline);
            }
            (x, y) = (cursor, 0.0);
            cursor += right.ceil();
            width = width.max(x + right);
            height = height.max(bottom);
        } else {
            if index > 0 {
                cursor += ROW_PADDING + overhang(top);
            }
            (x, y) = (0.0, cursor);
            cursor += bottom.ceil();
            width = width.max(right);
            height = height.max(y + bottom);
        }
        bottoms.push(bottom);
        entries.push(EntryBox {
            x,
            y,
            symbol: &entry.symbol,
            symbol_x: column / 2.0,
            symbol_y: center,
            label,
            label_x,
            label_y: center + baseline,
        });
    }
    if horizontal {
        // Entries of different heights are centered on the row.
        let row = height.ceil();
        for (entry, bottom) in entries.iter_mut().zip(bottoms) {
            entry.y = ((row - bottom) / 2.0).max(0.0);
        }
        height = entries
            .iter()
            .map(|entry| entry.y)
            .fold(0.0, f64::max)
            .max(height);
    }
    if let Some(title) = &title {
        let shift = title_size + TITLE_PADDING;
        for entry in &mut entries {
            entry.y += shift;
        }
        height = if entries.is_empty() {
            title_size
        } else {
            height + shift
        };
        width = width.max(f64::from(m.width(title, title_size as f32)));
    }
    LegendBox {
        legend,
        title,
        entries,
        gradient: None,
        width: width.ceil(),
        height: height.ceil(),
    }
}

impl LegendBox<'_> {
    fn draw(&self, items: &mut Vec<Prim>, x: f64, y: f64) {
        let legend = self.legend;
        let font = label_font(legend);
        for entry in &self.entries {
            let (left, top) = (x + entry.x, y + entry.y);
            draw_symbol(
                items,
                entry.symbol,
                left + entry.symbol_x,
                top + entry.symbol_y,
            );
            items.push(Prim::Text {
                x: left + entry.label_x,
                y: top + entry.label_y,
                size: font,
                anchor: Anchor::Start,
                fill: legend.label_color.unwrap_or(BLACK),
                content: entry.label.clone(),
                rotate_deg: None,
            });
        }
        if let Some(gradient) = &self.gradient {
            gradient.draw(items, legend, x, y);
        }
        if let Some(title) = &self.title {
            let size = title_font(legend);
            items.push(Prim::StyledText(Box::new(StyledText {
                x,
                // Vega's `top` baseline.
                y: y + (0.79 * size).round(),
                size,
                anchor: Anchor::Start,
                fill: legend.title_color.unwrap_or(BLACK),
                content: title.clone(),
                rotate_deg: None,
                baseline: TextBaseline::Alphabetic,
                font_family: None,
                font_weight: Some("bold".to_string()),
                font_style: None,
            })));
        }
    }
}

impl GradientBox<'_> {
    fn draw(&self, items: &mut Vec<Prim>, legend: &VegaLegend, x: f64, y: f64) {
        let (w, h) = if self.vertical {
            (GRADIENT_THICKNESS, self.length)
        } else {
            (self.length, GRADIENT_THICKNESS)
        };
        let VegaLegendGradient { ramp, opacity } = self.gradient;
        items.push(Prim::GradientRect(Box::new(GradientRect {
            x,
            y: y + self.y,
            w,
            h,
            vertical: self.vertical,
            stops: ramp
                .colors
                .iter()
                .map(|color| Color {
                    a: color.a * *opacity as f32,
                    ..*color
                })
                .collect(),
        })));
        for (label_x, label_y, anchor, content) in &self.labels {
            items.push(Prim::Text {
                x: x + label_x,
                y: y + label_y,
                size: label_font(legend),
                anchor: *anchor,
                fill: legend.label_color.unwrap_or(BLACK),
                content: content.clone(),
                rotate_deg: None,
            });
        }
    }
}

fn draw_symbol(items: &mut Vec<Prim>, symbol: &VegaLegendSymbol, cx: f64, cy: f64) {
    const CLEAR: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0.0,
    };
    match symbol.shape {
        VegaLegendShape::Stroke => {
            if let Some(stroke) = symbol.stroke {
                items.push(Prim::Line {
                    x1: cx - symbol.radius,
                    y1: cy,
                    x2: cx + symbol.radius,
                    y2: cy,
                    stroke,
                    stroke_width: symbol.stroke_width,
                    dash: symbol.dash.clone(),
                });
            }
        }
        VegaLegendShape::Point(style) => common::dataset_point_marker(
            items,
            cx,
            cy,
            symbol.radius,
            symbol.fill.unwrap_or(CLEAR),
            symbol.stroke.unwrap_or(CLEAR),
            if symbol.stroke.is_some() {
                symbol.stroke_width
            } else {
                0.0
            },
            Some(style),
        ),
    }
}

/// The legends on one side and the space they take together.
struct Side<'a> {
    boxes: Vec<LegendBox<'a>>,
    width: f64,
    height: f64,
}

impl<'a> Side<'a> {
    fn new(
        legends: &'a [VegaLegend],
        orient: LegendPos,
        view: (f64, f64),
        m: &TextMeasurer,
    ) -> Self {
        let boxes: Vec<_> = legends
            .iter()
            .filter(|legend| legend.orient == orient)
            .map(|legend| measure(legend, view, m))
            .collect();
        let gaps = MARGIN * boxes.len().saturating_sub(1) as f64;
        let (widths, heights) = (
            boxes.iter().map(|legend| legend.width),
            boxes.iter().map(|legend| legend.height),
        );
        let (width, height) = if matches!(orient, LegendPos::Top | LegendPos::Bottom) {
            (widths.sum::<f64>() + gaps, heights.fold(0.0, f64::max))
        } else {
            (widths.fold(0.0, f64::max), heights.sum::<f64>() + gaps)
        };
        Self {
            boxes,
            width,
            height,
        }
    }

    fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    fn place(self, x: f64, y: f64, row: bool, placed: &mut Vec<(f64, f64, LegendBox<'a>)>) {
        let (mut x, mut y) = (x, y);
        for legend in self.boxes {
            let (width, height) = (legend.width, legend.height);
            placed.push((x, y, legend));
            if row {
                x += width + MARGIN;
            } else {
                y += height + MARGIN;
            }
        }
    }
}

/// `spec` without its legends.
fn without_legends(spec: &ChartSpec) -> ChartSpec {
    let mut inner = spec.clone();
    inner.legend = LegendPos::None;
    inner.legend_title = None;
    inner.legend_options = Default::default();
    inner
}

/// The size of a chart whose view was fitted without its legends (`vega_view`), as the
/// canvas that also holds them.
pub(crate) fn fit_view(
    spec: &ChartSpec,
    m: &TextMeasurer,
    fit: impl FnOnce(&mut ChartSpec),
) -> Option<ChartSpec> {
    if spec.legend_options.vega_legends.is_empty() {
        return None;
    }
    let mut inner = without_legends(spec);
    fit(&mut inner);
    let (width, height) = (inner.width, inner.height);
    let size = around(spec, &inner, ChartSize { width, height }, m).size;
    let mut outer = spec.clone();
    outer.size_mode = SizeMode::Canvas;
    outer.width = size.width;
    outer.height = size.height;
    outer.legend_options.vega_inner_size = (Some(width), Some(height));
    // The axes tick for the view, not for the image around the legends.
    outer.x_axis.ticks.copy_vega_extents(&inner.x_axis.ticks);
    outer.y_axis.ticks.copy_vega_extents(&inner.y_axis.ticks);
    Some(outer)
}

/// Place `legends` around a chart of `inner_size` with its plot area at `plot`. Gradient
/// legends are as long as `view`, the first plot area of a concatenation. The result's `size` is what the chart and its legends need.
pub(crate) fn arrange<'a>(
    legends: &'a [VegaLegend],
    plot: Option<PlotRect>,
    view: Option<PlotRect>,
    inner_size: ChartSize,
    m: &TextMeasurer,
) -> Placement<'a> {
    let view = view.map_or((inner_size.width, inner_size.height), |view| {
        (view.right - view.left, view.bottom - view.top)
    });
    let side = |orient| Side::new(legends, orient, view, m);
    let (left, right) = (side(LegendPos::Left), side(LegendPos::Right));
    let (top, bottom) = (side(LegendPos::Top), side(LegendPos::Bottom));
    let pad = common::OUTER_PAD;
    let (plot_left, plot_top, plot_right) = plot
        .map(|rect| (rect.left, rect.top, rect.right))
        .unwrap_or((pad, pad, inner_size.width - pad));

    let dx = if left.is_empty() {
        0.0
    } else {
        left.width + OFFSET
    };
    let dy = if top.is_empty() {
        0.0
    } else {
        top.height + OFFSET
    };
    let mut width = dx + inner_size.width;
    let mut height = dy + inner_size.height;
    let mut chart = ChartSize { width, height };
    let mut placed = Vec::new();
    let beside = dy + plot_top;
    for (side, x) in [(left, pad), (right, dx + plot_right.ceil() + OFFSET)] {
        if side.is_empty() {
            continue;
        }
        width = width.max(x + side.width + pad);
        chart.width = width;
        height = height.max(beside + side.height + pad);
        side.place(x, beside, false, &mut placed);
    }
    // A legend below the chart ignores how far the ones beside it reach.
    for (side, y) in [(top, pad), (bottom, chart.height - pad + OFFSET)] {
        if side.is_empty() {
            continue;
        }
        width = width.max(dx + plot_left + side.width + pad);
        chart.height = chart.height.max(y + side.height + pad);
        height = height.max(chart.height);
        side.place(dx + plot_left, y, true, &mut placed);
    }
    Placement {
        dx,
        dy,
        size: ChartSize { width, height },
        chart,
        placed,
    }
}

/// Place the legends of `spec` around `inner`, laid out at `size`.
fn around<'a>(
    spec: &'a ChartSpec,
    inner: &ChartSpec,
    size: ChartSize,
    m: &TextMeasurer,
) -> Placement<'a> {
    let plot = vega_view::plot_rect(inner, m);
    arrange(&spec.legend_options.vega_legends, plot, plot, size, m)
}

/// The view sides of a chart on a given canvas that keep their size although the canvas
/// was resized: those with a `vega_inner_size`.
pub(crate) fn kept_view(spec: &ChartSpec, m: &TextMeasurer) -> (Option<f64>, Option<f64>) {
    let (width, height) = spec.legend_options.vega_inner_size;
    if width.is_none() && height.is_none() {
        return (None, None);
    }
    let mut inner = without_legends(spec);
    inner.chartjs_title = None;
    inner.chartjs_subtitle = None;
    inner.width = width.unwrap_or(inner.width);
    inner.height = height.unwrap_or(inner.height);
    let inner = vega_view::resolve(&inner, m);
    let Some(view) = vega_view::plot_rect(&inner, m) else {
        return (None, None);
    };
    (
        width.map(|_| view.right - view.left),
        height.map(|_| view.bottom - view.top),
    )
}

/// The size a Vega-Lite view takes without the legends around it, before it is laid out
/// on a canvas.
pub(crate) fn natural_inner_size(spec: &ChartSpec, m: &TextMeasurer) -> Option<ChartSize> {
    match spec.size_mode {
        SizeMode::VegaView => {
            let resolved = vega_view::resolve(spec, m);
            if spec.legend_options.vega_legends.is_empty() {
                return Some(ChartSize {
                    width: resolved.width,
                    height: resolved.height,
                });
            }
            let (width, height) = resolved.legend_options.vega_inner_size;
            Some(ChartSize {
                width: width?,
                height: height?,
            })
        }
        SizeMode::PlotArea => Some(super::chart_size_without_titles(&without_legends(spec), m)),
        SizeMode::Canvas => None,
    }
}

impl Placement<'_> {
    /// The side and the `[x, y, width, height]` of each legend.
    pub(crate) fn boxes(&self) -> impl Iterator<Item = (LegendPos, [f64; 4])> + '_ {
        self.placed
            .iter()
            .map(|(x, y, legend)| (legend.legend.orient, [*x, *y, legend.width, legend.height]))
    }

    /// The placement of a chart of `size` without legends.
    pub(crate) fn bare(size: ChartSize) -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            size,
            chart: size,
            placed: Vec::new(),
        }
    }

    /// Make room for what reaches past the edges of the `inner` chart, unless the legends
    /// beside it already do.
    pub(crate) fn with_room(mut self, inner: ChartSize, room: Overhang) -> Self {
        let x = (room.left - self.dx).max(0.0);
        let y = (room.top - self.dy).max(0.0);
        self.dx += x;
        self.dy += y;
        for (left, top, _) in &mut self.placed {
            *left += x;
            *top += y;
        }
        let right = self.dx + inner.width + room.right;
        let bottom = self.dy + inner.height + room.bottom;
        for size in [&mut self.size, &mut self.chart] {
            size.width = (size.width + x).max(right);
            size.height = (size.height + y).max(bottom);
        }
        self
    }

    /// The scene of the inner chart with the legends around it.
    pub(crate) fn wrap(self, scene: Scene) -> Scene {
        let mut items = if self.dx == 0.0 && self.dy == 0.0 {
            scene.items
        } else {
            vec![Prim::Group {
                translate_x: self.dx,
                translate_y: self.dy,
                clip: None,
                children: scene.items,
            }]
        };
        for (x, y, legend) in &self.placed {
            legend.draw(&mut items, *x, *y);
        }
        Scene {
            width: self.size.width,
            height: self.size.height,
            items,
        }
    }
}

/// The size that leaves a chart and its legends `canvas` in all. `fitted` sides are kept;
/// `needed` lays the chart out at a size and reports what it takes with its legends
/// ([`Placement::chart`]).
pub(crate) fn fit_beside(
    canvas: ChartSize,
    (fitted_width, fitted_height): (Option<f64>, Option<f64>),
    mut needed: impl FnMut(ChartSize) -> ChartSize,
) -> ChartSize {
    let mut size = ChartSize {
        width: fitted_width.unwrap_or(canvas.width),
        height: fitted_height.unwrap_or(canvas.height),
    };
    // The canvas holds the legends too: shrink the chart until both fit. The axis labels
    // that show may change with the size and take it back and forth past the canvas: then
    // the last size that fitted is the one.
    let mut fitting = None;
    for _ in 0..SOLVE_ROUNDS {
        let needed = needed(size);
        if needed.width <= canvas.width + 1e-6 && needed.height <= canvas.height + 1e-6 {
            fitting = Some(size);
        }
        let shrink = |fitted: Option<f64>, side: f64, needed: f64, canvas: f64| {
            if fitted.is_some() {
                side
            } else {
                (side - (needed - canvas)).clamp(1.0, canvas.max(1.0))
            }
        };
        let next = ChartSize {
            width: shrink(fitted_width, size.width, needed.width, canvas.width),
            height: shrink(fitted_height, size.height, needed.height, canvas.height),
        };
        let settled =
            (next.width - size.width).abs() <= 1e-6 && (next.height - size.height).abs() <= 1e-6;
        size = next;
        if settled {
            return size;
        }
    }
    fitting.unwrap_or(size)
}

/// Lay out the legends of `spec`, or `None` when it has none.
pub(crate) fn frame<'a>(spec: &'a ChartSpec, m: &TextMeasurer) -> Option<LegendFrame<'a>> {
    if spec.legend_options.vega_legends.is_empty() {
        return None;
    }
    let mut inner = without_legends(spec);
    if spec.size_mode != SizeMode::Canvas {
        // A line sizes its plot area, whatever surrounds it.
        let size = super::chart_size_without_titles(&inner, m);
        let placement = around(spec, &inner, size, m);
        return Some(LegendFrame { inner, placement });
    }
    let canvas = ChartSize {
        width: spec.width,
        height: spec.height,
    };
    let size = fit_beside(canvas, spec.legend_options.vega_inner_size, |size| {
        (inner.width, inner.height) = (size.width, size.height);
        around(spec, &inner, size, m).chart
    });
    (inner.width, inner.height) = (size.width, size.height);
    let mut placement = around(spec, &inner, size, m);
    placement.size = canvas;
    Some(LegendFrame { inner, placement })
}
