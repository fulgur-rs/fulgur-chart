//! A port of d3-shape's curve generators, which Vega uses to draw `line`, `area` and `trail`
//! marks with `interpolate`. Keeping the same state machines reproduces Vega's paths exactly,
//! including the closing behaviour of the `-closed` curves and the area outline order.
//!
//! The output uses space-separated tokens (`M 1 2 C …`), the form the raster backend reads.

use crate::num::fmt_num;
use std::fmt::Write;

/// d3-shape's tolerance for Catmull–Rom chord lengths.
const EPSILON: f64 = 1e-12;

pub use crate::ir::VegaCurve as D3Curve;

/// Collects d3-path commands as an SVG path string.
#[derive(Default)]
struct PathWriter {
    d: String,
    /// d3-path's `_x1 !== null`: `Z` is only written after a point.
    started: bool,
    /// When set, the path is flattened into these points instead of written as text.
    samples: Option<Vec<(f64, f64)>>,
    current: (f64, f64),
}

/// Points per cubic segment when a curve is flattened for an area fill.
const SAMPLES_PER_CURVE: usize = 16;

impl PathWriter {
    fn push(&mut self, command: char, values: &[f64]) {
        self.started = true;
        if let Some(samples) = self.samples.as_mut() {
            match command {
                'M' | 'L' => samples.push((values[0], values[1])),
                'C' => {
                    let (x0, y0) = self.current;
                    for step in 1..=SAMPLES_PER_CURVE {
                        let t = step as f64 / SAMPLES_PER_CURVE as f64;
                        let u = 1.0 - t;
                        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        samples.push((
                            a * x0 + b * values[0] + c * values[2] + d * values[4],
                            a * y0 + b * values[1] + c * values[3] + d * values[5],
                        ));
                    }
                }
                _ => {}
            }
            if let [.., x, y] = values {
                self.current = (*x, *y);
            }
            return;
        }
        if !self.d.is_empty() {
            self.d.push(' ');
        }
        self.d.push(command);
        for value in values {
            let _ = write!(self.d, " {}", fmt_num(*value));
        }
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.push('M', &[x, y]);
    }

    fn line_to(&mut self, x: f64, y: f64) {
        self.push('L', &[x, y]);
    }

    fn bezier_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        self.push('C', &[x1, y1, x2, y2, x, y]);
    }

    fn close(&mut self) {
        if self.started {
            self.push('Z', &[]);
        }
    }
}

/// JavaScript truthiness of d3's `_line` flag (`undefined`/`NaN` and `0` are false).
fn truthy(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}

/// One d3 curve instance with its private state, mirroring the JavaScript prototypes.
struct Curve {
    kind: D3Curve,
    out: PathWriter,
    line: f64,
    point: u8,
    x: [f64; 6],
    y: [f64; 6],
    t0: f64,
    step_t: f64,
    l01_a: f64,
    l12_a: f64,
    l23_a: f64,
    l01_2a: f64,
    l12_2a: f64,
    l23_2a: f64,
    xs: Vec<f64>,
    ys: Vec<f64>,
}

impl Curve {
    fn new(kind: D3Curve) -> Self {
        // `catmullRom.alpha(0)` and `bundle.beta(1)` fall back to simpler curves in d3.
        let kind = match kind {
            D3Curve::CatmullRom(0.0) => D3Curve::Cardinal(0.0),
            D3Curve::Bundle(1.0) => D3Curve::Basis,
            other => other,
        };
        let step_t = match kind {
            D3Curve::Step(t) => t,
            _ => 0.0,
        };
        Self {
            kind,
            out: PathWriter::default(),
            line: f64::NAN,
            point: 0,
            x: [f64::NAN; 6],
            y: [f64::NAN; 6],
            t0: f64::NAN,
            step_t,
            l01_a: 0.0,
            l12_a: 0.0,
            l23_a: 0.0,
            l01_2a: 0.0,
            l12_2a: 0.0,
            l23_2a: 0.0,
            xs: Vec::new(),
            ys: Vec::new(),
        }
    }

    #[cfg(test)]
    fn closed(&self) -> bool {
        matches!(
            self.kind,
            D3Curve::LinearClosed | D3Curve::BasisClosed | D3Curve::CardinalClosed(_)
        )
    }

    #[cfg(test)]
    fn area_start(&mut self) {
        if !self.closed() {
            self.line = 0.0;
        }
    }

