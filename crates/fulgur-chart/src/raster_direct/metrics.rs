//! Read-only calibration pass. Enable raster-metrics and set FULGUR_RASTER_METRICS
//! to print estimated percentages to stderr. No scene contents are logged.
use super::*;
use crate::scene::{StyledText, TextShadow};
use std::collections::HashSet;

#[derive(Default, Debug)]
pub(super) struct Work {
    paint_pixels: f64,
    edge_scanlines: f64,
    edge_sort_work: f64,
    dash_segments: f64,
    shadow_blur_work: f64,
    mask_build_pixels: u64,
    text_work: f64,
    prim_work: u64,
    path_data_bytes: usize,
}

impl Work {
    fn percentages(&self) -> [(&'static str, f64); 9] {
        [
            ("paint_pixels", self.paint_pixels / 1.5e9),
            ("edge_scanlines", self.edge_scanlines / 1e8),
            ("edge_sort_work", self.edge_sort_work / 3e8),
            ("dash_segments", self.dash_segments / 1e5),
            ("shadow_blur_work", self.shadow_blur_work / 1.5e8),
            ("mask_build_pixels", self.mask_build_pixels as f64 / 1e9),
            ("text_work", self.text_work / 5e5),
            ("prim_work", self.prim_work as f64 / 1.5e6),
            (
                "path_data_bytes",
                self.path_data_bytes as f64 / (64. * 1024. * 1024.),
            ),
        ]
        .map(|(name, ratio)| (name, 100. * ratio))
    }
    #[cfg(feature = "raster-metrics")]
    pub(super) fn report(&self) {
        use std::io::Write;
        let mut out = std::io::stderr().lock();
        let _ = write!(out, "raster-metrics");
        for (name, pct) in self.percentages() {
            let _ = write!(out, " {name}={pct:.6}%");
        }
        let _ = writeln!(out);
    }
    fn blur(&mut self, area: f64, sigma: f64) {
        let weight = if sigma <= 0. {
            1.
        } else if sigma < 2. {
            2. * (2. * (3. * sigma).ceil() + 1.)
        } else {
            14.
        };
        self.shadow_blur_work += area * weight;
    }
}

type XY = (f64, f64);
#[derive(Clone, Copy)]
struct Bounds {
    lo: XY,
    hi: XY,
}
impl Bounds {
    fn expand(self, p: f64) -> Self {
        Self {
            lo: (self.lo.0 - p, self.lo.1 - p),
            hi: (self.hi.0 + p, self.hi.1 + p),
        }
    }
    fn area(self, c: Context) -> f64 {
        span(self.lo.0, self.hi.0, c.w) * span(self.lo.1, self.hi.1, c.h)
    }
}
fn span(a: f64, b: f64, limit: f64) -> f64 {
    (a.clamp(0., limit) - b.clamp(0., limit)).abs()
}

#[derive(Clone, Copy)]
struct Context {
    t: Transform,
    w: f64,
    h: f64,
    style: StrokeCapJoin,
    clipped: bool,
    parent: Option<DeviceClipBounds>,
}
impl Context {
    fn scale(self) -> f64 {
        f64::from(self.t.sx)
    }
    fn device(self, (x, y): XY) -> XY {
        (
            x * self.scale() + f64::from(self.t.tx),
            y * self.scale() + f64::from(self.t.ty),
        )
    }
    fn area(self) -> u64 {
        (self.w * self.h) as u64
    }
    fn weight(self, color: &Color) -> f64 {
        if self.clipped || color.a < 1. { 5. } else { 1. }
    }
}

#[derive(Default)]
struct Meter {
    work: Work,
    masks: HashSet<ClipMaskKey>,
    x: Histogram,
    y: Histogram,
    min_run: usize,
}

pub(super) fn measure(
    items: &[Prim],
    w: u32,
    h: u32,
    scale: f32,
    min_run: usize,
    miter_limit: f32,
) -> Work {
    let mut meter = Meter {
        min_run,
        ..Default::default()
    };
    meter.visit(
        items,
        Context {
            t: Transform::from_scale(scale, scale),
            w: w.into(),
            h: h.into(),
            style: StrokeCapJoin {
                miter_limit,
                ..Default::default()
            },
            clipped: false,
            parent: None,
        },
    );
    meter.work
}

impl Meter {
    fn mask(&mut self, c: Context, clip: &ClipRect) {
        let key = clip_mask_key(clip, c.t);
        if !self.masks.contains(&key) {
            if self.masks.len() as u64 > clip_mask_cache_extra_bytes() / c.area().max(1) {
                self.masks.clear();
            }
            self.masks.insert(key);
            self.work.mask_build_pixels = self.work.mask_build_pixels.saturating_add(c.area());
        }
        if c.clipped
            && !c
                .parent
                .zip(device_clip_bounds(clip, c.t))
                .is_some_and(|(p, b)| p.safely_contains(b))
        {
            self.work.mask_build_pixels = self.work.mask_build_pixels.saturating_add(c.area());
        }
    }
    fn visit(&mut self, items: &[Prim], c: Context) {
        let mut run_end = 0;
        let mut stamped = false;
        for (i, item) in items.iter().enumerate() {
            if i >= run_end && matches!(item, Prim::Circle { .. }) {
                let n = uniform_circle_run_len(items, i);
                run_end = i + n;
                stamped = !c.clipped && n >= self.min_run && stampable_circle(item, c.t);
            }
            let mut local = c;
            if let Prim::ClippedPath { clip, .. } | Prim::ClippedCircle { clip, .. } = item {
                self.mask(c, clip);
                local.clipped = true;
            }
            match item {
                Prim::Group {
                    translate_x,
                    translate_y,
                    clip,
                    children,
                } => {
                    self.work.prim_work += 1;
                    local.t = c.t.pre_translate(*translate_x as f32, *translate_y as f32);
                    if let Some(clip) = clip {
                        self.work.mask_build_pixels =
                            self.work.mask_build_pixels.saturating_add(c.area());
                        local.clipped = true;
                        local.parent = device_clip_bounds(clip, local.t)
                            .and_then(|b| c.parent.map_or(Some(b), |p| p.intersection(b)));
                    }
                    self.visit(children, local);
                }
                Prim::StrokeStyle {
                    children,
                    cap,
                    join,
                } => {
                    self.work.prim_work += 1;
                    local.style.cap = *cap;
                    local.style.join = *join;
                    self.visit(children, local);
                }
                Prim::Shadow(s) => {
                    self.work.prim_work += 1;
                    if let Some(b) = shadow_buffer(s, c.t, c.w, c.h) {
                        let w = b.x1 - b.x0;
                        let h = b.y1 - b.y0;
                        self.work.blur(w * h, b.sigma);
                        self.visit(
                            &s.children,
                            Context {
                                w,
                                h,
                                t: c.t.post_translate(-b.x0 as f32, -b.y0 as f32),
                                clipped: false,
                                parent: None,
                                ..c
                            },
                        );
                    }
                }
                Prim::Rect { x, y, w, h, fill } => {
                    self.rect(c, (*x, *y), (*w, *h), c.weight(fill), 1.)
                }
                Prim::GradientRect(r) => self.rect(c, (r.x, r.y), (r.w, r.h), 13., 10.),
                Prim::Circle {
                    cx,
                    cy,
                    r,
                    fill,
                    stroke,
                    stroke_width,
                }
                | Prim::ClippedCircle {
                    cx,
                    cy,
                    r,
                    fill,
                    stroke,
                    stroke_width,
                    ..
                } => {
                    self.work.prim_work += if stamped && !local.clipped { 2 } else { 8 };
                    let center = c.device((*cx, *cy));
                    let r = r * c.scale();
                    let b = Bounds {
                        lo: center,
                        hi: center,
                    }
                    .expand(r);
                    let h = span(b.lo.1, b.hi.1, c.h);
                    self.work.paint_pixels += local.weight(fill) * b.area(c).min(PI * r * r);
                    self.work.edge_scanlines += 20. * h;
                    if *stroke_width > 0. {
                        let sw = stroke_width * c.scale();
                        self.work.paint_pixels += local.weight(stroke)
                            * b.expand(sw / 2.).area(c).min(PI * sw * (2. * r + sw));
                        self.work.edge_scanlines += 40. * (h + sw.min(c.h)).max(1.);
                    }
                }
                Prim::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    stroke,
                    stroke_width,
                    dash,
                } => {
                    self.lines(
                        c,
                        &[(*x1, *y1), (*x2, *y2)],
                        Pen::new(c, stroke, *stroke_width, dash, 0.),
                    );
                }
                Prim::Polyline {
                    points,
                    stroke,
                    stroke_width,
                } => self.lines(c, points, Pen::new(c, stroke, *stroke_width, &[], 0.)),
                Prim::StyledPolyline {
                    points,
                    stroke,
                    stroke_width,
                    dash,
                    dash_offset,
                } => self.lines(
                    c,
                    points,
                    Pen::new(c, stroke, *stroke_width, dash, *dash_offset),
                ),
                Prim::Path {
                    d,
                    fill,
                    stroke,
                    stroke_width,
                }
                | Prim::ClippedPath {
                    d,
                    fill,
                    stroke,
                    stroke_width,
                    ..
                } => {
                    self.path(
                        local,
                        d,
                        fill.as_ref().map(|f| local.weight(f)),
                        stroke
                            .as_ref()
                            .filter(|_| *stroke_width > 0.)
                            .map(|s| Pen::new(local, s, *stroke_width, &[], 0.)),
                    );
                }
                Prim::StyledPath {
                    d,
                    stroke,
                    stroke_width,
                    dash,
                    dash_offset,
                } => self.path(
                    c,
                    d,
                    None,
                    Some(Pen::new(c, stroke, *stroke_width, dash, *dash_offset)),
                ),
                Prim::EvenOddPath { d, fill } => self.path(c, d, Some(c.weight(fill)), None),
                Prim::GradientPath { d, .. } => self.path(c, d, Some(13.), None),
                Prim::GradientShape(s) => self.path(c, &s.d, Some(13.), None),
                Prim::Text {
                    x,
                    y,
                    anchor,
                    fill,
                    size,
                    content,
                    rotate_deg,
                } => self.text(
                    c,
                    (*x, *y),
                    *anchor,
                    *size,
                    content,
                    *rotate_deg,
                    *fill,
                    None,
                ),
                Prim::StyledText(t) => self.text(
                    c,
                    (t.x, t.y),
                    t.anchor,
                    t.size,
                    &t.content,
                    t.rotate_deg,
                    t.fill,
                    Some(t),
                ),
                // Unsupported images are rejected before the measurement hook.
                Prim::Image { .. } => {}
            }
        }
    }
    fn rect(&mut self, c: Context, lo: XY, (w, h): XY, weight: f64, base: f64) {
        let b = Bounds {
            lo: c.device(lo),
            hi: c.device((lo.0 + w, lo.1 + h)),
        };
        self.work.prim_work += 1;
        self.work.paint_pixels += weight * b.area(c);
        self.work.edge_scanlines += 2. * base * span(b.lo.1, b.hi.1, c.h);
    }

