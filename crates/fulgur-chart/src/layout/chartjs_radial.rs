//! Chart.js `radialLinear` scale (the `r` scale of radar and polarArea charts).
//!
//! Ports `RadialLinearScale` of Chart.js 4: the center and drawing area
//! (`setDimensions`), the tick limit taken from the drawing area before the point labels
//! shrink it (`computeTickLimit`), the room made for the point labels
//! (`fitWithPointLabels`), and the drawing of the point labels, grid rings, angle lines and
//! tick labels with their backdrops (`drawGrid`, `drawLabels`).

use super::common;
use crate::ir::{AxisTickOptions, ChartKind, ChartSpec, Color, RadialAxis, TextBaseline};
use crate::num::fmt_num;
use crate::scene::{Anchor, Prim, StyledText};
use crate::text::TextMeasurer;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::fmt::Write;

/// Chart.js `font.lineHeight` default.
const LINE_HEIGHT: f64 = 1.2;

/// Look of the grid rings or angle lines.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RadialLines {
    pub display: bool,
    /// `None` uses the theme grid color (Chart.js `borderColor`, `rgba(0,0,0,0.1)`).
    pub color: Option<Color>,
    pub line_width: f64,
}

/// `scales.r.pointLabels`: the category labels around the scale.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RadialPointLabels {
    pub display: bool,
    /// `None` uses the theme text color (Chart.js `color`, `#666`).
    pub color: Option<Color>,
    pub font_size: f64,
    pub padding: f64,
    /// `centerPointLabels`: labels sit between the angle lines.
    pub centered: bool,
    pub backdrop: Option<Color>,
    pub backdrop_padding: f64,
}

/// Resolved Chart.js `radialLinear` options.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RadialScaleStyle {
    pub display: bool,
    /// `startAngle`, in degrees clockwise from the top.
    pub start_angle: f64,
    pub reverse: bool,
    /// `ticks`: tick generation (`stepSize`, `count`, `maxTicksLimit`, `precision`,
    /// `format`) and the label look (`display`, `color`, `font.size`).
    pub ticks: AxisTickOptions,
    /// `ticks.backdropColor` when `ticks.showLabelBackdrop` is on.
    pub tick_backdrop: Option<Color>,
    pub tick_backdrop_padding: f64,
    pub point_labels: RadialPointLabels,
    pub grid: RadialLines,
    /// `grid.circular`: rings are circles instead of polygons.
    pub circular: bool,
    pub angle_lines: RadialLines,
}

impl RadialScaleStyle {
    /// Chart.js defaults of the radar chart's `r` scale (the scale defaults).
    pub(crate) fn chartjs_radar() -> Self {
        RadialScaleStyle {
            display: true,
            start_angle: 0.0,
            reverse: false,
            ticks: AxisTickOptions::default(),
            tick_backdrop: Some(Color {
                r: 255,
                g: 255,
                b: 255,
                a: 0.75,
            }),
            tick_backdrop_padding: 2.0,
            point_labels: RadialPointLabels {
                display: true,
                color: None,
                font_size: 10.0,
                padding: 5.0,
                centered: false,
                backdrop: None,
                backdrop_padding: 2.0,
            },
            grid: RadialLines {
                display: true,
                color: None,
                line_width: 1.0,
            },
            circular: false,
            angle_lines: RadialLines {
                display: true,
                color: None,
                line_width: 1.0,
            },
        }
    }

    /// Chart.js polarArea overrides: no angle lines or point labels, circular grid.
    pub(crate) fn chartjs_polar_area() -> Self {
        let mut style = Self::chartjs_radar();
        style.angle_lines.display = false;
        style.point_labels.display = false;
        style.circular = true;
        style
    }

    /// The defaults of a chart kind.
    pub(crate) fn for_kind(kind: &ChartKind) -> Self {
        if matches!(kind, ChartKind::PolarArea) {
            Self::chartjs_polar_area()
        } else {
            Self::chartjs_radar()
        }
    }
}