    #[cfg(test)]
    fn area_end(&mut self) {
        if !self.closed() {
            self.line = f64::NAN;
        }
    }

    fn line_start(&mut self) {
        self.point = 0;
        self.x = [f64::NAN; 6];
        self.y = [f64::NAN; 6];
        self.t0 = f64::NAN;
        self.l01_a = 0.0;
        self.l12_a = 0.0;
        self.l23_a = 0.0;
        self.l01_2a = 0.0;
        self.l12_2a = 0.0;
        self.l23_2a = 0.0;
        self.xs.clear();
        self.ys.clear();
    }

    /// The `this._line ? lineTo : moveTo` start of an open curve.
    fn start_at(&mut self, x: f64, y: f64) {
        if truthy(self.line) {
            self.out.line_to(x, y);
        } else {
            self.out.move_to(x, y);
        }
    }

    /// The shared end of the open curves: close an area's second line or a lone point.
    fn finish_line(&mut self, lone: bool) {
        if truthy(self.line) || (self.line != 0.0 && lone) {
            self.out.close();
        }
        self.line = 1.0 - self.line;
    }

    fn line_end(&mut self) {
        match self.kind {
            D3Curve::Linear => {
                let lone = self.point == 1;
                self.finish_line(lone);
            }
            D3Curve::LinearClosed => {
                if self.point != 0 {
                    self.out.close();
                }
            }
            D3Curve::Step(_) => {
                if 0.0 < self.step_t && self.step_t < 1.0 && self.point == 2 {
                    self.out.line_to(self.x[0], self.y[0]);
                }
                if truthy(self.line) || (self.line != 0.0 && self.point == 1) {
                    self.out.close();
                }
                if self.line >= 0.0 {
                    self.step_t = 1.0 - self.step_t;
                    self.line = 1.0 - self.line;
                }
            }
            D3Curve::Basis => {
                match self.point {
                    3 => {
                        let (x1, y1) = (self.x[1], self.y[1]);
                        self.basis_point(x1, y1);
                        self.out.line_to(x1, y1);
                    }
                    2 => self.out.line_to(self.x[1], self.y[1]),
                    _ => {}
                }
                let lone = self.point == 1;
                self.finish_line(lone);
            }
            D3Curve::BasisOpen | D3Curve::CardinalOpen(_) => {
                let lone = self.point == 3;
                self.finish_line(lone);
            }
            D3Curve::BasisClosed => match self.point {
                1 => {
                    self.out.move_to(self.x[2], self.y[2]);
                    self.out.close();
                }
                2 => {
                    let (x2, y2, x3, y3) = (self.x[2], self.y[2], self.x[3], self.y[3]);
                    self.out
                        .move_to((x2 + 2.0 * x3) / 3.0, (y2 + 2.0 * y3) / 3.0);
                    self.out
                        .line_to((x3 + 2.0 * x2) / 3.0, (y3 + 2.0 * y2) / 3.0);
                    self.out.close();
                }
                3 => {
                    let (x2, y2, x3, y3, x4, y4) = (
                        self.x[2], self.y[2], self.x[3], self.y[3], self.x[4], self.y[4],
                    );
                    self.point_at(x2, y2);
                    self.point_at(x3, y3);
                    self.point_at(x4, y4);
                }
                _ => {}
            },
            D3Curve::Bundle(beta) => {
                let xs = std::mem::take(&mut self.xs);
                let ys = std::mem::take(&mut self.ys);
                // Bundle drives a Basis curve with the straightened points.
                self.kind = D3Curve::Basis;
                self.line_start();
                if xs.len() > 1 {
                    let j = xs.len() - 1;
                    let (x0, y0) = (xs[0], ys[0]);
                    let (dx, dy) = (xs[j] - x0, ys[j] - y0);
                    for i in 0..=j {
                        let t = i as f64 / j as f64;
                        self.point_at(
                            beta * xs[i] + (1.0 - beta) * (x0 + t * dx),
                            beta * ys[i] + (1.0 - beta) * (y0 + t * dy),
                        );
                    }
                }
                self.line_end();
                self.kind = D3Curve::Bundle(beta);
            }
            D3Curve::Cardinal(_) => {
                match self.point {
                    2 => self.out.line_to(self.x[2], self.y[2]),
                    3 => {
                        let (x1, y1) = (self.x[1], self.y[1]);
                        self.cardinal_point(x1, y1);
                    }
                    _ => {}
                }
                let lone = self.point == 1;
                self.finish_line(lone);
            }
            D3Curve::CardinalClosed(_) => match self.point {
                1 => {
                    self.out.move_to(self.x[3], self.y[3]);
                    self.out.close();
                }
                2 => {
                    self.out.line_to(self.x[3], self.y[3]);
                    self.out.close();
                }
                3 => {
                    let (x3, y3, x4, y4, x5, y5) = (
                        self.x[3], self.y[3], self.x[4], self.y[4], self.x[5], self.y[5],
                    );
                    self.point_at(x3, y3);
                    self.point_at(x4, y4);
                    self.point_at(x5, y5);
                }
                _ => {}
            },
            D3Curve::CatmullRom(_) => {
                match self.point {
                    2 => self.out.line_to(self.x[2], self.y[2]),
                    3 => {
                        let (x2, y2) = (self.x[2], self.y[2]);
                        self.point_at(x2, y2);
                    }
                    _ => {}
                }
                let lone = self.point == 1;
                self.finish_line(lone);
            }
            D3Curve::MonotoneX | D3Curve::MonotoneY => {
                match self.point {
                    2 => {
                        let (x1, y1) = (self.x[1], self.y[1]);
                        self.mono_line_to(x1, y1);
                    }
                    3 => {
                        let t0 = self.t0;
                        let t1 = self.slope2(t0);
                        self.mono_point(t0, t1);
                    }
                    _ => {}
                }
                let lone = self.point == 1;
                self.finish_line(lone);
            }
            D3Curve::Natural => {
                let xs = std::mem::take(&mut self.xs);
                let ys = std::mem::take(&mut self.ys);
                let n = xs.len();
                if n > 0 {
                    self.start_at(xs[0], ys[0]);
                    if n == 2 {
                        self.out.line_to(xs[1], ys[1]);
                    } else if n > 2 {
                        let (px0, px1) = natural_control_points(&xs);
                        let (py0, py1) = natural_control_points(&ys);
                        for i in 0..n - 1 {
                            self.out.bezier_to(
                                px0[i],
                                py0[i],
                                px1[i],
                                py1[i],
                                xs[i + 1],
                                ys[i + 1],
                            );
                        }
                    }
                }
                self.finish_line(n == 1);
            }
        }
    }

