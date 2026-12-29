//! Vega-Lite text marks placed in the shared quantitative scatter frame.

use crate::ir::{ChartKind, VegaTextAlign};
use crate::layout::scatter;
use crate::scene::{Anchor, Prim, Scene, StyledText};
use crate::text::TextMeasurer;

pub(crate) fn build(spec: &crate::ir::ChartSpec, measurer: &TextMeasurer) -> Scene {
    build_with_layer_parts(spec, measurer).0
}

/// The scene and its number of trailing mark items, which look like axis titles.
pub(crate) fn build_with_layer_parts(
    spec: &crate::ir::ChartSpec,
    measurer: &TextMeasurer,
) -> (Scene, usize) {
    let mut scene = scatter::build(spec, measurer);
    let guide_count = scene.items.len();
    let ChartKind::VegaText(data) = &spec.kind else {
        return (scene, 0);
    };
    let layout = scatter::compute_scatter_layout(spec, measurer);

    for mark in &data.marks {
        let point = mark.point;
        if !crate::layout::common::axis_value_in_bounds(point.x, &layout.x_ticks)
            || !crate::layout::common::axis_value_in_bounds(point.y, &layout.y_ticks)
        {
            continue;
        }
        let Some(x) = scatter::map_scatter_line_axis(&layout.xs, point.x) else {
            continue;
        };
        let Some(y) = scatter::map_scatter_line_axis(&layout.ys, point.y) else {
            continue;
        };
        let anchor = match mark.align {
            VegaTextAlign::Left => Anchor::Start,
            VegaTextAlign::Center => Anchor::Middle,
            VegaTextAlign::Right => Anchor::End,
        };
        // Following lines sit `line_height` below the first, along the rotated text.
        let (sin, cos) = mark.angle.unwrap_or(0.0).to_radians().sin_cos();
        for (line_index, line) in mark.text.split('\n').enumerate() {
            let offset = mark.line_height * line_index as f64;
            scene.items.push(Prim::StyledText(Box::new(StyledText {
                x: x + mark.dx - offset * sin,
                y: y + mark.dy + offset * cos,
                size: mark.size,
                anchor,
                fill: mark.fill,
                content: truncate(line, mark, measurer),
                rotate_deg: mark.angle,
                baseline: mark.baseline,
                font_family: mark.font_family.clone(),
                font_weight: mark.font_weight.clone(),
                font_style: mark.font_style.clone(),
            })));
        }
    }

    let mark_count = scene.items.len() - guide_count;
    (scene, mark_count)
}

/// Vega's default `mark.ellipsis`.
pub(crate) const DEFAULT_ELLIPSIS: &str = "\u{2026}";

/// The text elements a label draws: one per `\n`-separated line.
pub(crate) fn line_count(text: &str) -> usize {
    text.split('\n').count()
}

/// A text mark's line, cut to `mark.limit`.
fn truncate(line: &str, mark: &crate::ir::VegaTextMark, measurer: &TextMeasurer) -> String {
    let Some(limit) = mark.limit else {
        return line.to_owned();
    };
    truncate_to(line, limit, mark.ellipsis.as_deref(), mark.size, measurer)
}

/// [`truncate`] for text outside a text mark, such as legend labels. A `limit` of zero is
/// none.
pub(crate) fn truncate_to(
    line: &str,
    limit: f64,
    ellipsis: Option<&str>,
    size: f64,
    measurer: &TextMeasurer,
) -> String {
    let size = size as f32;
    let width = |text: &str| f64::from(measurer.width(text, size));
    if line.is_empty() || limit <= 0.0 || width(line) < limit {
        return line.to_owned();
    }
    let ellipsis = ellipsis.unwrap_or(DEFAULT_ELLIPSIS);
    let limit = limit - width(ellipsis);
    let boundaries: Vec<usize> = line
        .char_indices()
        .map(|(index, _)| index)
        .skip(1)
        .chain(std::iter::once(line.len()))
        .collect();
    // Binary search over char counts, as Vega does over UTF-16 code units.
    let (mut lo, mut hi) = (0usize, boundaries.len());
    while lo < hi {
        let mid = 1 + (lo + hi) / 2;
        if width(&line[..boundaries[mid - 1]]) < limit {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let kept = if lo == 0 { 0 } else { boundaries[lo - 1] };
    format!("{}{ellipsis}", &line[..kept])
}
