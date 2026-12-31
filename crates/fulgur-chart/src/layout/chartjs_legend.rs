//! The Chart.js legend box, fitted and drawn like Chart.js 4's `Legend` element
//! (`fit` / `_fitRows` / `_fitCols` / `_draw` / `drawTitle`).
//!
//! A top or bottom legend lays its entries out in rows across the box and grows down; a
//! left or right legend lays them out in columns down the box and grows sideways. Each
//! entry is a box (`boxWidth` × `boxHeight`, 40 × font size by default) or a point style,
//! half a font size of gap, and the label. `labels.padding` (10) separates the entries and
//! pads the box, which also takes 10 px more on its growing side.
//!
//! Chart.js's layout gives the box the whole canvas side when `fullSize` (the default),
//! else the chart area's side, and keeps that side whatever `maxWidth` / `maxHeight` say:
//! they clip only the side the box grows along.

use super::common::{self, TEXT_BASELINE_RATIO};
use crate::ir::{ChartSpec, Color, LegendAlign, LegendBoxStroke, LegendOptions, LegendTextAlign};
use crate::scene::{Anchor, ClipRect, Prim};
use crate::text::TextMeasurer;

/// Chart.js `labels.boxWidth` default.
const DEFAULT_BOX_WIDTH: f64 = 40.0;
/// Chart.js `labels.padding` default.
const DEFAULT_PADDING: f64 = 10.0;
/// What `fit` adds to the side the box grows along.
const FIT_EXTRA: f64 = 10.0;
/// Chart.js's default font line height.
const LINE_HEIGHT: f64 = 1.2;

/// One legend entry.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub text: String,
    pub fill: Color,
    pub stroke: Option<LegendBoxStroke>,
    /// A hidden dataset: the label is struck through.
    pub hidden: bool,
    /// The dataset's first point shape and rotation, drawn by a point-style legend
    /// unless `labels.pointStyle` names one.
    pub point_style: Option<crate::ir::DatasetPointStyle>,
    pub rotation: f64,
}

/// The entries of a chart that lists its datasets: the shown series with the hidden
/// datasets put back at their places, then `reverse`.
pub(crate) fn series_entries(spec: &ChartSpec) -> Vec<Entry> {
    let options = &spec.legend_options;
    let mut shown = spec.series.iter().map(|series| Entry {
        text: series.name.clone(),
        fill: common::legend_entry_color(spec, series),
        stroke: series.legend_stroke.clone(),
        hidden: false,
        point_style: series.legend_marker_style(),
        rotation: series.legend_marker_rotation(),
    });
    let mut hidden = options.hidden_entries.iter().peekable();
    let total = spec.series.len() + options.hidden_entries.len();
    let mut entries = Vec::with_capacity(total);
    for position in 0..total {
        let entry = if hidden
            .peek()
            .is_some_and(|entry| entry.position <= position)
        {
            hidden.next().map(hidden_entry)
        } else {
            shown.next().or_else(|| hidden.next().map(hidden_entry))
        };
        entries.extend(entry);
    }
    if options.reverse {
        entries.reverse();
    }
    entries
}

fn hidden_entry(entry: &crate::ir::HiddenLegendEntry) -> Entry {
    Entry {
        text: entry.name.clone(),
        fill: entry.color,
        stroke: entry.stroke.clone(),
        hidden: true,
        point_style: entry.point_style.clone(),
        rotation: entry.rotation,
    }
}

/// The entries of a pie-like chart: its categories, colored by dataset 0, then `reverse`.
pub(crate) fn category_entries(spec: &ChartSpec, color: impl Fn(usize) -> Color) -> Vec<Entry> {
    let strokes = spec
        .legend_options
        .chartjs
        .as_ref()
        .map_or(&[][..], |chartjs| &chartjs.category_strokes[..]);
    let mut entries: Vec<Entry> = spec
        .categories
        .iter()
        .enumerate()
        .map(|(index, text)| Entry {
            text: text.clone(),
            fill: color(index),
            stroke: strokes.get(index).cloned().flatten(),
            hidden: false,
            // Pie-like legends take only `labels.pointStyle`, unturned.
            point_style: None,
            rotation: 0.0,
        })
        .collect();
    if spec.legend_options.reverse {
        entries.reverse();
    }
    entries
}

/// The sizes that come from the options alone.
#[derive(Clone, Copy, Debug)]
struct Metrics {
    font_size: f64,
    padding: f64,
    box_width: f64,
    box_height: f64,
    /// `max(fontSize, boxHeight)`.
    item_height: f64,
    title_height: f64,
    title_font_size: f64,
}

