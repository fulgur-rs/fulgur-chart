//! Vega-Lite legends of a chart or of a composition node, drawn beside the chart as Vega's layout does.
//!
//! The chart is laid out without its legends (`LegendFrame::inner`) and the legends go
//! around it: `orient: "right"` starts 18 px right of the plot area at its top edge,
//! `"left"` 18 px left of the axes, `"top"` and `"bottom"` 18 px above and below, and the
//! corner legends (`"top-left"` ...) 18 px inside the plot area. The
//! spacing constants are Vega 6's `config.legend`, and the entry geometry follows
//! `legend-symbol-groups.js` and the grid layout of `vega-view-transforms`.

use super::vega_composition::PlotRect;
use super::{ChartSize, common, vega_text, vega_view};
use crate::ir::{
    ChartJsTitleAlign, ChartSpec, Color, DatasetPointStyle, LegendPos, SizeMode, TextBaseline,
    VegaClasses, VegaColorRamp, VegaHeaderOrient, VegaLegend, VegaLegendGradient, VegaLegendOrient,
    VegaLegendShape, VegaLegendStyle, VegaLegendSymbol,
};
use crate::scale::D3Ticks;
use crate::scene::{Anchor, ClipRect, GradientRect, Prim, Scene, StyledText};
use crate::temporal::vega_dates;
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
    /// The right and lower ends of the label.
    size: (f64, f64),
    label: String,
    label_x: f64,
    label_y: f64,
}

/// The bar of a continuous color scale, positioned inside its legend.
struct GradientBox<'a> {
    gradient: &'a VegaLegendGradient,
    vertical: bool,
    x: f64,
    y: f64,
    length: f64,
    thickness: f64,
    /// Position, anchor and text of the labels.
    labels: Vec<(f64, f64, Anchor, String)>,
    /// Where the block of each class begins and ends, and its color. Empty for a bar whose
    /// colors change gradually.
    blocks: Vec<(f64, f64, Color)>,
}

/// The title, positioned inside its legend.
struct TitleBox {
    lines: Vec<String>,
    x: f64,
    y: f64,
    anchor: Anchor,
    rotate_deg: Option<f64>,
}

/// A measured legend.
struct LegendBox<'a> {
    legend: &'a VegaLegend,
    title: Option<TitleBox>,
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
    legend.style.label_font_size.unwrap_or(LABEL_FONT)
}

/// From one line of a title to the next, in Vega.
fn title_line_height(size: f64) -> f64 {
    size + 2.0
}

fn title_font(legend: &VegaLegend) -> f64 {
    legend.style.title_font_size.unwrap_or(TITLE_FONT)
}

/// Vega's `size` of an entry: the symbol with its outline, at least one label line.
fn entry_size(symbol: &VegaLegendSymbol, font: f64) -> f64 {
    (2.0 * symbol.radius + symbol.stroke_width).ceil().max(font)
}

/// The left, top, right and bottom ends of a symbol around its center. Vega adds twice the
/// stroke width around stroked symbols, the longest miter tip its default limit allows.
fn symbol_bounds(symbol: &VegaLegendSymbol) -> [f64; 4] {
    let half = match &symbol.shape {
        VegaLegendShape::Stroke => 0.0,
        VegaLegendShape::Point(
            DatasetPointStyle::VegaTriangleUp | DatasetPointStyle::VegaTriangleDown,
        ) => symbol.radius * 3.0_f64.sqrt() / 2.0,
        VegaLegendShape::Point(_) => symbol.radius,
    };
    let [left, top, right, bottom] = match &symbol.shape {
        VegaLegendShape::Point(DatasetPointStyle::VegaPath(path)) => {
            path.bounds().map(|end| end * symbol.radius)
        }
        _ => [-symbol.radius, -half, symbol.radius, half],
    };
    let outline = if symbol.outline_room {
        2.0 * symbol.stroke_width
    } else {
        0.0
    };
    [
        left - outline,
        top - outline,
        right + outline,
        bottom + outline,
    ]
}

/// The height that the symbols of a legend are cut to.
fn clip_height(legend: &VegaLegend) -> Option<f64> {
    legend.style.clip_height.filter(|height| *height > 0.0)
}

/// Whether the entries of a legend, or its color bar, run horizontally.
fn is_horizontal(legend: &VegaLegend) -> bool {
    runs_horizontally(legend, legend.orient, legend.style.horizontal)
}

/// The same for the legend on another side.
fn runs_horizontally(
    legend: &VegaLegend,
    orient: VegaLegendOrient,
    horizontal: Option<bool>,
) -> bool {
    horizontal.unwrap_or(match orient {
        VegaLegendOrient::Top | VegaLegendOrient::Bottom => true,
        orient => {
            let bar = legend.gradient.as_ref();
            orient.is_corner() && bar.is_some_and(|bar| bar.ramp.classes.is_none())
        }
    })
}

