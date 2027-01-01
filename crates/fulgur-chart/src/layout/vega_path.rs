//! Vega-Lite lines through the points of a scatter layout
//! ([`crate::ir::DatasetLineStyle::vega_path`]).

use super::scatter::{ScatterLayout, map_scatter_line_axis};
use super::vega_trail::{self, TrailPoint};
use crate::ir::{DatasetLineStyle, LineInterpolation, Series, VegaPathOrder};
use crate::scene::Prim;

/// The lines of `series`, one per path, or its trails if its points have widths.
pub(super) fn paths(
    series: &Series,
    style: &DatasetLineStyle,
    order: VegaPathOrder,
    layout: &ScatterLayout,
) -> Vec<Prim> {
    let groups = &style.path_groups;
    let widths = series.trail_widths.as_deref();
    let points: Vec<_> = series
        .points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let place = Place {
                x: map_scatter_line_axis(&layout.xs, point.x),
                y: map_scatter_line_axis(&layout.ys, point.y),
                width: match widths {
                    Some(widths) => widths.get(index).copied().filter(|width| !width.is_nan()),
                    None => Some(0.0),
                },
            };
            (groups.get(index), place)
        })
        .collect();
    let mut items = Vec::new();
    for path in points.chunk_by(|a, b| a.0 == b.0) {
        let mut path: Vec<_> = path.iter().map(|(_, place)| *place).collect();
        // Stable: points at one place keep their order.
        match order {
            VegaPathOrder::Listed => {}
            VegaPathOrder::AlongX => path.sort_by(|a, b| compare(a.x, b.x)),
            VegaPathOrder::AlongY => path.sort_by(|a, b| compare(a.y, b.y)),
        }
        // The line breaks at a point without a place or a width.
        let pieces = path
            .split(|place| place.point().is_none())
            .map(|piece| piece.iter().filter_map(Place::point).collect::<Vec<_>>());
        if widths.is_some() {
            let outlines: Vec<_> = pieces
                .filter_map(|piece| vega_trail::outline(&piece))
                .collect();
            if !outlines.is_empty() {
                let trail = Prim::Path {
                    d: outlines.join(" "),
                    fill: Some(series.fill_at(0)),
                    stroke: None,
                    stroke_width: 0.0,
                };
                items.push(super::common::with_gradient(trail, series));
            }
            continue;
        }
        for piece in pieces.filter(|piece| piece.len() > 1) {
            let piece = piece.into_iter().map(|point| (point.x, point.y)).collect();
            items.push(line(piece, series, style));
        }
    }
    items
}

/// A point of a path in pixels, as far as it has a place and a width.
#[derive(Clone, Copy)]
struct Place {
    x: Option<f64>,
    y: Option<f64>,
    width: Option<f64>,
}

impl Place {
    fn point(&self) -> Option<TrailPoint> {
        Some(TrailPoint {
            x: self.x?,
            y: self.y?,
            width: self.width?,
        })
    }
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
        LineInterpolation::ChartjsMonotone => super::chartjs_spline::monotone_path(&points, None),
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