fn metrics(options: &LegendOptions, title: Option<&str>, default_font_size: f64) -> Metrics {
    let font_size = common::legend_label_font_size(options, default_font_size);
    let chartjs = options.chartjs.as_deref();
    let finite = |value: Option<f64>| value.filter(|value| value.is_finite() && *value >= 0.0);
    // `getBoxSize`: both sides default to the font size, boxWidth to 40 through the
    // plugin's defaults.
    let mut box_width = finite(options.labels_box_width)
        .unwrap_or(DEFAULT_BOX_WIDTH)
        .min(10_000.0);
    let mut box_height = finite(options.labels_box_height)
        .unwrap_or(font_size)
        .min(10_000.0);
    if options.labels_use_point_style {
        box_height = box_height.min(font_size);
        box_width = chartjs
            .and_then(|chartjs| chartjs.point_style_width)
            .map_or(box_width.min(font_size), |width| width.min(10_000.0));
    }
    // `_computeTitleHeight` reads `title.font`, which falls back to the chart's default
    // font, not to `labels.font`.
    let title_font_size = common::legend_title_font_size(options, default_font_size);
    let padding = common::legend_title_padding(options);
    Metrics {
        font_size,
        padding: finite(options.labels_padding)
            .unwrap_or(DEFAULT_PADDING)
            .min(10_000.0),
        box_width,
        box_height,
        item_height: font_size.max(box_height),
        title_height: if title.is_some() {
            title_font_size * LINE_HEIGHT + padding.top + padding.bottom
        } else {
            0.0
        },
        title_font_size,
    }
}

/// A fitted legend box.
#[derive(Clone, Debug)]
pub(crate) struct Fitted {
    horizontal: bool,
    /// The box's size along the side it grows: its height when horizontal, else its width.
    pub thickness: f64,
    metrics: Metrics,
    /// The width of each entry: box, half a font size and the label.
    item_widths: Vec<f64>,
    /// Horizontal: each row's width, every entry counted with its trailing padding.
    line_widths: Vec<f64>,
    /// Vertical: each column's `(width, height)`.
    column_sizes: Vec<(f64, f64)>,
}

/// Fits the legend box (`Legend.fit`). `extent` is the length of the side the box keeps
/// (the canvas or chart area width for a top or bottom legend, the height for a left or
/// right one); `limit` the most it may grow the other way (Chart.js's layout allows half
/// the canvas), before `maxWidth` / `maxHeight`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fit(
    options: &LegendOptions,
    title: Option<&str>,
    entries: &[Entry],
    m: &TextMeasurer,
    default_font_size: f64,
    horizontal: bool,
    extent: f64,
    limit: f64,
) -> Fitted {
    let metrics = metrics(options, title, default_font_size);
    let font_size = metrics.font_size.min(512.0) as f32;
    let item_widths: Vec<f64> = entries
        .iter()
        .map(|entry| {
            metrics.box_width + metrics.font_size / 2.0 + m.width(&entry.text, font_size) as f64
        })
        .collect();
    let padding = metrics.padding;
    let chartjs = options.chartjs.as_deref();
    let mut line_widths = vec![0.0];
    let mut column_sizes = Vec::new();
    let thickness = if horizontal {
        // `_fitRows`.
        let line_height = metrics.item_height + padding;
        let mut total_height = metrics.title_height;
        for (index, width) in item_widths.iter().enumerate() {
            let last = line_widths.len() - 1;
            if index == 0 || line_widths[last] + width + 2.0 * padding > extent {
                total_height += line_height;
                if index > 0 {
                    line_widths.push(0.0);
                } else {
                    line_widths[last] = 0.0;
                }
            }
            *line_widths.last_mut().expect("one row") += width + padding;
        }
        let height = total_height + FIT_EXTRA;
        height.min(
            chartjs
                .and_then(|chartjs| chartjs.max_height)
                .unwrap_or(limit),
        )
    } else {
        // `_fitCols`.
        let height_limit = extent - metrics.title_height;
        let mut total_width = padding;
        let (mut column_width, mut column_height) = (0.0_f64, 0.0_f64);
        for (index, width) in item_widths.iter().enumerate() {
            if index > 0 && column_height + metrics.item_height + 2.0 * padding > height_limit {
                total_width += column_width + padding;
                column_sizes.push((column_width, column_height));
                column_width = 0.0;
                column_height = 0.0;
            }
            column_width = column_width.max(*width);
            column_height += metrics.item_height + padding;
        }
        total_width += column_width;
        column_sizes.push((column_width, column_height));
        let width = total_width + FIT_EXTRA;
        width.min(
            chartjs
                .and_then(|chartjs| chartjs.max_width)
                .unwrap_or(limit),
        )
    };
    Fitted {
        horizontal,
        thickness,
        metrics,
        item_widths,
        line_widths,
        column_sizes,
    }
}