    /// d3's `point(x, y)`.
    fn point_at(&mut self, x: f64, y: f64) {
        match self.kind {
            D3Curve::Linear => {
                if self.point == 0 {
                    self.point = 1;
                    self.start_at(x, y);
                } else {
                    self.point = 2;
                    self.out.line_to(x, y);
                }
            }
            D3Curve::LinearClosed => {
                if self.point != 0 {
                    self.out.line_to(x, y);
                } else {
                    self.point = 1;
                    self.out.move_to(x, y);
                }
            }
            D3Curve::Step(_) => {
                if self.point == 0 {
                    self.point = 1;
                    self.start_at(x, y);
                } else {
                    self.point = 2;
                    if self.step_t <= 0.0 {
                        self.out.line_to(self.x[0], y);
                        self.out.line_to(x, y);
                    } else {
                        let x1 = self.x[0] * (1.0 - self.step_t) + x * self.step_t;
                        self.out.line_to(x1, self.y[0]);
                        self.out.line_to(x1, y);
                    }
                }
                self.x[0] = x;
                self.y[0] = y;
            }
            D3Curve::Basis => {
                match self.point {
                    0 => {
                        self.point = 1;
                        self.start_at(x, y);
                    }
                    1 => self.point = 2,
                    2 => {
                        self.point = 3;
                        self.out.line_to(
                            (5.0 * self.x[0] + self.x[1]) / 6.0,
                            (5.0 * self.y[0] + self.y[1]) / 6.0,
                        );
                        self.basis_point(x, y);
                    }
                    _ => self.basis_point(x, y),
                }
                self.shift2(x, y);
            }
            D3Curve::BasisOpen => {
                match self.point {
                    0 => self.point = 1,
                    1 => self.point = 2,
                    2 => {
                        self.point = 3;
                        let x0 = (self.x[0] + 4.0 * self.x[1] + x) / 6.0;
                        let y0 = (self.y[0] + 4.0 * self.y[1] + y) / 6.0;
                        self.start_at(x0, y0);
                    }
                    _ => {
                        self.point = 4;
                        self.basis_point(x, y);
                    }
                }
                self.shift2(x, y);
            }
            D3Curve::BasisClosed => {
                match self.point {
                    0 => {
                        self.point = 1;
                        self.x[2] = x;
                        self.y[2] = y;
                    }
                    1 => {
                        self.point = 2;
                        self.x[3] = x;
                        self.y[3] = y;
                    }
                    2 => {
                        self.point = 3;
                        self.x[4] = x;
                        self.y[4] = y;
                        self.out.move_to(
                            (self.x[0] + 4.0 * self.x[1] + x) / 6.0,
                            (self.y[0] + 4.0 * self.y[1] + y) / 6.0,
                        );
                    }
                    _ => self.basis_point(x, y),
                }
                self.shift2(x, y);
            }
            D3Curve::Bundle(_) => {
                self.xs.push(x);
                self.ys.push(y);
            }
            D3Curve::Cardinal(_) => {
                match self.point {
                    0 => {
                        self.point = 1;
                        self.start_at(x, y);
                    }
                    1 => {
                        self.point = 2;
                        self.x[1] = x;
                        self.y[1] = y;
                    }
                    _ => {
                        self.point = 3;
                        self.cardinal_point(x, y);
                    }
                }
                self.shift3(x, y);
            }
            D3Curve::CardinalOpen(_) => {
                match self.point {
                    0 => self.point = 1,
                    1 => self.point = 2,
                    2 => {
                        self.point = 3;
                        let (x2, y2) = (self.x[2], self.y[2]);
                        self.start_at(x2, y2);
                    }
                    _ => {
                        self.point = 4;
                        self.cardinal_point(x, y);
                    }
                }
                self.shift3(x, y);
            }
            D3Curve::CardinalClosed(_) => {
                match self.point {
                    0 => {
                        self.point = 1;
                        self.x[3] = x;
                        self.y[3] = y;
                    }
                    1 => {
                        self.point = 2;
                        self.x[4] = x;
                        self.y[4] = y;
                        self.out.move_to(x, y);
                    }
                    2 => {
                        self.point = 3;
                        self.x[5] = x;
                        self.y[5] = y;
                    }
                    _ => self.cardinal_point(x, y),
                }
                self.shift3(x, y);
            }
            D3Curve::CatmullRom(alpha) => {
                if self.point != 0 {
                    let x23 = self.x[2] - x;
                    let y23 = self.y[2] - y;
                    self.l23_2a = (x23 * x23 + y23 * y23).powf(alpha);
                    self.l23_a = self.l23_2a.sqrt();
                }
                match self.point {
                    0 => {
                        self.point = 1;
                        self.start_at(x, y);
                    }
                    1 => self.point = 2,
                    _ => {
                        self.point = 3;
                        self.catmull_rom_point(x, y);
                    }
                }
                self.l01_a = self.l12_a;
                self.l12_a = self.l23_a;
                self.l01_2a = self.l12_2a;
                self.l12_2a = self.l23_2a;
                self.shift3(x, y);
            }
            D3Curve::MonotoneX | D3Curve::MonotoneY => {
                // MonotoneY runs MonotoneX on reflected coordinates.
                let (x, y) = if self.kind == D3Curve::MonotoneY {
                    (y, x)
                } else {
                    (x, y)
                };
                if x == self.x[1] && y == self.y[1] {
                    return;
                }
                let mut t1 = f64::NAN;
                match self.point {
                    0 => {
                        self.point = 1;
                        if truthy(self.line) {
                            self.mono_line_to(x, y);
                        } else {
                            self.mono_move_to(x, y);
                        }
                    }
                    1 => self.point = 2,
                    2 => {
                        self.point = 3;
                        t1 = self.slope3(x, y);
                        let t0 = self.slope2(t1);
                        self.mono_point(t0, t1);
                    }
                    _ => {
                        t1 = self.slope3(x, y);
                        let t0 = self.t0;
                        self.mono_point(t0, t1);
                    }
                }
                self.shift2(x, y);
                self.t0 = t1;
            }
            D3Curve::Natural => {
                self.xs.push(x);
                self.ys.push(y);
            }
        }
    }

