//! Chart.js line `tension` curves: `splineCurve` control points, kept inside the chart
//! area by `capBezierPoints` (Chart.js 4.6.2 `_updateBezierControlPoints`).

use std::fmt::Write as _;

use crate::num::fmt_num;

/// The chart area that `capBezierPoints` keeps control points in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CapArea {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

impl CapArea {
    /// The area with each pair of edges ordered, so a degenerate tiny canvas (bottom above
    /// top) never makes `clamp` panic (FCHART-47).
    pub(crate) fn new(left: f64, right: f64, top: f64, bottom: f64) -> Self {
        Self {
            left: left.min(right),
            right: left.max(right),
            top: top.min(bottom),
            bottom: top.max(bottom),
        }
    }

    /// `_isPointInArea` with its default half-pixel margin.
    fn contains(&self, (x, y): (f64, f64)) -> bool {
        x > self.left - 0.5 && x < self.right + 0.5 && y > self.top - 0.5 && y < self.bottom + 0.5
    }

    fn cap(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            x.clamp(self.left, self.right),
            y.clamp(self.top, self.bottom),
        )
    }
}

/// Chart.js `splineCurve` at `current`: the incoming and outgoing control points, scaled
/// by `tension` and by the share of each neighbor's pixel distance. A missing neighbor
/// (an end of the line or a gap) is `current` itself.
fn spline_curve(
    previous: (f64, f64),
    current: (f64, f64),
    next: (f64, f64),
    tension: f64,
) -> ((f64, f64), (f64, f64)) {
    let d01 = (current.0 - previous.0).hypot(current.1 - previous.1);
    let d12 = (next.0 - current.0).hypot(next.1 - current.1);
    let total = d01 + d12;
    // All three points equal: JS gets NaN shares and uses 0.
    let (s01, s12) = if total > 0.0 {
        (d01 / total, d12 / total)
    } else {
        (0.0, 0.0)
    };
    let (fa, fb) = (tension * s01, tension * s12);
    let (dx, dy) = (next.0 - previous.0, next.1 - previous.1);
    (
        (current.0 - fa * dx, current.1 - fa * dy),
        (current.0 + fb * dx, current.1 + fb * dy),
    )
}

/// The two control points of each segment `pts[i] → pts[i + 1]` of one unbroken line.
/// With `area`, a control point is capped to it when both ends of its segment are inside
/// (a clipped dataset can leave the area).
pub(crate) fn spline_controls(
    pts: &[(f64, f64)],
    tension: f64,
    area: Option<CapArea>,
) -> Vec<((f64, f64), (f64, f64))> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let curves: Vec<_> = (0..n)
        .map(|i| {
            let previous = pts[i.saturating_sub(1)];
            let next = pts[(i + 1).min(n - 1)];
            spline_curve(previous, pts[i], next, tension)
        })
        .collect();
    (0..n - 1)
        .map(|i| {
            let mut out = curves[i].1;
            let mut into = curves[i + 1].0;
            if let Some(area) = area
                && area.contains(pts[i])
                && area.contains(pts[i + 1])
            {
                out = area.cap(out);
                into = area.cap(into);
            }
            (out, into)
        })
        .collect()
}

/// SVG path data of a Chart.js `tension` curve through `pts` (at least two points).
pub(crate) fn spline_path(pts: &[(f64, f64)], tension: f64, area: Option<CapArea>) -> String {
    let mut d = String::new();
    let Some(first) = pts.first() else {
        return d;
    };
    write!(d, "M {} {} ", fmt_num(first.0), fmt_num(first.1)).unwrap();
    for ((cp1, cp2), end) in spline_controls(pts, tension, area).iter().zip(&pts[1..]) {
        write!(
            d,
            "C {} {} {} {} {} {} ",
            fmt_num(cp1.0),
            fmt_num(cp1.1),
            fmt_num(cp2.0),
            fmt_num(cp2.1),
            fmt_num(end.0),
            fmt_num(end.1)
        )
        .unwrap();
    }
    d
}

