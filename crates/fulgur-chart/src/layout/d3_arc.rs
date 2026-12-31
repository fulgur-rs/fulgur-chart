//! A port of d3-shape's `arc()` generator (with d3-path's `arc` command), which Vega uses to
//! draw `arc` marks. Keeping the same algorithm reproduces Vega's pad angles and rounded
//! corners exactly.
//!
//! Angles are in radians, measured clockwise from 12 o'clock, as in d3-shape.

use crate::num::fmt_num;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::fmt::Write;

/// d3-shape's tolerance.
const EPSILON: f64 = 1e-12;
/// d3-path's tolerance.
const PATH_EPSILON: f64 = 1e-6;

/// One arc mark, centred at (`cx`, `cy`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct D3Arc {
    pub cx: f64,
    pub cy: f64,
    pub inner_radius: f64,
    pub outer_radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
    pub pad_angle: f64,
    pub corner_radius: f64,
}

/// SVG path builder with d3-path's semantics, translated by the arc centre.
struct PathBuilder {
    cx: f64,
    cy: f64,
    d: String,
    last: Option<(f64, f64)>,
}

impl PathBuilder {
    /// Writes one command with space-separated tokens (`M 10 20 A …`), the form the raster
    /// backend's path parser reads.
    fn push(&mut self, command: char, points: &[f64]) {
        if !self.d.is_empty() {
            self.d.push(' ');
        }
        self.d.push(command);
        for value in points {
            let _ = write!(self.d, " {}", fmt_num(*value));
        }
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.push('M', &[self.cx + x, self.cy + y]);
        self.last = Some((x, y));
    }

    fn line_to(&mut self, x: f64, y: f64) {
        self.push('L', &[self.cx + x, self.cy + y]);
        self.last = Some((x, y));
    }

    fn close(&mut self) {
        if self.last.is_some() {
            self.d.push_str(" Z");
        }
    }

    /// d3-path `arc(x, y, r, a0, a1, ccw)`.
    fn arc(&mut self, x: f64, y: f64, r: f64, a0: f64, a1: f64, ccw: bool) {
        let r = r.max(0.0);
        let dx = r * a0.cos();
        let dy = r * a0.sin();
        let x0 = x + dx;
        let y0 = y + dy;
        let sweep = if ccw { 0.0 } else { 1.0 };
        let mut da = if ccw { a0 - a1 } else { a1 - a0 };
        match self.last {
            None => self.move_to(x0, y0),
            Some((lx, ly)) if (lx - x0).abs() > PATH_EPSILON || (ly - y0).abs() > PATH_EPSILON => {
                self.line_to(x0, y0)
            }
            Some(_) => {}
        }
        if r == 0.0 {
            return;
        }
        if da < 0.0 {
            da = da % TAU + TAU;
        }
        let (cx, cy) = (self.cx, self.cy);
        if da > TAU - PATH_EPSILON {
            self.push('A', &[r, r, 0.0, 1.0, sweep, cx + x - dx, cy + y - dy]);
            self.push('A', &[r, r, 0.0, 1.0, sweep, cx + x0, cy + y0]);
            self.last = Some((x0, y0));
        } else if da > PATH_EPSILON {
            let x1 = x + r * a1.cos();
            let y1 = y + r * a1.sin();
            let mut large = if da >= PI { 1.0 } else { 0.0 };
            if large == 1.0 && (x1 - x0).hypot(y1 - y0) < 0.1 * r {
                // Nearly a full turn. The ends are written with two digits: so close to each
                // other they no longer tell the center, and SVG draws nothing between equal
                // ones. A stop at two thirds of the way does tell it.
                let way = da * 2.0 / 3.0;
                let stop = if ccw { a0 - way } else { a0 + way };
                let (stop_x, stop_y) = (x + r * stop.cos(), y + r * stop.sin());
                self.push('A', &[r, r, 0.0, 1.0, sweep, cx + stop_x, cy + stop_y]);
                large = 0.0;
            }
            self.push('A', &[r, r, 0.0, large, sweep, cx + x1, cy + y1]);
            self.last = Some((x1, y1));
        }
    }
}

