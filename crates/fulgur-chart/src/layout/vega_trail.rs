//! The outline of Vega-Lite `trail` marks, whose width changes along the path. It has the
//! geometry of `path/trail.js` in vega-scenegraph.

use std::fmt::Write as _;

use crate::num::fmt_num;

/// A point of a trail and its width there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TrailPoint {
    pub x: f64,
    pub y: f64,
    pub width: f64,
}

/// The outline of the trail through `points`, or `None` if nothing is drawn: a single point
/// has no trail. Each segment is a shape of its own with round ends, so that those of its
/// neighbors join in the circle around their common point.
pub(super) fn outline(points: &[TrailPoint]) -> Option<String> {
    if points.len() < 2
        || points
            .iter()
            .any(|p| !(p.x.is_finite() && p.y.is_finite() && p.width.is_finite() && p.width >= 0.0))
    {
        return None;
    }
    let mut d = String::new();
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let (r1, r2) = (from.width / 2.0, to.width / 2.0);
        if !d.is_empty() {
            d.push(' ');
        }
        let normal = (from.y - to.y, to.x - from.x);
        let length = normal.0.hypot(normal.1);
        if length == 0.0 {
            // Two points at one place make a dot.
            let (left, right, y) = (fmt_num(to.x - r2), fmt_num(to.x + r2), fmt_num(to.y));
            let r = fmt_num(r2);
            write!(
                d,
                "M {right} {y} A {r} {r} 0 1 1 {left} {y} A {r} {r} 0 1 1 {right} {y} Z"
            )
            .expect("writing to a string");
            continue;
        }
        let (nx, ny) = (normal.0 / length, normal.1 / length);
        let at = |point: TrailPoint, offset: f64| {
            format!(
                "{} {}",
                fmt_num(point.x + nx * offset),
                fmt_num(point.y + ny * offset)
            )
        };
        write!(
            d,
            "M {} L {} A {r2} {r2} 0 1 1 {} L {} A {r1} {r1} 0 1 1 {} Z",
            at(from, -r1),
            at(to, -r2),
            at(to, r2),
            at(from, r1),
            at(from, -r1),
            r1 = fmt_num(r1),
            r2 = fmt_num(r2),
        )
        .expect("writing to a string");
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64, width: f64) -> TrailPoint {
        TrailPoint { x, y, width }
    }

    #[test]
    fn segments_have_round_ends() {
        assert_eq!(
            outline(&[point(0.0, 0.0, 2.0), point(10.0, 0.0, 4.0)]).unwrap(),
            "M 0 -1 L 10 -2 A 2 2 0 1 1 10 2 L 0 1 A 1 1 0 1 1 0 -1 Z"
        );
    }

    #[test]
    fn each_segment_is_a_shape_and_a_repeated_place_is_a_dot() {
        let d = outline(&[
            point(0.0, 0.0, 2.0),
            point(0.0, 0.0, 6.0),
            point(0.0, 5.0, 0.0),
        ])
        .unwrap();
        assert_eq!(
            d,
            "M 3 0 A 3 3 0 1 1 -3 0 A 3 3 0 1 1 3 0 Z \
             M 3 0 L 0 5 A 0 0 0 1 1 0 5 L -3 0 A 3 3 0 1 1 3 0 Z"
        );
    }

    #[test]
    fn nothing_is_drawn_without_two_places() {
        assert_eq!(outline(&[point(0.0, 0.0, 2.0)]), None);
        assert_eq!(
            outline(&[point(0.0, 0.0, 2.0), point(f64::NAN, 0.0, 2.0)]),
            None
        );
        assert_eq!(
            outline(&[point(0.0, 0.0, 2.0), point(1.0, 0.0, -2.0)]),
            None
        );
    }
}
