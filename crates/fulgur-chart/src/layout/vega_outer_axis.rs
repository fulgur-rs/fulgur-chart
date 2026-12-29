//! Axes of a layer's later charts whose scales are independent: Vega-Lite draws the x
//! axes above the plot and the y axes right of it. Here each further one moves outwards
//! instead of covering the one before.
//!
//! The axes are the ones the charts drew below / left of their own plot, mirrored to the
//! other side.

use super::common;
use super::vega_composition::PlotRect;
use crate::ir::{ChartSpec, LegendPos, VegaCompositionNode, VegaLayerNode, VegaResolutionMode};
use crate::scene::{Anchor, Prim};

/// The labels and title of an axis, and its tick marks' positions along it.
pub(crate) struct AxisParts {
    pub(crate) texts: Vec<Prim>,
    ticks: Vec<f64>,
}

impl AxisParts {
    /// Pair an axis's `texts` with the tick marks among a chart's `items`, drawn outside
    /// the `plot`.
    pub(crate) fn new(texts: Vec<Prim>, items: &[Prim], plot: PlotRect, horizontal: bool) -> Self {
        let ticks = items
            .iter()
            .filter_map(|item| match item {
                Prim::Line { x1, y1, x2, y2, .. } if horizontal => {
                    (x1 == x2 && y1.max(*y2) > plot.bottom + 0.5 && y1.min(*y2) > plot.top)
                        .then_some(*x1)
                }
                Prim::Line { x1, y1, x2, y2, .. } => {
                    (y1 == y2 && x1.min(*x2) < plot.left - 0.5 && x1.max(*x2) < plot.right)
                        .then_some(*y1)
                }
                _ => None,
            })
            .collect();
        Self { texts, ticks }
    }
}

/// Room each child's independent axis takes outside the shared view, from the bands left
/// of and below its plot. The first child keeps its axes in the view.
pub(crate) fn gutters(
    layer: &VegaLayerNode,
    plot_rect: impl Fn(&VegaCompositionNode) -> Option<PlotRect>,
) -> (Vec<f64>, Vec<f64>) {
    let band = |node: &VegaCompositionNode| match node {
        VegaCompositionNode::Unit(leaf) => plot_rect(node).map_or((0.0, 0.0), |rect| {
            (
                (leaf.spec.height - rect.bottom - common::OUTER_PAD).max(0.0),
                (rect.left - common::OUTER_PAD).max(0.0),
            )
        }),
        _ => (0.0, 0.0),
    };
    let (x, y): (Vec<f64>, Vec<f64>) = layer
        .children
        .iter()
        .enumerate()
        .map(|(index, child)| if index == 0 { (0.0, 0.0) } else { band(child) })
        .unzip();
    let when = |mode: VegaResolutionMode, gutters: Vec<f64>| {
        if mode == VegaResolutionMode::Independent {
            gutters
        } else {
            Vec::new()
        }
    };
    (when(layer.resolve.x_axis, x), when(layer.resolve.y_axis, y))
}

/// Where the first outer axis starts, in the coordinates of the shared view: on the edge
/// of the plot, or past the legend or title that lies there.
pub(crate) fn start(layer: &VegaLayerNode, plot: PlotRect, horizontal: bool) -> f64 {
    let occupied = layer.children.iter().any(|child| match child {
        VegaCompositionNode::Unit(leaf) if horizontal => {
            leaf.spec.title.is_some() || leaf.spec.legend == LegendPos::Top
        }
        VegaCompositionNode::Unit(leaf) => leaf.spec.legend == LegendPos::Right,
        _ => true,
    });
    match (horizontal, occupied) {
        (true, true) => common::OUTER_PAD,
        (true, false) => plot.top,
        (false, true) => layer.view_width - common::OUTER_PAD,
        (false, false) => plot.right,
    }
}

/// Draw an x axis upwards from `at`, or a y axis rightwards from it, `band` deep.
pub(crate) fn draw(
    spec: &ChartSpec,
    parts: AxisParts,
    plot: PlotRect,
    at: f64,
    band: f64,
    horizontal: bool,
) -> Vec<Prim> {
    let axis = if horizontal {
        &spec.x_axis
    } else {
        &spec.y_axis
    };
    // Outwards is up for an x axis and right for a y axis.
    let out = if horizontal { -1.0 } else { 1.0 };
    let line = |(x1, y1), (x2, y2), stroke, stroke_width, dash| Prim::Line {
        x1,
        y1,
        x2,
        y2,
        stroke,
        stroke_width,
        dash,
    };
    let mut items = Vec::with_capacity(parts.texts.len() + parts.ticks.len() + 1);
    if axis.grid.draws_tick_marks() {
        let color = axis.grid.resolved_tick_color(spec.theme.grid_color);
        let width = axis.grid.resolved_tick_width();
        let end = at + out * axis.grid.tick_length;
        items.extend(parts.ticks.iter().map(|&tick| {
            if horizontal {
                line((tick, at), (tick, end), color, width, Vec::new())
            } else {
                line((at, tick), (end, tick), color, width, Vec::new())
            }
        }));
    }
    let label_at = at + out * common::chartjs_tick_gap(axis).unwrap_or(0.0);
    let title = axis.title.as_ref().map(|title| title.text.as_str());
    // The title is drawn after the labels.
    let title_index = parts
        .texts
        .iter()
        .rposition(|text| matches!(text, Prim::StyledText(text) if title == Some(&text.content)));
    for (index, mut text) in parts.texts.into_iter().enumerate() {
        if let Some((x, y, anchor, rotate_deg)) = super::vega_composition::guide_text_mut(&mut text)
        {
            if Some(index) == title_index {
                let middle = axis.title.as_ref().map_or(0.0, |title| {
                    band - common::axis_title_font(spec, title) / 2.0
                });
                if horizontal {
                    *y = at - middle;
                } else {
                    *x = at + middle;
                    *rotate_deg = Some(90.0);
                }
            } else if !horizontal {
                *x = label_at;
                *anchor = Anchor::Start;
            } else if rotate_deg.is_some() {
                *y = label_at;
                *anchor = Anchor::Start;
            } else {
                // The descenders reach about 0.2 em below the baseline.
                *y = label_at - common::tick_label_font(spec, axis) * 0.2;
            }
        }
        items.push(text);
    }
    let border = &axis.border;
    if border.display {
        let (start, end) = if horizontal {
            ((plot.left, at), (plot.right, at))
        } else {
            ((at, plot.top), (at, plot.bottom))
        };
        items.push(line(
            start,
            end,
            border.color.unwrap_or(spec.theme.text_color),
            border.width,
            border.dash.clone(),
        ));
    }
    items
}
