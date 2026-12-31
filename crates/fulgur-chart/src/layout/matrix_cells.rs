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
        let [top, right, bottom, left] = cell.border;
        let inner = [x + left, y + top, w - left - right, h - top - bottom];
        let ringed = cell.border.iter().any(|width| *width > 0.0);
        let sharp = cell.radius.iter().all(|radius| *radius <= 0.0);
        // With a border the plugin fills the outline and its inside together (nonzero)
        // with the background, then the same path even-odd with the border color. The
        // inside keeps the radius, so radii past half its side leave holes in both.
        let both = || {
            format!(
                "{} {}",
                outline(outer, cell.radius, true),
                outline(inner, cell.radius, true)
            )
        };
        if sharp {
            items.push(Prim::Rect {
                x,
                y,
                w,
                h,
                fill: cell.fill,
            });
        } else if ringed {
            items.push(filled(both(), cell.fill));
        } else {
            items.push(filled(outline(outer, cell.radius, true), cell.fill));
        }
        if let Some(stroke) = cell.stroke {
            if sharp {
                // Rectangles never cross themselves, so the inside turned the other way
                // leaves the same hole as the even-odd rule.
                let ring = format!(
                    "{} {}",
                    outline(outer, cell.radius, true),
                    outline(inner, cell.radius, false)
                );
                items.push(filled(ring, stroke));
            } else {
                items.push(Prim::EvenOddPath {
                    d: both(),
                    fill: stroke,
                });
            }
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

/// The outline chartjs-chart-matrix draws for a rectangle `[x, y, w, h]` with rounded
/// corners (top left, top right, bottom right, bottom left): the arcs of Chart.js
/// `addRoundedRectPath`, which does not limit the radii, so radii past half a side overlap
/// as on the canvas. `clockwise` sets which way it runs; the canvas runs
/// counter-clockwise, which only matters against another outline.
fn outline([x, y, w, h]: [f64; 4], radius: [f64; 4], clockwise: bool) -> String {
    let [tl, tr, br, bl] = radius.map(|r| if r.is_finite() { r.max(0.0) } else { 0.0 });
    // Each corner's arc, counter-clockwise from `start` to `end`, and its radius.
    let top_left = ((x + tl, y), (x, y + tl), tl);
    let bottom_left = ((x, y + h - bl), (x + bl, y + h), bl);
    let bottom_right = ((x + w - br, y + h), (x + w, y + h - br), br);
    let top_right = ((x + w, y + tr), (x + w - tr, y), tr);
    let point = |(px, py): (f64, f64)| format!("{} {}", fmt_num(px), fmt_num(py));
    let mut path = String::new();
    // Clockwise walks each arc backwards, from its end to its start.
    let (corners, sweep) = if clockwise {
        let back = |(start, end, r)| (end, start, r);
        (
            [top_left, top_right, bottom_right, bottom_left].map(back),
            1,
        )
    } else {
        ([bottom_left, bottom_right, top_right, top_left], 0)
    };
    for (step, (from, to, r)) in corners.into_iter().enumerate() {
        let command = if step == 0 { "M" } else { " L" };
        let _ = write!(path, "{command} {}", point(from));
        if r > 0.0 {
            let r = fmt_num(r);
            let _ = write!(path, " A {r} {r} 0 0 {sweep} {}", point(to));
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
        assert!(round.starts_with("M 0 4 A 4 4 0 0 1 4 0 L 10 0"), "{round}");
        let back = outline([0.0, 0.0, 10.0, 10.0], [4.0, 0.0, 0.0, 0.0], false);
        assert!(back.ends_with("L 4 0 A 4 4 0 0 0 0 4 Z"), "{back}");
    }

    #[test]
    fn radii_past_half_a_side_overlap_as_on_the_canvas() {
        // A 10 x 10 cell with radius 8 at every corner: the arcs reach past the middle,
        // as the plugin draws them (no limit to 5).
        let path = outline([0.0, 0.0, 10.0, 10.0], [8.0; 4], false);
        assert_eq!(
            path,
            "M 0 2 A 8 8 0 0 0 8 10 L 2 10 A 8 8 0 0 0 10 2 L 10 8 A 8 8 0 0 0 2 0 \
             L 8 0 A 8 8 0 0 0 0 8 Z"
        );
    }
}