/// Domain options of a chart without `scales.r` bounds (Chart.js defaults per chart kind).
pub(crate) fn default_radial_axis(kind: &ChartKind) -> RadialAxis {
    RadialAxis {
        min: None,
        max: None,
        suggested_min: None,
        suggested_max: None,
        begin_at_zero: matches!(kind, ChartKind::PolarArea),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct PointLabelItem {
    x: f64,
    y: f64,
    anchor: Anchor,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

/// A laid-out radial scale.
#[derive(Clone, Debug)]
pub(crate) struct RadialScale {
    pub x_center: f64,
    pub y_center: f64,
    pub drawing_area: f64,
    pub min: f64,
    pub max: f64,
    ticks: Vec<f64>,
    tick_labels: Vec<String>,
    tick_label_widths: Vec<f64>,
    labels: Vec<String>,
    style: RadialScaleStyle,
    tick_font: f64,
    tick_color: Color,
    grid_color: Color,
    angle_color: Color,
    point_label_color: Color,
    items: Vec<PointLabelItem>,
}

/// Chart.js `Math.round`: halves go up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// Chart.js `_normalizeAngle`: the angle in `[0, 2π)`.
fn normalize_angle(angle: f64) -> f64 {
    ((angle % TAU) + TAU) % TAU
}

struct Limits {
    l: f64,
    r: f64,
    t: f64,
    b: f64,
}

/// Chart.js `determineLimits`.
fn determine_limits(angle: f64, pos: f64, size: f64, min: f64, max: f64) -> (f64, f64) {
    if angle == min || angle == max {
        (pos - size / 2.0, pos + size / 2.0)
    } else if angle < min || angle > max {
        (pos - size, pos)
    } else {
        (pos, pos + size)
    }
}

/// Chart.js `updateLimits`.
fn update_limits(
    limits: &mut Limits,
    orig: &Limits,
    angle: f64,
    h_limits: (f64, f64),
    v_limits: (f64, f64),
) {
    let sin = angle.sin().abs();
    let cos = angle.cos().abs();
    if h_limits.0 < orig.l {
        let x = (orig.l - h_limits.0) / sin;
        limits.l = limits.l.min(orig.l - x);
    } else if h_limits.1 > orig.r {
        let x = (h_limits.1 - orig.r) / sin;
        limits.r = limits.r.max(orig.r + x);
    }
    if v_limits.0 < orig.t {
        let y = (orig.t - v_limits.0) / cos;
        limits.t = limits.t.min(orig.t - y);
    } else if v_limits.1 > orig.b {
        let y = (v_limits.1 - orig.b) / cos;
        limits.b = limits.b.max(orig.b + y);
    }
}

impl RadialScale {
    /// Lays out the scale in the chart area `(left, top, right, bottom)` for the data range
    /// `data_min..=data_max` (infinite when there is no finite value).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        spec: &ChartSpec,
        style: RadialScaleStyle,
        axis: &RadialAxis,
        area: (f64, f64, f64, f64),
        data_min: f64,
        data_max: f64,
        labels: Vec<String>,
        m: &TextMeasurer,
    ) -> Self {
        let (left, top, right, bottom) = area;
        let tick_font = style.ticks.label_font_size.unwrap_or(spec.theme.font_size);
        // `getTickBackdropHeight`: the room the tick labels take, half of it padding the
        // scale on every side.
        let backdrop_height = if style.display && !style.ticks.hide_labels {
            tick_font + 2.0 * style.tick_backdrop_padding
        } else {
            0.0
        };
        let padding = backdrop_height / 2.0;
        let w = (right - left) - 2.0 * padding;
        let h = (bottom - top) - 2.0 * padding;
        let mut x_center = (left + w / 2.0 + padding).floor();
        let mut y_center = (top + h / 2.0 + padding).floor();
        let mut drawing_area = (w.min(h) / 2.0).floor();

        // Ticks: the limit comes from the drawing area before the point labels take room.
        let (lo, hi) = common::resolve_radial_domain(axis, data_min, data_max);
        let mut tick_options = style.ticks.clone();
        if tick_options.step_size.is_none() {
            let computed = (drawing_area / backdrop_height).ceil();
            let computed = if computed.is_finite() && computed >= 0.0 {
                computed.min(usize::MAX as f64) as usize
            } else {
                usize::MAX
            };
            tick_options.max_ticks_limit =
                Some(tick_options.max_ticks_limit.unwrap_or(11).min(computed));
        }
        let mut ticks = common::apply_hard_bounds(
            crate::scale::configured_ticks(lo, hi, &tick_options, axis.min, axis.max),
            axis.min,
            axis.max,
            &tick_options,
        )
        .ticks;
        ticks.retain(|tick| tick.is_finite());
        if ticks.is_empty() {
            ticks = vec![lo, hi];
        }
        let min = ticks.first().copied().unwrap_or(lo);
        let max = ticks.last().copied().unwrap_or(hi);
        if style.reverse {
            ticks.reverse();
        }
        let tick_labels: Vec<String> = ticks
            .iter()
            .map(|tick| crate::num::fmt_axis_tick(*tick, style.ticks.format.as_ref()))
            .collect();
        let tick_label_widths = tick_labels
            .iter()
            .map(|label| f64::from(m.width(label, tick_font as f32)))
            .collect();

        let mut scale = RadialScale {
            x_center,
            y_center,
            drawing_area,
            min,
            max,
            ticks,
            tick_labels,
            tick_label_widths,
            labels,
            tick_font,
            tick_color: style.ticks.label_color.unwrap_or(spec.theme.text_color),
            grid_color: style.grid.color.unwrap_or(spec.theme.grid_color),
            angle_color: style
                .angle_lines
                .color
                .or(style.grid.color)
                .unwrap_or(spec.theme.grid_color),
            point_label_color: style.point_labels.color.unwrap_or(spec.theme.text_color),
            style,
            items: Vec::new(),
        };

        // `fit`: make room for the point labels.
        if scale.style.display && scale.style.point_labels.display && !scale.labels.is_empty() {
            let orig = Limits {
                l: left + padding,
                r: right - padding,
                t: top + padding,
                b: bottom - padding,
            };
            let mut limits = Limits {
                l: orig.l,
                r: orig.r,
                t: orig.t,
                b: orig.b,
            };
            let font = scale.style.point_labels.font_size;
            let label_padding = scale.style.point_labels.padding;
            let additional = scale.additional_angle();
            let sizes: Vec<(f64, f64)> = scale
                .labels
                .iter()
                .map(|label| (f64::from(m.width(label, font as f32)), font * LINE_HEIGHT))
                .collect();
            for (index, &(text_w, text_h)) in sizes.iter().enumerate() {
                let (px, py, _) =
                    scale.point_position(index, scale.drawing_area + label_padding, additional);
                let radians = normalize_angle(scale.index_angle(index) + additional);
                let angle = js_round(radians.to_degrees());
                let h_limits = determine_limits(angle, px, text_w, 0.0, 180.0);
                let v_limits = determine_limits(angle, py, text_h, 90.0, 270.0);
                update_limits(&mut limits, &orig, radians, h_limits, v_limits);
            }
            let (lm, rm, tm, bm) = (
                orig.l - limits.l,
                limits.r - orig.r,
                orig.t - limits.t,
                limits.b - orig.b,
            );
            x_center += ((lm - rm) / 2.0).floor();
            y_center += ((tm - bm) / 2.0).floor();
            drawing_area -= (drawing_area / 2.0).min(lm.max(rm).max(tm).max(bm));
            scale.x_center = x_center;
            scale.y_center = y_center;
            scale.drawing_area = drawing_area;

            // `buildPointLabelItems`.
            let extra = backdrop_height / 2.0;
            scale.items = sizes
                .iter()
                .enumerate()
                .map(|(index, &(text_w, text_h))| {
                    let (x, py, angle) = scale.point_position(
                        index,
                        scale.drawing_area + extra + label_padding,
                        additional,
                    );
                    let angle = js_round(normalize_angle(angle + FRAC_PI_2).to_degrees());
                    let y = if angle == 90.0 || angle == 270.0 {
                        py - text_h / 2.0
                    } else if !(90.0..=270.0).contains(&angle) {
                        py - text_h
                    } else {
                        py
                    };
                    let (anchor, left) = if angle == 0.0 || angle == 180.0 {
                        (Anchor::Middle, x - text_w / 2.0)
                    } else if angle < 180.0 {
                        (Anchor::Start, x)
                    } else {
                        (Anchor::End, x - text_w)
                    };
                    PointLabelItem {
                        x,
                        y,
                        anchor,
                        left,
                        top: y,
                        right: left + text_w,
                        bottom: y + text_h,
                    }
                })
                .collect();
        }
        scale
    }

    fn additional_angle(&self) -> f64 {
        if self.style.point_labels.centered && !self.labels.is_empty() {
            PI / self.labels.len() as f64
        } else {
            0.0
        }
    }

    /// Chart.js `getIndexAngle`: clockwise from the top, in `[0, 2π)`.
    pub(crate) fn index_angle(&self, index: usize) -> f64 {
        let step = TAU / self.labels.len().max(1) as f64;
        normalize_angle(index as f64 * step + self.style.start_angle.to_radians())
    }

    /// Chart.js `getDistanceFromCenterForValue`, overflow-safe for very wide domains.
    pub(crate) fn distance(&self, value: f64) -> f64 {
        let (from, to) = if self.style.reverse {
            (self.max, value)
        } else {
            (value, self.min)
        };
        let span = self.max - self.min;
        let ratio = if span.is_finite() {
            (from - to) / span
        } else {
            (from * 0.5 - to * 0.5) / (self.max * 0.5 - self.min * 0.5)
        };
        let distance = ratio * self.drawing_area;
        if distance.is_finite() {
            // Far-out values only need to land well past the chart.
            distance.clamp(-1e6, 1e6)
        } else {
            0.0
        }
    }

    /// Chart.js `getPointPosition`: `(x, y, angle)` with the angle measured from the x axis.
    pub(crate) fn point_position(
        &self,
        index: usize,
        distance: f64,
        additional: f64,
    ) -> (f64, f64, f64) {
        let angle = self.index_angle(index) - FRAC_PI_2 + additional;
        (
            angle.cos() * distance + self.x_center,
            angle.sin() * distance + self.y_center,
            angle,
        )
    }

    /// Position of the value on the spoke of the label `index`.
    pub(crate) fn value_position(&self, index: usize, value: f64) -> (f64, f64) {
        let (x, y, _) = self.point_position(index, self.distance(value), 0.0);
        (x, y)
    }

    fn ring_path(&self, radius: f64) -> String {
        let mut d = String::new();
        if self.style.circular {
            let (cx, cy) = (self.x_center, self.y_center);
            write!(
                d,
                "M {} {} A {} {} 0 1 1 {} {} A {} {} 0 1 1 {} {} Z",
                fmt_num(cx + radius),
                fmt_num(cy),
                fmt_num(radius),
                fmt_num(radius),
                fmt_num(cx - radius),
                fmt_num(cy),
                fmt_num(radius),
                fmt_num(radius),
                fmt_num(cx + radius),
                fmt_num(cy),
            )
            .unwrap();
        } else {
            for index in 0..self.labels.len() {
                let (x, y, _) = self.point_position(index, radius, 0.0);
                let cmd = if index == 0 { 'M' } else { 'L' };
                write!(d, "{} {} {} ", cmd, fmt_num(x), fmt_num(y)).unwrap();
            }
            d.push('Z');
        }
        d
    }

    /// Chart.js `drawGrid` then `drawLabels`: point labels, grid rings, angle lines, and the
    /// tick labels on their backdrops. Drawn before the datasets.
    pub(crate) fn draw(&self, items: &mut Vec<Prim>) {
        if !self.style.display {
            return;
        }
        let count = self.labels.len();
        if self.style.point_labels.display {
            let font = self.style.point_labels.font_size;
            for (index, item) in self.items.iter().enumerate().rev() {
                if let Some(backdrop) = self.style.point_labels.backdrop {
                    let pad = self.style.point_labels.backdrop_padding;
                    items.push(Prim::Rect {
                        x: item.left - pad,
                        y: item.top - pad,
                        w: item.right - item.left + 2.0 * pad,
                        h: item.bottom - item.top + 2.0 * pad,
                        fill: backdrop,
                    });
                }
                let label = &self.labels[index];
                if label.is_empty() {
                    continue;
                }
                items.push(Prim::StyledText(Box::new(StyledText {
                    x: item.x,
                    y: item.y + font * LINE_HEIGHT / 2.0,
                    size: font,
                    anchor: item.anchor,
                    fill: self.point_label_color,
                    content: label.clone(),
                    rotate_deg: None,
                    baseline: TextBaseline::Middle,
                    font_family: None,
                    font_weight: None,
                    font_style: None,
                })));
            }
        }
        if self.style.grid.display && self.style.grid.line_width > 0.0 {
            for (index, &tick) in self.ticks.iter().enumerate() {
                if index == 0 && self.min >= 0.0 {
                    continue;
                }
                let radius = self.distance(tick);
                if radius < 0.0 || (!self.style.circular && count == 0) {
                    continue;
                }
                items.push(Prim::Path {
                    d: self.ring_path(radius),
                    fill: None,
                    stroke: Some(self.grid_color),
                    stroke_width: self.style.grid.line_width,
                });
            }
        }
        if self.style.angle_lines.display && self.style.angle_lines.line_width > 0.0 {
            let outer = self.distance(if self.style.reverse {
                self.min
            } else {
                self.max
            });
            for index in (0..count).rev() {
                let (x, y, _) = self.point_position(index, outer, 0.0);
                items.push(Prim::Line {
                    x1: self.x_center,
                    y1: self.y_center,
                    x2: x,
                    y2: y,
                    stroke: self.angle_color,
                    stroke_width: self.style.angle_lines.line_width,
                    dash: Vec::new(),
                });
            }
        }
        self.draw_tick_labels(items);
    }

    fn draw_tick_labels(&self, items: &mut Vec<Prim>) {
        if self.style.ticks.hide_labels {
            return;
        }
        let rotation = self.index_angle(0);
        let (sin, cos) = rotation.sin_cos();
        // Rotates a point given relative to the center (y down) by the start angle.
        let place = |dx: f64, dy: f64| {
            (
                self.x_center + dx * cos - dy * sin,
                self.y_center + dx * sin + dy * cos,
            )
        };
        let rotate_deg = (rotation != 0.0).then(|| rotation.to_degrees());
        for (index, (&tick, label)) in self.ticks.iter().zip(&self.tick_labels).enumerate() {
            if index == 0 && self.min >= 0.0 && !self.style.reverse {
                continue;
            }
            let offset = self.distance(tick);
            if let Some(backdrop) = self.style.tick_backdrop {
                let pad = self.style.tick_backdrop_padding;
                let width = self.tick_label_widths[index];
                let (x0, x1) = (-width / 2.0 - pad, width / 2.0 + pad);
                let (y0, y1) = (
                    -offset - self.tick_font / 2.0 - pad,
                    -offset + self.tick_font / 2.0 + pad,
                );
                if rotate_deg.is_none() {
                    items.push(Prim::Rect {
                        x: self.x_center + x0,
                        y: self.y_center + y0,
                        w: x1 - x0,
                        h: y1 - y0,
                        fill: backdrop,
                    });
                } else {
                    let mut d = String::new();
                    for (corner, (dx, dy)) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
                        .into_iter()
                        .enumerate()
                    {
                        let (x, y) = place(dx, dy);
                        let cmd = if corner == 0 { 'M' } else { 'L' };
                        write!(d, "{} {} {} ", cmd, fmt_num(x), fmt_num(y)).unwrap();
                    }
                    d.push('Z');
                    items.push(Prim::Path {
                        d,
                        fill: Some(backdrop),
                        stroke: None,
                        stroke_width: 0.0,
                    });
                }
            }
            let (x, y) = place(0.0, -offset);
            items.push(Prim::StyledText(Box::new(StyledText {
                x,
                y,
                size: self.tick_font,
                anchor: Anchor::Middle,
                fill: self.tick_color,
                content: label.clone(),
                rotate_deg,
                baseline: TextBaseline::Middle,
                font_family: self.style.ticks.label_font_family.clone(),
                font_weight: self.style.ticks.label_font_weight.clone(),
                font_style: self.style.ticks.label_font_style.clone(),
            })));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::chartjs;

    fn layout(json: &str, area: (f64, f64, f64, f64)) -> RadialScale {
        let spec = chartjs::parse(json, false).unwrap();
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for value in spec.series.iter().flat_map(|s| &s.values) {
            if value.is_finite() {
                lo = lo.min(*value);
                hi = hi.max(*value);
            }
        }
        let axis = spec
            .radial_axis
            .unwrap_or_else(|| default_radial_axis(&spec.kind));
        RadialScale::new(
            &spec,
            RadialScaleStyle::for_kind(&spec.kind),
            &axis,
            area,
            lo,
            hi,
            spec.categories.clone(),
            &m,
        )
    }

    const RADAR: &str = r#"{"type":"radar","data":{"labels":["Speed","Power","Skill","Defense","Magic","Luck"],"datasets":[{"data":[70,95,60,90,20,50]},{"data":[55,30,80,40,95,65]}]}}"#;

    #[test]
    fn radar_matches_chartjs_geometry() {
        // Chart.js 4.6.2 with the chart area 8..792 x 8..442: center (400, 225), drawing
        // area 192, ticks 20..100 (radar is not beginAtZero), labels at the measured spots.
        let scale = layout(RADAR, (8.0, 8.0, 792.0, 442.0));
        assert_eq!((scale.x_center, scale.y_center), (400.0, 225.0));
        assert_eq!(scale.drawing_area, 192.0);
        assert_eq!((scale.min, scale.max), (20.0, 100.0));
        assert_eq!(scale.ticks.len(), 9);
        let first = &scale.items[0];
        assert_eq!(
            (first.x, first.y, first.anchor),
            (400.0, 8.0, Anchor::Middle)
        );
        let second = &scale.items[1];
        assert!((second.x - 577.54).abs() < 0.01 && (second.y - 110.5).abs() < 0.01);
        assert_eq!(second.anchor, Anchor::Start);
        assert_eq!(scale.items[4].anchor, Anchor::End);
    }

    #[test]
    fn polar_area_matches_chartjs_geometry() {
        // polarArea: beginAtZero, no point labels, so the drawing area keeps its full size.
        let scale = layout(
            r#"{"type":"polarArea","data":{"labels":["a","b","c","d","e"],"datasets":[{"data":[11,16,7,3,14]}]}}"#,
            (8.0, 8.0, 792.0, 442.0),
        );
        assert_eq!((scale.x_center, scale.y_center), (400.0, 225.0));
        assert_eq!(scale.drawing_area, 209.0);
        assert_eq!((scale.min, scale.max), (0.0, 16.0));
        assert!(scale.items.is_empty());
    }

    #[test]
    fn hard_max_ends_the_scale() {
        let scale = layout(
            r#"{"type":"radar","data":{"labels":["a","b","c"],"datasets":[{"data":[95,95,95]}]},"options":{"scales":{"r":{"min":0,"max":95}}}}"#,
            (0.0, 0.0, 400.0, 400.0),
        );
        assert_eq!((scale.min, scale.max), (0.0, 95.0));
        assert_eq!(scale.distance(95.0), scale.drawing_area);
    }

    #[test]
    fn tick_limit_follows_the_drawing_area() {
        // A 100px tall area holds ceil(42 / 16) = 3 ticks.
        let scale = layout(
            r#"{"type":"polarArea","data":{"labels":["a","b"],"datasets":[{"data":[0,100]}]}}"#,
            (0.0, 0.0, 400.0, 100.0),
        );
        assert!(scale.ticks.len() <= 3, "{:?}", scale.ticks);
    }

    #[test]
    fn chartjs_helpers() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(determine_limits(0.0, 10.0, 4.0, 0.0, 180.0), (8.0, 12.0));
        assert_eq!(determine_limits(200.0, 10.0, 4.0, 0.0, 180.0), (6.0, 10.0));
        assert_eq!(determine_limits(90.0, 10.0, 4.0, 0.0, 180.0), (10.0, 14.0));
        assert!((normalize_angle(-FRAC_PI_2) - 3.0 * FRAC_PI_2).abs() < 1e-12);
    }
}