    /// `_x0 = _x1, _x1 = x` (and y).
    fn shift2(&mut self, x: f64, y: f64) {
        self.x[0] = self.x[1];
        self.x[1] = x;
        self.y[0] = self.y[1];
        self.y[1] = y;
    }

    /// `_x0 = _x1, _x1 = _x2, _x2 = x` (and y).
    fn shift3(&mut self, x: f64, y: f64) {
        self.x[0] = self.x[1];
        self.x[1] = self.x[2];
        self.x[2] = x;
        self.y[0] = self.y[1];
        self.y[1] = self.y[2];
        self.y[2] = y;
    }

    /// d3's basis `point$3`.
    fn basis_point(&mut self, x: f64, y: f64) {
        let (x0, x1, y0, y1) = (self.x[0], self.x[1], self.y[0], self.y[1]);
        self.out.bezier_to(
            (2.0 * x0 + x1) / 3.0,
            (2.0 * y0 + y1) / 3.0,
            (x0 + 2.0 * x1) / 3.0,
            (y0 + 2.0 * y1) / 3.0,
            (x0 + 4.0 * x1 + x) / 6.0,
            (y0 + 4.0 * y1 + y) / 6.0,
        );
    }

    /// d3's cardinal `point$2`.
    fn cardinal_point(&mut self, x: f64, y: f64) {
        let tension = match self.kind {
            D3Curve::Cardinal(t) | D3Curve::CardinalOpen(t) | D3Curve::CardinalClosed(t) => t,
            _ => 0.0,
        };
        let k = (1.0 - tension) / 6.0;
        let [x0, x1, x2, ..] = self.x;
        let [y0, y1, y2, ..] = self.y;
        self.out.bezier_to(
            x1 + k * (x2 - x0),
            y1 + k * (y2 - y0),
            x2 + k * (x1 - x),
            y2 + k * (y1 - y),
            x2,
            y2,
        );
    }

