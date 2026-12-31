//! chartjs-plugin-annotation 3.1.0: static line, box, label, point, ellipse and polygon annotations.
//!
//! The geometry follows the plugin's `resolveElementProperties` and `draw` of each element
//! type (`LineAnnotation`, `BoxAnnotation`, `LabelAnnotation`); events, animations and
//! scriptable options are out of scope.

use crate::ir::{
    AnnotationArrowHead, AnnotationArrows, AnnotationAxis, AnnotationCallout, AnnotationDrawTime,
    AnnotationFont, AnnotationLabel, AnnotationPosition, AnnotationShadow, AnnotationShape,
    AnnotationSize, CalloutSide, ChartJsAnnotation, ChartSpec, Color, DatasetPointStyle,
    LegendTextAlign, TextBaseline,
};
use crate::num::fmt_num;
use crate::scene::{Anchor, ClipRect, Prim, Shadow, StyledText, TextStroke};
use crate::text::TextMeasurer;

use super::datalabels::{frame_path, place};

/// A scale of the chart, as the plugin sees it.
pub(crate) struct Scale<'a> {
    /// `getPixelForValue`.
    pub pixel: &'a dyn Fn(f64) -> f64,
    /// Whether the scale runs along x.
    pub horizontal: bool,
    /// `options.reverse`: a missing bound falls back to the other edge.
    pub reverse: bool,
}

/// The chart area, in canvas pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Area {
    fn width(&self) -> f64 {
        self.right - self.left
    }

    fn height(&self) -> f64 {
        self.bottom - self.top
    }
}

/// The scales annotations can be placed on.
pub(crate) struct Scales<'a> {
    /// The index (category or time) scale.
    pub index: Scale<'a>,
    /// The value scales, the primary one first.
    pub values: Vec<Scale<'a>>,
    pub area: Area,
}

impl Scales<'_> {
    fn get(&self, axis: Option<AnnotationAxis>) -> Option<&Scale<'_>> {
        match axis? {
            AnnotationAxis::Index => Some(&self.index),
            AnnotationAxis::Value(index) => self.values.get(index),
        }
    }
}

/// The annotation layers of a chart, by `drawTime`.
#[derive(Default)]
pub(crate) struct Layers {
    pub before_draw: Vec<Prim>,
    pub before_datasets: Vec<Prim>,
    pub after_datasets: Vec<Prim>,
    pub after_draw: Vec<Prim>,
}

impl Layers {
    /// Whether nothing is drawn.
    pub(crate) fn is_empty(&self) -> bool {
        self.before_draw.is_empty()
            && self.before_datasets.is_empty()
            && self.after_datasets.is_empty()
            && self.after_draw.is_empty()
    }

    /// Puts the layers into `items`: `before_draw` first, `before_datasets` at
    /// `datasets_start`, `after_datasets` at `datasets_end` and `after_draw` last.
    pub(crate) fn insert_into(
        self,
        items: &mut Vec<Prim>,
        datasets_start: usize,
        datasets_end: usize,
    ) {
        if self.is_empty() {
            return;
        }
        let datasets_start = datasets_start.min(items.len());
        let datasets_end = datasets_end.clamp(datasets_start, items.len());
        let tail = items.split_off(datasets_end);
        let datasets = items.split_off(datasets_start);
        let head = std::mem::take(items);
        items.extend(self.before_draw);
        items.extend(head);
        items.extend(self.before_datasets);
        items.extend(datasets);
        items.extend(self.after_datasets);
        items.extend(tail);
        items.extend(self.after_draw);
    }
}

/// Chart.js's default color (`Chart.defaults.color`), which the plugin routes to border and
/// background colors.
const DEFAULT_COLOR: Color = Color {
    r: 0x66,
    g: 0x66,
    b: 0x66,
    a: 1.0,
};

/// One element to draw: an annotation or the label of one.
struct Drawable {
    z: f64,
    draw_time: AnnotationDrawTime,
    prims: Vec<Prim>,
}

/// Draws the annotations of `spec` on `scales`.
pub(crate) fn draw(spec: &ChartSpec, scales: &Scales<'_>, m: &TextMeasurer) -> Layers {
    let mut drawables = Vec::new();
    let clip = spec
        .chartjs_annotations
        .first()
        .is_some_and(|annotation| annotation.clip);
    for annotation in &spec.chartjs_annotations {
        annotation_drawables(annotation, scales, m, &mut drawables);
    }
    // The plugin sorts the elements of one draw time by `z`, keeping their order otherwise.
    drawables.sort_by(|a, b| a.z.total_cmp(&b.z));
    let mut layers = Layers::default();
    for drawable in drawables {
        let layer = match drawable.draw_time {
            AnnotationDrawTime::BeforeDraw => &mut layers.before_draw,
            AnnotationDrawTime::BeforeDatasetsDraw => &mut layers.before_datasets,
            AnnotationDrawTime::AfterDatasetsDraw => &mut layers.after_datasets,
            AnnotationDrawTime::AfterDraw => &mut layers.after_draw,
        };
        layer.extend(drawable.prims);
    }
    // The plugin's `clip` clips each draw time's annotations to the chart area.
    if clip {
        let area = scales.area;
        for layer in [
            &mut layers.before_draw,
            &mut layers.before_datasets,
            &mut layers.after_datasets,
            &mut layers.after_draw,
        ] {
            if layer.is_empty() {
                continue;
            }
            let children = std::mem::take(layer);
            layer.push(Prim::Group {
                translate_x: 0.0,
                translate_y: 0.0,
                clip: Some(Box::new(ClipRect {
                    x: area.left,
                    y: area.top,
                    w: area.width().max(0.0),
                    h: area.height().max(0.0),
                })),
                children,
            });
        }
    }
    layers
}

fn annotation_drawables(
    annotation: &ChartJsAnnotation,
    scales: &Scales<'_>,
    m: &TextMeasurer,
    out: &mut Vec<Drawable>,
) {
    let start = out.len();
    element_drawables(annotation, scales, m, out);
    // `setBorderStyle`: the element's own caps and joins (its first drawable; labels keep
    // theirs).
    let style = (annotation.border_cap, annotation.border_join);
    if style != Default::default()
        && let Some(element) = out.get_mut(start)
        && !element.prims.is_empty()
    {
        element.prims = vec![Prim::StrokeStyle {
            cap: style.0,
            join: style.1,
            children: std::mem::take(&mut element.prims),
        }];
    }
}