/// How long the color bar of `legend` is beside a view of the given size.
fn gradient_length(legend: &VegaLegend, view: (f64, f64)) -> f64 {
    let is_classed = legend
        .gradient
        .as_ref()
        .is_some_and(|bar| bar.ramp.classes.is_some());
    let drawn = (legend.orient, legend.style.horizontal);
    let (orient, horizontal) = legend.own_side.unwrap_or(drawn);
    let fitted = if is_classed {
        // `config.legend.gradientLength` of Vega.
        GRADIENT_MAX_LENGTH
    } else if !runs_horizontally(legend, orient, horizontal) {
        view.1.clamp(GRADIENT_MIN_HEIGHT, GRADIENT_MAX_LENGTH)
    } else if matches!(orient, VegaLegendOrient::Top | VegaLegendOrient::Bottom) {
        view.0.clamp(GRADIENT_MIN_WIDTH, GRADIENT_MAX_LENGTH)
    } else {
        GRADIENT_MIN_WIDTH
    };
    legend.style.gradient_length.unwrap_or(fitted)
}

/// The bar with its labels at `(left, top)`, and the size they take from there.
fn measure_gradient<'a>(
    gradient: &'a VegaLegendGradient,
    vertical: bool,
    length: f64,
    (left, top): (f64, f64),
    style: &VegaLegendStyle,
    m: &TextMeasurer,
) -> (GradientBox<'a>, f64, f64) {
    let font = style.label_font_size.unwrap_or(LABEL_FONT);
    let thickness = style.gradient_thickness.unwrap_or(GRADIENT_THICKNESS);
    let label_start = thickness + style.label_offset.unwrap_or(GRADIENT_LABEL_OFFSET);
    let VegaColorRamp { min, max, .. } = gradient.ramp;
    let fitted = (2.0 * (length / 100.0).floor()).max(2.0);
    let format = gradient.format.as_ref();
    let ticks = D3Ticks::new(min, max, gradient.tick_count.unwrap_or(fitted)).with_format(format);
    let classes = gradient.ramp.classes.as_ref();
    let mut blocks = Vec::new();
    let values = if let Some(classes) = classes {
        blocks = class_blocks(classes, gradient, length);
        let text = classes.labels(format, gradient.tick_count);
        // The first block has a label without text.
        blocks
            .iter()
            .enumerate()
            .map(|(index, (start, _, value, _))| {
                let label = (index > 0).then(|| text(*value));
                (start / length, label.unwrap_or_default())
            })
            .collect()
    } else if let Some(format) = &gradient.time_format {
        let dates = gradient.values.clone().unwrap_or_else(|| {
            let dates = vega_dates(min, max, gradient.tick_count.unwrap_or(fitted));
            // With fewer than three ticks Vega labels the ends of the scale.
            if dates.len() < 3 && min != max {
                vec![min, max]
            } else {
                dates
            }
        });
        dates
            .iter()
            .map(|&date| {
                let label = format.format(date as i64).unwrap_or_default();
                let place = if min == max {
                    0.5
                } else {
                    fraction(date, min, max)
                };
                (place, label)
            })
            .collect()
    } else if let Some(values) = &gradient.values {
        let mut seen = std::collections::HashSet::with_capacity(values.len());
        values
            .iter()
            // `+ 0.0` turns -0 into 0.
            .filter(|value| seen.insert((**value + 0.0).to_bits()))
            .map(|&value| {
                let label = if min == max {
                    single_value_label(value, format)
                } else {
                    ticks.label(value)
                };
                (fraction(value, min, max), label)
            })
            .collect()
    } else if min == max {
        vec![(0.5, single_value_label(min, format))]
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
            let position = if gradient.ramp.descending {
                1.0 - position
            } else {
                position
            };
            let label = match style.label_limit {
                Some(limit) => vega_text::truncate_to(&label, limit, None, font, m),
                None => label,
            };
            let width = f64::from(m.width(&label, font as f32));
            if vertical {
                let baseline = match position {
                    _ if classes.is_some() && min == max => middle,
                    p if p <= 0.0 => below,
                    p if p >= 1.0 => above,
                    _ => middle,
                };
                let x = label_start;
                let y = (1.0 - position) * length + baseline;
                let span = (y - ascent, y - ascent + font);
                (span, x + width, (left + x, top + y, Anchor::Start, label))
            } else {
                let (anchor, before) = match position {
                    _ if classes.is_some() && min == max => (Anchor::Middle, width / 2.0),
                    p if p <= 0.0 => (Anchor::Start, 0.0),
                    p if p >= 1.0 => (Anchor::End, width),
                    _ => (Anchor::Middle, width / 2.0),
                };
                let x = match &classes {
                    // Vega puts the only label of a bar without length at its start.
                    Some(_) if min == max => 0.0,
                    _ => position * length,
                };
                let y = label_start + above;
                let span = (x - before, x - before + width);
                (span, span.1, (left + x, top + y, anchor, label))
            }
        })
        .collect();
    // Labels without text do not count.
    labels.retain(|label| !label.2.3.is_empty() || classes.is_none());
    if classes.is_some_and(|classes| classes.drops_single_labels) {
        drop_single_labels(&mut labels, |label| label.0);
    } else {
        drop_overlapping(&mut labels, |label| label.0);
    }
    let right = labels.iter().map(|label| label.1).fold(0.0, f64::max);
    let (width, height) = if vertical {
        let bottom = labels.iter().map(|label| label.0.1).fold(length, f64::max);
        (right.max(thickness), bottom)
    } else {
        let bottom = if labels.is_empty() {
            thickness
        } else {
            (label_start + above - ascent + font).max(thickness)
        };
        (right.max(length), bottom)
    };
    let gradient = GradientBox {
        gradient,
        vertical,
        x: left,
        y: top,
        length,
        thickness,
        labels: labels.into_iter().map(|(_, _, label)| label).collect(),
        blocks: blocks
            .into_iter()
            .map(|(start, end, _, color)| (start, end, color))
            .collect(),
    };
    (gradient, width, height)
}