/// `_alignStartEnd`.
fn align_start_end(align: LegendAlign, start: f64, end: f64) -> f64 {
    match align {
        LegendAlign::Start => start,
        LegendAlign::Center => (start + end) / 2.0,
        LegendAlign::End => end,
    }
}

/// The legend box on the canvas.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Draws the fitted legend into `rect` (`Legend._draw`), clipped to it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    items: &mut Vec<Prim>,
    fitted: &Fitted,
    entries: &[Entry],
    title: Option<&str>,
    rect: Rect,
    default_ink: Color,
    options: &LegendOptions,
    m: &TextMeasurer,
) {
    let Metrics {
        font_size,
        padding,
        box_width,
        box_height,
        item_height,
        title_height,
        title_font_size,
    } = fitted.metrics;
    let chartjs = options.chartjs.as_deref().cloned().unwrap_or_default();
    let rtl = chartjs.rtl;
    let ink = common::legend_label_color(options, default_ink);
    let align = options.align;
    let Rect {
        left,
        top,
        right,
        bottom,
    } = rect;
    // `getRtlAdapter(rtl, left, width)`: mirrors x across the box.
    let mirror = |x: f64| if rtl { left + right - x } else { x };
    let mut children = Vec::new();
    // Chart.js clips the legend to its box; the clip is only written when something would
    // reach past it, so a legend that fits stays plain primitives.
    let mut overflows = false;
    let outside = |x0: f64, y0: f64, x1: f64, y1: f64| {
        const EPS: f64 = 1e-6;
        x0 < left - EPS || y0 < top - EPS || x1 > right + EPS || y1 > bottom + EPS
    };

    if let Some(title) = title {
        let y = if fitted.horizontal {
            top
        } else {
            let column_height = fitted
                .column_sizes
                .iter()
                .map(|size| size.1)
                .fold(0.0, f64::max);
            align_start_end(align, top, bottom - column_height - padding - title_height)
        };
        let padding = common::legend_title_padding(options);
        let center_y = y + padding.top + title_font_size / 2.0;
        let x = if fitted.horizontal {
            let max_width = fitted.line_widths.iter().copied().fold(0.0, f64::max);
            align_start_end(align, left, right - max_width) + max_width / 2.0
        } else {
            (left + right) / 2.0
        };
        let title_width = m.width(title, title_font_size.min(512.0) as f32) as f64;
        overflows |= outside(
            x - title_width / 2.0,
            y,
            x + title_width / 2.0,
            y + title_height,
        );
        children.push(common::legend_text_prim(
            x,
            center_y + title_font_size * TEXT_BASELINE_RATIO,
            title_font_size,
            Anchor::Middle,
            options.title_color.unwrap_or(ink),
            title.to_string(),
            options,
            true,
        ));
    }

    let line_height = item_height + padding;
    let mut line = 0usize;
    let (mut x, mut y) = if fitted.horizontal {
        (
            align_start_end(align, left + padding, right - fitted.line_widths[0]),
            top + padding + title_height,
        )
    } else {
        (
            left + padding,
            align_start_end(
                align,
                top + title_height + padding,
                bottom - fitted.column_sizes[0].1,
            ),
        )
    };
    for (index, entry) in entries.iter().enumerate() {
        let width = fitted.item_widths[index];
        if fitted.horizontal {
            if index > 0 && x + width + padding > right {
                y += line_height;
                line += 1;
                let line_width = fitted.line_widths.get(line).copied().unwrap_or(0.0);
                x = align_start_end(align, left + padding, right - line_width);
            }
        } else if index > 0 && y + line_height > bottom {
            x += fitted.column_sizes.get(line).map_or(0.0, |size| size.0) + padding;
            line += 1;
            let column_height = fitted.column_sizes.get(line).map_or(0.0, |size| size.1);
            y = align_start_end(align, top + title_height + padding, bottom - column_height);
        }
        overflows |= outside(x, y, x + width, y + item_height);
        if !options.labels_use_point_style
            && let Some(stroke) = &entry.stroke
        {
            // The outline is centered on the box edge, so half of it reaches outside.
            let half = stroke.width / 2.0;
            let box_top = y + ((font_size - box_height) / 2.0).max(0.0);
            overflows |= outside(
                x - half,
                box_top - half,
                x + box_width + half,
                box_top + box_height + half,
            );
        }
        let real_x = mirror(x);
        draw_box(
            &mut children,
            entry,
            if rtl { real_x - box_width } else { real_x },
            y,
            font_size,
            box_width,
            box_height,
            options,
        );
        // `_textX`: `right` is the entry's end in a row, the box's right edge in a column.
        let text_left = x + box_width + font_size / 2.0;
        let text_right = if fitted.horizontal { x + width } else { right };
        let (text_x, anchor) = match chartjs.text_align {
            LegendTextAlign::Left => (text_left, Anchor::Start),
            LegendTextAlign::Center => ((text_left + text_right) / 2.0, Anchor::Middle),
            LegendTextAlign::Right => (text_right, Anchor::End),
        };
        let anchor = match (rtl, anchor) {
            (true, Anchor::Start) => Anchor::End,
            (true, Anchor::End) => Anchor::Start,
            (_, anchor) => anchor,
        };
        let text_x = mirror(text_x);
        let baseline = y + item_height / 2.0 + font_size * TEXT_BASELINE_RATIO;
        children.push(common::legend_text_prim(
            text_x,
            baseline,
            font_size,
            anchor,
            ink,
            entry.text.clone(),
            options,
            false,
        ));
        if entry.hidden {
            let text_width = m.width(&entry.text, font_size.min(512.0) as f32) as f64;
            let start = match anchor {
                Anchor::Start => text_x,
                Anchor::Middle => text_x - text_width / 2.0,
                Anchor::End => text_x - text_width,
            };
            children.push(common::legend_strikethrough(
                start, baseline, text_width, font_size, ink,
            ));
        }
        if fitted.horizontal {
            x += width + padding;
        } else {
            y += line_height;
        }
    }
    if !overflows {
        items.extend(children);
        return;
    }
    items.push(Prim::Group {
        translate_x: 0.0,
        translate_y: 0.0,
        clip: Some(Box::new(ClipRect {
            x: left,
            y: top,
            w: (right - left).max(0.0),
            h: (bottom - top).max(0.0),
        })),
        children,
    });
}