fn element_drawables(
    annotation: &ChartJsAnnotation,
    scales: &Scales<'_>,
    m: &TextMeasurer,
    out: &mut Vec<Drawable>,
) {
    let push = |out: &mut Vec<Drawable>, z: f64, draw_time, prims| {
        out.push(Drawable {
            z,
            draw_time,
            prims,
        });
    };
    match &annotation.shape {
        AnnotationShape::Box { label, rotation } => {
            let Some(rect) = box_rect(annotation, scales) else {
                return;
            };
            push(
                out,
                annotation.z,
                annotation.draw_time,
                shadowed(box_prims(annotation, rect, *rotation), &annotation.shadow),
            );
            if let Some(label) = label {
                push(
                    out,
                    label.z,
                    label.draw_time,
                    box_label_prims(annotation, rect, label, m),
                );
            }
        }
        AnnotationShape::Line {
            scale,
            value,
            end_value,
            label,
            arrows,
            curve,
        } => {
            let Some(line) = line_segment(annotation, scales, *scale, *value, *end_value) else {
                return;
            };
            let control = curve.map(|point| control_point(line.points, line.center, point));
            push(
                out,
                annotation.z,
                annotation.draw_time,
                line_prims(annotation, line.points, arrows.as_deref(), control),
            );
            if let (Some(label), true) = (label, line.inside) {
                push(
                    out,
                    label.z,
                    label.draw_time,
                    line_label_prims(line.points, control, label, &scales.area, m),
                );
            }
        }
        AnnotationShape::Label(label) => {
            push(
                out,
                annotation.z,
                annotation.draw_time,
                label_annotation_prims(annotation, label, scales, m),
            );
        }
        AnnotationShape::Point {
            style,
            radius,
            rotation,
            adjust,
        } => {
            let Some((center, r)) = point_circle(annotation, scales, *radius, *adjust) else {
                return;
            };
            push(
                out,
                annotation.z,
                annotation.draw_time,
                shadowed(
                    point_prims(annotation, center, r, style.clone(), *rotation),
                    &annotation.shadow,
                ),
            );
        }
        AnnotationShape::Ellipse { rotation, label } => {
            let Some(rect) = box_rect(annotation, scales) else {
                return;
            };
            push(
                out,
                annotation.z,
                annotation.draw_time,
                shadowed(
                    ellipse_prims(annotation, rect, *rotation),
                    &annotation.shadow,
                ),
            );
            if let Some(label) = label {
                push(
                    out,
                    label.z,
                    label.draw_time,
                    box_label_prims(annotation, rect, label, m),
                );
            }
        }
        AnnotationShape::Polygon {
            sides,
            radius,
            rotation,
            adjust,
        } => {
            let Some((center, r)) = point_circle(annotation, scales, *radius, *adjust) else {
                return;
            };
            push(
                out,
                annotation.z,
                annotation.draw_time,
                shadowed(
                    polygon_prims(annotation, center, r, *sides, *rotation),
                    &annotation.shadow,
                ),
            );
        }
    }
}

/// `getChartPoint`: the pixels of `xValue` / `yValue`, each falling back to the middle of
/// its scale; without a scale the plugin takes half the chart area's size.
fn chart_point(annotation: &ChartJsAnnotation, scales: &Scales<'_>) -> (f64, f64) {
    let area = scales.area;
    let x = match scales.get(annotation.x_scale) {
        Some(scale) => scale_value(scale, annotation.x_value, area.left + area.width() / 2.0),
        None => area.width() / 2.0,
    };
    let y = match scales.get(annotation.y_scale) {
        Some(scale) => scale_value(scale, annotation.y_value, area.top + area.height() / 2.0),
        None => area.height() / 2.0,
    };
    (x, y)
}

/// `resolvePointProperties`: the centre and radius of a point or polygon annotation. At a
/// value point (`xValue` or `yValue` set) it is `radius` around that point; else it is
/// centred in the box of the min / max values, and a `radius` of 0 takes half the box's
/// shorter side. Both move by `xAdjust` / `yAdjust`. `None` without any scale.
fn point_circle(
    annotation: &ChartJsAnnotation,
    scales: &Scales<'_>,
    radius: f64,
    (x_adjust, y_adjust): (f64, f64),
) -> Option<((f64, f64), f64)> {
    let (center, radius) = if annotation.x_value.is_some() || annotation.y_value.is_some() {
        (chart_point(annotation, scales), radius)
    } else {
        let rect = box_rect(annotation, scales)?;
        let radius = if radius == 0.0 {
            (rect.x2 - rect.x).min(rect.y2 - rect.y) / 2.0
        } else {
            radius
        };
        (((rect.x + rect.x2) / 2.0, (rect.y + rect.y2) / 2.0), radius)
    };
    Some(((center.0 + x_adjust, center.1 + y_adjust), radius))
}

/// Fills `d` and outlines it with the annotation's border (`setBorderStyle`: none at
/// width 0), dashed through a separate stroke.
fn fill_and_outline(
    annotation: &ChartJsAnnotation,
    d: String,
    fill: Option<Color>,
    out: &mut Vec<Prim>,
) {
    let fill = fill.filter(|color| color.a > 0.0);
    let width = annotation.border_width;
    let color = annotation.border_color.unwrap_or(DEFAULT_COLOR);
    if width > 0.0 && !annotation.border_dash.is_empty() {
        if fill.is_some() {
            out.push(Prim::Path {
                d: d.clone(),
                fill,
                stroke: None,
                stroke_width: 0.0,
            });
        }
        out.push(Prim::StyledPath {
            d,
            stroke: color,
            stroke_width: width,
            dash: annotation.border_dash.clone(),
            dash_offset: annotation.border_dash_offset,
        });
    } else if width > 0.0 {
        out.push(Prim::Path {
            d,
            fill,
            stroke: Some(color),
            stroke_width: width,
        });
    } else if fill.is_some() {
        out.push(Prim::Path {
            d,
            fill,
            stroke: None,
            stroke_width: 0.0,
        });
    }
}

/// The path of a circle of radius `r` around `(cx, cy)`, in two half turns clockwise from
/// its right end like canvas `arc(x, y, r, 0, TAU)`, so dashes start where the plugin's do.
fn circle_path(cx: f64, cy: f64, r: f64) -> String {
    format!(
        "M {} {} A {r} {r} 0 1 1 {} {} A {r} {r} 0 1 1 {} {} Z",
        fmt_num(cx + r),
        fmt_num(cy),
        fmt_num(cx - r),
        fmt_num(cy),
        fmt_num(cx + r),
        fmt_num(cy),
        r = fmt_num(r),
    )
}

/// `PointAnnotation.draw`: nothing below a radius of 0.1, else Chart.js's point style
/// (`drawPointStyle`), filled with the background and outlined with the border.
fn point_prims(
    annotation: &ChartJsAnnotation,
    (cx, cy): (f64, f64),
    radius: f64,
    style: DatasetPointStyle,
    rotation: f64,
) -> Vec<Prim> {
    if radius < 0.1 || !radius.is_finite() || !cx.is_finite() || !cy.is_finite() {
        return Vec::new();
    }
    let mut marker = Vec::new();
    let border = annotation.border_color.unwrap_or(DEFAULT_COLOR);
    let fill = annotation.background_color.unwrap_or(DEFAULT_COLOR);
    super::common::chartjs_point_marker(
        &mut marker,
        cx,
        cy,
        radius,
        fill,
        border,
        annotation.border_width,
        Some(style),
        rotation,
    );
    // The marker strokes solid lines: take its shapes and outline them with the border.
    let mut prims = Vec::with_capacity(marker.len());
    for prim in marker {
        match prim {
            Prim::Circle { cx, cy, r, .. } => {
                fill_and_outline(annotation, circle_path(cx, cy, r), Some(fill), &mut prims);
            }
            Prim::Path { d, fill, .. } => fill_and_outline(annotation, d, fill, &mut prims),
            other => prims.push(other),
        }
    }
    prims
}

/// `EllipseAnnotation.draw`: the ellipse inscribed in `rect`, turned by `rotation` degrees
/// around its centre.
fn ellipse_prims(annotation: &ChartJsAnnotation, rect: Rect, rotation: f64) -> Vec<Prim> {
    let (rx, ry) = ((rect.x2 - rect.x) / 2.0, (rect.y2 - rect.y) / 2.0);
    let (cx, cy) = ((rect.x + rect.x2) / 2.0, (rect.y + rect.y2) / 2.0);
    if !(rx > 0.0 || ry > 0.0) || !cx.is_finite() || !cy.is_finite() {
        return Vec::new();
    }
    // The plugin draws `ellipse(cx, cy, h / 2, w / 2, PI / 2, 0, TAU)` turned by
    // `rotation`: clockwise from the bottom of the unturned ellipse, so dashes start there.
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (x0, y0) = (cx - ry * sin, cy + ry * cos);
    let (x1, y1) = (cx + ry * sin, cy - ry * cos);
    let d = if ry == 0.0 {
        // A flat ellipse: canvas strokes its width from the centre out and back.
        format!(
            "M {} {} L {} {} L {} {} Z",
            fmt_num(cx),
            fmt_num(cy),
            fmt_num(cx - rx * cos),
            fmt_num(cy - rx * sin),
            fmt_num(cx + rx * cos),
            fmt_num(cy + rx * sin),
        )
    } else {
        format!(
            "M {} {} A {rx} {ry} {phi} 1 1 {} {} A {rx} {ry} {phi} 1 1 {} {} Z",
            fmt_num(x0),
            fmt_num(y0),
            fmt_num(x1),
            fmt_num(y1),
            fmt_num(x0),
            fmt_num(y0),
            rx = fmt_num(rx),
            ry = fmt_num(ry),
            phi = fmt_num(rotation),
        )
    };
    let mut prims = Vec::new();
    fill_and_outline(
        annotation,
        d,
        Some(annotation.background_color.unwrap_or(DEFAULT_COLOR)),
        &mut prims,
    );
    prims
}