/// Chart.js `splineCurveMonotone` (index axis x) on one unbroken line, then
/// `capBezierPoints`: the two control points of each segment `pts[i] → pts[i + 1]`.
pub(crate) fn monotone_controls(
    pts: &[(f64, f64)],
    area: Option<CapArea>,
) -> Vec<((f64, f64), (f64, f64))> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    // Slopes of the segments, 0 where two points share an x.
    let delta: Vec<f64> = pts
        .windows(2)
        .map(|w| {
            let dx = w[1].0 - w[0].0;
            if dx != 0.0 {
                (w[1].1 - w[0].1) / dx
            } else {
                0.0
            }
        })
        .collect();
    let sign = |v: f64| {
        if v > 0.0 {
            1
        } else if v < 0.0 {
            -1
        } else {
            0
        }
    };
    let mut m: Vec<f64> = (0..n)
        .map(|i| {
            if i == 0 {
                delta[0]
            } else if i == n - 1 {
                delta[n - 2]
            } else if sign(delta[i - 1]) != sign(delta[i]) {
                0.0
            } else {
                (delta[i - 1] + delta[i]) / 2.0
            }
        })
        .collect();
    // `monotoneAdjust`.
    for i in 0..n - 1 {
        if delta[i].abs() < f64::EPSILON {
            m[i] = 0.0;
            m[i + 1] = 0.0;
            continue;
        }
        let (alpha, beta) = (m[i] / delta[i], m[i + 1] / delta[i]);
        let squared = alpha * alpha + beta * beta;
        if squared <= 9.0 {
            continue;
        }
        let tau = 3.0 / squared.sqrt();
        m[i] = alpha * tau * delta[i];
        m[i + 1] = beta * tau * delta[i];
    }
    // `monotoneCompute`, then `capBezierPoints`.
    (0..n - 1)
        .map(|i| {
            let (a, b) = (pts[i], pts[i + 1]);
            let third = (b.0 - a.0) / 3.0;
            let mut out = (a.0 + third, a.1 + third * m[i]);
            let mut into = (b.0 - third, b.1 - third * m[i + 1]);
            if let Some(area) = area
                && area.contains(a)
                && area.contains(b)
            {
                out = area.cap(out);
                into = area.cap(into);
            }
            (out, into)
        })
        .collect()
}

/// SVG path data of a Chart.js monotone curve through `pts`.
pub(crate) fn monotone_path(pts: &[(f64, f64)], area: Option<CapArea>) -> String {
    let mut d = String::new();
    let Some(first) = pts.first() else {
        return d;
    };
    write!(d, "M {} {} ", fmt_num(first.0), fmt_num(first.1)).unwrap();
    for ((cp1, cp2), end) in monotone_controls(pts, area).iter().zip(&pts[1..]) {
        write!(
            d,
            "C {} {} {} {} {} {} ",
            fmt_num(cp1.0),
            fmt_num(cp1.1),
            fmt_num(cp2.0),
            fmt_num(cp2.1),
            fmt_num(end.0),
            fmt_num(end.1)
        )
        .unwrap();
    }
    d
}

/// SVG path data of a closed Chart.js `tension` curve through `pts` (a radar dataset's
/// `_fullLoop` line): each point's neighbors wrap around, and the last segment curves back
/// to the first point. `capBezierPoints` does not wrap: the first point's incoming and the
/// last point's outgoing control points are never capped.
pub(crate) fn spline_loop_path(pts: &[(f64, f64)], tension: f64, area: CapArea) -> String {
    let n = pts.len();
    let mut d = String::new();
    if n == 0 {
        return d;
    }
    let mut curves: Vec<_> = (0..n)
        .map(|i| spline_curve(pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n], tension))
        .collect();
    for i in 0..n {
        if !area.contains(pts[i]) {
            continue;
        }
        if i > 0 && area.contains(pts[i - 1]) {
            curves[i].0 = area.cap(curves[i].0);
        }
        if i + 1 < n && area.contains(pts[i + 1]) {
            curves[i].1 = area.cap(curves[i].1);
        }
    }
    write!(d, "M {} {} ", fmt_num(pts[0].0), fmt_num(pts[0].1)).unwrap();
    for i in 0..n {
        let j = (i + 1) % n;
        let ((cp1, cp2), end) = ((curves[i].1, curves[j].0), pts[j]);
        write!(
            d,
            "C {} {} {} {} {} {} ",
            fmt_num(cp1.0),
            fmt_num(cp1.1),
            fmt_num(cp2.0),
            fmt_num(cp2.1),
            fmt_num(end.0),
            fmt_num(end.1)
        )
        .unwrap();
    }
    d.push('Z');
    d
}