/// One entry's box (`drawLegendBox`): a rectangle filled and outlined like the dataset, or
/// its point style.
#[allow(clippy::too_many_arguments)]
fn draw_box(
    items: &mut Vec<Prim>,
    entry: &Entry,
    x: f64,
    y: f64,
    font_size: f64,
    box_width: f64,
    box_height: f64,
    options: &LegendOptions,
) {
    if !(box_width > 0.0 && box_height >= 0.0) {
        return;
    }
    if options.labels_use_point_style {
        // Point styles are drawn centered half a font size down, `boxHeight · √2 / 2` in
        // radius. `pointStyleWidth` (the box width here) stretches them sideways, as
        // `drawPointLegend(…, w)` does; that case still draws the legend-level style
        // inside the box.
        let stretch = options
            .chartjs
            .as_deref()
            .is_some_and(|chartjs| chartjs.point_style_width.is_some());
        if !stretch {
            // `drawPointLegend` with `labels.pointStyle || style.pointStyle`, filled and
            // outlined like the dataset's first point.
            let (stroke, stroke_width) = entry
                .stroke
                .as_ref()
                .map_or((entry.fill, 0.0), |stroke| (stroke.color, stroke.width));
            common::chartjs_point_marker(
                items,
                x + box_width / 2.0,
                y + font_size / 2.0,
                box_height * std::f64::consts::SQRT_2 / 2.0,
                entry.fill,
                stroke,
                stroke_width,
                options
                    .labels_point_style
                    .map(crate::ir::DatasetPointStyle::from)
                    .or_else(|| entry.point_style.clone()),
                entry.rotation,
            );
            return;
        }
        common::legend_point_marker(
            items,
            x,
            y + font_size / 2.0 - box_height / 2.0,
            box_width,
            box_height,
            entry.fill,
            options,
            stretch,
        );
        return;
    }
    let top = y + ((font_size - box_height) / 2.0).max(0.0);
    items.push(Prim::Rect {
        x,
        y: top,
        w: box_width,
        h: box_height,
        fill: entry.fill,
    });
    if let Some(stroke) = &entry.stroke {
        let d = format!(
            "M {} {} L {} {} L {} {} L {} {} Z",
            crate::num::fmt_num(x),
            crate::num::fmt_num(top),
            crate::num::fmt_num(x + box_width),
            crate::num::fmt_num(top),
            crate::num::fmt_num(x + box_width),
            crate::num::fmt_num(top + box_height),
            crate::num::fmt_num(x),
            crate::num::fmt_num(top + box_height),
        );
        let outline = if stroke.dash.is_empty() {
            Prim::Path {
                d,
                fill: None,
                stroke: Some(stroke.color),
                stroke_width: stroke.width,
            }
        } else {
            Prim::StyledPath {
                d,
                stroke: stroke.color,
                stroke_width: stroke.width,
                dash: stroke.dash.clone(),
                dash_offset: stroke.dash_offset,
            }
        };
        if stroke.cap == crate::ir::LineCap::default()
            && stroke.join == crate::ir::LineJoin::default()
        {
            items.push(outline);
        } else {
            items.push(Prim::StrokeStyle {
                cap: stroke.cap,
                join: stroke.join,
                children: vec![outline],
            });
        }
    }
}