/// Vega's `labelOverlap: "parity"`: drop every other label until none overlap or only two
/// are left. The last label then stays in place of the second.
fn drop_overlapping<T>(labels: &mut Vec<T>, span: impl Fn(&T) -> (f64, f64)) {
    reduce_labels(
        labels,
        |label| span(label),
        |shown, _| shown.into_iter().step_by(2).collect(),
    );
}

/// Vega's `labelOverlap: "greedy"`: drop each label that overlaps the last one kept.
fn drop_single_labels<T>(labels: &mut Vec<T>, span: impl Fn(&T) -> (f64, f64)) {
    reduce_labels(
        labels,
        |label| span(label),
        |shown, overlap| {
            let mut kept: Vec<usize> = Vec::with_capacity(shown.len());
            for index in shown {
                if kept.last().is_none_or(|last| !overlap(*last, index)) {
                    kept.push(index);
                }
            }
            kept
        },
    );
}

/// Let `reduce` drop labels until none overlap or only two are left. The last label then stays
/// in place of the second.
fn reduce_labels<T>(
    labels: &mut Vec<T>,
    span: impl Fn(&T) -> (f64, f64),
    reduce: impl Fn(Vec<usize>, &dyn Fn(usize, usize) -> bool) -> Vec<usize>,
) {
    let count = labels.len();
    let mut shown: Vec<usize> = (0..count).collect();
    let is_overlap = |first: usize, second: usize| {
        let (a, b) = (span(&labels[first]), span(&labels[second]));
        a.0 < b.1 && b.0 < a.1
    };
    let overlap = |shown: &[usize]| shown.windows(2).any(|pair| is_overlap(pair[0], pair[1]));
    while shown.len() > 2 && overlap(&shown) {
        shown = reduce(shown, &is_overlap);
    }
    if shown.len() < 3 && shown.last().is_some_and(|last| last + 1 < count) {
        shown.truncate(1);
        shown.push(count - 1);
    }
    let mut index = 0;
    let mut shown = shown.into_iter().peekable();
    labels.retain(|_| {
        index += 1;
        shown.next_if_eq(&(index - 1)).is_some()
    });
}

/// The block of a value that the scale does not hold.
const NO_COLOR: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0.0,
};

/// The blocks of a bar of classes: where each begins and ends, its number and its color.
fn class_blocks(
    classes: &VegaClasses,
    gradient: &VegaLegendGradient,
    length: f64,
) -> Vec<(f64, f64, f64, Color)> {
    let values = gradient.values.clone().unwrap_or_else(|| {
        let first = std::iter::once(classes.start());
        first.chain(classes.bounds.iter().copied()).collect()
    });
    let mut values = values;
    // Of equal ones, Vega keeps one block.
    values.dedup();
    let (min, max) = classes.span;
    // Without any length of the domain, the first block has none and the others start at the end.
    let place = |value: f64| match max > min {
        true => fraction(value, min, max) * length,
        false => length,
    };
    let colors = &gradient.ramp.colors;
    values
        .iter()
        .enumerate()
        .map(|(index, &value)| {
            let start = if index == 0 { 0.0 } else { place(value) };
            let end = match values.get(index + 1) {
                _ if max <= min => start,
                None => length,
                Some(next) => place(*next),
            };
            let color = classes
                .place(value, colors.len())
                .map_or(NO_COLOR, |place| colors[place]);
            (start, end, value, color)
        })
        .collect()
}

/// The place of `value` between `min` and `max`, which may be too far apart to subtract.
pub(crate) fn fraction(value: f64, min: f64, max: f64) -> f64 {
    let half = max / 2.0 - min / 2.0;
    if half > 0.0 && half.is_finite() {
        (value / 2.0 - min / 2.0) / half
    } else {
        0.5
    }
}

/// d3 has no step to round the only value of a scale by and keeps six digits.
pub(crate) fn single_value_label(
    value: f64,
    format: Option<&crate::d3format::NumberFormat>,
) -> String {
    if let Some(format) = format {
        return format.for_single(value).format(value);
    }
    crate::d3format::NumberFormat::parse(",.6f").map_or_else(
        |_| crate::d3format::js_to_string(value),
        |format| format.format(value),
    )
}

