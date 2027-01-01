//! chartjs-plugin-datalabels (v2) label placement and drawing.
//!
//! Layouts collect a [`LabelTarget`] for each drawn element and call [`draw`] once, after the
//! datasets, as the plugin draws its labels in `afterDatasetsDraw`. Placement follows the
//! plugin's positioners (`arc`, `bar`, `point`, with a radial scale's centre as origin), `compute`
//! (anchor and clamp), `aligned` and `coordinates` (offset and rotation), and its frame and
//! text geometry.

use crate::ir::{
    ChartSpec, Color, DataLabelAlign, DataLabelAnchor, DataLabelStyle, DataLabelTextAlign,
    TextBaseline,
};
use crate::num::fmt_num;
use crate::scene::{Anchor, ClipRect, Prim, StyledText, TextShadow, TextStroke};
use crate::text::TextMeasurer;

/// The element a label belongs to, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LabelGeometry {
    /// A bar from its base to its value end. `horizontal` bars grow along x.
    Bar {
        left: f64,
        top: f64,
        right: f64,
        bottom: f64,
        horizontal: bool,
    },
    /// A point marker of `radius` at (`x`, `y`).
    Point { x: f64, y: f64, radius: f64 },
    /// An arc element centred on (`x`, `y`) from `start` to `end` (radians, clockwise from
    /// 3 o'clock) between `inner` and `outer` radii.
    Arc {
        x: f64,
        y: f64,
        start: f64,
        end: f64,
        inner: f64,
        outer: f64,
    },
    /// A point marker of `radius` at (`x`, `y`) on a radial scale centred on
    /// (`center_x`, `center_y`): "outward" points away from the centre.
    RadialPoint {
        x: f64,
        y: f64,
        radius: f64,
        center_x: f64,
        center_y: f64,
    },
}

/// One label to draw: the series, the value index and its element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LabelTarget {
    pub series: usize,
    pub index: usize,
    pub geometry: LabelGeometry,
}

/// The chart area, which `clamp` and `clip` use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// A segment along the element with the direction labels move "outward" (`end`).
struct Range {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    vx: f64,
    vy: f64,
}

/// A label position on the value axis for a pixel the scale maps a value to without clipping
/// it to the axis. The plugin places labels of out-of-range points where the points would be;
/// far away positions are pulled in to stay finite, which keeps them off the canvas.
pub(crate) fn unclipped_pixel(pixel: f64, canvas: f64) -> Option<f64> {
    (!pixel.is_nan()).then(|| pixel.clamp(-4.0 * canvas, 5.0 * canvas))
}

impl LabelGeometry {
    /// The plugin's positioners. Bars and points have no scale centre, so the direction is
    /// fixed by the orientation (`orient` with a null origin coordinate): up for vertical
    /// bars and points, right for horizontal bars, whatever the sign of the value.
    fn range(self) -> Range {
        match self {
            LabelGeometry::Bar {
                left,
                top,
                right,
                bottom,
                horizontal: false,
            } => {
                let x = (left + right) / 2.0;
                Range {
                    x0: x,
                    y0: bottom,
                    x1: x,
                    y1: top,
                    vx: 0.0,
                    vy: -1.0,
                }
            }
            LabelGeometry::Bar {
                left,
                top,
                right,
                bottom,
                horizontal: true,
            } => {
                let y = (top + bottom) / 2.0;
                Range {
                    x0: left,
                    y0: y,
                    x1: right,
                    y1: y,
                    vx: 1.0,
                    vy: 0.0,
                }
            }
            LabelGeometry::Point { x, y, radius } => Range {
                x0: x,
                y0: y + radius,
                x1: x,
                y1: y - radius,
                vx: 0.0,
                vy: -1.0,
            },
            // The `arc` positioner: along the arc's mid angle from its inner to its outer
            // radius, pointing outward.
            LabelGeometry::Arc {
                x,
                y,
                start,
                end,
                inner,
                outer,
            } => {
                let angle = (start + end) / 2.0;
                let (vy, vx) = angle.sin_cos();
                Range {
                    x0: x + vx * inner,
                    y0: y + vy * inner,
                    x1: x + vx * outer,
                    y1: y + vy * outer,
                    vx,
                    vy,
                }
            }
            // `orient` from the scale's `xCenter` / `yCenter`; a point on the centre
            // points up.
            LabelGeometry::RadialPoint {
                x,
                y,
                radius,
                center_x,
                center_y,
            } => {
                let (dx, dy) = (x - center_x, y - center_y);
                let length = (dx * dx + dy * dy).sqrt();
                let (vx, vy) = if length > 0.0 {
                    (dx / length, dy / length)
                } else {
                    (0.0, -1.0)
                };
                Range {
                    x0: x - vx * radius,
                    y0: y - vy * radius,
                    x1: x + vx * radius,
                    y1: y + vy * radius,
                    vx,
                    vy,
                }
            }
        }
    }
}

const R_LEFT: u8 = 1;
const R_RIGHT: u8 = 2;
const R_BOTTOM: u8 = 4;
const R_TOP: u8 = 8;

fn region(x: f64, y: f64, area: &Area) -> u8 {
    let mut code = 0;
    if x < area.left {
        code |= R_LEFT;
    } else if x > area.right {
        code |= R_RIGHT;
    }
    if y < area.top {
        code |= R_TOP;
    } else if y > area.bottom {
        code |= R_BOTTOM;
    }
    code
}

/// The plugin's Cohen-Sutherland `clipped`: a segment that crosses the area keeps only its
/// inside part; one wholly outside on one side is left as it is.
fn clipped(range: &Range, area: &Area) -> (f64, f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (range.x0, range.y0, range.x1, range.y1);
    let mut r0 = region(x0, y0, area);
    let mut r1 = region(x1, y1, area);
    // Each pass moves one end onto an area edge, so a few passes always settle.
    for _ in 0..8 {
        if (r0 | r1) == 0 || (r0 & r1) != 0 {
            break;
        }
        let r = if r0 != 0 { r0 } else { r1 };
        let (x, y) = if r & R_TOP != 0 {
            (x0 + (x1 - x0) * (area.top - y0) / (y1 - y0), area.top)
        } else if r & R_BOTTOM != 0 {
            (x0 + (x1 - x0) * (area.bottom - y0) / (y1 - y0), area.bottom)
        } else if r & R_RIGHT != 0 {
            (area.right, y0 + (y1 - y0) * (area.right - x0) / (x1 - x0))
        } else {
            (area.left, y0 + (y1 - y0) * (area.left - x0) / (x1 - x0))
        };
        if r == r0 {
            (x0, y0) = (x, y);
            r0 = region(x0, y0, area);
        } else {
            (x1, y1) = (x, y);
            r1 = region(x1, y1, area);
        }
    }
    (x0, y0, x1, y1)
}