/// SVG path data of the part `range` of a Chart.js `tension` curve through all of `pts`:
/// the points outside `range` are not drawn but shape the control points, like the
/// neighbors Chart.js keeps past a category window.
pub(crate) fn spline_path_between(
    pts: &[(f64, f64)],
    tension: f64,
    area: Option<CapArea>,
    range: std::ops::Range<usize>,
) -> String {
    let mut d = String::new();
    let Some(first) = pts.get(range.start) else {
        return d;
    };
    write!(d, "M {} {} ", fmt_num(first.0), fmt_num(first.1)).unwrap();
    let controls = spline_controls(pts, tension, area);
    for i in range.start..range.end.saturating_sub(1) {
        let ((cp1, cp2), end) = (controls[i], pts[i + 1]);
        write!(
            d,
            "C {} {} {} {} {} {} ",
            fmt_num(cp1.0),
            fmt_num(cp1.1),
            fmt_num(cp2.0),
            fmt_num(cp2.1),
            fmt_num(end.0),
            fmt_num(end.1)
        )
        .unwrap();
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    #[test]
    fn control_points_follow_chartjs_spline_curve() {
        // Chart.js 4.6.2 `_updateBezierControlPoints` with tension 0.4 on (0,0) (3,4) (9,4):
        // point 1 has d01 = 5, d12 = 6, so its tangent (9,4) is scaled by 0.4·5/11 in and
        // 0.4·6/11 out; the ends use themselves as their missing neighbor.
        let pts = [(0.0, 0.0), (3.0, 4.0), (9.0, 4.0)];
        let controls = spline_controls(&pts, 0.4, None);
        assert_eq!(controls.len(), 2);
        assert!(close(controls[0].0, (1.2, 1.6)), "{controls:?}");
        let fa = 0.4 * 5.0 / 11.0;
        let fb = 0.4 * 6.0 / 11.0;
        assert!(
            close(controls[0].1, (3.0 - fa * 9.0, 4.0 - fa * 4.0)),
            "{controls:?}"
        );
        assert!(
            close(controls[1].0, (3.0 + fb * 9.0, 4.0 + fb * 4.0)),
            "{controls:?}"
        );
        assert!(close(controls[1].1, (9.0 - 0.4 * 6.0, 4.0)), "{controls:?}");
    }

    #[test]
    fn coincident_points_keep_their_controls_on_the_point() {
        let pts = [(2.0, 2.0), (2.0, 2.0)];
        assert_eq!(
            spline_controls(&pts, 0.4, None),
            vec![((2.0, 2.0), (2.0, 2.0))]
        );
    }

    #[test]
    fn controls_are_capped_only_between_points_inside_the_area() {
        let area = CapArea::new(0.0, 10.0, 10.0, 0.0);
        // A peak at the top edge overshoots above it without the cap.
        let pts = [(0.0, 5.0), (5.0, 0.0), (10.0, 5.0)];
        for (cp1, cp2) in spline_controls(&pts, 1.0, Some(area)) {
            for (x, y) in [cp1, cp2] {
                assert!((0.0..=10.0).contains(&x) && (0.0..=10.0).contains(&y));
            }
        }
        // A point outside the area leaves both of its segments uncapped.
        let pts = [(0.0, 5.0), (5.0, -20.0), (10.0, 5.0)];
        let controls = spline_controls(&pts, 0.4, Some(area));
        assert_eq!(controls, spline_controls(&pts, 0.4, None));
    }
}