    // Use a character envelope rather than shaping a second time. Text shadows
    // therefore use estimated ink bounds, unlike explicitly bounded group shadows.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        c: Context,
        pos: XY,
        anchor: Anchor,
        size: f64,
        content: &str,
        angle: Option<f64>,
        fill: Color,
        style: Option<&StyledText>,
    ) {
        self.work.prim_work += 4;
        let chars = content.chars().count() as f64;
        let size = size.max(0.) * c.scale();
        let bold = bold_weight(style.and_then(|t| t.font_weight.as_deref()));
        let stroke = style
            .and_then(|t| t.stroke.as_deref())
            .filter(|s| s.width > 0.);
        let sw = stroke.map_or(0., |s| s.width * c.scale());
        let mult = match (bold, stroke.is_some()) {
            (true, true) => 3.5,
            (false, false) => 1.,
            _ => 2.5,
        };
        self.work.text_work += chars * (1. + 0.5 * (size.min(c.h) + sw.min(c.h))) * mult;
        let (x, y) = c.device(pos);
        let w = chars * size;
        let h = size * 1.2;
        let left = x - match anchor {
            Anchor::Start => 0.,
            Anchor::Middle => w / 2.,
            Anchor::End => w,
        };
        let top = match style.map(|t| t.baseline) {
            Some(crate::ir::TextBaseline::Top) => y,
            Some(crate::ir::TextBaseline::Middle) => y - h / 2.,
            Some(crate::ir::TextBaseline::Bottom) => y - h,
            _ => y - size,
        };
        let b = if angle.is_some_and(|a| a % 360. != 0.) {
            Bounds {
                lo: (x, y),
                hi: (x, y),
            }
            .expand(w.hypot(h))
        } else {
            Bounds {
                lo: (left, top),
                hi: (left + w, top + h),
            }
        };
        let b = b.expand(if bold { size * 0.0175 } else { 0. });
        if fill.a > 0. {
            self.work.paint_pixels += b.area(c) * c.weight(&fill);
        }
        if let Some(s) = stroke {
            self.work.paint_pixels += b.expand(sw / 2.).area(c) * c.weight(&s.color);
        }
        if let Some(TextShadow { blur, color }) = style.and_then(|t| t.shadow.as_deref())
            && *blur > 0.
            && color.a > 0.
        {
            let sigma = blur * c.scale() / 2.;
            let reach = (3. * sigma).ceil() + 1.;
            let b = b.expand(reach + sw + size * 0.05);
            let dim = |lo: f64, hi: f64, limit: f64| {
                (hi.min(limit + reach).ceil() - lo.max(-reach).floor()).max(0.)
            };
            self.work
                .blur(dim(b.lo.0, b.hi.0, c.w) * dim(b.lo.1, b.hi.1, c.h), sigma);
        }
    }
    fn lines(&mut self, c: Context, points: &[XY], pen: Pen) {
        self.geometry(
            c,
            |emit| {
                for pair in points.windows(2) {
                    emit(pair[0], pair[1]);
                }
            },
            None,
            Some(pen),
        );
    }
    fn path(&mut self, c: Context, d: &str, fill: Option<f64>, pen: Option<Pen>) {
        self.work.path_data_bytes = self.work.path_data_bytes.saturating_add(d.len());
        if let Some(path) = parse_path_data(d) {
            self.geometry(c, |emit| walk(&path, emit), fill, pen);
        }
    }
    // Replay edges for the histogram only on large paths. Never store a copy of
    // the vertex list or materialize individual dashes.
    fn geometry(
        &mut self,
        c: Context,
        edges: impl Fn(&mut dyn FnMut(XY, XY)),
        fill: Option<f64>,
        pen: Option<Pen>,
    ) {
        let mut b = Bounds {
            lo: (f64::INFINITY, f64::INFINITY),
            hi: (f64::NEG_INFINITY, f64::NEG_INFINITY),
        };
        let mut count = 0usize;
        let mut length = 0.;
        let mut vertical = 0.;
        let mut outline = 0.;
        let sw = pen.map_or(0., |p| p.width);
        edges(&mut |a, z| {
            count += 1;
            length += distance(a, z);
            let (a, z) = (c.device(a), c.device(z));
            for (x, y) in [a, z] {
                b.lo.0 = b.lo.0.min(x);
                b.lo.1 = b.lo.1.min(y);
                b.hi.0 = b.hi.0.max(x);
                b.hi.1 = b.hi.1.max(y);
            }
            let dy = span(a.1, z.1, c.h);
            vertical += dy;
            outline += (2. * dy + sw.min(c.h)).max(1.);
        });
        if count == 0 {
            return;
        }
        let base = count as f64;
        if let Some(weight) = fill {
            self.work.paint_pixels += b.area(c) * weight;
            self.scan(c, b, &edges, base, vertical, None);
        }
        if let Some(p) = pen {
            let dashes = p.dashes(length);
            self.work.dash_segments += dashes;
            // Spread the total projected vertical distance across dash intervals.
            // The sum avoids division by zero for empty paths.
            let (n, px) = if dashes > 0. {
                (dashes, vertical + dashes * sw.min(c.h).max(1.))
            } else {
                (base, outline)
            };
            self.scan(c, b, &edges, 2. * n, px, Some(p));
            let pad = sw / 2.
                * if c.style.join == LineJoin::Miter {
                    f64::from(c.style.miter_limit.max(1.))
                } else {
                    1.
                };
            let cap_join = (base.max(dashes) + 1.) * (2. * pad).powi(2);
            self.work.paint_pixels += p.weight
                * b.expand(pad)
                    .area(c)
                    .min(length * c.scale() * sw + cap_join);
        }
    }

    fn scan(
        &mut self,
        c: Context,
        b: Bounds,
        edges: &impl Fn(&mut dyn FnMut(XY, XY)),
        n: f64,
        px: f64,
        pen: Option<Pen>,
    ) {
        self.work.prim_work += 8;
        let mut active_y = 0.;
        if n > 64. {
            let pad = pen.map_or(0., |p| p.width / 2.);
            let b = b.expand(pad);
            self.x.reset(b.lo.0, b.hi.0, c.w);
            self.y.reset(b.lo.1, b.hi.1, c.h);
            edges(&mut |a, z| {
                let weight = pen.map_or(1., |p| 2. * p.dashes(distance(a, z)).max(1.));
                let (a, z) = (c.device(a), c.device(z));
                self.x.add(a.0, z.0, pad, weight);
                self.y.add(a.1, z.1, pad, weight);
            });
            active_y = self.y.peak();
            self.work.edge_sort_work += n * active_y.min(self.x.peak());
        }
        self.work.edge_scanlines += px * (10. + active_y / 1000.);
    }
}