/// The label's centre: the anchor on the element, moved along the align direction by half
/// the frame (as rotated) plus `offset`.
fn center(
    geometry: LabelGeometry,
    style: &DataLabelStyle,
    area: &Area,
    frame_w: f64,
    frame_h: f64,
) -> (f64, f64) {
    let range = geometry.range();
    let (x0, y0, x1, y1) = if style.clamp {
        clipped(&range, area)
    } else {
        (range.x0, range.y0, range.x1, range.y1)
    };
    let (x, y) = match style.anchor {
        DataLabelAnchor::Start => (x0, y0),
        DataLabelAnchor::End => (x1, y1),
        DataLabelAnchor::Center => ((x0 + x1) / 2.0, (y0 + y1) / 2.0),
    };
    let (vx, vy) = match style.align {
        DataLabelAlign::Center => (0.0, 0.0),
        DataLabelAlign::Bottom => (0.0, 1.0),
        DataLabelAlign::Right => (1.0, 0.0),
        DataLabelAlign::Left => (-1.0, 0.0),
        DataLabelAlign::Top => (0.0, -1.0),
        DataLabelAlign::Start => (-range.vx, -range.vy),
        DataLabelAlign::End => (range.vx, range.vy),
        DataLabelAlign::Degrees(degrees) => {
            let radians = degrees.to_radians();
            (radians.cos(), radians.sin())
        }
    };
    if vx == 0.0 && vy == 0.0 {
        return (x, y);
    }
    let rotation = style.rotation.to_radians();
    let (sin, cos) = rotation.sin_cos();
    let mut dx = (frame_w / 2.0 * cos).abs() + (frame_h / 2.0 * sin).abs();
    let mut dy = (frame_w / 2.0 * sin).abs() + (frame_h / 2.0 * cos).abs();
    // Scale the direction so the label clears its bounding box, not an inscribed ellipse.
    let scale = 1.0 / vx.abs().max(vy.abs());
    dx *= vx * scale;
    dy *= vy * scale;
    (x + dx + style.offset * vx, y + dy + style.offset * vy)
}

fn faded(color: Color, opacity: f64) -> Color {
    Color {
        a: (f64::from(color.a) * opacity.clamp(0.0, 1.0)) as f32,
        ..color
    }
}

/// Rotates the local point (`x`, `y`) about the origin by `rotation` and moves it to `c`.
pub(crate) fn place(c: (f64, f64), rotation: (f64, f64), x: f64, y: f64) -> (f64, f64) {
    let (sin, cos) = rotation;
    (c.0 + x * cos - y * sin, c.1 + x * sin + y * cos)
}

/// The frame outline as path data: a rectangle, rounded by `radius`, centred on `c` and
/// rotated. Drawing it inset by half the border keeps the stroke inside the frame.
pub(crate) fn frame_path(
    c: (f64, f64),
    rotation: (f64, f64),
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
) -> String {
    let p = |px: f64, py: f64| {
        let (x, y) = place(c, rotation, px, py);
        format!("{} {}", fmt_num(x), fmt_num(y))
    };
    let r = radius.min(h / 2.0).min(w / 2.0).max(0.0);
    if r <= 0.0 {
        return format!(
            "M {} L {} L {} L {} Z",
            p(x, y),
            p(x + w, y),
            p(x + w, y + h),
            p(x, y + h)
        );
    }
    let arc = |px: f64, py: f64| format!(" A {} {} 0 0 1 {}", fmt_num(r), fmt_num(r), p(px, py));
    format!(
        "M {} L {}{} L {}{} L {}{} L {}{} Z",
        p(x + r, y),
        p(x + w - r, y),
        arc(x + w, y + r),
        p(x + w, y + h - r),
        arc(x + w - r, y + h),
        p(x + r, y + h),
        arc(x, y + h - r),
        p(x, y + r),
        arc(x + r, y),
    )
}

/// One label ready to draw: its style, text lines, frame size and centre.
struct Placed<'a> {
    style: &'a DataLabelStyle,
    lines: Vec<&'a str>,
    text_w: f64,
    text_h: f64,
    frame_w: f64,
    frame_h: f64,
    c: (f64, f64),
}

impl Placed<'_> {
    /// The frame's corners, rotated about the frame's own centre as the plugin's
    /// `HitBox._points` does (off the label's centre when the paddings differ).
    fn corners(&self) -> [(f64, f64); 4] {
        let [pad_top, _, _, pad_left] = self.style.padding;
        let border = self.style.border_width;
        let x = -self.text_w / 2.0 - pad_left - border;
        let y = -self.text_h / 2.0 - pad_top - border;
        let (w, h) = (self.frame_w, self.frame_h);
        let mid = (x + w / 2.0, y + h / 2.0);
        let rotation = self.style.rotation.to_radians().sin_cos();
        let center = (self.c.0 + mid.0, self.c.1 + mid.1);
        [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
            .map(|(px, py)| place(center, rotation, px - mid.0, py - mid.1))
    }
}

/// A label's hit box for the overlap test.
struct HitBox {
    corners: [(f64, f64); 4],
    rotation: f64,
    /// Axis-aligned bounds of the corners: left, top, right, bottom.
    bounds: [f64; 4],
    /// Whether the frame has a non-zero width and height.
    solid: bool,
    hidable: bool,
    visible: bool,
}

impl HitBox {
    fn new(label: &Placed) -> Self {
        let corners = label.corners();
        let bounds = corners.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[l, t, r, b], p| [l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1)],
        );
        Self {
            corners,
            rotation: label.style.rotation,
            bounds,
            solid: label.frame_w != 0.0 && label.frame_h != 0.0,
            hidable: label.style.display_auto,
            visible: true,
        }
    }

    /// The plugin's separating-axis test between two frames.
    fn intersects(&self, other: &HitBox) -> bool {
        // Frames whose bounds are apart never meet: the shortcut skips the full test. A
        // zero-size frame has a NaN axis, which the full test treats as separating nothing.
        let finite = |b: &[f64; 4]| b.iter().all(|v| v.is_finite());
        if self.solid
            && other.solid
            && finite(&self.bounds)
            && finite(&other.bounds)
            && (self.bounds[2] < other.bounds[0]
                || other.bounds[2] < self.bounds[0]
                || self.bounds[3] < other.bounds[1]
                || other.bounds[3] < self.bounds[1])
        {
            return false;
        }
        let (r0, r1) = (&self.corners, &other.corners);
        let axis = |p0: (f64, f64), p1: (f64, f64)| {
            let (vx, vy) = (p1.0 - p0.0, p1.1 - p0.1);
            let ln = vx.hypot(vy);
            (vx / ln, vy / ln, p0)
        };
        let axes = [
            axis(r0[0], r0[1]),
            axis(r0[0], r0[3]),
            axis(r1[0], r1[1]),
            axis(r1[0], r1[3]),
        ];
        // The other frame's axes only matter when it is rotated differently.
        let count = if self.rotation != other.rotation {
            4
        } else {
            2
        };
        let projected = |points: &[(f64, f64); 4], (vx, vy, origin): (f64, f64, (f64, f64))| {
            // `Math.min` / `Math.max` keep a NaN, unlike `f64::min` / `f64::max`.
            let js = |a: f64, b: f64, pick: fn(f64, f64) -> f64| {
                if a.is_nan() || b.is_nan() {
                    f64::NAN
                } else {
                    pick(a, b)
                }
            };
            points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                let dp = vx * (p.0 - origin.0) + vy * (p.1 - origin.1);
                (js(lo, dp, f64::min), js(hi, dp, f64::max))
            })
        };
        axes[..count].iter().all(|&axis| {
            let (min0, max0) = projected(r0, axis);
            let (min1, max1) = projected(r1, axis);
            // A degenerate axis (NaN, from a zero-size frame) separates nothing, as in
            // the plugin.
            !(max0 < min1 || max1 < min0)
        })
    }
}

/// Most label pairs the overlap test compares; past it the remaining labels stay visible,
/// so hostile input with very many labels cannot make the quadratic pass hang.
const MAX_COLLIDE_PAIRS: u64 = 1 << 25;