/// `PolygonAnnotation`: the corners `rotation` degrees clockwise from the top and then
/// every `360° / sides` (as many as `i < sides` counts), joined, filled and outlined.
fn polygon_prims(
    annotation: &ChartJsAnnotation,
    (cx, cy): (f64, f64),
    radius: f64,
    sides: f64,
    rotation: f64,
) -> Vec<Prim> {
    if sides.is_nan()
        || sides <= 0.0
        || sides > crate::guard::MAX_ANNOTATION_POLYGON_SIDES
        || !cx.is_finite()
        || !cy.is_finite()
        || !radius.is_finite()
    {
        return Vec::new();
    }
    let angle = std::f64::consts::TAU / sides;
    let mut rad = rotation.to_radians();
    let mut d = String::new();
    let mut i = 0.0;
    while i < sides {
        let (sin, cos) = rad.sin_cos();
        let command = if d.is_empty() { "M" } else { " L" };
        d.push_str(&format!(
            "{command} {} {}",
            fmt_num(cx + sin * radius),
            fmt_num(cy - cos * radius)
        ));
        i += 1.0;
        rad += angle;
    }
    d.push_str(" Z");
    let mut prims = Vec::new();
    fill_and_outline(
        annotation,
        d,
        Some(annotation.background_color.unwrap_or(DEFAULT_COLOR)),
        &mut prims,
    );
    prims
}

/// `x`, `y`, `x2`, `y2` of an element.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    x2: f64,
    y2: f64,
}

/// `scaleValue`: the pixel of `value`, or `fallback` where it is unset or not finite.
fn scale_value(scale: &Scale<'_>, value: Option<f64>, fallback: f64) -> f64 {
    match value {
        Some(value) if value.is_finite() => {
            let pixel = (scale.pixel)(value);
            if pixel.is_finite() { pixel } else { fallback }
        }
        _ => fallback,
    }
}

/// `getDimensionByScale`: the pixels of `min` and `max`, falling back to the scale's
/// `start` and `end` edges (swapped on a reversed scale).
fn dimension(
    scale: &Scale<'_>,
    min: Option<f64>,
    max: Option<f64>,
    start: f64,
    end: f64,
) -> (f64, f64) {
    let (start_fallback, end_fallback) = if scale.reverse {
        (end, start)
    } else {
        (start, end)
    };
    (
        scale_value(scale, min, start_fallback),
        scale_value(scale, max, end_fallback),
    )
}

/// `resolveBoxProperties`: the box spanned by the min / max values, or `None` without
/// either scale.
fn box_rect(annotation: &ChartJsAnnotation, scales: &Scales<'_>) -> Option<Rect> {
    let x_scale = scales.get(annotation.x_scale);
    let y_scale = scales.get(annotation.y_scale);
    if x_scale.is_none() && y_scale.is_none() {
        return None;
    }
    let area = scales.area;
    let sorted = |(a, b): (f64, f64)| (a.min(b), a.max(b));
    let (x, x2) = match x_scale {
        Some(scale) => sorted(dimension(
            scale,
            annotation.x_min,
            annotation.x_max,
            area.left,
            area.right,
        )),
        None => (area.left, area.right),
    };
    let (y, y2) = match y_scale {
        Some(scale) => sorted(dimension(
            scale,
            annotation.y_min,
            annotation.y_max,
            area.bottom,
            area.top,
        )),
        None => (area.top, area.bottom),
    };
    Some(Rect { x, y, x2, y2 })
}

/// A line annotation's segment, limited to the chart area when it crosses it.
struct LineSegment {
    points: Rect,
    /// Whether the line crosses the chart area; its label is drawn only then.
    inside: bool,
    /// The middle of the line before it is cut to the chart area (`centerX` / `centerY`).
    center: (f64, f64),
}

fn line_segment(
    annotation: &ChartJsAnnotation,
    scales: &Scales<'_>,
    scale: Option<AnnotationAxis>,
    value: Option<f64>,
    end_value: Option<f64>,
) -> Option<LineSegment> {
    let area = scales.area;
    let mut line = Rect {
        x: area.left,
        y: area.top,
        x2: area.right,
        y2: area.bottom,
    };
    if let Some(scale) = scales.get(scale) {
        // `resolveFullLineProperties`: across the chart area at `value`.
        let min = scale_value(scale, value, f64::NAN);
        let max = scale_value(scale, end_value, min);
        if scale.horizontal {
            line.x = min;
            line.x2 = max;
        } else {
            line.y = min;
            line.y2 = max;
        }
    } else {
        // `resolveLimitedLineProperties`.
        if let Some(scale) = scales.get(annotation.x_scale) {
            (line.x, line.x2) = dimension(
                scale,
                annotation.x_min,
                annotation.x_max,
                area.left,
                area.right,
            );
        }
        if let Some(scale) = scales.get(annotation.y_scale) {
            (line.y, line.y2) = dimension(
                scale,
                annotation.y_min,
                annotation.y_max,
                area.bottom,
                area.top,
            );
        }
    }
    if ![line.x, line.y, line.x2, line.y2]
        .iter()
        .all(|v| v.is_finite())
    {
        return None;
    }
    let inside = !((line.x < area.left && line.x2 < area.left)
        || (line.x > area.right && line.x2 > area.right)
        || (line.y < area.top && line.y2 < area.top)
        || (line.y > area.bottom && line.y2 > area.bottom));
    let center = ((line.x + line.x2) / 2.0, (line.y + line.y2) / 2.0);
    if inside {
        let (x, y) = limit_point_to_area((line.x, line.y), (line.x2, line.y2), &area);
        let (x2, y2) = limit_point_to_area((line.x2, line.y2), (line.x, line.y), &area);
        line = Rect { x, y, x2, y2 };
    }
    Some(LineSegment {
        points: line,
        inside,
        center,
    })
}

/// `limitPointToArea`: moves `p` along the line to `other` onto the chart area's edges.
fn limit_point_to_area(p: (f64, f64), other: (f64, f64), area: &Area) -> (f64, f64) {
    let (mut x, mut y) = p;
    // `pointInLine(p1, p2, |(edge - p1) / (p2 - p1)|)`.
    let interpolate_y = |x: f64, from: (f64, f64)| {
        let t = ((x - from.0) / (other.0 - from.0)).abs();
        from.1 + t * (other.1 - from.1)
    };
    let interpolate_x = |y: f64, from: (f64, f64)| {
        let t = ((y - from.1) / (other.1 - from.1)).abs();
        from.0 + t * (other.0 - from.0)
    };
    if x < area.left {
        y = interpolate_y(area.left, (x, y));
        x = area.left;
    }
    if x > area.right {
        y = interpolate_y(area.right, (x, y));
        x = area.right;
    }
    if y < area.top {
        x = interpolate_x(area.top, (x, y));
        y = area.top;
    }
    if y > area.bottom {
        x = interpolate_x(area.bottom, (x, y));
        y = area.bottom;
    }
    (x, y)
}

