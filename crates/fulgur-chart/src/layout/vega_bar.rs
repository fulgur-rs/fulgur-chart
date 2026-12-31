//! The rectangles of Vega-Lite bars that have a look of their own ([`VegaBarLook`]).

use super::bar::{BarBounds, BarSide, rounded_rect_path};
use crate::ir::{Color, VegaBarLook, VegaBarSize};
use crate::num::fmt_num;
use crate::scene::{ClipRect, Prim};
use std::fmt::Write;

/// The thickness Vega-Lite falls back to where a share of a band has no band.
const NO_BAND: f64 = 18.0;

/// The pixels that a mark `size` takes of a band `band` pixels wide.
pub(crate) fn thickness(size: VegaBarSize, band: Option<f64>) -> f64 {
    match size {
        VegaBarSize::Pixels(pixels) => pixels,
        VegaBarSize::Band(share) => band.map_or(NO_BAND, |band| share * band),
    }
}

/// Move the bar of a bar chart along its values. A bar that does not stack keeps its base.
pub(crate) fn moved_along(bounds: BarBounds, base: BarSide, look: &VegaBarLook) -> BarBounds {
    let BarBounds { x, y, w, h } = bounds;
    let vertical = matches!(base, BarSide::Top | BarSide::Bottom);
    let by = look.offset[usize::from(vertical)];
    if by == 0.0 {
        return bounds;
    }
    let (start, end) = if vertical { (y, y + h) } else { (x, x + w) };
    let (start, end) = match base {
        _ if look.stacked => (start + by, end + by),
        BarSide::Bottom | BarSide::Right => (start + by, end),
        BarSide::Top | BarSide::Left => (start, end + by),
    };
    let (low, length) = (start.min(end), (end - start).abs());
    if vertical {
        BarBounds {
            y: low,
            h: length,
            ..bounds
        }
    } else {
        BarBounds {
            x: low,
            w: length,
            ..bounds
        }
    }
}

/// What a stack of bars covers, and on which sides of it values end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StackShape {
    pub(crate) bounds: BarBounds,
    /// Top, right, bottom, left.
    pub(crate) ends: [bool; 4],
}

impl StackShape {
    /// The shape of one bar that starts at `base`. A bar without a length has no end.
    pub(crate) fn of(bounds: BarBounds, base: BarSide) -> Self {
        let mut shape = Self::without_end(bounds);
        let length = match base {
            BarSide::Top | BarSide::Bottom => bounds.h,
            BarSide::Left | BarSide::Right => bounds.w,
        };
        if length > 0.0 {
            shape.ends[match base {
                BarSide::Bottom => 0,
                BarSide::Left => 1,
                BarSide::Top => 2,
                BarSide::Right => 3,
            }] = true;
        }
        shape
    }

    pub(crate) fn without_end(bounds: BarBounds) -> Self {
        Self {
            bounds,
            ends: [false; 4],
        }
    }

    /// Where it is without the offset along the values of a stack.
    pub(crate) fn without_offset(mut self, look: &VegaBarLook) -> Self {
        match look.upright {
            Some(true) => self.bounds.y -= look.offset[1],
            Some(false) => self.bounds.x -= look.offset[0],
            None => {}
        }
        self
    }

    /// The part of `bounds` inside it.
    fn cut(&self, bounds: BarBounds) -> BarBounds {
        let cut = |at: f64, length: f64, from: f64, whole: f64| {
            let start = at.max(from);
            (start, ((at + length).min(from + whole) - start).max(0.0))
        };
        let (x, w) = cut(bounds.x, bounds.w, self.bounds.x, self.bounds.w);
        let (y, h) = cut(bounds.y, bounds.h, self.bounds.y, self.bounds.h);
        BarBounds { x, y, w, h }
    }

    pub(crate) fn join(&mut self, other: Self) {
        let (a, b) = (self.bounds, other.bounds);
        let (left, top) = (a.x.min(b.x), a.y.min(b.y));
        let (right, bottom) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
        self.bounds = BarBounds {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        };
        for (end, other) in self.ends.iter_mut().zip(other.ends) {
            *end |= other;
        }
    }

    /// The radii of its corners: top left, top right, bottom right, bottom left.
    fn radii(&self, look: &VegaBarLook) -> [f64; 4] {
        let mut radii = look.radii;
        if let Some(radius) = look.end_radius {
            for (side, ended) in self.ends.into_iter().enumerate() {
                if ended {
                    radii[side] = radius;
                    radii[(side + 1) % 4] = radius;
                }
            }
        }
        let largest = self.bounds.w.min(self.bounds.h).max(0.0) / 2.0;
        radii.map(|radius| radius.clamp(0.0, largest))
    }
}