    /// d3's Catmull–Rom `point$1`.
    fn catmull_rom_point(&mut self, x: f64, y: f64) {
        let [x0, mut x1, mut x2, ..] = self.x;
        let [y0, mut y1, mut y2, ..] = self.y;
        let (end_x, end_y) = (x2, y2);
        if self.l01_a > EPSILON {
            let a = 2.0 * self.l01_2a + 3.0 * self.l01_a * self.l12_a + self.l12_2a;
            let n = 3.0 * self.l01_a * (self.l01_a + self.l12_a);
            x1 = (x1 * a - x0 * self.l12_2a + x2 * self.l01_2a) / n;
            y1 = (y1 * a - y0 * self.l12_2a + y2 * self.l01_2a) / n;
        }
        if self.l23_a > EPSILON {
            let b = 2.0 * self.l23_2a + 3.0 * self.l23_a * self.l12_a + self.l12_2a;
            let m = 3.0 * self.l23_a * (self.l23_a + self.l12_a);
            x2 = (x2 * b + self.x[1] * self.l23_2a - x * self.l12_2a) / m;
            y2 = (y2 * b + self.y[1] * self.l23_2a - y * self.l12_2a) / m;
        }
        self.out.bezier_to(x1, y1, x2, y2, end_x, end_y);
    }

    fn mono_move_to(&mut self, x: f64, y: f64) {
        if self.kind == D3Curve::MonotoneY {
            self.out.move_to(y, x);
        } else {
            self.out.move_to(x, y);
        }
    }

    fn mono_line_to(&mut self, x: f64, y: f64) {
        if self.kind == D3Curve::MonotoneY {
            self.out.line_to(y, x);
        } else {
            self.out.line_to(x, y);
        }
    }

    /// d3's monotone `slope3`: Steffen's tangent at the middle point.
    fn slope3(&self, x2: f64, y2: f64) -> f64 {
        let h0 = self.x[1] - self.x[0];
        let h1 = x2 - self.x[1];
        let s0 = (self.y[1] - self.y[0]) / js_or_signed_zero(h0, h1);
        let s1 = (y2 - self.y[1]) / js_or_signed_zero(h1, h0);
        let p = (s0 * h1 + s1 * h0) / (h0 + h1);
        let slope = (sign(s0) + sign(s1)) * s0.abs().min(s1.abs()).min(0.5 * p.abs());
        // `|| 0` turns NaN into 0; JavaScript's Math.min propagates NaN.
        if slope.is_nan() || s0.is_nan() || s1.is_nan() || p.is_nan() {
            0.0
        } else {
            slope
        }
    }