fn line_prims(
    annotation: &ChartJsAnnotation,
    line: Rect,
    arrows: Option<&AnnotationArrows>,
    control: Option<(f64, f64)>,
) -> Vec<Prim> {
    // `setBorderStyle`: no border width draws no line.
    if annotation.border_width <= 0.0 {
        return Vec::new();
    }
    let color = annotation.border_color.unwrap_or(DEFAULT_COLOR);
    let start = arrows.and_then(|arrows| arrows.start.as_ref());
    let end = arrows.and_then(|arrows| arrows.end.as_ref());
    if start.is_none() && end.is_none() && control.is_none() {
        let line_shadow = border_only(annotation.shadow);
        if annotation.border_dash.is_empty() {
            return shadowed(
                vec![Prim::Line {
                    x1: line.x,
                    y1: line.y,
                    x2: line.x2,
                    y2: line.y2,
                    stroke: color,
                    stroke_width: annotation.border_width,
                    dash: Vec::new(),
                }],
                &line_shadow,
            );
        }
        return shadowed(
            vec![Prim::StyledPath {
                d: format!(
                    "M {} {} L {} {}",
                    fmt_num(line.x),
                    fmt_num(line.y),
                    fmt_num(line.x2),
                    fmt_num(line.y2)
                ),
                stroke: color,
                stroke_width: annotation.border_width,
                dash: annotation.border_dash.clone(),
                dash_offset: annotation.border_dash_offset,
            }],
            &line_shadow,
        );
    }
    let length = (line.x2 - line.x).hypot(line.y2 - line.y);
    let start_adjust = arrow_adjust(annotation, start);
    let end_adjust = arrow_adjust(annotation, end);
    let mut prims = Vec::new();
    // Where each head's prims start, with its shadows; the line's own come first.
    let mut heads: Vec<(usize, AnnotationShadow)> = Vec::new();
    let stroke = |d: String, prims: &mut Vec<Prim>| {
        prims.push(Prim::StyledPath {
            d,
            stroke: color,
            stroke_width: annotation.border_width,
            dash: annotation.border_dash.clone(),
            dash_offset: annotation.border_dash_offset,
        });
    };
    match control {
        Some(cp) => {
            // `drawCurve`: a quadratic curve from `startAdjust` to `endAdjust` along it,
            // the heads turned to its ends' tangents.
            let p1 = (line.x, line.y);
            let p2 = (line.x2, line.y2);
            let at = |t: f64| quadratic_point(p1, cp, p2, t);
            let tangent = |t: f64| {
                let dx = 2.0 * (1.0 - t) * (cp.0 - p1.0) + 2.0 * t * (p2.0 - cp.0);
                let dy = 2.0 * (1.0 - t) * (cp.1 - p1.1) + 2.0 * t * (p2.1 - cp.1);
                -dx.atan2(dy) + std::f64::consts::FRAC_PI_2
            };
            let (t0, t1) = (start_adjust / length, 1.0 - end_adjust / length);
            let (ps, pe) = (at(t0), at(t1));
            // `quadraticCurveTo(cp, pe)` from `ps`: a new curve that keeps the original
            // control point, written as the equivalent cubic.
            if [ps.0, ps.1, pe.0, pe.1, cp.0, cp.1]
                .iter()
                .all(|v| v.is_finite())
            {
                stroke(
                    format!(
                        "M {} {} C {} {} {} {} {} {}",
                        fmt_num(ps.0),
                        fmt_num(ps.1),
                        fmt_num(ps.0 + 2.0 / 3.0 * (cp.0 - ps.0)),
                        fmt_num(ps.1 + 2.0 / 3.0 * (cp.1 - ps.1)),
                        fmt_num(pe.0 + 2.0 / 3.0 * (cp.0 - pe.0)),
                        fmt_num(pe.1 + 2.0 / 3.0 * (cp.1 - pe.1)),
                        fmt_num(pe.0),
                        fmt_num(pe.1),
                    ),
                    &mut prims,
                );
            }
            // `drawArrowHeadOnCurve`: `drawArrowHead(ctx, 0, -adjust)` at the curve's end,
            // each between `save` and `restore`.
            let state = line_stroke(annotation);
            if let Some(head) = start {
                let angle = tangent(0.0);
                heads.push((prims.len(), head_shadow(head)));
                arrow_prims(
                    annotation,
                    head,
                    state.clone(),
                    ps,
                    angle,
                    0.0,
                    -start_adjust,
                    &mut prims,
                );
            }
            if let Some(head) = end {
                let angle = tangent(1.0) - std::f64::consts::PI;
                heads.push((prims.len(), head_shadow(head)));
                arrow_prims(
                    annotation,
                    head,
                    state,
                    pe,
                    angle,
                    0.0,
                    -end_adjust,
                    &mut prims,
                );
            }
        }
        None => {
            let angle = (line.y2 - line.y).atan2(line.x2 - line.x);
            let (sin, cos) = angle.sin_cos();
            let along = |d: f64| (line.x + d * cos, line.y + d * sin);
            let (a, b) = (along(start_adjust), along(length - end_adjust));
            if [a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
                stroke(
                    format!(
                        "M {} {} L {} {}",
                        fmt_num(a.0),
                        fmt_num(a.1),
                        fmt_num(b.0),
                        fmt_num(b.1)
                    ),
                    &mut prims,
                );
            }
            let origin = (line.x, line.y);
            // No save / restore between the two heads: an end head without a border width
            // strokes with what the start head set.
            let mut state = line_stroke(annotation);
            if let Some(head) = start {
                heads.push((prims.len(), head_shadow(head)));
                state = arrow_prims(
                    annotation,
                    head,
                    state,
                    origin,
                    angle,
                    0.0,
                    start_adjust,
                    &mut prims,
                );
            }
            if let Some(head) = end {
                heads.push((prims.len(), head_shadow(head)));
                arrow_prims(
                    annotation,
                    head,
                    state,
                    origin,
                    angle,
                    length,
                    -end_adjust,
                    &mut prims,
                );
            }
        }
    }
    let mut out = Vec::new();
    let mut parts = Vec::new();
    for (at, shadow) in heads.into_iter().rev() {
        parts.push((prims.split_off(at), shadow));
    }
    out.extend(shadowed(prims, &border_only(annotation.shadow)));
    for (part, shadow) in parts.into_iter().rev() {
        out.extend(shadowed(part, &shadow));
    }
    out
}

/// A line's stroke casts its `borderShadowColor` only.
fn border_only(shadow: AnnotationShadow) -> AnnotationShadow {
    AnnotationShadow {
        background: None,
        ..shadow
    }
}

/// `drawArrowHead`: a filled head's fill casts the background shadow and its stroke none;
/// an open head's stroke casts the border shadow.
fn head_shadow(head: &AnnotationArrowHead) -> AnnotationShadow {
    if head.fill {
        AnnotationShadow {
            border: None,
            ..head.shadow
        }
    } else {
        border_only(head.shadow)
    }
}

