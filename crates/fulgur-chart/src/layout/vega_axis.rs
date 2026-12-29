//! Axis drawing shared by the layouts that only Vega-Lite marks use (error marks, rules,
//! ticks, box plots and heatmap rects): grid, tick marks, labels, axis line and title.
//! The spacing rules are the ones of the other Cartesian layouts (`common.rs`).

use super::common;
use super::vega_composition::PlotRect;
use crate::ir::{AxisTitleAlign, ChartSpec};
use crate::scene::{Anchor, Prim};
use crate::text::TextMeasurer;

/// Where one axis is drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AxisPlacement {
    pub(crate) plot: PlotRect,
    /// Left edge of the y axis band, where its rotated title starts.
    pub(crate) band_left: f64,
    /// The x axis below the plot, or the y axis left of it.
    pub(crate) horizontal: bool,
}

/// Width of the y axis band: title, labels and tick marks.
pub(crate) fn y_axis_width(spec: &ChartSpec, m: &TextMeasurer<'_>, labels: &[String]) -> f64 {
    let axis = &spec.y_axis;
    common::y_label_room(axis, widest(spec, m, labels))
        + axis
            .title
            .as_ref()
            .map_or(0.0, |title| common::y_axis_title_band(spec, title))
        + common::outside_tick_margin(axis)
}

/// Height of the x axis band: tick marks, labels and title.
pub(crate) fn x_axis_height(spec: &ChartSpec, m: &TextMeasurer<'_>, labels: &[String]) -> f64 {
    common::x_label_band_for(spec, m, labels.iter().map(String::as_str))
        + common::x_axis_title_band(spec)
        + common::outside_tick_margin(&spec.x_axis)
}

fn widest(spec: &ChartSpec, m: &TextMeasurer<'_>, labels: &[String]) -> f64 {
    let font = common::tick_label_font(spec, &spec.y_axis) as f32;
    labels
        .iter()
        .map(|label| f64::from(m.width(label, font)))
        .fold(0.0, f64::max)
}

/// Draw an axis with `ticks` at the given pixel positions along it.
pub(crate) fn draw_axis(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    m: &TextMeasurer<'_>,
    placement: AxisPlacement,
    ticks: &[(f64, String)],
) {
    let AxisPlacement {
        plot,
        band_left,
        horizontal,
    } = placement;
    let axis = if horizontal {
        &spec.x_axis
    } else {
        &spec.y_axis
    };
    let ink = spec.theme.text_color;
    let line =
        |(x1, y1): (f64, f64), (x2, y2): (f64, f64), stroke, stroke_width, dash| Prim::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
            stroke_width,
            dash,
        };
    let grid = &axis.grid;
    if grid.display {
        let color = grid.color.unwrap_or(spec.theme.grid_color);
        items.extend(ticks.iter().map(|&(at, _)| {
            let (start, end) = if horizontal {
                ((at, plot.top), (at, plot.bottom))
            } else {
                ((plot.left, at), (plot.right, at))
            };
            line(start, end, color, grid.line_width, Vec::new())
        }));
    }
    if grid.draws_tick_marks() {
        let color = grid.resolved_tick_color(spec.theme.grid_color);
        let width = grid.resolved_tick_width();
        items.extend(ticks.iter().map(|&(at, _)| {
            let (start, end) = if horizontal {
                ((at, plot.bottom), (at, plot.bottom + grid.tick_length))
            } else {
                ((plot.left - grid.tick_length, at), (plot.left, at))
            };
            line(start, end, color, width, Vec::new())
        }));
    }
    if !axis.ticks.hide_labels {
        let font = common::tick_label_font(spec, axis);
        let fill = common::tick_label_ink(spec, axis);
        let (y_label_x, y_label_anchor) =
            common::y_tick_label_anchor(axis, plot.left, false, 0.0, 0.0);
        let x_anchors = horizontal
            .then(|| {
                super::vega_labels::x_label_anchors(
                    axis,
                    m,
                    font,
                    (plot.left, plot.right),
                    ticks.iter().map(|(at, label)| (*at, label.as_str())),
                )
            })
            .flatten();
        for (index, (at, label)) in ticks.iter().enumerate() {
            if horizontal {
                let anchor = x_anchors
                    .as_ref()
                    .map_or(Some(Anchor::Middle), |anchors| anchors[index]);
                if let Some(anchor) = anchor {
                    items.push(common::x_tick_label(
                        spec,
                        m,
                        plot.bottom,
                        *at,
                        anchor,
                        label,
                    ));
                }
                continue;
            }
            items.push(common::tick_label_text(
                axis,
                Prim::Text {
                    x: y_label_x,
                    y: common::y_tick_label_baseline(axis, *at, font),
                    size: font,
                    anchor: y_label_anchor,
                    fill,
                    content: label.clone(),
                    rotate_deg: None,
                },
            ));
        }
    }
    let border = &axis.border;
    if border.display {
        let start = if horizontal {
            (plot.right, plot.bottom)
        } else {
            (plot.left, plot.top)
        };
        items.push(line(
            (plot.left, plot.bottom),
            start,
            border.color.unwrap_or(ink),
            border.width,
            border.dash.clone(),
        ));
    }
    if let Some(title) = &axis.title {
        // A rotated title reads bottom to top, so it starts at the bottom of the plot.
        let (start, end) = if horizontal {
            (plot.left, plot.right)
        } else {
            (plot.bottom, plot.top)
        };
        let (at, anchor) = match title.align {
            AxisTitleAlign::Start => (start, Anchor::Start),
            AxisTitleAlign::Center => ((start + end) / 2.0, Anchor::Middle),
            AxisTitleAlign::End => (end, Anchor::End),
        };
        let (x, y, rotate) = if horizontal {
            let labels = ticks.iter().map(|(_, label)| label.as_str());
            let label_band = common::x_label_band_for(spec, m, labels);
            let y = common::x_axis_title_y(spec, title, plot.bottom, label_band, spec.height, 0.0);
            (at, y, None)
        } else {
            (
                band_left + common::y_axis_title_offset(spec, title),
                at,
                Some(-90.0),
            )
        };
        items.push(common::axis_title_prim(
            spec, title, x, y, anchor, rotate, ink,
        ));
    }
}