/// d3-shape's `asin`, clamped to ±π/2 past ±1 (NaN stays NaN).
fn asin(x: f64) -> f64 {
    if x >= 1.0 {
        FRAC_PI_2
    } else if x <= -1.0 {
        -FRAC_PI_2
    } else {
        x.asin()
    }
}

/// d3-shape's `acos`, clamped to 0 / π past ±1 (NaN stays NaN).
fn acos(x: f64) -> f64 {
    if x > 1.0 {
        0.0
    } else if x < -1.0 {
        PI
    } else {
        x.acos()
    }
}

/// `value > EPSILON`, false for NaN as in d3-shape's `!(value > epsilon)` tests.
fn exceeds_epsilon(value: f64) -> bool {
    value > EPSILON
}

fn intersect(points: [f64; 8]) -> Option<(f64, f64)> {
    let [x0, y0, x1, y1, x2, y2, x3, y3] = points;
    let x10 = x1 - x0;
    let y10 = y1 - y0;
    let x32 = x3 - x2;
    let y32 = y3 - y2;
    let t = y32 * x10 - x32 * y10;
    if t * t < EPSILON {
        return None;
    }
    let t = (x32 * (y0 - y2) - y32 * (x0 - x2)) / t;
    Some((x0 + t * x10, y0 + t * y10))
}

struct Tangent {
    cx: f64,
    cy: f64,
    x01: f64,
    y01: f64,
    x11: f64,
    y11: f64,
}

/// d3-shape `cornerTangents`.
fn corner_tangents(x0: f64, y0: f64, x1: f64, y1: f64, r1: f64, rc: f64, cw: bool) -> Tangent {
    let x01 = x0 - x1;
    let y01 = y0 - y1;
    let lo = (if cw { rc } else { -rc }) / (x01 * x01 + y01 * y01).sqrt();
    let ox = lo * y01;
    let oy = -lo * x01;
    let x11 = x0 + ox;
    let y11 = y0 + oy;
    let x10 = x1 + ox;
    let y10 = y1 + oy;
    let x00 = (x11 + x10) / 2.0;
    let y00 = (y11 + y10) / 2.0;
    let dx = x10 - x11;
    let dy = y10 - y11;
    let d2 = dx * dx + dy * dy;
    let r = r1 - rc;
    let cross = x11 * y10 - x10 * y11;
    let d = (if dy < 0.0 { -1.0 } else { 1.0 }) * (r * r * d2 - cross * cross).max(0.0).sqrt();
    let mut cx0 = (cross * dy - dx * d) / d2;
    let mut cy0 = (-cross * dx - dy * d) / d2;
    let cx1 = (cross * dy + dx * d) / d2;
    let cy1 = (-cross * dx + dy * d) / d2;
    let dx0 = cx0 - x00;
    let dy0 = cy0 - y00;
    let dx1 = cx1 - x00;
    let dy1 = cy1 - y00;
    if dx0 * dx0 + dy0 * dy0 > dx1 * dx1 + dy1 * dy1 {
        cx0 = cx1;
        cy0 = cy1;
    }
    Tangent {
        cx: cx0,
        cy: cy0,
        x01: -ox,
        y01: -oy,
        x11: cx0 * (r1 / r - 1.0),
        y11: cy0 * (r1 / r - 1.0),
    }
}