#[derive(Clone, Copy)]
struct Pen {
    width: f64,
    weight: f64,
    period: f64,
    intervals: f64,
}
impl Pen {
    fn new(c: Context, color: &Color, width: f64, dash: &[f64], offset: f64) -> Self {
        let mut pen = Self {
            weight: c.weight(color),
            width: width.max(0.) * c.scale(),
            period: 0.,
            intervals: 0.,
        };
        if (offset as f32).is_finite() && dash.iter().all(|v| (*v as f32).is_finite() && *v >= 0.) {
            let repeat = if dash.len().is_multiple_of(2) { 1. } else { 2. };
            pen.period = dash.iter().map(|v| f64::from(*v as f32)).sum::<f64>() * repeat;
            pen.intervals = dash.len() as f64 * repeat / 2.;
        }
        pen
    }
    fn dashes(self, length: f64) -> f64 {
        if self.period > 0. {
            (length / self.period).ceil() * self.intervals
        } else {
            0.
        }
    }
}

#[derive(Default)]
struct Histogram {
    diff: Vec<f64>,
    origin: f64,
    end: f64,
    scale: f64,
}
impl Histogram {
    fn reset(&mut self, lo: f64, hi: f64, limit: f64) {
        self.origin = lo.clamp(0., limit);
        self.end = hi.clamp(0., limit);
        let range = (self.end - self.origin).max(1.);
        let bins = range.ceil().min(2048.) as usize;
        self.diff.clear();
        self.diff.resize(bins + 1, 0.);
        self.scale = bins as f64 / range;
    }
    fn add(&mut self, a: f64, b: f64, pad: f64, weight: f64) {
        let lo = a.min(b) - pad;
        let hi = a.max(b) + pad;
        if lo > self.end || hi < self.origin {
            return;
        }
        let index = |v: f64| (((v - self.origin) * self.scale) as usize).min(self.diff.len() - 2);
        let (i, j) = (index(lo), index(hi));
        self.diff[i] += weight;
        self.diff[j + 1] -= weight;
    }
    fn peak(&self) -> f64 {
        let mut current = 0.;
        self.diff.iter().fold(0_f64, |peak, v| {
            current += v;
            peak.max(current)
        })
    }
}