/// The legend of a Chart.js chart, ready to reserve its band and draw.
pub(crate) struct Placed<'a> {
    spec: &'a ChartSpec,
    entries: Vec<Entry>,
    fitted: Fitted,
    title: Option<&'a str>,
    limit: f64,
    default_font_size: f64,
}

impl<'a> Placed<'a> {
    /// Fits the legend of `spec` with `entries` against the canvas: a top or bottom legend
    /// across its width, a left or right one down its height; either may grow to half the
    /// canvas the other way (Chart.js's `hBoxMaxHeight` / `vBoxMaxWidth`).
    pub(crate) fn new(
        spec: &'a ChartSpec,
        entries: Vec<Entry>,
        m: &TextMeasurer,
        default_font_size: f64,
    ) -> Self {
        let title = common::legend_title(spec);
        let horizontal = matches!(
            spec.legend,
            crate::ir::LegendPos::Top | crate::ir::LegendPos::Bottom
        );
        // Chart.js sizes the layout from the whole canvas, which reaches past this view
        // when a Chart.js title is laid out around it. `hBoxMaxHeight = availableHeight / 2`;
        // `vBoxMaxWidth` also splits the half width between every displayed left or right
        // box (y scales, side titles and the legend). A full-size legend fits against the
        // canvas side it spans, any other against this view.
        let chartjs = spec.legend_options.chartjs.as_deref();
        let (inset_left, inset_top, inset_right, inset_bottom) =
            chartjs.map_or((0.0, 0.0, 0.0, 0.0), |legend| legend.canvas_inset);
        let canvas_width = spec.width + inset_left + inset_right;
        let canvas_height = spec.height + inset_top + inset_bottom;
        let full_size = chartjs.is_none_or(|legend| legend.full_size);
        let refit_extent = chartjs.and_then(|legend| legend.refit_extent);
        let (extent, limit) = if horizontal {
            (
                if full_size {
                    canvas_width
                } else {
                    refit_extent.unwrap_or(spec.width)
                },
                canvas_height / 2.0,
            )
        } else {
            (
                if full_size {
                    canvas_height
                } else {
                    refit_extent.unwrap_or(spec.height)
                },
                canvas_width / 2.0 / vertical_box_count(spec) as f64,
            )
        };
        let fitted = fit(
            &spec.legend_options,
            title,
            &entries,
            m,
            default_font_size,
            horizontal,
            extent.max(0.0),
            limit.max(0.0),
        );
        Self {
            spec,
            entries,
            fitted,
            title,
            limit: limit.max(0.0),
            default_font_size,
        }
    }

    /// The band the legend takes: its height for a top or bottom legend, else its width.
    pub(crate) fn thickness(&self) -> f64 {
        self.fitted.thickness
    }