/// One bar, or the part of a rounded `stack` that it covers. `bounds` has its offset, which
/// moves the bars of a rounded stack behind its outline, as in Vega-Lite.
pub(crate) fn primitive(
    bounds: BarBounds,
    stack: StackShape,
    look: &VegaBarLook,
    fill: Color,
    stroke: Color,
) -> Prim {
    let radii = stack.radii(look);
    let outline = look.stroke_width.filter(|width| *width > 0.0);
    let bounds = if radii == [0.0; 4] || same(bounds, stack.bounds) {
        bounds
    } else {
        stack.cut(bounds)
    };
    let is_whole = same(bounds, stack.bounds);
    // The outline of a bar without a height is still a line.
    let is_flat = bounds.w <= 0.0 || bounds.h <= 0.0;
    if is_flat && (outline.is_none() || bounds.w < 0.0 || bounds.h < 0.0) {
        let BarBounds { x, y, w, h } = bounds;
        return Prim::Rect { x, y, w, h, fill };
    }
    if radii == [0.0; 4] && outline.is_none() {
        let BarBounds { x, y, w, h } = bounds;
        return Prim::Rect { x, y, w, h, fill };
    }
    let whole = look.rounds_stacks().then_some(stack.bounds);
    let d = if radii == [0.0; 4] {
        rect_path(bounds)
    } else if is_whole {
        rounded_rect_path(bounds, radii, false)
    } else if (bounds.w - stack.bounds.w).abs() < 1e-6 {
        slice(bounds, stack.bounds, radii, false)
    } else {
        slice(bounds, stack.bounds, radii, true)
    };
    let bar = Prim::Path {
        d,
        fill: Some(fill),
        stroke: outline.map(|_| stroke),
        stroke_width: outline.unwrap_or(0.0),
    };
    match whole {
        Some(BarBounds { x, y, w, h }) if outline.is_some() => Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: Some(Box::new(ClipRect { x, y, w, h })),
            children: vec![bar],
        },
        _ => bar,
    }
}

/// The outline of a rounded stack, over its bars.
pub(crate) fn outline(stack: &StackShape, look: &VegaBarLook) -> Option<Prim> {
    let width = look.stroke_width.filter(|width| *width > 0.0)?;
    let color = look.outline.filter(|_| look.rounds_stacks())?;
    Some(Prim::Path {
        d: rounded_rect_path(stack.bounds, stack.radii(look), false),
        fill: None,
        stroke: Some(color),
        stroke_width: width,
    })
}

fn same(a: BarBounds, b: BarBounds) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(a, b)| (a - b).abs() < 1e-6)
}

fn rect_path(BarBounds { x, y, w, h }: BarBounds) -> String {
    let (left, right) = (fmt_num(x), fmt_num(x + w));
    let (top, bottom) = (fmt_num(y), fmt_num(y + h));
    format!("M {left} {top} L {right} {top} L {right} {bottom} L {left} {bottom} Z")
}

/// The part of the rounded rectangle `stack` between the top and the bottom of `bar`, or
/// between its left and its right when `sideways`: the same with x and y exchanged.
fn slice(bar: BarBounds, stack: BarBounds, radii: [f64; 4], sideways: bool) -> String {
    let flip = |bounds: BarBounds| BarBounds {
        x: bounds.y,
        y: bounds.x,
        w: bounds.h,
        h: bounds.w,
    };
    let [tl, tr, br, bl] = radii;
    let (bar, stack, [tl, tr, br, bl]) = if sideways {
        (flip(bar), flip(stack), [tl, bl, br, tr])
    } else {
        (bar, stack, radii)
    };
    let (top, bottom) = (stack.y, stack.y + stack.h);
    let (from, to) = (bar.y.max(top), (bar.y + bar.h).min(bottom));
    // How far a side is moved in at the height `y`.
    let inset = |y: f64, upper: f64, lower: f64| {
        let into = |radius: f64, depth: f64| {
            if depth < radius {
                let rest = radius - depth.max(0.0);
                radius - (radius * radius - rest * rest).max(0.0).sqrt()
            } else {
                0.0
            }
        };
        into(upper, y - top).max(into(lower, bottom - y))
    };
    let left = |y: f64| stack.x + inset(y, tl, bl);
    let right = |y: f64| stack.x + stack.w - inset(y, tr, br);
    let point = |x: f64, y: f64| {
        let (x, y) = if sideways { (y, x) } else { (x, y) };
        format!("{} {}", fmt_num(x), fmt_num(y))
    };
    let sweep = u8::from(!sideways);
    let mut d = format!(
        "M {} L {}",
        point(left(from), from),
        point(right(from), from)
    );
    let arc = |d: &mut String, radius: f64, end: String| {
        let radius = fmt_num(radius);
        write!(d, " A {radius} {radius} 0 0 {sweep} {end}").unwrap();
    };
    // Down the right side.
    if from < top + tr {
        let end = to.min(top + tr);
        arc(&mut d, tr, point(right(end), end));
    }
    let straight = to.min(bottom - br);
    if straight > from.max(top + tr) {
        write!(d, " L {}", point(right(straight), straight)).unwrap();
    }
    if to > bottom - br {
        arc(&mut d, br, point(right(to), to));
    }
    write!(d, " L {}", point(left(to), to)).unwrap();
    // Up the left side.
    if to > bottom - bl {
        let end = from.max(bottom - bl);
        arc(&mut d, bl, point(left(end), end));
    }
    let straight = from.max(top + tl);
    if straight < to.min(bottom - bl) {
        write!(d, " L {}", point(left(straight), straight)).unwrap();
    }
    if from < top + tl {
        arc(&mut d, tl, point(left(from), from));
    }
    d.push_str(" Z");
    d
}