/// Measure a legend beside a view of the given size.
fn measure<'a>(legend: &'a VegaLegend, view: (f64, f64), m: &TextMeasurer) -> LegendBox<'a> {
    let style = &legend.style;
    let title_size = title_font(legend);
    let title_limit = style.title_limit.unwrap_or(TITLE_LIMIT);
    let title = legend.title.as_deref().map(|title| {
        let lines = title
            .split('\n')
            .map(|line| vega_text::truncate_to(line.trim(), title_limit, None, title_size, m));
        lines.collect::<Vec<_>>()
    });
    let padding = style.padding.unwrap_or(0.0);
    let vertical_bar = legend.gradient.is_some() && !is_horizontal(legend);
    let (mut entries, mut gradient) = (Vec::new(), None);
    let mut bar = None;
    let content = if let Some(ramp) = &legend.gradient {
        let length = gradient_length(legend, view);
        let (measured, width, height) =
            measure_gradient(ramp, vertical_bar, length, (0.0, 0.0), style, m);
        bar = Some(if vertical_bar {
            (measured.thickness, length)
        } else {
            (length, measured.thickness)
        });
        gradient = Some(measured);
        (width, height)
    } else {
        let (boxes, width, height) = measure_entries(legend, m);
        entries = boxes;
        (width, height)
    };
    let placed = place_title(
        style,
        title.map(|lines| {
            let widths = lines
                .iter()
                .map(|line| f64::from(m.width(line, title_size as f32)));
            let width = widths.fold(0.0, f64::max);
            (lines, width, title_size)
        }),
        content,
        bar,
        vertical_bar,
    );
    let (dx, dy) = placed.content;
    for entry in &mut entries {
        entry.x += dx;
        entry.y += dy;
    }
    if let Some(gradient) = &mut gradient {
        gradient.x += dx;
        gradient.y += dy;
        for label in &mut gradient.labels {
            label.0 += dx;
            label.1 += dy;
        }
    }
    let (right, bottom) = placed.end;
    LegendBox {
        legend,
        title: placed.title,
        entries,
        gradient,
        width: (right + padding).ceil(),
        height: (bottom + padding).ceil(),
    }
}

/// Where the parts of a legend are.
struct PlacedTitle {
    title: Option<TitleBox>,
    /// The start of the entries or the bar.
    content: (f64, f64),
    /// The right and lower ends of all.
    end: (f64, f64),
}