    /// d3's monotone `slope2`: a one-sided tangent.
    fn slope2(&self, t: f64) -> f64 {
        let h = self.x[1] - self.x[0];
        if h != 0.0 && !h.is_nan() {
            (3.0 * (self.y[1] - self.y[0]) / h - t) / 2.0
        } else {
            t
        }
    }

    /// d3's monotone `point`: the Hermite segment as a cubic Bézier.
    fn mono_point(&mut self, t0: f64, t1: f64) {
        let (x0, y0, x1, y1) = (self.x[0], self.y[0], self.x[1], self.y[1]);
        let dx = (x1 - x0) / 3.0;
        let (c1x, c1y, c2x, c2y) = (x0 + dx, y0 + dx * t0, x1 - dx, y1 - dx * t1);
        if self.kind == D3Curve::MonotoneY {
            self.out.bezier_to(c1y, c1x, c2y, c2x, y1, x1);
        } else {
            self.out.bezier_to(c1x, c1y, c2x, c2y, x1, y1);
        }
    }
}

/// `h0 || h1 < 0 && -0`: the divisor d3 uses so a zero step keeps the slope's sign.
fn js_or_signed_zero(h: f64, other: f64) -> f64 {
    if h != 0.0 && !h.is_nan() {
        h
    } else if other < 0.0 {
        -0.0
    } else {
        // `false` coerces to +0.
        0.0
    }
}

fn sign(value: f64) -> f64 {
    if value < 0.0 { -1.0 } else { 1.0 }
}

/// d3's natural cubic spline control points.
fn natural_control_points(x: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = x.len() - 1;
    let mut a = vec![0.0; n];
    let mut b = vec![0.0; n];
    let mut r = vec![0.0; n];
    a[0] = 0.0;
    b[0] = 2.0;
    r[0] = x[0] + 2.0 * x[1];
    for i in 1..n.saturating_sub(1) {
        a[i] = 1.0;
        b[i] = 4.0;
        r[i] = 4.0 * x[i] + 2.0 * x[i + 1];
    }
    a[n - 1] = 2.0;
    b[n - 1] = 7.0;
    r[n - 1] = 8.0 * x[n - 1] + x[n];
    for i in 1..n {
        let m = a[i] / b[i - 1];
        b[i] -= m;
        r[i] -= m * r[i - 1];
    }
    a[n - 1] = r[n - 1] / b[n - 1];
    for i in (0..n - 1).rev() {
        a[i] = (r[i] - a[i + 1]) / b[i];
    }
    b[n - 1] = (x[n] + a[n - 1]) / 2.0;
    for i in 0..n - 1 {
        b[i] = 2.0 * x[i + 1] - a[i + 1];
    }
    (a, b)
}

/// d3 `line().curve(curve)` over one defined run of points.
pub fn line_path(points: &[(f64, f64)], curve: D3Curve) -> String {
    let mut c = Curve::new(curve);
    if !points.is_empty() {
        c.line_start();
        for &(x, y) in points {
            c.point_at(x, y);
        }
        c.line_end();
    }
    c.out.d
}

/// The d3 line of one defined run flattened into points, for fills that are built from
/// polylines. Closing commands are dropped.
pub fn line_samples(points: &[(f64, f64)], curve: D3Curve) -> Vec<(f64, f64)> {
    let mut c = Curve::new(curve);
    c.out.samples = Some(Vec::new());
    if !points.is_empty() {
        c.line_start();
        for &(x, y) in points {
            c.point_at(x, y);
        }
        c.line_end();
    }
    c.out.samples.unwrap_or_default()
}