/// Hides overlapping `display: 'auto'` labels as the plugin's `collide` does: walking from
/// the last label (drawn on top, highest priority) down, a label hides the visible ones
/// before it that it overlaps when they are hidable, or else itself when it is.
/// Returns each label's visibility.
fn collide(placed: &[Placed]) -> Vec<bool> {
    let mut boxes: Vec<HitBox> = placed.iter().map(HitBox::new).collect();
    let mut pairs = 0u64;
    'outer: for i in (0..boxes.len()).rev() {
        for j in (0..i).rev() {
            if !boxes[i].visible {
                break;
            }
            pairs += 1;
            if pairs > MAX_COLLIDE_PAIRS {
                break 'outer;
            }
            // Two fixed labels change nothing.
            if !(boxes[i].hidable || boxes[j].hidable) || !boxes[j].visible {
                continue;
            }
            if boxes[i].intersects(&boxes[j]) {
                if boxes[j].hidable {
                    boxes[j].visible = false;
                } else {
                    boxes[i].visible = false;
                }
            }
        }
    }
    boxes.into_iter().map(|hit| hit.visible).collect()
}

/// Draws the labels of `targets`, in the plugin's order: the last value index first and,
/// for one index, the last dataset first, so the first labels end up on top. A value's
/// named labels are drawn in key order. `display: 'auto'` labels that overlap a label
/// above them are left out.
pub(crate) fn draw(
    spec: &ChartSpec,
    targets: &[LabelTarget],
    area: Area,
    m: &TextMeasurer,
) -> Vec<Prim> {
    // The plugin orders by the dataset's input index, not by the (order-sorted) series.
    let dataset = |target: &LabelTarget| {
        spec.series
            .get(target.series)
            .and_then(|series| series.data_label.as_deref())
            .map_or(target.series, |style| style.dataset_index)
    };
    // The plugin orders by each element's index in its own dataset.
    let data_index = |target: &LabelTarget| {
        spec.series
            .get(target.series)
            .and_then(|series| series.data_label.as_deref())
            .and_then(|style| style.draw_order.get(target.index).copied())
            .unwrap_or(target.index)
    };
    let mut order: Vec<&LabelTarget> = targets.iter().collect();
    order.sort_by(|a, b| {
        data_index(b)
            .cmp(&data_index(a))
            .then(dataset(b).cmp(&dataset(a)))
            .then(b.series.cmp(&a.series))
    });
    let mut placed = Vec::new();
    for target in order {
        let Some(series) = spec.series.get(target.series) else {
            continue;
        };
        let Some(main) = series.data_label.as_deref() else {
            continue;
        };
        let Some(Some(text)) = main.texts.get(target.index) else {
            continue;
        };
        for style in std::iter::once(main).chain(main.extra.iter()) {
            // An invisible label (opacity 0) takes no part in the overlap test either.
            if style.opacity <= 0.0 {
                continue;
            }
            let lines: Vec<&str> = text.split('\n').collect();
            let size = style.font_size;
            let text_w = lines
                .iter()
                .map(|line| f64::from(m.width(line, size as f32)))
                .fold(0.0, f64::max);
            let text_h = style.line_height * lines.len() as f64;
            let [pad_top, pad_right, pad_bottom, pad_left] = style.padding;
            let border = style.border_width;
            let frame_w = text_w + pad_left + pad_right + 2.0 * border;
            let frame_h = text_h + pad_top + pad_bottom + 2.0 * border;
            let c = center(target.geometry, style, &area, frame_w, frame_h);
            if !(c.0.is_finite() && c.1.is_finite()) {
                continue;
            }
            placed.push(Placed {
                style,
                lines,
                text_w,
                text_h,
                frame_w,
                frame_h,
                c,
            });
        }
    }
    let visible = if placed.iter().any(|label| label.style.display_auto) {
        collide(&placed)
    } else {
        vec![true; placed.len()]
    };
    let mut items = Vec::new();
    for (label, _) in placed
        .into_iter()
        .zip(visible)
        .filter(|(_, visible)| *visible)
    {
        let Placed {
            style,
            lines,
            text_w,
            text_h,
            frame_w,
            frame_h,
            c,
            ..
        } = label;
        let size = style.font_size;
        let [pad_top, _, _, pad_left] = style.padding;
        let border = style.border_width;
        let rotation = style.rotation.to_radians().sin_cos();
        let mut label = Vec::with_capacity(lines.len() + 1);
        let fill = style
            .background_color
            .map(|color| faded(color, style.opacity));
        let stroke = style
            .border_color
            .filter(|_| border > 0.0)
            .map(|color| faded(color, style.opacity));
        if fill.is_some() || stroke.is_some() {
            let x = -text_w / 2.0 - pad_left - border;
            let y = -text_h / 2.0 - pad_top - border;
            label.push(Prim::Path {
                d: frame_path(
                    c,
                    rotation,
                    x + border / 2.0,
                    y + border / 2.0,
                    frame_w - border,
                    frame_h - border,
                    style.border_radius,
                ),
                fill,
                stroke,
                stroke_width: if stroke.is_some() { border } else { 0.0 },
            });
        }
        // The plugin strokes the text when it has an outline color and width, then fills it
        // when it has a color.
        let outline = style
            .text_stroke_color
            .filter(|_| style.text_stroke_width > 0.0)
            .map(|color| TextStroke {
                color: faded(color, style.opacity),
                width: style.text_stroke_width,
            });
        // Canvas casts the shadow from the drawn outline (or else fill), so its alpha also
        // scales the shadow's.
        let source_alpha = match &outline {
            Some(_) => style.text_stroke_color.map_or(0.0, |color| color.a),
            None => style.color.map_or(0.0, |color| color.a),
        };
        let shadow = style
            .text_shadow_color
            .filter(|_| style.text_shadow_blur > 0.0)
            .map(|color| TextShadow {
                color: faded(
                    Color {
                        a: color.a * source_alpha,
                        ..color
                    },
                    style.opacity,
                ),
                blur: style.text_shadow_blur,
            });
        if style.color.is_some() || outline.is_some() {
            let color = style.color.map_or(
                Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0.0,
                },
                |color| faded(color, style.opacity),
            );
            let (line_x, anchor) = match style.text_align {
                DataLabelTextAlign::Start => (-text_w / 2.0, Anchor::Start),
                DataLabelTextAlign::Center => (0.0, Anchor::Middle),
                DataLabelTextAlign::End => (text_w / 2.0, Anchor::End),
            };
            for (i, line) in lines.iter().enumerate() {
                let line_y = -text_h / 2.0 + style.line_height * (i as f64 + 0.5);
                let (x, y) = place(c, rotation, line_x, line_y);
                label.push(Prim::StyledText(Box::new(StyledText {
                    x,
                    y,
                    size,
                    anchor,
                    fill: color,
                    content: (*line).to_owned(),
                    rotate_deg: (style.rotation != 0.0).then_some(style.rotation),
                    baseline: TextBaseline::Middle,
                    font_family: style.font_family.clone(),
                    font_weight: style.font_weight.clone(),
                    font_style: style.font_style.clone(),
                    stroke: outline.map(Box::new),
                    shadow: shadow.map(Box::new),
                })));
            }
        }
        if style.clip {
            items.push(Prim::Group {
                translate_x: 0.0,
                translate_y: 0.0,
                clip: Some(Box::new(ClipRect {
                    x: area.left,
                    y: area.top,
                    w: (area.right - area.left).max(0.0),
                    h: (area.bottom - area.top).max(0.0),
                })),
                children: label,
            });
        } else {
            items.extend(label);
        }
    }
    items
}