/// Vega's `legendGroupLayout`. `title` has the lines with their width and font size, `content` the
/// size of the entries or of the bar with its labels, and `bar` that of the bar itself.
fn place_title(
    style: &VegaLegendStyle,
    title: Option<(Vec<String>, f64, f64)>,
    content: (f64, f64),
    bar: Option<(f64, f64)>,
    vertical_bar: bool,
) -> PlacedTitle {
    use ChartJsTitleAlign::{Center, End, Start};
    let padding = style.padding.unwrap_or(0.0);
    let round = |value: f64| (value + 0.5).floor();
    let Some((lines, width, size)) = title else {
        return PlacedTitle {
            title: None,
            content: (padding, padding),
            end: (padding + content.0, padding + content.1),
        };
    };
    let gap = style.title_padding.unwrap_or(TITLE_PADDING);
    let orient = style.title_orient.unwrap_or(VegaHeaderOrient::Top);
    let beside = matches!(orient, VegaHeaderOrient::Left | VegaHeaderOrient::Right);
    let anchor = style
        .title_anchor
        .unwrap_or(if beside { Center } else { Start });
    // A title beside a vertical bar runs along it.
    let turned = vertical_bar && beside;
    let align = match (turned, orient) {
        (true, VegaHeaderOrient::Right) => match anchor {
            Start => End,
            Center => Center,
            End => Start,
        },
        (false, VegaHeaderOrient::Left | VegaHeaderOrient::Right) => Start,
        _ => anchor,
    };
    // The start of the text before its position, along its line.
    let before = match align {
        Start => 0.0,
        Center => width / 2.0,
        End => width,
    };
    // Vega's baselines: how far below the position the text stands.
    let (top, middle, bottom) = (
        (0.79 * size).round(),
        (0.3 * size).round(),
        -(0.21 * size).round(),
    );
    let below = match (turned, orient) {
        (true, VegaHeaderOrient::Right) => bottom,
        (true, _) => top,
        (false, _) if beside => match anchor {
            Start => top,
            Center => middle,
            End => bottom,
        },
        _ => top,
    };
    let line = below - (0.8 * size).round();
    // The room of the lines after the first.
    let more = lines.len().saturating_sub(1) as f64 * title_line_height(size);
    let high = size + more;
    // The bounds around the position, and where the text starts to be drawn.
    let ((x1, x2), (y1, y2), pen, rotate_deg) = match (turned, orient) {
        (true, VegaHeaderOrient::Right) => (
            (-line - high, -line),
            (-before, width - before),
            (-below, 0.0),
            Some(90.0),
        ),
        (true, _) => (
            (line, line + high),
            (before - width, before),
            (below, 0.0),
            Some(-90.0),
        ),
        _ => (
            (-before, width - before),
            (line, line + high),
            (0.0, below),
            None,
        ),
    };
    let (mut entry_x, mut entry_y) = (padding, padding);
    match orient {
        VegaHeaderOrient::Left => entry_x += (x2 - x1).ceil() + gap,
        VegaHeaderOrient::Top => entry_y += (y2 - y1) + gap,
        VegaHeaderOrient::Right | VegaHeaderOrient::Bottom => {}
    }
    let entry_end = (entry_x + content.0, entry_y + content.1);
    // Vega's `legendTitleOffset`: along the bar or the entries. `along_side` is for titles
    // left and right of them.
    let offset = |anchor: ChartJsTitleAlign, vertical: bool, along_side: bool, whole: bool| {
        // The bounds of the bar do not move with it.
        let end = bar
            .filter(|_| (along_side || !vertical_bar) && !whole)
            .unwrap_or(entry_end);
        let span = if vertical { end.1 } else { end.0 } - padding;
        let (start, end) = if vertical_bar && along_side {
            (span, 0.0)
        } else {
            (0.0, span)
        };
        // The lines of a title beside the legend end where a single one would.
        let more = if along_side { more } else { 0.0 };
        round(match anchor {
            Start => start,
            Center => 0.5 * (span - more),
            End => end - more,
        })
    };
    let (mut x, mut y) = (padding, padding);
    match orient {
        VegaHeaderOrient::Left => y += offset(anchor, true, true, false),
        VegaHeaderOrient::Right => {
            x += offset(End, false, false, false) + gap;
            y += offset(anchor, true, true, false);
        }
        VegaHeaderOrient::Bottom => {
            x += offset(anchor, false, false, false);
            y += offset(End, true, false, true) + gap;
        }
        VegaHeaderOrient::Top => x += offset(anchor, false, false, false),
    }
    // A title that sticks out at the left moves all of it.
    let shift = (-round(x + x1 - padding)).max(0.0);
    x += shift;
    entry_x += shift;
    PlacedTitle {
        title: Some(TitleBox {
            lines,
            x: x + pen.0,
            y: y + pen.1,
            anchor: match align {
                Start => Anchor::Start,
                Center => Anchor::Middle,
                End => Anchor::End,
            },
            rotate_deg,
        }),
        content: (entry_x, entry_y),
        end: if content.1 > 0.0 {
            ((entry_x + content.0).max(x + x2), entry_end.1.max(y + y2))
        } else {
            (x + x2, y + y2)
        },
    }
}