/// d3 `area().curve(curve)` over one defined run: the upper edge `(x1, y1)` forwards, then
/// the baseline `(x0, y0)` backwards, as d3 draws it. Only the tests use it, to check the
/// state machines against d3's area output; fills are built from [`line_samples`].
#[cfg(test)]
pub fn area_path(top: &[(f64, f64)], baseline: &[(f64, f64)], curve: D3Curve) -> String {
    let mut c = Curve::new(curve);
    if top.is_empty() {
        return c.out.d;
    }
    c.area_start();
    c.line_start();
    for &(x, y) in top {
        c.point_at(x, y);
    }
    c.line_end();
    c.line_start();
    for &(x, y) in baseline.iter().rev() {
        c.point_at(x, y);
    }
    c.line_end();
    c.area_end();
    c.out.d
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS: [(f64, f64); 5] = [
        (0.0, 120.0),
        (75.0, 240.0),
        (150.0, 60.0),
        (225.0, 180.0),
        (300.0, 0.0),
    ];

    /// Rewrites a d3 path (`M0,1C…`) into the space-separated form written here.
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
    fn monotone_matches_vega() {
        // Vega 6 scenegraph path of a line mark with interpolate "monotone".
        assert_eq!(
            line_path(&POINTS, D3Curve::MonotoneX),
            d3(
                "M0,120C25,180,50,240,75,240C100,240,125,60,150,60C175,60,200,180,225,180C250,180,275,90,300,0"
            )
        );
    }

    /// Splits a path into commands and numbers.
    fn tokens(path: &str) -> (String, Vec<f64>) {
        let mut commands = String::new();
        let mut numbers = Vec::new();
        let mut current = String::new();
        let flush = |current: &mut String, numbers: &mut Vec<f64>| {
            if !current.is_empty() {
                numbers.push(current.parse::<f64>().expect("number"));
                current.clear();
            }
        };
        for c in path.chars() {
            if c.is_ascii_alphabetic() && c != 'e' {
                flush(&mut current, &mut numbers);
                commands.push(c);
            } else if c == ',' || c == ' ' {
                flush(&mut current, &mut numbers);
            } else if c == '-' && !current.is_empty() && !current.ends_with('e') {
                flush(&mut current, &mut numbers);
                current.push(c);
            } else {
                current.push(c);
            }
        }
        flush(&mut current, &mut numbers);
        (commands, numbers)
    }

    fn curve(name: &str) -> D3Curve {
        match name {
            "linear" => D3Curve::Linear,
            "linear-closed" => D3Curve::LinearClosed,
            "step" => D3Curve::Step(0.5),
            "step-before" => D3Curve::Step(0.0),
            "step-after" => D3Curve::Step(1.0),
            "basis" => D3Curve::Basis,
            "basis-open" => D3Curve::BasisOpen,
            "basis-closed" => D3Curve::BasisClosed,
            "bundle" => D3Curve::Bundle(0.85),
            "cardinal" => D3Curve::Cardinal(0.0),
            "cardinal-open" => D3Curve::CardinalOpen(0.3),
            "cardinal-closed" => D3Curve::CardinalClosed(0.0),
            "catmull-rom" => D3Curve::CatmullRom(0.5),
            "monotoneX" => D3Curve::MonotoneX,
            "monotoneY" => D3Curve::MonotoneY,
            "natural" => D3Curve::Natural,
            other => panic!("unknown curve {other}"),
        }
    }

    #[test]
    fn every_curve_matches_d3_lines_and_areas() {
        // d3-shape 3 paths for 1, 2, 3 and 5 points (tests/fixtures/d3_curves.json).
        let fixtures: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/d3_curves.json")).unwrap();
        for (key, expected) in &fixtures {
            let mut parts = key.split('|');
            let (name, shape, count) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap().parse::<usize>().unwrap(),
            );
            let points = &POINTS[..count];
            let ours = if shape == "line" {
                line_path(points, curve(name))
            } else {
                let baseline: Vec<_> = points.iter().map(|&(x, _)| (x, 300.0)).collect();
                area_path(points, &baseline, curve(name))
            };
            let (our_commands, our_numbers) = tokens(&ours);
            let (commands, numbers) = tokens(expected.as_str().unwrap());
            assert_eq!(our_commands, commands, "{key}: {ours} vs {expected}");
            assert_eq!(
                our_numbers.len(),
                numbers.len(),
                "{key}: {ours} vs {expected}"
            );
            for (a, b) in our_numbers.iter().zip(&numbers) {
                assert!((a - b).abs() < 0.006, "{key}: {ours} vs {expected}");
            }
        }
    }

    #[test]
    fn single_points_and_empty_runs() {
        assert_eq!(line_path(&[], D3Curve::Linear), "");
        assert_eq!(line_path(&[(1.0, 2.0)], D3Curve::Linear), "M 1 2 Z");
        assert_eq!(line_path(&[(1.0, 2.0)], D3Curve::MonotoneX), "M 1 2 Z");
        assert_eq!(line_path(&[(1.0, 2.0)], D3Curve::Natural), "M 1 2 Z");
    }
}