/// The anchor point of the first data label line reading `content`, looking inside clip groups.
#[cfg(test)]
pub(crate) fn label_at(items: &[Prim], content: &str) -> Option<(f64, f64)> {
    items.iter().find_map(|item| match item {
        Prim::StyledText(text) if text.content == content => Some((text.x, text.y)),
        Prim::Group { children, .. } => label_at(children, content),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::label_at;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;
    use crate::ir::ChartSpec;
    use crate::scene::{Prim, Scene};
    use crate::text::TextMeasurer;

    /// Frame height of a one-line 12px label: line height 1.2 plus 4px padding on each side.
    const FRAME_H: f64 = 14.4 + 8.0;

    fn parse(json: &str) -> ChartSpec {
        chartjs::parse(json, true).unwrap()
    }

    fn scene(spec: &ChartSpec) -> Scene {
        crate::layout::build_scene(spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
    }

    /// `(x, y, w, h)` of every bar rectangle wider and taller than a legend swatch.
    fn bars(scene: &Scene) -> Vec<(f64, f64, f64, f64)> {
        scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, y, w, h, .. } if *w > 13.0 && *h > 0.0 => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect()
    }

    fn bar_chart(data: &str, options: &str) -> String {
        format!(
            r#"{{"type":"bar","data":{{"labels":["a","b"],"datasets":[{{"data":{data}}}]}},
              "options":{{"plugins":{{"legend":{{"display":false}},"datalabels":{options}}}}}}}"#
        )
    }

    #[test]
    fn end_aligned_labels_sit_above_the_top_of_vertical_bars_of_either_sign() {
        let spec = parse(&bar_chart(
            "[30,-20]",
            r#"{"anchor":"end","align":"end","textAlign":"center"}"#,
        ));
        let scene = scene(&spec);
        let bars = bars(&scene);
        assert_eq!(bars.len(), 2, "{bars:?}");
        // The plugin's bar segment runs from the bottom to the top edge whatever the sign,
        // so the negative bar's label sits above its top edge, at the zero line.
        for ((x, y, w, _), text) in bars.iter().zip(["30", "-20"]) {
            let (label_x, label_y) = label_at(&scene.items, text).expect(text);
            assert!((label_x - (x + w / 2.0)).abs() < 1e-9, "{text} x {label_x}");
            let expected = y - 4.0 - FRAME_H / 2.0;
            assert!(
                (label_y - expected).abs() < 1e-9,
                "{text} y {label_y} vs {expected}"
            );
        }
    }

    #[test]
    fn start_aligned_labels_sit_left_of_horizontal_bars() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[30]}]},
              "options":{"indexAxis":"y","plugins":{"legend":{"display":false},
                "datalabels":{"anchor":"start","align":"start","offset":6,"textAlign":"center"}}}}"#,
        );
        let scene = scene(&spec);
        let (x, y, _, h) = bars(&scene)[0];
        let width = f64::from(TextMeasurer::new(DEFAULT_FONT).unwrap().width("30", 12.0));
        let (label_x, label_y) = label_at(&scene.items, "30").unwrap();
        let expected = x - 6.0 - (width + 8.0) / 2.0;
        assert!((label_x - expected).abs() < 1e-6, "{label_x} vs {expected}");
        assert!((label_y - (y + h / 2.0)).abs() < 1e-9);
    }

    #[test]
    fn clamp_keeps_the_anchor_inside_the_chart_area() {
        let json = |clamp: bool| {
            format!(
                r#"{{"type":"line","data":{{"labels":["a","b","c"],
                  "datasets":[{{"data":[10,5,30],"pointRadius":10}}]}},
                  "options":{{"scales":{{"y":{{"min":0,"max":10}}}},"plugins":{{
                    "legend":{{"display":false}},
                    "datalabels":{{"anchor":"end","align":"center","clamp":{clamp}}}}}}}}}"#
            )
        };
        let clamped = scene(&parse(&json(true)));
        let free = scene(&parse(&json(false)));
        // The marker crosses the bounded top edge, so its dataset is drawn in a clip group.
        let mut marker_y = None;
        crate::scene::visit_prims(&free.items, 0.0, 0.0, &mut |item, _, _| {
            if let Prim::Circle { cy, r, .. } = item
                && *r == 10.0
                && marker_y.is_none()
            {
                marker_y = Some(*cy);
            }
        });
        let marker_y = marker_y.expect("marker at the y max");
        // The marker straddles the area's top edge: unclamped, the `end` anchor is the
        // marker's top; clamped, it is cut back to the area edge, where the point sits.
        let (_, free_y) = label_at(&free.items, "10").unwrap();
        let (_, clamped_y) = label_at(&clamped.items, "10").unwrap();
        assert!((free_y - (marker_y - 10.0)).abs() < 1e-9, "free {free_y}");
        assert!((clamped_y - marker_y).abs() < 1e-9, "clamped {clamped_y}");
        // A point wholly outside the area is left alone, as the plugin's Cohen-Sutherland
        // clipping keeps segments that lie on one side of the area.
        assert_eq!(
            label_at(&free.items, "30").unwrap(),
            label_at(&clamped.items, "30").unwrap()
        );
    }

    #[test]
    fn clip_wraps_labels_in_a_chart_area_clip() {
        let spec = parse(&bar_chart("[3,4]", r#"{"clip":true}"#));
        let scene = scene(&spec);
        let clipped = scene
            .items
            .iter()
            .filter(|item| {
                matches!(item, Prim::Group { clip: Some(_), children, .. }
                    if children.iter().any(|child| matches!(child, Prim::StyledText(_))))
            })
            .count();
        assert_eq!(clipped, 2);
    }

    #[test]
    fn frames_are_drawn_under_their_text_and_rotation_is_kept() {
        let spec = parse(&bar_chart(
            "[3,4]",
            r##"{"backgroundColor":"#123456","borderColor":"#ff0000","borderWidth":2,
                "borderRadius":4,"rotation":-30,"color":"#ffffff"}"##,
        ));
        let scene = scene(&spec);
        let text_index = scene
            .items
            .iter()
            .position(|item| matches!(item, Prim::StyledText(text) if text.content == "3"))
            .unwrap();
        let Prim::StyledText(text) = &scene.items[text_index] else {
            unreachable!()
        };
        assert_eq!(text.rotate_deg, Some(-30.0));
        assert!(matches!(
            &scene.items[text_index - 1],
            Prim::Path { fill: Some(_), stroke: Some(_), stroke_width, .. } if *stroke_width == 2.0
        ));
    }

    #[test]
    fn dataset_options_override_and_disable_the_chart_options() {
        let spec = parse(
            r##"{"type":"bar","data":{"labels":["a"],"datasets":[
                {"data":[1],"datalabels":{"color":"#ff0000","font":{"size":20}}},
                {"data":[2],"datalabels":false},
                {"data":[3]}]},
              "options":{"plugins":{"datalabels":{"color":"#0000ff","font":{"weight":"bold"}}}}}"##,
        );
        let first = spec.series[0].data_label.as_deref().unwrap();
        assert_eq!(first.font_size, 20.0);
        assert_eq!(first.font_weight.as_deref(), Some("bold"));
        assert_eq!(first.color.map(|c| (c.r, c.b)), Some((255, 0)));
        assert!(spec.series[1].data_label.is_none());
        let third = spec.series[2].data_label.as_deref().unwrap();
        assert_eq!(third.color.map(|c| (c.r, c.b)), Some((0, 255)));
    }

    #[test]
    fn labels_follow_the_default_formatter_and_skip_null_values() {
        let spec = parse(
            r#"{"type":"line","data":{"labels":["a","b","c","d"],
              "datasets":[{"data":[1e21,1e-7,null,1.5]}]},
              "options":{"plugins":{"datalabels":{}}}}"#,
        );
        let texts = &spec.series[0].data_label.as_deref().unwrap().texts;
        assert_eq!(
            texts,
            &[
                Some("1e+21".to_owned()),
                Some("1e-7".to_owned()),
                None,
                Some("1.5".to_owned())
            ]
        );
    }

    #[test]
    fn labels_are_windowed_with_category_bounds() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3]}]},
              "options":{"scales":{"x":{"min":"b"}},"plugins":{"datalabels":{}}}}"#,
        );
        let texts = &spec.series[0].data_label.as_deref().unwrap().texts;
        assert_eq!(texts, &[Some("2".to_owned()), Some("3".to_owned())]);
    }

    #[test]
    fn strict_mode_checks_datalabels_options() {
        let ok = bar_chart(
            "[1,2]",
            r##"{"display":true,"anchor":"end","align":45,"offset":2,"clamp":true,"clip":false,
                "rotation":10,"color":"#333","font":{"size":10,"family":"serif","weight":700,
                "style":"italic","lineHeight":1.5},"backgroundColor":null,"borderColor":"red",
                "borderWidth":1,"borderRadius":2,"padding":{"top":1,"left":2},"opacity":0.5,
                "textAlign":"right"}"##,
        );
        assert!(chartjs::parse(&ok, true).is_ok());
        for bad in [
            r#"{"anchor":"middle"}"#,
            r#"{"formatter":"x"}"#,
            r#"{"opacity":2}"#,
            r#"{"padding":{"inner":1}}"#,
            r#"{"font":{"size":-1}}"#,
            r#"{"color":"not a color"}"#,
        ] {
            let json = bar_chart("[1,2]", bad);
            assert!(chartjs::parse(&json, true).is_err(), "{bad}");
            assert!(chartjs::parse(&json, false).is_ok(), "{bad}");
        }
        let dataset = r#"{"type":"line","data":{"labels":["a"],"datasets":[
            {"data":[1],"datalabels":{"align":"top"}},{"data":[2],"datalabels":false}]}}"#;
        assert!(chartjs::parse(dataset, true).is_ok());
        let bad_dataset = r#"{"type":"line","data":{"labels":["a"],"datasets":[
            {"data":[1],"datalabels":{"align":"up"}}]}}"#;
        assert!(chartjs::parse(bad_dataset, true).is_err());
    }

    #[test]
    fn null_options_are_unset_options_in_strict_mode() {
        let chart = bar_chart("[1]", "null");
        assert!(chartjs::parse(&chart, true).is_ok());
        let dataset = r#"{"type":"bar","data":{"labels":["a"],
            "datasets":[{"data":[1],"datalabels":null}]},
            "options":{"plugins":{"datalabels":{}}}}"#;
        let spec = chartjs::parse(dataset, true).unwrap();
        assert!(spec.series[0].data_label.is_some());
    }

    #[test]
    fn padding_overrides_replace_the_default_like_chart_js_to_padding() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                {"data":[1],"datalabels":{"padding":{"top":10}}},{"data":[2]}]},
              "options":{"plugins":{"datalabels":{"padding":0}}}}"#,
        );
        let padding = |i: usize| spec.series[i].data_label.as_deref().unwrap().padding;
        assert_eq!(padding(0), [10.0, 0.0, 0.0, 0.0]);
        assert_eq!(padding(1), [0.0; 4]);
        let unset = parse(&bar_chart("[1]", "{}"));
        assert_eq!(
            unset.series[0].data_label.as_deref().unwrap().padding,
            [4.0; 4]
        );
    }

    #[test]
    fn overlapping_labels_follow_input_dataset_order_not_draw_order() {
        // `order` draws the second dataset first, but the plugin still sorts labels by
        // dataset index: the first dataset's label is drawn last, on top.
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                {"label":"first","data":[5],"order":10},
                {"label":"second","data":[5],"order":0}]},
              "options":{"scales":{"x":{"stacked":true},"y":{"stacked":false}},
                "plugins":{"datalabels":{}}}}"#,
        );
        // The parser sorts series by `order`, so series 0 is the second dataset.
        assert_eq!(
            spec.series[0].data_label.as_deref().unwrap().dataset_index,
            1
        );
        let order = draw_order(&spec);
        assert_eq!(
            order,
            vec![1, 0],
            "second dataset first, first dataset on top"
        );
    }

    /// Dataset indices of the labels in the order `draw` paints them, one label per series
    /// at x = 100 × series.
    fn draw_order(spec: &ChartSpec) -> Vec<usize> {
        let targets: Vec<super::LabelTarget> = (0..spec.series.len())
            .map(|series| super::LabelTarget {
                series,
                index: 0,
                geometry: super::LabelGeometry::Point {
                    x: 100.0 * series as f64,
                    y: 10.0,
                    radius: 0.0,
                },
            })
            .collect();
        let area = super::Area {
            left: 0.0,
            top: 0.0,
            right: 1000.0,
            bottom: 100.0,
        };
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        super::draw(spec, &targets, area, &m)
            .iter()
            .filter_map(|prim| match prim {
                Prim::StyledText(text) => Some(((text.x + 50.0) / 100.0).floor() as usize),
                _ => None,
            })
            .map(|series| {
                spec.series[series]
                    .data_label
                    .as_deref()
                    .unwrap()
                    .dataset_index
            })
            .collect()
    }

    #[test]
    fn strict_mode_checks_display_only_datalabels_of_other_charts() {
        let pie = |options: &str| {
            format!(
                r#"{{"type":"pie","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},
                  "options":{{"plugins":{{"datalabels":{options}}}}}}}"#
            )
        };
        for ok in [r#"{"display":false}"#, "{}", r#"{"display":null}"#, "null"] {
            assert!(chartjs::parse(&pie(ok), true).is_ok(), "{ok}");
        }
        for bad in [r#"{"display":"false"}"#, "5"] {
            assert!(chartjs::parse(&pie(bad), true).is_err(), "{bad}");
        }
        let nulls = bar_chart(
            "[1]",
            r#"{"display":null,"anchor":null,"offset":null,"padding":{"top":null},
                "font":{"size":null},"clamp":null}"#,
        );
        assert!(chartjs::parse(&nulls, true).is_ok());
    }

    #[test]
    fn guard_limits_the_text_primitives_labels_expand_to() {
        let mut spec = parse(&bar_chart("[1,2]", "{}"));
        let style = spec.series[0].data_label.as_mut().unwrap();
        style.texts = vec![Some("\n".repeat(9)), Some("x".to_owned())];
        let limits = crate::guard::InputLimits {
            max_categorical_primitives: 10,
            ..crate::guard::InputLimits::default()
        };
        let error = crate::guard::validate_spec(&spec, &limits).unwrap_err();
        assert!(error.contains("data label lines 11"), "{error}");
        spec.series[0].data_label.as_mut().unwrap().texts[0] = Some("\n".repeat(8));
        assert!(crate::guard::validate_spec(&spec, &limits).is_ok());
    }

    #[test]
    fn guard_limits_data_label_font_strings() {
        let family = "a".repeat(crate::guard::InputLimits::default().max_label_bytes + 1);
        let json = bar_chart("[1]", &format!(r#"{{"font":{{"family":"{family}"}}}}"#));
        let spec = chartjs::parse(&json, false).unwrap();
        let error =
            crate::guard::validate_spec(&spec, &crate::guard::InputLimits::default()).unwrap_err();
        assert!(error.contains("datalabels.font.family"), "{error}");
    }

    /// The centres and radii of the point markers of a scene, in drawing order.
    fn circles(items: &[Prim]) -> Vec<(f64, f64, f64)> {
        items
            .iter()
            .flat_map(|item| match item {
                Prim::Circle { cx, cy, r, .. } => vec![(*cx, *cy, *r)],
                Prim::Group { children, .. } => circles(children),
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn scatter_points_take_their_labels_at_the_marker() {
        // The `point` positioner: anchor and align `center` put the label on the point.
        // The default formatter writes an object datum as `key: value` pairs, or its
        // `label`; a dataset's `datalabels: false` hides its labels.
        let spec = parse(
            r#"{"type":"scatter","data":{"datasets":[
                {"label":"a","data":[{"x":1,"y":2},{"x":3,"y":5,"label":"P"}]},
                {"label":"b","data":[{"x":2,"y":4}],"datalabels":false}]},
              "options":{"plugins":{"legend":{"display":false},
                "datalabels":{"textAlign":"center"}}}}"#,
        );
        let scene = scene(&spec);
        let points = circles(&scene.items);
        assert_eq!(points.len(), 3, "{points:?}");
        let (x, y) = label_at(&scene.items, "x: 1, y: 2").expect("first point labelled");
        assert!((x - points[0].0).abs() < 1e-9 && (y - points[0].1).abs() < 1e-9);
        let (x, y) = label_at(&scene.items, "P").expect("label key");
        assert!((x - points[1].0).abs() < 1e-9 && (y - points[1].1).abs() < 1e-9);
        assert!(label_at(&scene.items, "x: 2, y: 4").is_none());
    }

    #[test]
    fn bubble_labels_leave_the_bubble_by_its_radius() {
        // Anchor `end` is the top of the bubble (`radius` up from its centre), and align
        // `end` moves the label on up by half its frame plus `offset` (4).
        let spec = parse(
            r#"{"type":"bubble","data":{"datasets":[
                {"label":"a","data":[{"x":1,"y":2,"r":10},{"x":3,"y":5,"r":20}]}]},
              "options":{"plugins":{"legend":{"display":false},
                "datalabels":{"anchor":"end","align":"end"}}}}"#,
        );
        let scene = scene(&spec);
        let points = circles(&scene.items);
        assert_eq!(points.len(), 2, "{points:?}");
        for (text, (_, cy, r)) in ["10", "20"].into_iter().zip(points) {
            let (_, y) = label_at(&scene.items, text).expect("bubble labelled by its r");
            assert!(
                (y - (cy - r - FRAME_H / 2.0 - 4.0)).abs() < 1e-9,
                "{text}: {y} {cy} {r}"
            );
        }
    }

    #[test]
    fn strict_mode_reads_the_datalabels_options_of_point_charts() {
        let chart = |labels: &str| {
            format!(
                r#"{{"type":"scatter","data":{{"datasets":[{{"label":"a","data":[{{"x":1,"y":2}}],
                    "datalabels":{labels}}}]}},"options":{{"plugins":{{"datalabels":{labels}}}}}}}"#
            )
        };
        assert!(chartjs::parse(&chart(r#"{"anchor":"end","offset":2}"#), true).is_ok());
        assert!(chartjs::parse(&chart(r#"{"anchor":"top"}"#), true).is_err());
    }

    #[test]
    fn radar_labels_point_away_from_the_scale_centre() {
        // `getScaleOrigin` is the radial scale's centre, so `end` leaves the top vertex
        // upwards and the right-hand vertex rightwards (by half the frame plus `offset`).
        let spec = parse(
            r#"{"type":"radar","data":{"labels":["A","B","C","D"],
                "datasets":[{"label":"a","data":[4,3,2,1]}]},
              "options":{"scales":{"r":{"ticks":{"display":false}}},
                "plugins":{"legend":{"display":false},
                "datalabels":{"anchor":"end","align":"end","textAlign":"center"}}}}"#,
        );
        let scene = scene(&spec);
        let points = circles(&scene.items);
        assert_eq!(points.len(), 4, "{points:?}");
        let (x, y) = label_at(&scene.items, "4").expect("top vertex labelled");
        let (px, py, r) = points[0];
        assert!((x - px).abs() < 1e-9, "{x} {px}");
        assert!(
            (y - (py - r - FRAME_H / 2.0 - 4.0)).abs() < 1e-9,
            "{y} {py}"
        );
        let (x, y) = label_at(&scene.items, "3").expect("right vertex labelled");
        let (px, py, r) = points[1];
        // Half the frame: half a digit plus 4px padding.
        let half_frame = x - px - r - 4.0;
        assert!(
            half_frame > 6.0 && half_frame < 10.0,
            "half frame {half_frame}"
        );
        assert!((y - py).abs() < 1e-9, "{y} {py}");
    }

    #[test]
    fn a_scatter_point_past_the_axis_range_keeps_its_label() {
        // Chart.js keeps the element of a point beyond `max` (it only skips NaN pixels), so
        // the plugin labels it where the point would be, above the chart area.
        let spec = parse(
            r#"{"type":"scatter","data":{"datasets":[
                {"label":"a","data":[{"x":1,"y":2},{"x":2,"y":8}]}]},
              "options":{"scales":{"y":{"min":0,"max":4}},
                "plugins":{"legend":{"display":false},"datalabels":{}}}}"#,
        );
        let scene = scene(&spec);
        let points = circles(&scene.items);
        assert_eq!(
            points.len(),
            1,
            "only the point in range is drawn: {points:?}"
        );
        let (_, low) = label_at(&scene.items, "x: 1, y: 2").expect("in range");
        let (_, high) = label_at(&scene.items, "x: 2, y: 8").expect("past max, still labelled");
        // y 2 is half way up 0..4, so y 8 sits one and a half plot heights above it.
        assert!((low - points[0].1).abs() < 1e-9);
        let plot_height = 2.0 * (low - high) / 3.0;
        assert!(plot_height > 100.0, "{low} {high}");
    }

    #[test]
    fn arc_labels_sit_on_the_mid_angle_whatever_the_slice_offset() {
        // The `arc` positioner: half way between the inner and outer radius along the
        // slice's mid angle. Slice 3 spans 12 to 9 o'clock (mid 45° below the right) and
        // slice 1 the last quarter (mid 225°), so their labels mirror through the centre.
        // `offset` moves only the drawn arc, not the element the plugin reads.
        let chart = |offset: &str| {
            parse(&format!(
                r#"{{"type":"doughnut","data":{{"labels":["a","b"],
                    "datasets":[{{"data":[3,1],"offset":{offset}}}]}},
                  "options":{{"plugins":{{"legend":{{"display":false}},
                    "datalabels":{{"textAlign":"center"}}}}}}}}"#
            ))
        };
        // An offset arc is drawn moved out, but its element keeps the chart's centre (the
        // largest offset only shrinks the radius), so the labels still mirror.
        for offset in ["0", "[30,0]"] {
            let scene = scene(&chart(offset));
            let (x3, y3) = label_at(&scene.items, "3").expect("slice 3 labelled");
            let (x1, y1) = label_at(&scene.items, "1").expect("slice 1 labelled");
            let (dx, dy) = (x3 - x1, y3 - y1);
            assert!(dx > 0.0 && (dx - dy).abs() < 1e-6, "{offset}: {dx} {dy}");
        }
    }

    #[test]
    fn polar_area_labels_run_from_the_centre_to_the_value() {
        // A polarArea arc runs from the centre (inner radius 0) to the value's radius, so
        // `anchor: start` puts every label on the centre.
        let spec = parse(
            r#"{"type":"polarArea","data":{"labels":["a","b","c"],
                "datasets":[{"data":[3,5,4]}]},
              "options":{"scales":{"r":{"ticks":{"display":false}}},
                "plugins":{"legend":{"display":false},
                "datalabels":{"anchor":"start","textAlign":"center"}}}}"#,
        );
        let scene = scene(&spec);
        let at = |text: &str| label_at(&scene.items, text).expect("labelled");
        let (x3, y3) = at("3");
        for text in ["5", "4"] {
            let (x, y) = at(text);
            assert!((x - x3).abs() < 1e-9 && (y - y3).abs() < 1e-9, "{text}");
        }
    }

    #[test]
    fn strict_mode_reads_the_datalabels_options_of_arc_charts() {
        for chart_type in ["pie", "doughnut", "polarArea"] {
            let chart = |labels: &str| {
                format!(
                    r#"{{"type":"{chart_type}","data":{{"labels":["a"],"datasets":[{{"data":[1],
                        "datalabels":{labels}}}]}},"options":{{"plugins":{{"datalabels":{labels}}}}}}}"#
                )
            };
            assert!(
                chartjs::parse(&chart(r#"{"anchor":"end"}"#), true).is_ok(),
                "{chart_type}"
            );
            assert!(
                chartjs::parse(&chart(r#"{"anchor":"top"}"#), true).is_err(),
                "{chart_type}"
            );
        }
    }

    /// The texts of the data labels in `items`, in draw order.
    fn label_texts(items: &[Prim]) -> Vec<String> {
        items
            .iter()
            .flat_map(|item| match item {
                Prim::StyledText(text) => vec![text.content.clone()],
                Prim::Group { children, .. } => label_texts(children),
                _ => Vec::new(),
            })
            .collect()
    }

    fn two_lines(first: &str, second: &str) -> String {
        format!(
            r#"{{"type":"line","data":{{"labels":["a","b","c","d","e","f"],"datasets":[
                {{"data":[10,20,30,40,50,60],"datalabels":{{"display":{first}}}}},
                {{"data":[11,21,29,70,51,9],"datalabels":{{"display":{second}}}}}]}},
              "options":{{"scales":{{"x":{{"display":false}},"y":{{"display":false}}}},
                "plugins":{{"legend":{{"display":false}},"datalabels":{{"font":{{"size":14}}}}}}}}}}"#
        )
    }

    #[test]
    fn auto_labels_hide_where_a_label_drawn_above_them_overlaps() {
        // Checked against chartjs-plugin-datalabels 2.2.0: the first dataset's labels are
        // drawn above the second's, so the second's overlapping labels give way.
        let both = scene(&parse(&two_lines(r#""auto""#, r#""auto""#)));
        let texts = label_texts(&both.items);
        for shown in ["10", "20", "30", "40", "50", "60", "70", "9"] {
            assert!(texts.iter().any(|t| t == shown), "{shown} shown: {texts:?}");
        }
        for hidden in ["11", "21", "29", "51"] {
            assert!(!texts.iter().any(|t| t == hidden), "{hidden} hidden");
        }
    }

    #[test]
    fn an_auto_label_gives_way_to_a_fixed_label_drawn_below_it() {
        let texts = label_texts(&scene(&parse(&two_lines(r#""auto""#, "true"))).items);
        for shown in ["40", "60", "11", "21", "29", "70", "51", "9"] {
            assert!(texts.iter().any(|t| t == shown), "{shown} shown: {texts:?}");
        }
        for hidden in ["10", "20", "30", "50"] {
            assert!(!texts.iter().any(|t| t == hidden), "{hidden} hidden");
        }
        // Without `auto` every label stays, overlapping or not.
        let fixed = label_texts(&scene(&parse(&two_lines("true", "true"))).items);
        assert_eq!(fixed.len(), 12);
    }

    #[test]
    fn named_labels_each_draw_every_value_in_key_order() {
        // `Object.keys` order puts the array-index key "1" first; `false` leaves a label
        // out. Checked against chartjs-plugin-datalabels 2.2.0.
        let spec = parse(&bar_chart(
            "[10,20]",
            r##"{"color":"#000","labels":{"top":{"anchor":"end","align":"end","color":"red"},
                "off":false,"1":{"anchor":"start","align":"end"},"mid":{}}}"##,
        ));
        let style = spec.series[0].data_label.as_deref().unwrap();
        assert_eq!(style.extra.len(), 2);
        assert_eq!(style.anchor, crate::ir::DataLabelAnchor::Start);
        assert_eq!(style.extra[0].anchor, crate::ir::DataLabelAnchor::End);
        assert_eq!(style.extra[0].color.unwrap().r, 255);
        assert_eq!(style.extra[1].anchor, crate::ir::DataLabelAnchor::Center);
        let scene = scene(&spec);
        let ys: Vec<f64> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::StyledText(text) if text.content == "20" => Some(text.y),
                _ => None,
            })
            .collect();
        let (_, top, _, h) = bars(&scene)[1];
        assert_eq!(ys.len(), 3, "one label per name");
        // "1" just above the base, "top" above the bar, "mid" in its middle, drawn in that
        // order.
        assert!(
            (ys[0] - (top + h - 4.0 - FRAME_H / 2.0)).abs() < 1.0,
            "{ys:?}"
        );
        assert!((ys[1] - (top - 4.0 - FRAME_H / 2.0)).abs() < 1.0, "{ys:?}");
        assert!((ys[2] - (top + h / 2.0)).abs() < 1.0, "{ys:?}");
    }

    #[test]
    fn named_labels_merge_chart_and_dataset_options() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],
                "datalabels":{"labels":{"a":{"offset":7},"b":false}}}]},
              "options":{"plugins":{"datalabels":{"offset":2,
                "labels":{"a":{"clamp":true},"b":{},"c":{"display":false}}}}}}"#,
        );
        let style = spec.series[0].data_label.as_deref().unwrap();
        assert!(style.extra.is_empty(), "b is switched off, c hidden");
        assert!(style.clamp && style.offset == 7.0);
        // Every named label hidden: no labels at all.
        let none = parse(&bar_chart(
            "[1]",
            r#"{"labels":{"a":{"display":false},"b":null}}"#,
        ));
        assert!(none.series[0].data_label.is_none());
        // An empty `labels` keeps the one default label.
        let empty = parse(&bar_chart("[1]", r#"{"labels":{}}"#));
        assert!(empty.series[0].data_label.is_some());
    }

    #[test]
    fn strict_mode_checks_display_auto_and_named_labels() {
        for ok in [
            r#"{"display":"auto"}"#,
            r#"{"labels":{"a":{"display":"auto","anchor":"end"},"b":false,"c":null,"d":true}}"#,
            r#"{"labels":null}"#,
            r#"{"labels":{"a":{"labels":{}}}}"#,
        ] {
            assert!(chartjs::parse(&bar_chart("[1]", ok), true).is_ok(), "{ok}");
        }
        for bad in [
            r#"{"display":"yes"}"#,
            r#"{"labels":[]}"#,
            r#"{"labels":{"a":1}}"#,
            r#"{"labels":{"a":{"anchor":"top"}}}"#,
            r#"{"labels":{"a":{"labels":{"b":{"anchor":"top"}}}}}"#,
        ] {
            let json = bar_chart("[1]", bad);
            assert!(chartjs::parse(&json, true).is_err(), "{bad}");
            assert!(chartjs::parse(&json, false).is_ok(), "{bad}");
        }
    }

    /// A label of a `side` × `side` frame (no padding) rotated by `rotation` at `c`.
    fn square(style: &crate::ir::DataLabelStyle, c: (f64, f64), side: f64) -> super::Placed<'_> {
        super::Placed {
            style,
            lines: Vec::new(),
            text_w: side,
            text_h: side,
            frame_w: side,
            frame_h: side,
            c,
        }
    }

    #[test]
    fn rotated_frames_collide_by_their_shape_not_their_bounds() {
        let mut style = crate::ir::DataLabelStyle::with_texts(Vec::new());
        style.padding = [0.0; 4];
        style.rotation = 45.0;
        // Diamonds 10px from centre to corner: their bounds overlap at both distances, the
        // shapes only at the closer one.
        let side = 10.0 * 2f64.sqrt();
        let hit = |label: &super::Placed| super::HitBox::new(label);
        let a = hit(&square(&style, (0.0, 0.0), side));
        assert!(!a.intersects(&hit(&square(&style, (11.0, 11.0), side))));
        assert!(a.intersects(&hit(&square(&style, (7.0, 7.0), side))));
        // One unrotated square against a diamond tests the other's axes too.
        let mut flat = style.clone();
        flat.rotation = 0.0;
        let b = hit(&square(&flat, (16.0, 0.0), 10.0));
        assert!(!a.intersects(&b) && !b.intersects(&a));
        let c = hit(&square(&flat, (14.0, 0.0), 10.0));
        assert!(a.intersects(&c) && c.intersects(&a));
    }

    #[test]
    fn guard_counts_named_labels() {
        let spec = parse(&bar_chart("[1,2]", r#"{"labels":{"a":{},"b":{},"c":{}}}"#));
        let limits = crate::guard::InputLimits {
            max_categorical_primitives: 5,
            ..crate::guard::InputLimits::default()
        };
        let err = crate::guard::validate_spec(&spec, &limits).unwrap_err();
        assert!(err.contains("data label lines 6"), "{err}");
    }

    #[test]
    fn a_later_named_label_hides_an_earlier_auto_label_it_overlaps() {
        // A value's named labels are drawn in key order, so the later one wins.
        let spec = parse(&bar_chart(
            "[10]",
            r##"{"display":"auto","labels":{"a":{"color":"red"},"b":{"color":"blue"},
                "c":{"anchor":"end","align":"end","color":"green"}}}"##,
        ));
        let scene = scene(&spec);
        let colors: Vec<u8> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::StyledText(text) if text.content == "10" => Some(text.fill.b),
                _ => None,
            })
            .collect();
        let blue = |c: &u8| *c == 255;
        assert_eq!(colors.len(), 2, "{colors:?}");
        assert!(colors.iter().any(blue), "b on top of a: {colors:?}");
    }

    #[test]
    fn many_named_labels_over_large_options_copy_only_what_labels_read() {
        let junk = "x".repeat(200_000);
        let keys: Vec<String> = (0..2_000)
            .map(|i| format!(r#""k{i}":{{"offset":{i}}}"#))
            .collect();
        let json = bar_chart(
            "[1]",
            &format!(
                r#"{{"junk":"{junk}","font":{{"junk":"{junk}"}},"labels":{{{}}}}}"#,
                keys.join(",")
            ),
        );
        let spec = chartjs::parse(&json, false).unwrap();
        let style = spec.series[0].data_label.as_deref().unwrap();
        assert_eq!(style.extra.len(), 1_999);
        assert_eq!(style.extra[1_998].offset, 1_999.0);
    }

    #[test]
    fn text_strokes_outline_labels_in_the_text_color_by_default() {
        let spec = parse(&bar_chart(
            "[10]",
            r##"{"color":"#123456","textStrokeWidth":3,"labels":{
                "a":{},"b":{"textStrokeColor":"red"},"c":{"color":null,"textStrokeColor":"blue"},
                "d":{"color":null},"e":{"textStrokeColor":null}}}"##,
        ));
        let scene = scene(&spec);
        let texts: Vec<&crate::scene::StyledText> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::StyledText(text) if text.content == "10" => Some(text.as_ref()),
                _ => None,
            })
            .collect();
        // "d" has neither a fill nor an outline color: the plugin draws no text.
        assert_eq!(texts.len(), 4);
        let stroke = |i: usize| texts[i].stroke.as_deref().map(|s| (s.color, s.width));
        let fill = |i: usize| texts[i].fill;
        let (a, _) = stroke(0).unwrap();
        assert_eq!((a.r, a.g, a.b), (0x12, 0x34, 0x56));
        assert_eq!(stroke(1).unwrap().0.r, 255);
        assert_eq!(stroke(1).unwrap().1, 3.0);
        assert_eq!(
            (stroke(2).unwrap().0.b, fill(2).a),
            (255, 0.0),
            "outline only"
        );
        assert!(
            stroke(3).is_none() && fill(3).a == 1.0,
            "null outline color"
        );
        // The SVG writer needs the default font.
        #[cfg(feature = "default-font")]
        {
            let svg = crate::render::render_chart(&spec);
            assert!(
                svg.contains(r##"stroke="#ff0000" stroke-width="3" stroke-linejoin="round" paint-order="stroke""##),
                "{svg}"
            );
        }
    }

    #[test]
    fn strict_mode_checks_text_stroke_options() {
        let ok = bar_chart("[1]", r##"{"textStrokeColor":"#fff","textStrokeWidth":2}"##);
        assert!(chartjs::parse(&ok, true).is_ok());
        for bad in [r#"{"textStrokeColor":"nope"}"#, r#"{"textStrokeWidth":-1}"#] {
            let json = bar_chart("[1]", bad);
            assert!(chartjs::parse(&json, true).is_err(), "{bad}");
            assert!(chartjs::parse(&json, false).is_ok(), "{bad}");
        }
    }

    #[test]
    fn text_shadows_take_the_text_color_by_default() {
        let spec = parse(&bar_chart(
            "[10]",
            r##"{"color":"#123456","textShadowBlur":6,"opacity":0.5,"labels":{
                "a":{},"b":{"textShadowColor":"red","textStrokeWidth":2},
                "c":{"textShadowColor":null},"d":{"textShadowBlur":0},
                "e":{"color":"rgba(0,0,0,0.5)"},"f":{"textStrokeWidth":2,
                "textStrokeColor":"rgba(0,0,0,0)","textShadowColor":"red"}}}"##,
        ));
        let scene = scene(&spec);
        let shadows: Vec<Option<(crate::ir::Color, f64)>> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::StyledText(text) if text.content == "10" => {
                    Some(text.shadow.as_deref().map(|s| (s.color, s.blur)))
                }
                _ => None,
            })
            .collect();
        assert_eq!(shadows.len(), 6);
        // The shadow also takes the alpha of what casts it: the fill, or the outline.
        assert_eq!(shadows[4].unwrap().0.a, 0.5 * 0.5 * 0.5);
        assert_eq!(shadows[5].unwrap().0.a, 0.0);
        let (a, blur) = shadows[0].unwrap();
        assert_eq!((a.r, a.g, a.b, a.a, blur), (0x12, 0x34, 0x56, 0.5, 6.0));
        assert_eq!(shadows[1].unwrap().0.r, 255);
        assert!(shadows[2].is_none() && shadows[3].is_none());
        // The SVG writer needs the default font.
        #[cfg(feature = "default-font")]
        {
            let svg = crate::render::render_chart(&spec);
            // Outlined: the shadow copies the outline; else the fill.
            assert!(
                svg.contains(r#"<feGaussianBlur stdDeviation="3"/>"#),
                "{svg}"
            );
            assert!(
                svg.contains(
                    r##"fill="none" stroke="#ff0000" stroke-opacity="0.5" stroke-width="2""##
                ),
                "{svg}"
            );
            assert!(svg.contains(r##"fill="#123456" fill-opacity="0.5" filter="url(#tshadow0)""##));
        }
    }

    #[test]
    fn strict_mode_checks_text_shadow_options() {
        let ok = bar_chart("[1]", r##"{"textShadowColor":"#fff","textShadowBlur":2}"##);
        assert!(chartjs::parse(&ok, true).is_ok());
        for bad in [r#"{"textShadowColor":"nope"}"#, r#"{"textShadowBlur":-1}"#] {
            let json = bar_chart("[1]", bad);
            assert!(chartjs::parse(&json, true).is_err(), "{bad}");
            assert!(chartjs::parse(&json, false).is_ok(), "{bad}");
        }
    }
}