/// `prims` drawn with their shadows (canvas order: the fill's shadow, the fill, the
/// border's shadow, the border). Unchanged when no shadow shows.
fn shadowed(prims: Vec<Prim>, shadow: &AnnotationShadow) -> Vec<Prim> {
    if !shadow.is_drawn() || prims.is_empty() {
        return prims;
    }
    let mut fills = Vec::new();
    let mut strokes = Vec::new();
    for prim in prims {
        match prim {
            Prim::Path {
                d,
                fill,
                stroke,
                stroke_width,
            } => {
                if fill.is_some() {
                    fills.push(Prim::Path {
                        d: d.clone(),
                        fill,
                        stroke: None,
                        stroke_width: 0.0,
                    });
                }
                if stroke.is_some() && stroke_width > 0.0 {
                    strokes.push(Prim::Path {
                        d,
                        fill: None,
                        stroke,
                        stroke_width,
                    });
                }
            }
            Prim::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
                stroke_width,
            } => {
                let clear = Color { a: 0.0, ..fill };
                if fill.a > 0.0 {
                    fills.push(Prim::Circle {
                        cx,
                        cy,
                        r,
                        fill,
                        stroke: clear,
                        stroke_width: 0.0,
                    });
                }
                if stroke.a > 0.0 && stroke_width > 0.0 {
                    strokes.push(Prim::Circle {
                        cx,
                        cy,
                        r,
                        fill: clear,
                        stroke,
                        stroke_width,
                    });
                }
            }
            other => strokes.push(other),
        }
    }
    let mut out = Vec::new();
    for (color, part) in [(shadow.background, fills), (shadow.border, strokes)] {
        if part.is_empty() {
            continue;
        }
        if let Some(color) = color.filter(|color| color.a > 0.0)
            && let Some(bounds) = prims_bounds(&part)
        {
            out.push(Prim::Shadow(Box::new(Shadow {
                color,
                blur: shadow.blur,
                offset: shadow.offset,
                bounds,
                children: part.clone(),
            })));
        }
        out.extend(part);
    }
    out
}

/// A box holding everything `prims` paint: path points (control points and arc ends
/// grown by twice the radius included), grown by the widest stroke with room for miters.
fn prims_bounds(prims: &[Prim]) -> Option<(f64, f64, f64, f64)> {
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    let mut add = |x: f64, y: f64, grow: f64| {
        if !(x.is_finite() && y.is_finite() && grow.is_finite()) {
            return;
        }
        let (l, t, r, b) = bounds.unwrap_or((x, y, x, y));
        bounds = Some((
            l.min(x - grow),
            t.min(y - grow),
            r.max(x + grow),
            b.max(y + grow),
        ));
    };
    let path_points = |d: &str, grow: f64, add: &mut dyn FnMut(f64, f64, f64)| {
        let tokens: Vec<&str> = d.split_whitespace().collect();
        let number = |i: usize| tokens.get(i).and_then(|t| t.parse::<f64>().ok());
        let mut i = 0;
        let mut command = 'M';
        while i < tokens.len() {
            if let Some(c) = tokens[i].chars().next().filter(char::is_ascii_alphabetic) {
                command = c;
                i += 1;
                if c == 'Z' || c == 'z' {
                    continue;
                }
            }
            let count = match command {
                'A' => 7,
                'C' => 6,
                'Q' => 4,
                _ => 2,
            };
            if command == 'A' {
                let radius = number(i)
                    .unwrap_or(0.0)
                    .abs()
                    .max(number(i + 1).unwrap_or(0.0).abs());
                if let (Some(x), Some(y)) = (number(i + 5), number(i + 6)) {
                    add(x, y, grow + 2.0 * radius);
                }
            } else {
                for k in (0..count).step_by(2) {
                    if let (Some(x), Some(y)) = (number(i + k), number(i + k + 1)) {
                        add(x, y, grow);
                    }
                }
            }
            i += count;
        }
    };
    // Room for a miter join under the canvas limit of 10.
    let stroke_grow = |width: f64| 5.0 * width.max(0.0);
    for prim in prims {
        match prim {
            Prim::Path {
                d,
                stroke,
                stroke_width,
                ..
            } => {
                let grow = if stroke.is_some() {
                    stroke_grow(*stroke_width)
                } else {
                    0.0
                };
                path_points(d, grow, &mut add);
            }
            Prim::StyledPath {
                d, stroke_width, ..
            } => {
                path_points(d, stroke_grow(*stroke_width), &mut add);
            }
            Prim::Line {
                x1,
                y1,
                x2,
                y2,
                stroke_width,
                ..
            } => {
                add(*x1, *y1, stroke_width / 2.0);
                add(*x2, *y2, stroke_width / 2.0);
            }
            Prim::Circle {
                cx,
                cy,
                r,
                stroke_width,
                ..
            } => {
                add(*cx, *cy, r.abs() + stroke_width.max(0.0) / 2.0);
            }
            _ => {}
        }
    }
    bounds
}

/// `getLineAdjust`: how far the line stops short of a head's tip, so its border does not
/// poke out past the head's point.
fn arrow_adjust(annotation: &ChartJsAnnotation, head: Option<&AnnotationArrowHead>) -> f64 {
    let Some(head) = head else {
        return 0.0;
    };
    // `interpolateX(0, {x: length, y: width + w / 2}, {x: 0, y: w / 2})`.
    let half = annotation.border_width / 2.0;
    let t = ((0.0 - (head.width + half)) / (half - (head.width + half))).abs();
    (head.length + t * (0.0 - head.length)).abs()
}

/// The canvas stroke style: color, width, dash and dash offset.
#[derive(Clone)]
struct StrokeState {
    color: Color,
    width: f64,
    dash: Vec<f64>,
    dash_offset: f64,
}

fn line_stroke(annotation: &ChartJsAnnotation) -> StrokeState {
    StrokeState {
        color: annotation.border_color.unwrap_or(DEFAULT_COLOR),
        width: annotation.border_width,
        dash: annotation.border_dash.clone(),
        dash_offset: annotation.border_dash_offset,
    }
}

/// `drawArrowHead(ctx, offset, adjust, opts)` in the frame turned by `angle` at `origin`:
/// the sides from `|offset - length| + adjust` (±`width`) to the tip at `offset + adjust`.
/// `setBorderStyle` sets the head's own stroke only when its border width (else the
/// line's) is not 0; otherwise the canvas keeps `state`. Returns the stroke style the
/// canvas is left with.
#[allow(clippy::too_many_arguments)]
fn arrow_prims(
    annotation: &ChartJsAnnotation,
    head: &AnnotationArrowHead,
    state: StrokeState,
    origin: (f64, f64),
    angle: f64,
    offset: f64,
    adjust: f64,
    out: &mut Vec<Prim>,
) -> StrokeState {
    let head_color = head
        .border_color
        .unwrap_or(annotation.border_color.unwrap_or(DEFAULT_COLOR));
    let width = head.border_width.unwrap_or(annotation.border_width);
    let state = if width > 0.0 {
        StrokeState {
            color: head_color,
            width,
            dash: head
                .border_dash
                .clone()
                .unwrap_or_else(|| annotation.border_dash.clone()),
            dash_offset: head
                .border_dash_offset
                .unwrap_or(annotation.border_dash_offset),
        }
    } else {
        state
    };
    let (sin, cos) = angle.sin_cos();
    let at = |x: f64, y: f64| (origin.0 + x * cos - y * sin, origin.1 + x * sin + y * cos);
    let back = (offset - head.length).abs() + adjust;
    let points = [
        at(back, -head.width),
        at(offset + adjust, 0.0),
        at(back, head.width),
    ];
    if !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
        return state;
    }
    let mut d = format!(
        "M {} {} L {} {} L {} {}",
        fmt_num(points[0].0),
        fmt_num(points[0].1),
        fmt_num(points[1].0),
        fmt_num(points[1].1),
        fmt_num(points[2].0),
        fmt_num(points[2].1),
    );
    if head.fill {
        d.push_str(" Z");
        // `backgroundColor || borderColor`: the head's own resolved colors.
        let fill = head
            .background_color
            .or(annotation.background_color)
            .unwrap_or(head_color);
        out.push(Prim::Path {
            d: d.clone(),
            fill: Some(fill),
            stroke: None,
            stroke_width: 0.0,
        });
    }
    out.push(Prim::StyledPath {
        d,
        stroke: state.color,
        stroke_width: state.width,
        dash: state.dash.clone(),
        dash_offset: state.dash_offset,
    });
    state
}