fn walk(path: &tiny_skia::Path, emit: &mut dyn FnMut(XY, XY)) {
    let mut current = (0., 0.);
    let mut start = current;
    for seg in path.segments() {
        let mut line = |p| {
            emit(current, p);
            current = p;
        };
        match seg {
            PathSegment::MoveTo(p) => {
                start = point_xy(p);
                current = start;
            }
            PathSegment::LineTo(p) => line(point_xy(p)),
            PathSegment::QuadTo(a, b) => {
                line(point_xy(a));
                line(point_xy(b));
            }
            PathSegment::CubicTo(a, b, z) => {
                line(point_xy(a));
                line(point_xy(b));
                line(point_xy(z));
            }
            PathSegment::Close => line(start),
        }
    }
}

#[cfg(test)]
mod corpus;

#[cfg(test)]
mod tests {
    use super::*;
    const BLACK: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 1.,
    };
    fn sample(items: &[Prim]) -> Work {
        measure(items, 100, 80, 1., 2, 4.)
    }
    fn clip() -> Box<ClipRect> {
        Box::new(ClipRect {
            x: 0.,
            y: 0.,
            w: 10.,
            h: 10.,
        })
    }
    fn local() -> Prim {
        Prim::ClippedCircle {
            cx: 4.,
            cy: 4.,
            r: 2.,
            fill: BLACK,
            stroke: BLACK,
            stroke_width: 0.,
            clip: clip(),
        }
    }

    #[test]
    fn target_and_clip_have_different_roles() {
        let rect = Prim::Rect {
            x: 0.,
            y: 0.,
            w: 50.,
            h: 20.,
            fill: BLACK,
        };
        let plain = sample(std::slice::from_ref(&rect));
        assert_eq!(plain.paint_pixels, 1000.);
        let group = Prim::Group {
            translate_x: 75.,
            translate_y: 0.,
            clip: Some(clip()),
            children: vec![rect],
        };
        let work = sample(&[group]);
        assert_eq!(work.paint_pixels, 25. * 20. * 5.);
        assert_eq!(work.edge_scanlines, 40.);
        assert_eq!(work.mask_build_pixels, 8000);
    }
    #[test]
    fn masks_and_stamps_follow_runs() {
        let work = sample(&[local(), local()]);
        assert_eq!(work.mask_build_pixels, 8000);
        assert_eq!(work.prim_work, 16);
        let circle = Prim::Circle {
            cx: 20.,
            cy: 20.,
            r: 3.,
            fill: BLACK,
            stroke: BLACK,
            stroke_width: 0.,
        };
        assert_eq!(
            sample(&[circle.clone(), circle.clone(), local(), circle]).prim_work,
            4 + 8 + 8
        );
    }
    #[test]
    fn nested_shadow_uses_its_own_target() {
        let item = Prim::Shadow(Box::new(crate::scene::Shadow {
            color: BLACK,
            blur: 4.,
            offset: (0., 0.),
            bounds: (10., 10., 20., 20.),
            children: vec![local(), local()],
        }));
        let work = sample(&[item]);
        assert_eq!(work.mask_build_pixels, 26 * 26);
        assert_eq!(work.shadow_blur_work, 26. * 26. * 14.);
    }
    #[test]
    fn dashes_and_text_accumulate() {
        let d = "M 0 0 L 40 0";
        let path = Prim::StyledPath {
            d: d.into(),
            stroke: BLACK,
            stroke_width: 2.,
            dash: vec![5.],
            dash_offset: 0.,
        };
        let text = Prim::Text {
            x: 5.,
            y: 20.,
            size: 10.,
            anchor: Anchor::Start,
            fill: BLACK,
            content: "文字".into(),
            rotate_deg: None,
        };
        let work = sample(&[path.clone(), text, path]);
        assert_eq!(work.dash_segments, 8.);
        assert_eq!(work.path_data_bytes, 2 * d.len());
        assert_eq!(work.text_work, 12.);
        assert_eq!(work.edge_scanlines, 160.);
        assert!(work.percentages().iter().all(|(_, v)| v.is_finite()));
    }
    #[test]
    fn histogram_reuse_and_empty_ranges() {
        let mut hist = Histogram::default();
        hist.reset(0., 100., 100.);
        hist.add(0., 10., 0., 2.);
        hist.add(5., 100., 0., 1.);
        assert_eq!(hist.peak(), 3.);
        hist.reset(7., 7., 100.);
        hist.add(7., 7., 0., 1.);
        assert_eq!(hist.peak(), 1.);
    }
    #[test]
    fn long_lines_use_both_axes() {
        let line = Prim::Polyline {
            points: (0..100).map(|i| (f64::from(i), 10.)).collect(),
            stroke: BLACK,
            stroke_width: 1.,
        };
        let work = sample(&[line]);
        assert!(work.edge_sort_work > 0.);
        assert!(work.edge_sort_work < 198. * 198.);
    }
}