    /// Draws a top or bottom legend in the band starting at `top`, across `left..right`
    /// (the canvas when `fullSize`), or a left or right one in the band starting at `left`,
    /// down `top..bottom`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        items: &mut Vec<Prim>,
        band_start: f64,
        span: (f64, f64),
        ink: Color,
        m: &TextMeasurer,
    ) {
        let rect = if self.fitted.horizontal {
            Rect {
                left: span.0,
                top: band_start,
                right: span.1,
                bottom: band_start + self.fitted.thickness,
            }
        } else {
            Rect {
                left: band_start,
                top: span.0,
                right: band_start + self.fitted.thickness,
                bottom: span.1,
            }
        };
        // A legend that is not full-size spans the chart area, which is only known once the
        // band is reserved. [`refit_to_chart_area`] reserves the band from a first drawing's
        // chart area; the rows or columns are refit to the final span with that thickness,
        // so wrapping and alignment agree with what is drawn (what no longer fits is clipped).
        let refitted;
        let fitted = if self.full_size() {
            &self.fitted
        } else {
            record_chart_area_side(span.1 - span.0);
            let mut fitted = fit(
                &self.spec.legend_options,
                self.title,
                &self.entries,
                m,
                self.default_font_size,
                self.fitted.horizontal,
                (span.1 - span.0).max(0.0),
                self.limit,
            );
            fitted.thickness = self.fitted.thickness;
            refitted = fitted;
            &refitted
        };
        draw(
            items,
            fitted,
            &self.entries,
            self.title,
            rect,
            ink,
            &self.spec.legend_options,
            m,
        );
    }

    /// Whether the band spans the canvas (`fullSize`) rather than the chart area.
    pub(crate) fn full_size(&self) -> bool {
        self.spec
            .legend_options
            .chartjs
            .as_ref()
            .is_none_or(|chartjs| chartjs.full_size)
    }
}

thread_local! {
    /// `None` outside [`refit_to_chart_area`]; while it draws a chart, `Some` of the chart
    /// area's side that its legend spans (`Some(None)` until a legend that is not
    /// `fullSize` reports one).
    static CHART_AREA_SIDE: std::cell::Cell<Option<Option<f64>>> =
        const { std::cell::Cell::new(None) };
}

fn record_chart_area_side(side: f64) {
    CHART_AREA_SIDE.with(|cell| {
        if cell.get().is_some() {
            cell.set(Some(Some(side)));
        }
    });
}

/// Draws a chart with `build`, refitting a Chart.js legend that is not `fullSize` against
/// the chart area like Chart.js's layout: the box is fitted against the canvas side (less
/// the full-size boxes) first, and once the scales have taken their room it is fitted
/// again against the chart area's side, which sets its final thickness. The chart area is
/// only known after a drawing, so such a chart is drawn once to learn it and again with
/// the legend refitted.
pub(crate) fn refit_to_chart_area<T>(
    spec: &ChartSpec,
    mut build: impl FnMut(&ChartSpec) -> T,
) -> T {
    let refits = !matches!(spec.legend, crate::ir::LegendPos::None)
        && spec
            .legend_options
            .chartjs
            .as_deref()
            .is_some_and(|legend| !legend.full_size && legend.refit_extent.is_none());
    if !refits {
        return build(spec);
    }
    let outer = CHART_AREA_SIDE.with(|cell| cell.replace(Some(None)));
    let first = build(spec);
    let side = CHART_AREA_SIDE.with(|cell| cell.replace(outer)).flatten();
    let Some(side) = side.filter(|side| side.is_finite()) else {
        return first;
    };
    let mut refit = spec.clone();
    if let Some(legend) = refit.legend_options.chartjs.as_deref_mut() {
        legend.refit_extent = Some(side.max(0.0));
    }
    build(&refit)
}

/// `visibleVerticalBoxCount`: the left and right layout boxes whose `display` is not
/// `false`, the legend included. Radial and pie charts have no such scale.
fn vertical_box_count(spec: &ChartSpec) -> usize {
    use crate::ir::ChartKind;
    let shown = |axis: &crate::ir::AxisSpec| {
        // `scales.<id>.display: false` leaves no labels, grid, border or title.
        !(axis.ticks.hide_labels
            && !axis.grid.display
            && !axis.border.display
            && axis.title.is_none())
    };
    let scales = match &spec.kind {
        ChartKind::Pie { .. } | ChartKind::Radar | ChartKind::PolarArea => 0,
        ChartKind::Bar { horizontal, .. } | ChartKind::Mixed { horizontal, .. } if *horizontal => {
            usize::from(shown(&spec.y_axis))
        }
        _ => {
            usize::from(shown(&spec.y_axis))
                + spec.value_axes.as_deref().map_or(0, |axes| {
                    axes.extra.iter().filter(|extra| shown(&extra.axis)).count()
                })
        }
    };
    scales
        + spec
            .legend_options
            .chartjs
            .as_deref()
            .map_or(0, |legend| legend.side_titles)
        + 1
}