/// The SVG path of one arc, as d3-shape draws it.
pub(crate) fn arc_path(arc: &D3Arc) -> String {
    let mut path = PathBuilder {
        cx: arc.cx,
        cy: arc.cy,
        d: String::new(),
        last: None,
    };
    let mut r0 = arc.inner_radius;
    let mut r1 = arc.outer_radius;
    let a0 = arc.start_angle - FRAC_PI_2;
    let a1 = arc.end_angle - FRAC_PI_2;
    let da = (a1 - a0).abs();
    let cw = a1 > a0;

    if r1 < r0 {
        std::mem::swap(&mut r0, &mut r1);
    }

    if !exceeds_epsilon(r1) {
        path.move_to(0.0, 0.0);
    } else if da > TAU - EPSILON {
        path.move_to(r1 * a0.cos(), r1 * a0.sin());
        path.arc(0.0, 0.0, r1, a0, a1, !cw);
        if r0 > EPSILON {
            path.move_to(r0 * a1.cos(), r0 * a1.sin());
            path.arc(0.0, 0.0, r0, a1, a0, cw);
        }
    } else {
        let mut a01 = a0;
        let mut a11 = a1;
        let mut a00 = a0;
        let mut a10 = a1;
        let mut da0 = da;
        let mut da1 = da;
        let ap = arc.pad_angle / 2.0;
        let rp = if ap > EPSILON {
            (r0 * r0 + r1 * r1).sqrt()
        } else {
            0.0
        };
        let rc = ((r1 - r0).abs() / 2.0).min(arc.corner_radius);
        let mut rc0 = rc;
        let mut rc1 = rc;

        if rp > EPSILON {
            let mut p0 = asin(rp / r0 * ap.sin());
            let mut p1 = asin(rp / r1 * ap.sin());
            da0 -= p0 * 2.0;
            if da0 > EPSILON {
                p0 *= if cw { 1.0 } else { -1.0 };
                a00 += p0;
                a10 -= p0;
            } else {
                da0 = 0.0;
                a00 = (a0 + a1) / 2.0;
                a10 = a00;
            }
            da1 -= p1 * 2.0;
            if da1 > EPSILON {
                p1 *= if cw { 1.0 } else { -1.0 };
                a01 += p1;
                a11 -= p1;
            } else {
                da1 = 0.0;
                a01 = (a0 + a1) / 2.0;
                a11 = a01;
            }
        }

        let x01 = r1 * a01.cos();
        let y01 = r1 * a01.sin();
        let x10 = r0 * a10.cos();
        let y10 = r0 * a10.sin();
        let x11 = r1 * a11.cos();
        let y11 = r1 * a11.sin();
        let x00 = r0 * a00.cos();
        let y00 = r0 * a00.sin();

        if rc > EPSILON && da < PI {
            if let Some((ocx, ocy)) = intersect([x01, y01, x00, y00, x11, y11, x10, y10]) {
                let ax = x01 - ocx;
                let ay = y01 - ocy;
                let bx = x11 - ocx;
                let by = y11 - ocy;
                let kc = 1.0
                    / (acos(
                        (ax * bx + ay * by)
                            / ((ax * ax + ay * ay).sqrt() * (bx * bx + by * by).sqrt()),
                    ) / 2.0)
                        .sin();
                let lc = (ocx * ocx + ocy * ocy).sqrt();
                rc0 = rc.min((r0 - lc) / (kc - 1.0));
                rc1 = rc.min((r1 - lc) / (kc + 1.0));
            } else {
                rc0 = 0.0;
                rc1 = 0.0;
            }
        }

        if !exceeds_epsilon(da1) {
            path.move_to(x01, y01);
        } else if rc1 > EPSILON {
            let t0 = corner_tangents(x00, y00, x01, y01, r1, rc1, cw);
            let t1 = corner_tangents(x11, y11, x10, y10, r1, rc1, cw);
            path.move_to(t0.cx + t0.x01, t0.cy + t0.y01);
            if rc1 < rc {
                path.arc(
                    t0.cx,
                    t0.cy,
                    rc1,
                    t0.y01.atan2(t0.x01),
                    t1.y01.atan2(t1.x01),
                    !cw,
                );
            } else {
                path.arc(
                    t0.cx,
                    t0.cy,
                    rc1,
                    t0.y01.atan2(t0.x01),
                    t0.y11.atan2(t0.x11),
                    !cw,
                );
                path.arc(
                    0.0,
                    0.0,
                    r1,
                    (t0.cy + t0.y11).atan2(t0.cx + t0.x11),
                    (t1.cy + t1.y11).atan2(t1.cx + t1.x11),
                    !cw,
                );
                path.arc(
                    t1.cx,
                    t1.cy,
                    rc1,
                    t1.y11.atan2(t1.x11),
                    t1.y01.atan2(t1.x01),
                    !cw,
                );
            }
        } else {
            path.move_to(x01, y01);
            path.arc(0.0, 0.0, r1, a01, a11, !cw);
        }

        if !exceeds_epsilon(r0) || !exceeds_epsilon(da0) {
            path.line_to(x10, y10);
        } else if rc0 > EPSILON {
            let t0 = corner_tangents(x10, y10, x11, y11, r0, -rc0, cw);
            let t1 = corner_tangents(x01, y01, x00, y00, r0, -rc0, cw);
            path.line_to(t0.cx + t0.x01, t0.cy + t0.y01);
            if rc0 < rc {
                path.arc(
                    t0.cx,
                    t0.cy,
                    rc0,
                    t0.y01.atan2(t0.x01),
                    t1.y01.atan2(t1.x01),
                    !cw,
                );
            } else {
                path.arc(
                    t0.cx,
                    t0.cy,
                    rc0,
                    t0.y01.atan2(t0.x01),
                    t0.y11.atan2(t0.x11),
                    !cw,
                );
                path.arc(
                    0.0,
                    0.0,
                    r0,
                    (t0.cy + t0.y11).atan2(t0.cx + t0.x11),
                    (t1.cy + t1.y11).atan2(t1.cx + t1.x11),
                    cw,
                );
                path.arc(
                    t1.cx,
                    t1.cy,
                    rc0,
                    t1.y11.atan2(t1.x11),
                    t1.y01.atan2(t1.x01),
                    !cw,
                );
            }
        } else {
            path.arc(0.0, 0.0, r0, a10, a00, cw);
        }
    }

    path.close();
    path.d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arc(inner_radius: f64, outer_radius: f64, start: f64, end: f64, pad: f64) -> D3Arc {
        D3Arc {
            cx: 10.0,
            cy: 20.0,
            inner_radius,
            outer_radius,
            start_angle: start,
            end_angle: end,
            pad_angle: pad,
            corner_radius: 0.0,
        }
    }

    /// Rewrites a d3 path (`M10,20Z`) into the space-separated form `arc_path` writes.
    fn d3(path: &str) -> String {
        let mut out = String::new();
        for c in path.chars() {
            if c.is_ascii_alphabetic() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push(c);
            } else if c == ',' {
                out.push(' ');
            } else {
                if out.ends_with(|last: char| last.is_ascii_alphabetic()) {
                    out.push(' ');
                }
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn paths_use_space_separated_tokens() {
        assert_eq!(arc_path(&arc(0.0, 0.0, 0.0, 1.0, 0.0)), "M 10 20 Z");
    }

    #[test]
    fn zero_radius_is_a_point() {
        assert_eq!(arc_path(&arc(0.0, 0.0, 0.0, 1.0, 0.0)), d3("M10,20Z"));
    }

    #[test]
    fn quarter_pie_matches_d3() {
        // d3.arc()({innerRadius: 0, outerRadius: 100, startAngle: 0, endAngle: π/2})
        assert_eq!(
            arc_path(&arc(0.0, 100.0, 0.0, FRAC_PI_2, 0.0)),
            d3("M10,-80A100,100,0,0,1,110,20L10,20Z")
        );
    }

    #[test]
    fn padding_past_the_inner_ring_clamps_like_d3() {
        // d3.arc()({innerRadius: 10, outerRadius: 100, startAngle: 0, endAngle: 1.5π,
        //           padAngle: 0.3}): the inner pad clamps to a quarter turn.
        assert_eq!(
            arc_path(&arc(10.0, 100.0, 0.0, 1.5 * PI, 0.3)),
            d3("M25.02,-78.87A100,100,0,1,1,-88.87,35.02L10,30A10,10,0,0,0,20,20Z")
        );
    }

    #[test]
    fn padding_wider_than_the_slice_collapses_it_to_a_line() {
        // d3.arc()({innerRadius: 10, outerRadius: 100, startAngle: 0, endAngle: 0.1,
        //           padAngle: 0.2}) is "M4.998,-99.875L0.5,-9.988Z".
        let path = arc_path(&arc(10.0, 100.0, 0.0, 0.1, 0.2));
        assert_eq!(path, d3("M15,-79.88L10.5,10.01Z"));
    }
}