/// Arrange the entries of a legend in Vega's grid, and measure it.
fn measure_entries<'a>(legend: &'a VegaLegend, m: &TextMeasurer) -> (Vec<EntryBox<'a>>, f64, f64) {
    let style = &legend.style;
    let font = label_font(legend);
    let count = legend.entries.len();
    let columns = style.columns.unwrap_or(usize::from(!is_horizontal(legend)));
    // A legend with columns lines its symbols up; a single row gives each its own width.
    let widest = (columns > 0).then(|| {
        legend
            .entries
            .iter()
            // Vega measures the column before it adds the entry for the rest.
            .filter(|entry| !entry.is_rest)
            .map(|entry| entry_size(&entry.symbol, font))
            .fold(0.0, f64::max)
    });
    // Vertical legends fill one column after the other.
    let mut order: Vec<usize> = (0..count).collect();
    if !is_horizontal(legend) {
        let rows = count.div_ceil(columns.max(1)).max(1);
        order.sort_by_key(|index| (index % rows, *index));
    }
    let columns = if columns == 0 { count } else { columns }.max(1);
    let rows = count.div_ceil(columns);

    // Vega's `middle` baseline and text bounds.
    let baseline = (0.3 * font).round();
    let text_top = baseline - (0.8 * font).round();
    let label_limit = style.label_limit.unwrap_or(LABEL_LIMIT);
    let label_offset = style.label_offset.unwrap_or(LABEL_OFFSET);
    let overhang = |low: f64| if low < 0.0 { (-low).ceil() } else { 0.0 };
    // The width of each column and the height of each row, and the gaps before them.
    let mut column_widths = vec![(0.0_f64, 0.0_f64); columns.min(count)];
    let mut row_heights = vec![(0.0_f64, 0.0_f64); rows];
    let mut extents = Vec::with_capacity(count);
    let mut entries = Vec::with_capacity(count);
    for (place, entry) in order
        .into_iter()
        .map(|index| &legend.entries[index])
        .enumerate()
    {
        let symbol = &entry.symbol;
        let size = entry_size(symbol, font);
        let column = widest.unwrap_or(size);
        // A cut symbol takes the height that it is cut to, whatever its size.
        let center = clip_height(legend).unwrap_or(size) / 2.0;
        let bounds = symbol_bounds(symbol);
        let label = vega_text::truncate_to(&entry.label, label_limit, None, font, m);
        let label_x = column + label_offset;
        let (above, below) = clip_height(legend).map_or((bounds[1], bounds[3]), |height| {
            (-height / 2.0, height / 2.0)
        });
        let (mut left, mut right) = (0.0, label_x + f64::from(m.width(&label, font as f32)));
        let label_end = right;
        if clip_height(legend).is_none() {
            left = column / 2.0 + bounds[0];
            right = right.max(column / 2.0 + bounds[2]);
        }
        let top = (center + above).min(center + text_top);
        let bottom = (center + below).max(center + text_top + font);
        let (gap, width) = &mut column_widths[place % columns];
        *gap = gap.max(overhang(left));
        *width = width.max(right.ceil());
        let (gap, height) = &mut row_heights[place / columns];
        *gap = gap.max(overhang(top));
        *height = height.max(bottom.ceil());
        extents.push((right, bottom));
        entries.push(EntryBox {
            x: 0.0,
            y: 0.0,
            symbol,
            symbol_x: column / 2.0,
            symbol_y: center,
            size: (label_end, center + text_top + font),
            label,
            label_x,
            label_y: center + baseline,
        });
    }
    let starts = |tracks: &[(f64, f64)], padding: f64| -> Vec<f64> {
        let mut end = 0.0;
        tracks
            .iter()
            .enumerate()
            .map(|(index, (gap, length))| {
                let start = if index == 0 { 0.0 } else { end + padding + gap };
                end = start + length;
                start
            })
            .collect()
    };
    let xs = starts(
        &column_widths,
        style.column_padding.unwrap_or(COLUMN_PADDING),
    );
    let ys = starts(&row_heights, style.row_padding.unwrap_or(ROW_PADDING));
    let (mut width, mut height) = (0.0_f64, 0.0_f64);
    for (place, (entry, (right, bottom))) in entries.iter_mut().zip(extents).enumerate() {
        let row = place / columns;
        entry.x = xs[place % columns];
        entry.y = ys[row];
        if columns > 1 {
            // Vega centers entries on their row, but takes the row's own position for a
            // part of their height, so in effect only on the first one.
            entry.y += ((row_heights[row].1 - bottom - ys[row]) / 2.0).max(0.0);
        }
        width = width.max(entry.x + right);
        height = height.max(entry.y + bottom);
    }
    (entries, width, height)
}

impl LegendBox<'_> {
    fn draw(&self, items: &mut Vec<Prim>, x: f64, y: f64) {
        let legend = self.legend;
        let font = label_font(legend);
        for entry in &self.entries {
            let (left, top) = (x + entry.x, y + entry.y);
            let mut symbol = Vec::new();
            draw_symbol(
                &mut symbol,
                entry.symbol,
                left + entry.symbol_x,
                top + entry.symbol_y,
            );
            match clip_height(legend) {
                Some(h) => items.push(Prim::Group {
                    translate_x: 0.0,
                    translate_y: 0.0,
                    clip: Some(Box::new(ClipRect {
                        x: left,
                        y: top,
                        w: entry.size.0,
                        // Vega cuts at the end of the entry, which holds the label.
                        h: h.max(entry.size.1),
                    })),
                    children: symbol,
                }),
                None => items.extend(symbol),
            }
            items.push(Prim::Text {
                x: left + entry.label_x,
                y: top + entry.label_y,
                size: font,
                anchor: Anchor::Start,
                fill: legend.style.label_color.unwrap_or(BLACK),
                content: entry.label.clone(),
                rotate_deg: None,
            });
        }
        if let Some(gradient) = &self.gradient {
            gradient.draw(items, legend, x, y);
        }
        if let Some(title) = &self.title {
            let size = title_font(legend);
            let drawn = title.lines.iter().enumerate();
            for (index, line) in drawn.filter(|(_, line)| !line.is_empty()) {
                // Across the lines, which turn with the text.
                let down = index as f64 * title_line_height(size);
                let (dx, dy) = match title.rotate_deg {
                    Some(angle) if angle < 0.0 => (down, 0.0),
                    Some(_) => (-down, 0.0),
                    None => (0.0, down),
                };
                items.push(Prim::StyledText(Box::new(StyledText {
                    x: x + title.x + dx,
                    y: y + title.y + dy,
                    size,
                    anchor: title.anchor,
                    fill: legend.style.title_color.unwrap_or(BLACK),
                    content: line.clone(),
                    rotate_deg: title.rotate_deg,
                    baseline: TextBaseline::Alphabetic,
                    font_family: None,
                    font_weight: Some("bold".to_string()),
                    font_style: None,
                    stroke: None,
                    shadow: None,
                })));
            }
        }
    }
}

