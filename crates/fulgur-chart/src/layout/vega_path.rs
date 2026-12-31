//! Vega-Lite lines through the points of a scatter layout
//! ([`crate::ir::DatasetLineStyle::vega_path`]).

use super::scatter::{ScatterLayout, map_scatter_line_axis};
use crate::ir::{DatasetLineStyle, LineInterpolation, Series, VegaPathOrder};
use crate::scene::Prim;

/// The lines of `series`, one per path.
pub(super) fn paths(
    series: &Series,
    style: &DatasetLineStyle,
    order: VegaPathOrder,
    layout: &ScatterLayout,
) -> Vec<Prim> {
    let groups = &style.path_groups;
    let points: Vec<_> = series
        .points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let x = map_scatter_line_axis(&layout.xs, point.x);
            let y = map_scatter_line_axis(&layout.ys, point.y);
            (groups.get(index), (x, y))
        })
        .collect();
    let mut items = Vec::new();
    for path in points.chunk_by(|a, b| a.0 == b.0) {
        let mut path: Vec<_> = path.iter().map(|(_, place)| *place).collect();
        // Stable: points at one place keep their order.
        match order {
            VegaPathOrder::Listed => {}
            VegaPathOrder::AlongX => path.sort_by(|a, b| compare(a.0, b.0)),
            VegaPathOrder::AlongY => path.sort_by(|a, b| compare(a.1, b.1)),
        }
        // The line breaks at a point without a place.
        for piece in path.split(|(x, y)| x.is_none() || y.is_none()) {
            let piece: Vec<_> = piece.iter().filter_map(|(x, y)| x.zip(*y)).collect();
            if piece.len() > 1 {
                items.push(line(piece, series, style));
            }
        }
    }
    items
}

fn compare(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    a.unwrap_or(f64::NEG_INFINITY)
        .total_cmp(&b.unwrap_or(f64::NEG_INFINITY))
}

fn line(points: Vec<(f64, f64)>, series: &Series, style: &DatasetLineStyle) -> Prim {
    let stroke = series.stroke_at(0);
    let stroke_width = style.line_width.unwrap_or(series.stroke_width);
    let dash = style.border_dash.clone();
    let dash_offset = style.border_dash_offset;
    let d = match series.interpolation {
        LineInterpolation::Vega(curve) => super::d3_curve::line_path(&points, curve),
        LineInterpolation::Monotone => super::monotone::monotone_path(&points),
        // Vega-Lite's own curves are above.
        LineInterpolation::Linear | LineInterpolation::CatmullRom { .. } if dash.is_empty() => {
            return Prim::Polyline {
                points,
                stroke,
                stroke_width,
            };
        }
        LineInterpolation::Linear | LineInterpolation::CatmullRom { .. } => {
            return Prim::StyledPolyline {
                points,
                stroke,
                stroke_width,
                dash,
                dash_offset,
            };
        }
    };
    Prim::StyledPath {
        d,
        stroke,
        stroke_width,
        dash,
        dash_offset,
    }
}
