//! The rectangles of a Chart.js matrix chart (chartjs-chart-matrix's `MatrixElement`), drawn
//! on the scales of the scatter layout.

use super::scatter::{ScatterLayout, map_scatter_line_axis};
use crate::ir::{ChartSpec, MatrixCell};
use crate::num::fmt_num;
use crate::scale::ValueScale;
use crate::scene::Prim;
use std::fmt::Write;

/// A rectangle on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CellBox {
    pub series: usize,
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A value's pixel. Chart.js puts 0 at the start of a logarithmic scale and leaves out
/// negative values.
fn position(scale: &ValueScale, value: f64) -> Option<f64> {
    if value == 0.0 {
        return Some(scale.map(value));
    }
    map_scatter_line_axis(scale, value)
}

/// Every rectangle with a position, in the order they are painted: Chart.js paints the last
/// dataset first. The plugin does not clip them to the chart area.
pub(crate) fn boxes<'a>(
    spec: &'a ChartSpec,
    cells: &'a [Vec<MatrixCell>],
    layout: &'a ScatterLayout,
) -> impl Iterator<Item = (CellBox, &'a MatrixCell)> + 'a {
    spec.series
        .iter()
        .zip(cells)
        .enumerate()
        .rev()
        .flat_map(move |(series, (dataset, cells))| {
            dataset
                .points
                .iter()
                .zip(cells)
                .filter_map(move |(point, cell)| {
                    let x = position(&layout.xs, point.x)? - cell.anchor[0] * cell.width;
                    let y = position(&layout.ys, point.y)? - cell.anchor[1] * cell.height;
                    (x.is_finite() && y.is_finite()).then_some((
                        CellBox {
                            series,
                            index: cell.index,
                            x,
                            y,
                            w: cell.width,
                            h: cell.height,
                        },
                        cell,
                    ))
                })
        })
}

pub(crate) fn draw(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    cells: &[Vec<MatrixCell>],
    layout: &ScatterLayout,
) {
    for (rect, cell) in boxes(spec, cells, layout) {
        let CellBox { x, y, w, h, .. } = rect;
        let outer = [x, y, w, h];
        if cell.radius.iter().all(|radius| *radius <= 0.0) {
            items.push(Prim::Rect {
                x,
                y,
                w,
                h,
                fill: cell.fill,
            });
        } else {
            items.push(filled(outline(outer, cell.radius, true), cell.fill));
        }
        if let Some(stroke) = cell.stroke {
            // The plugin fills the ring between the rectangle and its inside, which keeps
            // the radius. Turning the inner outline the other way leaves the hole.
            let [top, right, bottom, left] = cell.border;
            let inner = [x + left, y + top, w - left - right, h - top - bottom];
            let ring = format!(
                "{} {}",
                outline(outer, cell.radius, true),
                outline(inner, cell.radius, false)
            );
            items.push(filled(ring, stroke));
        }
    }
}

fn filled(d: String, fill: crate::ir::Color) -> Prim {
    Prim::Path {
        d,
        fill: Some(fill),
        stroke: None,
        stroke_width: 0.0,
    }
}

/// The path of a rectangle `[x, y, w, h]` with rounded corners (top left, top right, bottom
/// right, bottom left), clockwise or counter-clockwise. Radii stop at half the shorter side;
/// the plugin lets larger ones overlap, which leaves holes in the rectangle.
fn outline([x, y, w, h]: [f64; 4], radius: [f64; 4], clockwise: bool) -> String {
    /// Bezier handle length of a quarter circle.
    const KAPPA: f64 = 0.552_284_749_830_793_6;
    let limit = w.min(h).max(0.0) / 2.0;
    // Each corner: its point and the unit vectors along the sides before and after it.
    let corners = [
        (x, y, [0.0, -1.0], [1.0, 0.0]),
        (x + w, y, [1.0, 0.0], [0.0, 1.0]),
        (x + w, y + h, [0.0, 1.0], [-1.0, 0.0]),
        (x, y + h, [-1.0, 0.0], [0.0, -1.0]),
    ];
    let mut path = String::new();
    for step in 0..4 {
        let index = if clockwise { step } else { 3 - step };
        let (cx, cy, before, after) = corners[index];
        // Walking backwards swaps the sides and their directions.
        let (from, to) = if clockwise {
            ([-before[0], -before[1]], after)
        } else {
            (after, [-before[0], -before[1]])
        };
        let r = radius[index].min(limit);
        let at = |side: [f64; 2], distance: f64| {
            format!(
                "{} {}",
                fmt_num(cx + side[0] * distance),
                fmt_num(cy + side[1] * distance)
            )
        };
        let command = if step == 0 { "M" } else { " L" };
        let _ = write!(path, "{command} {}", at(from, r));
        if r > 0.0 {
            let handle = r * (1.0 - KAPPA);
            let _ = write!(
                path,
                " C {} {} {}",
                at(from, handle),
                at(to, handle),
                at(to, r)
            );
        }
    }
    path.push_str(" Z");
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_run_both_ways() {
        let sharp = [0.0; 4];
        assert_eq!(
            outline([1.0, 2.0, 10.0, 20.0], sharp, true),
            "M 1 2 L 11 2 L 11 22 L 1 22 Z"
        );
        assert_eq!(
            outline([1.0, 2.0, 10.0, 20.0], sharp, false),
            "M 1 22 L 11 22 L 11 2 L 1 2 Z"
        );
        let round = outline([0.0, 0.0, 10.0, 10.0], [4.0, 0.0, 0.0, 0.0], true);
        assert!(
            round.starts_with("M 0 4 C 0 1.79 1.79 0 4 0 L 10 0"),
            "{round}"
        );
        let back = outline([0.0, 0.0, 10.0, 10.0], [4.0, 0.0, 0.0, 0.0], false);
        assert!(back.ends_with("L 4 0 C 1.79 0 0 1.79 0 4 Z"), "{back}");
    }
}