impl GradientBox<'_> {
    fn draw(&self, items: &mut Vec<Prim>, legend: &VegaLegend, x: f64, y: f64) {
        let (w, h) = if self.vertical {
            (self.thickness, self.length)
        } else {
            (self.length, self.thickness)
        };
        let VegaLegendGradient { ramp, opacity, .. } = self.gradient;
        for (start, end, color) in &self.blocks {
            let (low, high) = (start.min(*end), start.max(*end));
            let (left, top, w, h) = if self.vertical {
                (0.0, self.length - high, self.thickness, high - low)
            } else {
                (low, 0.0, high - low, self.thickness)
            };
            items.push(Prim::Rect {
                x: x + self.x + left,
                y: y + self.y + top,
                w,
                h,
                fill: Color {
                    a: color.a * *opacity as f32,
                    ..*color
                },
            });
        }
        let mut stops: Vec<Color> = ramp
            .colors
            .iter()
            .map(|color| Color {
                a: color.a * *opacity as f32,
                ..*color
            })
            .collect();
        if ramp.descending {
            stops.reverse();
        }
        if ramp.classes.is_none() {
            items.push(Prim::GradientRect(Box::new(GradientRect {
                x: x + self.x,
                y: y + self.y,
                w,
                h,
                vertical: self.vertical,
                stops,
            })));
        }
        for (label_x, label_y, anchor, content) in &self.labels {
            items.push(Prim::Text {
                x: x + label_x,
                y: y + label_y,
                size: label_font(legend),
                anchor: *anchor,
                fill: legend.style.label_color.unwrap_or(BLACK),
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
    match &symbol.shape {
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
        VegaLegendShape::Point(style) => {
            let stroke = symbol.stroke.unwrap_or(CLEAR);
            let stroke_width = symbol.stroke.map_or(0.0, |_| symbol.stroke_width);
            let marker = |fill, stroke, stroke_width| {
                let mut parts = Vec::new();
                common::dataset_point_marker(
                    &mut parts,
                    cx,
                    cy,
                    symbol.radius,
                    fill,
                    stroke,
                    stroke_width,
                    Some(style.clone()),
                );
                parts
            };
            if symbol.dash.is_empty() {
                items.extend(marker(symbol.fill.unwrap_or(CLEAR), stroke, stroke_width));
            } else {
                // Only lines have dashes, so the fill is a part of its own.
                if let Some(fill) = symbol.fill {
                    items.extend(marker(fill, CLEAR, 0.0));
                }
                let outline = marker(CLEAR, stroke, stroke_width);
                items.extend(outline.into_iter().map(|part| dashed(part, &symbol.dash)));
            }
        }
    }
}

/// A part of a hollow marker with a dashed outline.
fn dashed(part: Prim, pattern: &[f64]) -> Prim {
    let (d, stroke, stroke_width) = match part {
        Prim::Circle {
            cx,
            cy,
            r,
            stroke,
            stroke_width,
            ..
        } => {
            let [left, right, y, r] = [cx - r, cx + r, cy, r].map(crate::num::fmt_num);
            let arcs = format!("A {r} {r} 0 1 1 {left} {y} A {r} {r} 0 1 1 {right} {y}");
            (format!("M {right} {y} {arcs}"), stroke, stroke_width)
        }
        Prim::Path {
            d,
            stroke: Some(stroke),
            stroke_width,
            ..
        } => (d, stroke, stroke_width),
        other => return other,
    };
    Prim::StyledPath {
        d,
        stroke,
        stroke_width,
        dash: pattern.to_vec(),
        dash_offset: 0.0,
    }
}

/// The legends on one side and the space they take together.
struct Side<'a> {
    boxes: Vec<LegendBox<'a>>,
    width: f64,
    height: f64,
    /// Distance from the chart: the largest one its legends ask for.
    offset: f64,
}

impl<'a> Side<'a> {
    fn new(
        legends: &'a [VegaLegend],
        orient: VegaLegendOrient,
        views: &[(f64, f64)],
        m: &TextMeasurer,
    ) -> Self {
        let view_of = |legend: &VegaLegend| {
            let view = views.get(legend.view).or(views.first());
            view.copied().unwrap_or_default()
        };
        let boxes: Vec<_> = legends
            .iter()
            .filter(|legend| legend.orient == orient)
            .map(|legend| measure(legend, view_of(legend), m))
            .collect();
        let gaps = MARGIN * boxes.len().saturating_sub(1) as f64;
        let (widths, heights) = (
            boxes.iter().map(|legend| legend.width),
            boxes.iter().map(|legend| legend.height),
        );
        let (width, height) = if matches!(orient, VegaLegendOrient::Left | VegaLegendOrient::Right)
        {
            (widths.fold(0.0, f64::max), heights.sum::<f64>() + gaps)
        } else {
            (widths.sum::<f64>() + gaps, heights.fold(0.0, f64::max))
        };
        let offset = boxes
            .iter()
            .filter_map(|legend| legend.legend.style.offset)
            .reduce(f64::max)
            .unwrap_or(OFFSET);
        Self {
            boxes,
            width,
            height,
            offset,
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
/// legends are as long as `view`, the first plot area of a concatenation, and corner
/// legends stand in the corners of a view of the size `corners` at the origin of `plot`.
/// The result's `size` is what the chart and its legends need, except that legends in a
/// corner may stick out of it.
pub(crate) fn arrange<'a>(
    legends: &'a [VegaLegend],
    plot: Option<PlotRect>,
    views: &[(f64, f64)],
    corners: Option<(f64, f64)>,
    inner_size: ChartSize,
    m: &TextMeasurer,
) -> Placement<'a> {
    let side = |orient| Side::new(legends, orient, views, m);
    let (left, right) = (side(VegaLegendOrient::Left), side(VegaLegendOrient::Right));
    let (top, bottom) = (side(VegaLegendOrient::Top), side(VegaLegendOrient::Bottom));
    let pad = common::OUTER_PAD;
    let plot = plot.unwrap_or(PlotRect {
        left: pad,
        top: pad,
        right: inner_size.width - pad,
        bottom: inner_size.height - pad,
    });
    let corner_view = corners.unwrap_or((plot.right - plot.left, plot.bottom - plot.top));
    let corners = [
        (VegaLegendOrient::TopLeft, false, false),
        (VegaLegendOrient::TopRight, true, false),
        (VegaLegendOrient::BottomLeft, false, true),
        (VegaLegendOrient::BottomRight, true, true),
    ]
    .into_iter()
    .map(|(orient, at_right, at_bottom)| {
        let side = side(orient);
        let x = if at_right {
            plot.left + (corner_view.0 - side.offset - side.width).round()
        } else {
            plot.left + side.offset
        };
        let y = if at_bottom {
            plot.top + (corner_view.1 - side.offset - side.height).round()
        } else {
            plot.top + side.offset
        };
        (side, x, y)
    })
    .filter(|(side, ..)| !side.is_empty());

    let before = |side: &Side, length: f64| {
        if side.is_empty() {
            0.0
        } else {
            length + side.offset
        }
    };
    let dx = before(&left, left.width);
    let dy = before(&top, top.height);
    let mut width = dx + inner_size.width;
    let mut height = dy + inner_size.height;
    let mut chart = ChartSize { width, height };
    let mut placed = Vec::new();
    let beside = dy + plot.top;
    let left_x = dx - before(&left, left.width) + pad;
    let right_x = dx + plot.right.ceil() + right.offset;
    for (side, x) in [(left, left_x), (right, right_x)] {
        if side.is_empty() {
            continue;
        }
        width = width.max(x + side.width + pad);
        chart.width = width;
        height = height.max(beside + side.height + pad);
        side.place(x, beside, false, &mut placed);
    }
    let top_y = dy - before(&top, top.height) + pad;
    // A legend below the chart ignores how far the ones beside it reach.
    let bottom_y = chart.height - pad + bottom.offset;
    for (side, y) in [(top, top_y), (bottom, bottom_y)] {
        if side.is_empty() {
            continue;
        }
        width = width.max(dx + plot.left + side.width + pad);
        chart.height = chart.height.max(y + side.height + pad);
        height = height.max(chart.height);
        side.place(dx + plot.left, y, true, &mut placed);
    }
    for (side, x, y) in corners {
        side.place(dx + x, dy + y, true, &mut placed);
    }
    for legend in side(VegaLegendOrient::Free).boxes {
        let (x, y) = legend.legend.style.position;
        let origin = (dx + plot.left, dy + plot.top);
        let (x, y) = (origin.0 + x.unwrap_or(0.0), origin.1 + y.unwrap_or(0.0));
        placed.push((x, y, legend));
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
    let legends = &spec.legend_options.vega_legends;
    let view = vega_view::plot_rect(inner, m);
    // The chart is laid out without its axes. Legends stand beyond the axes on their side.
    let reach = super::vega_axes::unit_reach(inner, m);
    let (left, top) = (reach.left.ceil(), reach.top.ceil());
    let plot = view.map(|view| PlotRect {
        left: view.left + left,
        top: view.top + top,
        right: view.right + left + reach.right,
        bottom: view.bottom + top,
    });
    let corners = view.map(|view| (view.right - view.left, view.bottom - view.top));
    let size = ChartSize {
        width: size.width + left + reach.right.ceil(),
        height: size.height + top + reach.bottom.ceil(),
    };
    let view = corners.unwrap_or((size.width, size.height));
    let mut placement = arrange(legends, plot, &[view], corners, size, m);
    placement.dx += left;
    placement.dy += top;
    placement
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
    pub(crate) fn boxes(&self) -> impl Iterator<Item = (VegaLegendOrient, [f64; 4])> + '_ {
        self.placed.iter().map(|(x, y, legend)| {
            let orient = legend.legend.orient;
            let (mut width, mut height) = (legend.width, legend.height);
            if orient == VegaLegendOrient::Free {
                // Vega makes no room along an axis without a position.
                let position = legend.legend.style.position;
                width = position.0.map_or(0.0, |_| width);
                height = position.1.map_or(0.0, |_| height);
            }
            (orient, [*x, *y, width, height])
        })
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