/// `getControlPoint`: the control point, offset from the centre of the uncut line by sizes
/// of the drawn line's length, turned with the line.
fn control_point(
    line: Rect,
    (cx, cy): (f64, f64),
    (x, y): (AnnotationSize, AnnotationSize),
) -> (f64, f64) {
    let length = (line.x2 - line.x).hypot(line.y2 - line.y);
    let (dx, dy) = (x.of(length), y.of(length));
    let (sin, cos) = (line.y2 - line.y).atan2(line.x2 - line.x).sin_cos();
    (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
}

/// `pointInCurve`.
fn quadratic_point(p1: (f64, f64), cp: (f64, f64), p2: (f64, f64), t: f64) -> (f64, f64) {
    let at =
        |a: f64, c: f64, b: f64| (1.0 - t) * (1.0 - t) * a + 2.0 * (1.0 - t) * t * c + t * t * b;
    (at(p1.0, cp.0, p2.0), at(p1.1, cp.1, p2.1))
}

/// `drawBox`: a rectangle, rounded by `radius`, filled and outlined. The path is centred on
/// `c` and rotated by `rotation` (sine, cosine).
#[allow(clippy::too_many_arguments)]
fn rounded_box(
    c: (f64, f64),
    rotation: (f64, f64),
    w: f64,
    h: f64,
    radius: f64,
    fill: Option<Color>,
    stroke: Option<(Color, f64, &[f64], f64)>,
    out: &mut Vec<Prim>,
) {
    let radius = radius.clamp(0.0, w.min(h).max(0.0) / 2.0);
    let d = frame_path(c, rotation, -w / 2.0, -h / 2.0, w, h, radius);
    let fill = fill.filter(|color| color.a > 0.0);
    match stroke {
        Some((color, width, dash, dash_offset)) if width > 0.0 && !dash.is_empty() => {
            if fill.is_some() {
                out.push(Prim::Path {
                    d: d.clone(),
                    fill,
                    stroke: None,
                    stroke_width: 0.0,
                });
            }
            out.push(Prim::StyledPath {
                d,
                stroke: color,
                stroke_width: width,
                dash: dash.to_vec(),
                dash_offset,
            });
        }
        Some((color, width, _, _)) if width > 0.0 => out.push(Prim::Path {
            d,
            fill,
            stroke: Some(color),
            stroke_width: width,
        }),
        _ => {
            if fill.is_some() {
                out.push(Prim::Path {
                    d,
                    fill,
                    stroke: None,
                    stroke_width: 0.0,
                });
            }
        }
    }
}

/// `BoxAnnotation.draw`: the box turned by `rotation` degrees around its centre.
fn box_prims(annotation: &ChartJsAnnotation, rect: Rect, rotation: f64) -> Vec<Prim> {
    let mut prims = Vec::new();
    let (w, h) = (rect.x2 - rect.x, rect.y2 - rect.y);
    rounded_box(
        ((rect.x + rect.x2) / 2.0, (rect.y + rect.y2) / 2.0),
        rotation.to_radians().sin_cos(),
        w,
        h,
        annotation.border_radius,
        Some(annotation.background_color.unwrap_or(DEFAULT_COLOR)),
        Some((
            annotation.border_color.unwrap_or(DEFAULT_COLOR),
            annotation.border_width,
            &annotation.border_dash,
            annotation.border_dash_offset,
        )),
        &mut prims,
    );
    prims
}

/// `measureLabelSize` (`calculateLabelSize`): the text block, as wide as its widest line and
/// as high as its line heights together, each line in its own font, plus the text outline.
fn text_size(label: &AnnotationLabel, m: &TextMeasurer) -> (f64, f64) {
    let stroke = label.text_stroke.map_or(0.0, |(_, width)| width);
    let mut width: f64 = 0.0;
    let mut height = stroke;
    for (i, line) in label.content.iter().enumerate() {
        let font = line_font(label, i);
        width = width.max(f64::from(m.width(line, font.size as f32)) + stroke);
        height += font.line_height;
    }
    (width, height)
}

/// The font of line `i`: past the end of the list, the last one.
fn line_font(label: &AnnotationLabel, i: usize) -> &AnnotationFont {
    &label.fonts[i.min(label.fonts.len() - 1)]
}

/// `getRelativePosition`: where `position` puts something along `size`.
fn relative(size: f64, position: f64) -> f64 {
    size * position
}

/// `drawBox` + `drawLabel` of a label element whose padded frame (`w` × `h`, border
/// included) is centred on `c` and rotated by `degrees`.
fn label_prims(
    label: &AnnotationLabel,
    c: (f64, f64),
    (w, h): (f64, f64),
    degrees: f64,
    background: Option<Color>,
    border_color: Option<Color>,
    shadow: &AnnotationShadow,
) -> Vec<Prim> {
    let mut frame = Vec::new();
    let rotation = degrees.to_radians().sin_cos();
    rounded_box(
        c,
        rotation,
        w,
        h,
        label.border_radius,
        background,
        border_color.map(|color| (color, label.border_width, label.border_dash.as_slice(), 0.0)),
        &mut frame,
    );
    // `drawBox` casts the shadows; the text casts none.
    let mut prims = shadowed(frame, shadow);
    // `getLabelSize`: the text rectangle inside the padding and half the border.
    let [pad_top, _, _, pad_left] = label.padding;
    let half_border = label.border_width / 2.0;
    let left = -w / 2.0 + pad_left + half_border;
    let top = -h / 2.0 + pad_top + half_border;
    let inner_width = w - label.padding[1] - pad_left - label.border_width;
    let (x, anchor) = match label.text_align {
        LegendTextAlign::Left => (left, Anchor::Start),
        LegendTextAlign::Center => (left + inner_width / 2.0, Anchor::Middle),
        LegendTextAlign::Right => (left + inner_width, Anchor::End),
    };
    // `drawLabel`: the text starts half the outline down; each line is centred in its
    // own line height.
    let stroke = label
        .text_stroke
        .map(|(color, width)| Box::new(TextStroke { color, width }));
    let mut y = top + stroke.as_ref().map_or(0.0, |stroke| stroke.width / 2.0);
    let mut lines = Vec::with_capacity(label.content.len());
    for (i, line) in label.content.iter().enumerate() {
        let font = line_font(label, i);
        let (px, py) = place(c, rotation, x, y + font.line_height / 2.0);
        y += font.line_height;
        lines.push(StyledText {
            x: px,
            y: py,
            size: font.size,
            anchor,
            fill: label.colors[i.min(label.colors.len() - 1)],
            content: line.clone(),
            rotate_deg: (degrees != 0.0).then_some(degrees),
            baseline: TextBaseline::Middle,
            font_family: font.family.clone(),
            font_weight: font.weight.clone(),
            font_style: font.style.clone(),
            stroke: stroke.clone(),
            shadow: None,
        });
    }
    // `drawLabel` strokes every line before it fills any, so a later outline never covers
    // an earlier line's glyphs: with more than one line, the outlines go first on their
    // own (no fill), then the fills.
    if stroke.is_some() && lines.len() > 1 {
        for line in &lines {
            prims.push(Prim::StyledText(Box::new(StyledText {
                fill: Color {
                    a: 0.0,
                    ..line.fill
                },
                ..line.clone()
            })));
        }
        for line in &mut lines {
            line.stroke = None;
        }
    }
    prims.extend(
        lines
            .into_iter()
            .map(|line| Prim::StyledText(Box::new(line))),
    );
    prims
}

/// The label of a box (`resolveLabelElementProperties` of `BoxAnnotation`): placed inside
/// the box by `position`, without a background.
fn box_label_prims(
    annotation: &ChartJsAnnotation,
    rect: Rect,
    label: &AnnotationLabel,
    m: &TextMeasurer,
) -> Vec<Prim> {
    if label.content.is_empty() {
        return Vec::new();
    }
    let (text_w, text_h) = text_size(label, m);
    let [pad_top, pad_right, pad_bottom, pad_left] = label.padding;
    let border = annotation.border_width;
    // `calculatePosition`.
    let position =
        |start: f64, end: f64, pad_start: f64, pad_end: f64, adjust: f64, size: f64, at: f64| {
            let available = end - border - start - pad_start - pad_end - size;
            start + border / 2.0 + adjust + relative(available, at)
        };
    let x = position(
        rect.x,
        rect.x2,
        pad_left,
        pad_right,
        label.x_adjust,
        text_w,
        label.position.0.fraction(),
    );
    let y = position(
        rect.y,
        rect.y2,
        pad_top,
        pad_bottom,
        label.y_adjust,
        text_h,
        label.position.1.fraction(),
    );
    let w = text_w + pad_left + pad_right;
    let h = text_h + pad_top + pad_bottom;
    label_prims(
        label,
        (x + w / 2.0, y + h / 2.0),
        (w, h),
        label.rotation.unwrap_or(0.0),
        None,
        label.border_color,
        &label.shadow,
    )
}

/// The label of a line (`resolveLabelElementProperties` of `LineAnnotation`).
fn line_label_prims(
    line: Rect,
    control: Option<(f64, f64)>,
    label: &AnnotationLabel,
    area: &Area,
    m: &TextMeasurer,
) -> Vec<Prim> {
    if label.content.is_empty() {
        return Vec::new();
    }
    let (text_w, text_h) = text_size(label, m);
    let [pad_top, pad_right, pad_bottom, pad_left] = label.padding;
    let width = text_w + pad_left + pad_right + label.border_width;
    let height = text_h + pad_top + pad_bottom + label.border_width;
    let rotation = match label.rotation {
        Some(degrees) => degrees.to_radians(),
        None => {
            // `calculateAutoRotation`: along the line, kept upright.
            let r = (line.y2 - line.y).atan2(line.x2 - line.x);
            let half = std::f64::consts::FRAC_PI_2;
            if r > half {
                r - std::f64::consts::PI
            } else if r < -half {
                r + std::f64::consts::PI
            } else {
                r
            }
        }
    };
    let (sin, cos) = rotation.sin_cos();
    let size_w = (width * cos).abs() + (height * sin).abs();
    let size_h = (width * sin).abs() + (height * cos).abs();
    // `calculateT`.
    let space = {
        let t = line.y.min(line.y2) - area.top;
        let l = line.x.min(line.x2) - area.left;
        let b = area.bottom - line.y.max(line.y2);
        let r = area.right - line.x.max(line.x2);
        (
            l.min(r),
            t.min(b),
            if l <= r { 1.0 } else { -1.0 },
            if t <= b { 1.0 } else { -1.0 },
        )
    };
    let t_adjust = |line_w: f64, line_h: f64| {
        let (space_x, space_y, dx, dy) = space;
        let line_w = line_w * dx;
        let line_h = line_h * dy;
        let x = if line_w > 0.0 {
            (size_w / 2.0 + pad_left - space_x) / line_w
        } else {
            0.0
        };
        let y = if line_h > 0.0 {
            (size_h / 2.0 + pad_top - space_y) / line_h
        } else {
            0.0
        };
        x.max(y).clamp(0.0, 0.25)
    };
    // A line label's `position` is one value (the x of the pair).
    let t = match label.position.0 {
        AnnotationPosition::Start => t_adjust(line.x2 - line.x, line.y2 - line.y),
        AnnotationPosition::End => 1.0 - t_adjust(line.x - line.x2, line.y - line.y2),
        other => other.fraction(),
    };
    let point = match control {
        Some(cp) => quadratic_point((line.x, line.y), cp, (line.x2, line.y2), t),
        None => (
            line.x + t * (line.x2 - line.x),
            line.y + t * (line.y2 - line.y),
        ),
    };
    // `adjustLabelCoordinate`: kept inside the chart area where it fits.
    let adjust = |coordinate: f64, size: f64, min: f64, max: f64, padding: f64| {
        let half = size / 2.0;
        if size > max - min {
            return (max + min) / 2.0;
        }
        let mut coordinate = coordinate;
        if min >= coordinate - padding - half {
            coordinate = min + padding + half;
        }
        if max <= coordinate + padding + half {
            coordinate = max - padding - half;
        }
        coordinate
    };
    let center_x = adjust(point.0, size_w, area.left, area.right, pad_left) + label.x_adjust;
    let center_y = adjust(point.1, size_h, area.top, area.bottom, pad_top) + label.y_adjust;
    label_prims(
        label,
        (center_x, center_y),
        (width, height),
        rotation.to_degrees(),
        label.background_color,
        label.border_color,
        &label.shadow,
    )
}

/// A label annotation (`LabelAnnotation.resolveElementProperties`): at (`xValue`,
/// `yValue`), or in the middle of the box the min / max values span.
fn label_annotation_prims(
    annotation: &ChartJsAnnotation,
    label: &AnnotationLabel,
    scales: &Scales<'_>,
    m: &TextMeasurer,
) -> Vec<Prim> {
    if label.content.is_empty() {
        return Vec::new();
    }
    let point = if annotation.x_value.is_some() || annotation.y_value.is_some() {
        chart_point(annotation, scales)
    } else {
        match box_rect(annotation, scales) {
            Some(rect) => ((rect.x + rect.x2) / 2.0, (rect.y + rect.y2) / 2.0),
            None => return Vec::new(),
        }
    };
    let (text_w, text_h) = text_size(label, m);
    let [pad_top, pad_right, pad_bottom, pad_left] = label.padding;
    let border = annotation.border_width;
    let width = text_w + pad_left + pad_right + border;
    let height = text_h + pad_top + pad_bottom + border;
    // `measureLabelRectangle`.
    let x = point.0 - relative(width, label.position.0.fraction()) + label.x_adjust;
    let y = point.1 - relative(height, label.position.1.fraction()) + label.y_adjust;
    let label = AnnotationLabel {
        border_width: border,
        border_radius: annotation.border_radius,
        border_dash: annotation.border_dash.clone(),
        ..label.clone()
    };
    let rotation = label.rotation.unwrap_or(0.0);
    let rect = Rect {
        x,
        y,
        x2: x + width,
        y2: y + height,
    };
    // `drawCallout` comes before `drawBox`.
    let mut prims = label
        .callout
        .as_ref()
        .map(|callout| callout_prims(callout, rect, point, rotation, border))
        .unwrap_or_default();
    prims.extend(label_prims(
        &label,
        (x + width / 2.0, y + height / 2.0),
        (width, height),
        rotation,
        annotation.background_color,
        Some(annotation.border_color.unwrap_or(DEFAULT_COLOR)),
        &annotation.shadow,
    ));
    prims
}

/// `drawCallout`: a label annotation's callout from the box `rect` (unrotated, turned by
/// `rotation` degrees about its centre) to `point`. `border` is the label's border width.
fn callout_prims(
    callout: &AnnotationCallout,
    rect: Rect,
    point: (f64, f64),
    rotation: f64,
    border: f64,
) -> Vec<Prim> {
    let (width, height) = (rect.x2 - rect.x, rect.y2 - rect.y);
    let centre = ((rect.x + rect.x2) / 2.0, (rect.y + rect.y2) / 2.0);
    let (sin, cos) = rotation.to_radians().sin_cos();
    // `rotated` by `rotation` (`sign` 1) or back (`sign` -1) about the centre.
    let turn = |(x, y): (f64, f64), sign: f64| {
        let (dx, dy) = (x - centre.0, y - centre.1);
        (
            centre.0 + cos * dx - sign * sin * dy,
            centre.1 + sign * sin * dx + cos * dy,
        )
    };
    let x_start = callout.start.of(width);
    let y_start = callout.start.of(height);
    let side = callout.position.unwrap_or_else(|| {
        // `resolveCalloutAutoPosition`: the candidate nearest the point (the first on a tie,
        // as the sort is stable).
        let candidates = [
            (CalloutSide::Left, (rect.x, rect.y + y_start)),
            (CalloutSide::Bottom, (rect.x + x_start, rect.y2)),
            (CalloutSide::Top, (rect.x + x_start, rect.y)),
            (CalloutSide::Right, (rect.x2, rect.y2)),
        ];
        let mut best = (CalloutSide::Left, f64::INFINITY);
        for (side, candidate) in candidates {
            let (cx, cy) = turn(candidate, 1.0);
            let distance = (cx - point.0).hypot(cy - point.1);
            if distance < best.1 {
                best = (side, distance);
            }
        }
        best.0
    });
    // `isPointInRange`: the point, `margin` toward the box, inside it (`inLabelRange`).
    let margin = callout.margin;
    let shifted = match side {
        CalloutSide::Left => (point.0 + margin, point.1),
        CalloutSide::Right => (point.0 - margin, point.1),
        CalloutSide::Top => (point.0, point.1 + margin),
        CalloutSide::Bottom => (point.0, point.1 - margin),
    };
    let (px, py) = turn(shifted, -1.0);
    let hit = border / 2.0;
    const EPSILON: f64 = 0.001;
    if px >= rect.x - hit - EPSILON
        && px <= rect.x2 + hit + EPSILON
        && py >= rect.y - hit - EPSILON
        && py <= rect.y2 + hit + EPSILON
    {
        return Vec::new();
    }
    // `getCalloutSeparatorCoord` and `getCalloutSideCoord`.
    let adjust = margin + border / 2.0;
    let (separator, side_start, side_end) = match side {
        CalloutSide::Left | CalloutSide::Right => {
            let sx = if side == CalloutSide::Right {
                rect.x + width + adjust
            } else {
                rect.x - adjust
            };
            let along = if side == CalloutSide::Right {
                callout.side
            } else {
                -callout.side
            };
            let start = (sx, rect.y + y_start);
            (
                [(sx, rect.y), (sx, rect.y2)],
                start,
                (start.0 + along, start.1),
            )
        }
        CalloutSide::Top | CalloutSide::Bottom => {
            let sy = if side == CalloutSide::Bottom {
                rect.y + height + adjust
            } else {
                rect.y - adjust
            };
            let along = if side == CalloutSide::Bottom {
                callout.side
            } else {
                -callout.side
            };
            let start = (rect.x + x_start, sy);
            (
                [(rect.x, sy), (rect.x2, sy)],
                start,
                (start.0, start.1 + along),
            )
        }
    };
    let mut points = Vec::with_capacity(5);
    if margin > 0.0 || border == 0.0 {
        points.push(('M', turn(separator[0], 1.0)));
        points.push(('L', turn(separator[1], 1.0)));
    }
    points.push(('M', turn(side_start, 1.0)));
    points.push(('L', turn(side_end, 1.0)));
    // The last line ends at the point itself (`rotated` back, then turned with the box).
    points.push(('L', point));
    if !points
        .iter()
        .all(|(_, (x, y))| x.is_finite() && y.is_finite())
    {
        return Vec::new();
    }
    let d = points
        .iter()
        .map(|(command, (x, y))| format!("{command} {} {}", fmt_num(*x), fmt_num(*y)))
        .collect::<Vec<_>>()
        .join(" ");
    let path = Prim::StyledPath {
        d,
        stroke: callout.border_color,
        stroke_width: callout.border_width,
        dash: callout.border_dash.clone(),
        dash_offset: callout.border_dash_offset,
    };
    if (callout.border_cap, callout.border_join) == Default::default() {
        vec![path]
    } else {
        vec![Prim::StrokeStyle {
            cap: callout.border_cap,
            join: callout.border_join,
            children: vec![path],
        }]
    }
}

/// The annotation layers of a vertical bar, line or mixed chart drawn on `frame`.
pub(crate) fn draw_vertical(
    spec: &ChartSpec,
    frame: &super::common::Frame,
    m: &TextMeasurer,
) -> Layers {
    if spec.chartjs_annotations.is_empty() {
        return Layers::default();
    }
    let n = spec.categories.len().max(1);
    let index_pixel = |value: f64| match (&spec.x_positions, frame.xs.as_ref()) {
        (crate::ir::XPositions::Temporal { .. }, Some(scale)) => {
            scale.map_millis(value.clamp(i64::MIN as f64, i64::MAX as f64) as i64)
        }
        _ => {
            let first = super::common::category_x(spec, frame, 0, n);
            let spacing = super::common::category_spacing(spec, frame, n);
            // A reversed category scale runs right to left.
            let step = if spec.x_axis.band_padding.reverse {
                -spacing
            } else {
                spacing
            };
            first + value * step
        }
    };
    let value_pixels: Vec<Box<dyn Fn(f64) -> f64 + '_>> = (0..spec.value_axis_count())
        .map(|axis| {
            let (_, scale) = frame.value_axis_scale(axis);
            Box::new(move |value: f64| scale.map_unfloored(value)) as Box<dyn Fn(f64) -> f64>
        })
        .collect();
    let scales = Scales {
        index: Scale {
            pixel: &index_pixel,
            horizontal: true,
            reverse: spec.x_axis.band_padding.reverse,
        },
        values: value_pixels
            .iter()
            .enumerate()
            .map(|(axis, pixel)| Scale {
                pixel: pixel.as_ref(),
                horizontal: false,
                reverse: spec.value_axis(axis).ticks.reverse,
            })
            .collect(),
        area: Area {
            left: frame.plot_left,
            top: frame.plot_top,
            right: frame.plot_right,
            bottom: frame.plot_bottom,
        },
    };
    draw(spec, &scales, m)
}

/// The annotation layers of a horizontal bar or mixed chart: the index scale runs down
/// `index_pixel`, the value scale along `value_scale`.
pub(crate) fn draw_horizontal(
    spec: &ChartSpec,
    area: Area,
    index_pixel: &dyn Fn(f64) -> f64,
    value_scale: &crate::scale::ValueScale,
    m: &TextMeasurer,
) -> Layers {
    if spec.chartjs_annotations.is_empty() {
        return Layers::default();
    }
    let value_pixel = |value: f64| value_scale.map_unfloored(value);
    let scales = Scales {
        index: Scale {
            pixel: index_pixel,
            horizontal: false,
            reverse: spec.y_axis.band_padding.reverse,
        },
        values: vec![Scale {
            pixel: &value_pixel,
            horizontal: true,
            reverse: spec.x_axis.ticks.reverse,
        }],
        area,
    };
    draw(spec, &scales, m)
}

/// The annotation layers of a scatter or bubble chart: x values on the linear (or time)
/// x scale, y values on the y scale.
pub(crate) fn draw_points(
    spec: &ChartSpec,
    layout: &super::scatter::ScatterLayout,
    m: &TextMeasurer,
) -> Layers {
    if spec.chartjs_annotations.is_empty() {
        return Layers::default();
    }
    let x_pixel = |value: f64| layout.xs.map_unfloored(value);
    let y_pixel = |value: f64| layout.ys.map_unfloored(value);
    let scales = Scales {
        index: Scale {
            pixel: &x_pixel,
            horizontal: true,
            reverse: spec.x_axis.ticks.reverse,
        },
        values: vec![Scale {
            pixel: &y_pixel,
            horizontal: false,
            reverse: spec.y_axis.ticks.reverse,
        }],
        area: Area {
            left: layout.plot_left,
            top: layout.plot_top,
            right: layout.plot_right,
            bottom: layout.plot_bottom,
        },
    };
    draw(spec, &scales, m)
}
