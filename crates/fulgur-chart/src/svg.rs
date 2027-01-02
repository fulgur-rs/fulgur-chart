//! Scene → 決定的な SVG 文字列。座標・寸法・不透明度はすべて fmt_num を通す。

use crate::ir::Color;
use crate::num::fmt_num;
use crate::scene::{Anchor, ClipRect, LineCap, LineJoin, Prim, Scene, visit_prims};
use std::collections::HashMap;
use std::fmt::{self, Write};
use std::sync::Arc;

type ClipKey = (u64, u64, u64, u64);

pub fn render_svg(scene: &Scene, font_family: &str) -> String {
    render_svg_with_miter_limit(scene, font_family, SVG_MITER_LIMIT)
}

/// The SVG default `stroke-miterlimit`.
const SVG_MITER_LIMIT: f64 = 4.0;

/// [`render_svg`] for a chart whose strokes use `miter_limit` (Chart.js keeps the canvas
/// 10). A stroke gets a `stroke-miterlimit` only when one of its miter joins would turn
/// out differently under the SVG default 4, so every other stroke stays byte-identical.
pub fn render_svg_with_miter_limit(scene: &Scene, font_family: &str, miter_limit: f64) -> String {
    render_svg_with_miter_limit_and_max_bytes(scene, font_family, miter_limit, usize::MAX)
        .expect("writing SVG to an unlimited String")
}

struct BoundedSvgWriter {
    buf: String,
    max_bytes: usize,
}

impl Write for BoundedSvgWriter {
    fn write_str(&mut self, chunk: &str) -> fmt::Result {
        if self
            .buf
            .len()
            .checked_add(chunk.len())
            .is_none_or(|n| n > self.max_bytes)
        {
            return Err(fmt::Error);
        }
        self.buf.push_str(chunk);
        Ok(())
    }
}

/// Serialize a complete SVG or return an error before writing past the byte limit.
pub fn render_svg_with_miter_limit_and_max_bytes(
    scene: &Scene,
    font_family: &str,
    miter_limit: f64,
    max_bytes: usize,
) -> Result<String, String> {
    let mut writer = BoundedSvgWriter {
        buf: String::new(),
        max_bytes,
    };
    write_scene(&mut writer, scene, font_family, miter_limit)
        .map_err(|_| format!("SVG output exceeds max_svg_bytes ({max_bytes})"))?;
    Ok(writer.buf)
}

enum Definition<'a> {
    Path(f64, f64, &'a Color, &'a Color),
    Rect(&'a crate::scene::GradientRect),
    Shape(usize, &'a crate::ir::VegaGradient),
}

fn write_scene(
    s: &mut BoundedSvgWriter,
    scene: &Scene,
    font_family: &str,
    miter_limit: f64,
) -> fmt::Result {
    let w = fmt_num(scene.width);
    let h = fmt_num(scene.height);
    write!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    )?;

    // Preserve first-use order and the separate id spaces for gradients and clips.
    let mut defs = Vec::new();
    let mut clips = Vec::new();
    let mut clip_ids = HashMap::new();
    let mut gradients = Gradients::default();
    visit_prims(&scene.items, 0., 0., &mut |item, _, _| match item {
        Prim::GradientPath {
            x0,
            x1,
            stop0,
            stop1,
            ..
        } => defs.push(Definition::Path(*x0, *x1, stop0, stop1)),
        Prim::GradientRect(r) => defs.push(Definition::Rect(r)),
        Prim::GradientShape(shape) => {
            let index = gradients.fills.len();
            gradients
                .fills
                .entry(Arc::as_ptr(&shape.gradient))
                .or_insert_with(|| {
                    defs.push(Definition::Shape(index, &shape.gradient));
                    index
                });
        }
        Prim::ClippedPath { clip, .. }
        | Prim::ClippedCircle { clip, .. }
        | Prim::Group {
            clip: Some(clip), ..
        } => {
            clip_ids.entry(clip_key(clip)).or_insert_with(|| {
                let id = clips.len();
                clips.push(clip.as_ref());
                id
            });
        }
        _ => {}
    });
    if !defs.is_empty() || !clips.is_empty() {
        s.write_str("<defs>")?;
        let mut gi = 0;
        for def in defs {
            match def {
                Definition::Path(x0, x1, a, b) => {
                    write_linear_gradient(s, gi, (x0, 0.), (x1, 0.), [(0., a), (1., b)])?
                }
                Definition::Rect(r) => {
                    let (from, to) = r.ends();
                    write_linear_gradient(s, gi, from, to, r.offsets())?;
                }
                Definition::Shape(id, g) => {
                    write_shape_gradient(s, id, g)?;
                    continue;
                }
            }
            gi += 1;
        }
        for (id, clip) in clips.into_iter().enumerate() {
            write_clip_def(clip, id, s)?;
        }
        s.write_str("</defs>")?;
    }

    // 各プリミティブの出力は write_prim が担う。GradientPath は出現順に grad{n} を
    // 参照する必要があるため、defs パスと同じ順序で採番するカウンタを渡す。
    let mut filter_idx = 0usize;
    for item in &scene.items {
        write_prim(
            s,
            item,
            font_family,
            &mut gradients,
            &clip_ids,
            &mut filter_idx,
            miter_limit,
        )?;
    }
    s.write_str("</svg>\n")
}

/// The ids of the gradients in `<defs>`.
#[derive(Default)]
struct Gradients {
    /// How many of those with places in the drawing are used so far, in the order drawn.
    used: usize,
    /// Those that span the shapes they fill, which the shapes of a mark share.
    fills: HashMap<*const crate::ir::VegaGradient, usize>,
}

impl Gradients {
    fn take_next(&mut self) -> usize {
        self.used += 1;
        self.used - 1
    }
}

fn write_linear_gradient<'a>(
    s: &mut BoundedSvgWriter,
    idx: usize,
    (x1, y1): (f64, f64),
    (x2, y2): (f64, f64),
    stops: impl IntoIterator<Item = (f64, &'a Color)>,
) -> fmt::Result {
    let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(fmt_num);
    write!(
        s,
        r#"<linearGradient id="grad{idx}" gradientUnits="userSpaceOnUse" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">"#
    )?;
    write_gradient_stops(s, stops)?;
    s.write_str("</linearGradient>")?;
    Ok(())
}

/// A gradient between corners of the bounding box of each shape that it fills.
fn write_shape_gradient(
    s: &mut BoundedSvgWriter,
    idx: usize,
    gradient: &crate::ir::VegaGradient,
) -> fmt::Result {
    let ((x1, y1), (x2, y2)) = (gradient.from, gradient.to);
    let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(fmt_num);
    write!(
        s,
        r#"<linearGradient id="fill{idx}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">"#
    )?;
    let stops = &gradient.stops;
    write_gradient_stops(s, stops.iter().map(|(offset, color)| (*offset, color)))?;
    s.write_str("</linearGradient>")?;
    Ok(())
}

fn write_gradient_stops<'a>(
    s: &mut BoundedSvgWriter,
    stops: impl IntoIterator<Item = (f64, &'a Color)>,
) -> fmt::Result {
    for (offset, color) in stops {
        let offset = fmt_num(offset);
        let opacity = opacity_attr("stop-opacity", color.a);
        let color = color_hex(color);
        write!(
            s,
            r#"<stop offset="{offset}" stop-color="{color}"{opacity}/>"#
        )?;
    }
    Ok(())
}

fn clip_key(clip: &ClipRect) -> ClipKey {
    (
        clip.x.to_bits(),
        clip.y.to_bits(),
        clip.w.to_bits(),
        clip.h.to_bits(),
    )
}

fn write_clip_def(clip: &ClipRect, idx: usize, clip_defs: &mut BoundedSvgWriter) -> fmt::Result {
    write!(
        clip_defs,
        r#"<clipPath id="clip{idx}" clipPathUnits="userSpaceOnUse"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath>"#,
        fmt_num(clip.x),
        fmt_num(clip.y),
        fmt_num(clip.w),
        fmt_num(clip.h)
    )?;
    Ok(())
}

/// 色を小文字 `#rrggbb` に整形する。
fn color_hex(c: &Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// alpha が 1.0 未満のとき ` {name}="{value}"` を出す。1.0 以上なら空。
fn opacity_attr(name: &str, a: f32) -> String {
    if a < 1.0 {
        let v = fmt_num(a as f64);
        format!(r#" {name}="{v}""#)
    } else {
        String::new()
    }
}

fn write_prim(
    s: &mut BoundedSvgWriter,
    prim: &Prim,
    font_family: &str,
    gradients: &mut Gradients,
    clip_ids: &HashMap<ClipKey, usize>,
    filter_idx: &mut usize,
    miter_limit: f64,
) -> fmt::Result {
    match prim {
        Prim::Rect { x, y, w, h, fill } => {
            let x = fmt_num(*x);
            let y = fmt_num(*y);
            let w = fmt_num(*w);
            let h = fmt_num(*h);
            let hex = color_hex(fill);
            let op = opacity_attr("fill-opacity", fill.a);
            write!(
                s,
                r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{hex}"{op}/>"#
            )?;
        }
        Prim::Image {
            x,
            y,
            width,
            height,
            href,
        } => {
            write!(
                s,
                r#"<image x="{}" y="{}" width="{}" height="{}" href="{}"/>"#,
                fmt_num(*x),
                fmt_num(*y),
                fmt_num(*width),
                fmt_num(*height),
                xml_escape_attr(href),
            )?;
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
            let x1 = fmt_num(*x1);
            let y1 = fmt_num(*y1);
            let x2 = fmt_num(*x2);
            let y2 = fmt_num(*y2);
            let hex = color_hex(stroke);
            let sw = fmt_num(*stroke_width);
            let op = opacity_attr("stroke-opacity", stroke.a);
            // 空 Vec は実線 → stroke-dasharray を省略(既存出力と後方互換)。
            let dash_attr = Dash(dash, false);
            write!(
                s,
                r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{hex}" stroke-width="{sw}"{op}{dash_attr}/>"#
            )?;
        }
        Prim::Polyline {
            points,
            stroke,
            stroke_width,
        } => {
            let pts = Points(points);
            let hex = color_hex(stroke);
            let sw = fmt_num(*stroke_width);
            let op = opacity_attr("stroke-opacity", stroke.a);
            let ml = miter_limit_attr(
                miter_limit,
                *stroke_width,
                polyline_joins(points.iter().copied()),
            );
            write!(
                s,
                r#"<polyline points="{pts}" fill="none" stroke="{hex}" stroke-width="{sw}"{op}{ml}/>"#
            )?;
        }
        Prim::StyledPolyline {
            points,
            stroke,
            stroke_width,
            dash,
            dash_offset,
        } => {
            let pts = Points(points);
            let hex = color_hex(stroke);
            let sw = fmt_num(*stroke_width);
            let op = opacity_attr("stroke-opacity", stroke.a);
            let joined = Dash(dash, true);
            let offset = if *dash_offset == 0.0 {
                String::new()
            } else {
                format!(r#" stroke-dashoffset="{}""#, fmt_num(*dash_offset))
            };
            let ml = miter_limit_attr(
                miter_limit,
                *stroke_width,
                polyline_joins(points.iter().copied()),
            );
            write!(
                s,
                r#"<polyline points="{pts}" fill="none" stroke="{hex}" stroke-width="{sw}"{op}{joined}{offset}{ml}/>"#
            )?;
        }
        Prim::Path {
            d,
            fill,
            stroke,
            stroke_width,
        } => {
            let fill_attr = match fill {
                Some(c) => color_hex(c),
                None => "none".to_string(),
            };
            let stroke_attr = match stroke {
                Some(c) => color_hex(c),
                None => "none".to_string(),
            };
            let mut tail = String::new();
            if stroke.is_some() {
                let sw = fmt_num(*stroke_width);
                write!(tail, r#" stroke-width="{sw}""#)?;
            }
            if let Some(c) = fill {
                tail.push_str(&opacity_attr("fill-opacity", c.a));
            }
            if let Some(c) = stroke {
                tail.push_str(&opacity_attr("stroke-opacity", c.a));
                tail.push_str(&miter_limit_attr(miter_limit, *stroke_width, path_joins(d)));
            }
            let d = xml_escape_attr(d);
            write!(
                s,
                r#"<path d="{d}" fill="{fill_attr}" stroke="{stroke_attr}"{tail}/>"#
            )?;
        }
        Prim::ClippedPath {
            d,
            fill,
            stroke,
            stroke_width,
            clip,
        } => {
            let key = clip_key(clip);
            let clip_id = clip_ids.get(&key).expect("clipped path definition");
            let fill_attr = fill
                .as_ref()
                .map(color_hex)
                .unwrap_or_else(|| "none".to_string());
            let stroke_attr = stroke
                .as_ref()
                .map(color_hex)
                .unwrap_or_else(|| "none".to_string());
            let mut tail = format!(r#" clip-path="url(#clip{clip_id})""#);
            if stroke.is_some() {
                write!(tail, r#" stroke-width="{}""#, fmt_num(*stroke_width))?;
            }
            if let Some(color) = fill {
                tail.push_str(&opacity_attr("fill-opacity", color.a));
            }
            if let Some(color) = stroke {
                tail.push_str(&opacity_attr("stroke-opacity", color.a));
                tail.push_str(&miter_limit_attr(miter_limit, *stroke_width, path_joins(d)));
            }
            let d = xml_escape_attr(d);
            write!(
                s,
                r#"<path d="{d}" fill="{fill_attr}" stroke="{stroke_attr}"{tail}/>"#
            )?;
        }
        Prim::StyledPath {
            d,
            stroke,
            stroke_width,
            dash,
            dash_offset,
        } => {
            let hex = color_hex(stroke);
            let sw = fmt_num(*stroke_width);
            let op = opacity_attr("stroke-opacity", stroke.a);
            let dasharray = Dash(dash, false);
            let offset = if *dash_offset == 0.0 {
                String::new()
            } else {
                format!(r#" stroke-dashoffset="{}""#, fmt_num(*dash_offset))
            };
            let ml = miter_limit_attr(miter_limit, *stroke_width, path_joins(d));
            let d = xml_escape_attr(d);
            write!(
                s,
                r#"<path d="{d}" fill="none" stroke="{hex}" stroke-width="{sw}"{op}{dasharray}{offset}{ml}/>"#
            )?;
        }
        // GradientPath: render_svg の defs パスが出力した grad{n} を url() で参照する。
        // 採番は defs パスと同じ「出現順」で、`Gradients::take_next` で進める。
        Prim::GradientPath { d, .. } => {
            let d = xml_escape_attr(d);
            let index = gradients.take_next();
            write!(
                s,
                r#"<path d="{d}" fill="url(#grad{index})" stroke="none"/>"#
            )?;
        }
        Prim::GradientRect(rect) => {
            let [x, y, w, h] = [rect.x, rect.y, rect.w, rect.h].map(fmt_num);
            let index = gradients.take_next();
            write!(
                s,
                r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="url(#grad{index})"/>"#
            )?;
        }
        Prim::EvenOddPath { d, fill } => {
            let d = xml_escape_attr(d);
            let hex = color_hex(fill);
            let opacity = opacity_attr("fill-opacity", fill.a);
            write!(
                s,
                r#"<path d="{d}" fill="{hex}"{opacity} fill-rule="evenodd"/>"#
            )?;
        }
        Prim::GradientShape(shape) => {
            let d = xml_escape_attr(&shape.d);
            let index = gradients.fills[&Arc::as_ptr(&shape.gradient)];
            let opacity = opacity_attr("fill-opacity", shape.opacity);
            write!(s, r#"<path d="{d}" fill="url(#fill{index})"{opacity}/>"#)?;
        }
        Prim::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
            stroke_width,
        } => {
            let cx = fmt_num(*cx);
            let cy = fmt_num(*cy);
            let r = fmt_num(*r);
            let fill_hex = color_hex(fill);
            write!(
                s,
                r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill_hex}""#
            )?;
            if *stroke_width > 0.0 {
                let stroke_hex = color_hex(stroke);
                let sw = fmt_num(*stroke_width);
                write!(s, r#" stroke="{stroke_hex}" stroke-width="{sw}""#)?;
            }
            s.write_str(&opacity_attr("fill-opacity", fill.a))?;
            if *stroke_width > 0.0 {
                s.write_str(&opacity_attr("stroke-opacity", stroke.a))?;
            }
            s.write_str("/>")?;
        }
        Prim::ClippedCircle {
            cx,
            cy,
            r,
            fill,
            stroke,
            stroke_width,
            clip,
        } => {
            let key = (
                clip.x.to_bits(),
                clip.y.to_bits(),
                clip.w.to_bits(),
                clip.h.to_bits(),
            );
            let clip_id = clip_ids.get(&key).expect("clipped circle definition");
            let cx = fmt_num(*cx);
            let cy = fmt_num(*cy);
            let r = fmt_num(*r);
            let fill_hex = color_hex(fill);
            write!(
                s,
                r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill_hex}" clip-path="url(#clip{clip_id})""#
            )?;
            if *stroke_width > 0.0 {
                let stroke_hex = color_hex(stroke);
                let sw = fmt_num(*stroke_width);
                write!(s, r#" stroke="{stroke_hex}" stroke-width="{sw}""#)?;
            }
            s.write_str(&opacity_attr("fill-opacity", fill.a))?;
            if *stroke_width > 0.0 {
                s.write_str(&opacity_attr("stroke-opacity", stroke.a))?;
            }
            s.write_str("/>")?;
        }
        Prim::Text {
            x,
            y,
            size,
            anchor,
            fill,
            content,
            rotate_deg,
        } => {
            let xv = fmt_num(*x);
            let yv = fmt_num(*y);
            let size = fmt_num(*size);
            let anchor = match anchor {
                Anchor::Start => "start",
                Anchor::Middle => "middle",
                Anchor::End => "end",
            };
            let hex = color_hex(fill);
            let op = opacity_attr("fill-opacity", fill.a);
            let escaped = xml_escape(content);
            // font_family は --font のフォント name table 由来(信頼できない)になり得る。
            // 二重引用符属性なので `"` を含む family 名による属性インジェクションを防ぐ。
            let fam = xml_escape_attr(font_family);
            let transform = rotate_deg
                .map(|d| format!(" transform=\"rotate({},{},{})\"", fmt_num(d), xv, yv))
                .unwrap_or_default();
            write!(
                s,
                r#"<text x="{xv}" y="{yv}"{transform} font-family="{fam}" font-size="{size}" text-anchor="{anchor}" fill="{hex}"{op}>{escaped}</text>"#
            )?;
        }
        Prim::StyledText(text) => {
            let xv = fmt_num(text.x);
            let yv = fmt_num(text.y);
            let size = fmt_num(text.size);
            let anchor = match text.anchor {
                Anchor::Start => "start",
                Anchor::Middle => "middle",
                Anchor::End => "end",
            };
            let hex = color_hex(&text.fill);
            let op = opacity_attr("fill-opacity", text.fill.a);
            let escaped = xml_escape(&text.content);
            let fam = xml_escape_attr(text.font_family.as_deref().unwrap_or(font_family));
            let weight = FontAttr("font-weight", text.font_weight.as_deref());
            let style = FontAttr("font-style", text.font_style.as_deref());
            let dominant_baseline = match text.baseline {
                crate::ir::TextBaseline::Alphabetic => String::new(),
                crate::ir::TextBaseline::Top => {
                    " dominant-baseline=\"text-before-edge\"".to_owned()
                }
                crate::ir::TextBaseline::Middle => " dominant-baseline=\"central\"".to_owned(),
                crate::ir::TextBaseline::Bottom => {
                    " dominant-baseline=\"text-after-edge\"".to_owned()
                }
            };
            let transform = text
                .rotate_deg
                .map(|d| format!(" transform=\"rotate({},{},{})\"", fmt_num(d), xv, yv))
                .unwrap_or_default();
            // Canvas strokes the text before filling it: `paint-order` keeps the fill on top.
            let stroke = text
                .stroke
                .as_deref()
                .map(|stroke| {
                    format!(
                        r#" stroke="{}"{} stroke-width="{}" stroke-linejoin="round" paint-order="stroke""#,
                        color_hex(&stroke.color),
                        opacity_attr("stroke-opacity", stroke.color.a),
                        fmt_num(stroke.width)
                    )
                })
                .unwrap_or_default();
            // A shadow is a blurred copy underneath: of the outline when there is one, else
            // of the fill. The filter region bounds the text generously in its own
            // (rotated) user space: no glyph is wider than 1.5 em.
            let outlined = text
                .stroke
                .as_deref()
                .filter(|stroke| stroke.width > 0.0 && stroke.width.is_finite());
            if let Some(shadow) = text.shadow.as_deref().filter(|shadow| {
                shadow.blur > 0.0
                    && shadow.blur.is_finite()
                    && shadow.color.a > 0.0
                    && (outlined.is_some() || text.fill.a > 0.0)
            }) {
                let sigma = shadow.blur / 2.0;
                let reach = 3.0 * sigma + outlined.map_or(0.0, |stroke| stroke.width) + text.size;
                let half_w = text.content.chars().count() as f64 * text.size * 1.5 + reach;
                let half_h = text.size * 1.5 + reach;
                let id = *filter_idx;
                *filter_idx += 1;
                write!(
                    s,
                    r#"<filter id="tshadow{id}" filterUnits="userSpaceOnUse" x="{}" y="{}" width="{}" height="{}" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="{}"/></filter>"#,
                    fmt_num(text.x - half_w),
                    fmt_num(text.y - half_h),
                    fmt_num(2.0 * half_w),
                    fmt_num(2.0 * half_h),
                    fmt_num(sigma)
                )?;
                let color = color_hex(&shadow.color);
                let paint = match outlined {
                    Some(stroke) => format!(
                        r#" fill="none" stroke="{color}"{} stroke-width="{}" stroke-linejoin="round""#,
                        opacity_attr("stroke-opacity", shadow.color.a),
                        fmt_num(stroke.width)
                    ),
                    None => format!(
                        r#" fill="{color}"{}"#,
                        opacity_attr("fill-opacity", shadow.color.a)
                    ),
                };
                write!(
                    s,
                    r#"<text x="{xv}" y="{yv}"{transform} font-family="{fam}" font-size="{size}"{weight}{style} text-anchor="{anchor}"{dominant_baseline}{paint} filter="url(#tshadow{id})">{escaped}</text>"#
                )?;
            }
            write!(
                s,
                r#"<text x="{xv}" y="{yv}"{transform} font-family="{fam}" font-size="{size}"{weight}{style} text-anchor="{anchor}"{dominant_baseline} fill="{hex}"{op}{stroke}>{escaped}</text>"#
            )?;
        }
        Prim::Group {
            translate_x,
            translate_y,
            clip,
            children,
        } => {
            let translate_x = fmt_num(*translate_x);
            let translate_y = fmt_num(*translate_y);
            write!(
                s,
                r#"<g transform="translate({translate_x} {translate_y})""#
            )?;
            if let Some(clip) = clip {
                let id = clip_ids
                    .get(&clip_key(clip))
                    .expect("group clip definition");
                write!(s, r#" clip-path="url(#clip{id})""#)?;
            }
            s.write_char('>')?;
            for child in children {
                write_prim(
                    s,
                    child,
                    font_family,
                    gradients,
                    clip_ids,
                    filter_idx,
                    miter_limit,
                )?;
            }
            s.write_str("</g>")?;
        }
        Prim::StrokeStyle {
            cap,
            join,
            children,
        } => {
            let cap = match cap {
                LineCap::Butt => "butt",
                LineCap::Round => "round",
                LineCap::Square => "square",
            };
            let join = match join {
                LineJoin::Miter => "miter",
                LineJoin::Round => "round",
                LineJoin::Bevel => "bevel",
            };
            write!(s, r#"<g stroke-linecap="{cap}" stroke-linejoin="{join}">"#)?;
            for child in children {
                write_prim(
                    s,
                    child,
                    font_family,
                    gradients,
                    clip_ids,
                    filter_idx,
                    miter_limit,
                )?;
            }
            s.write_str("</g>")?;
        }
        Prim::Shadow(shadow) => {
            let (left, top, right, bottom) = shadow.bounds;
            let (dx, dy) = shadow.offset;
            let blur = shadow.blur.max(0.0);
            let drawn = shadow.color.a > 0.0
                && [left, top, right, bottom, dx, dy, blur]
                    .iter()
                    .all(|v| v.is_finite())
                && right >= left
                && bottom >= top;
            if !drawn {
                return Ok(());
            }
            // The region holds the moved, blurred shape: three standard deviations
            // (1.5 × blur) and a pixel around it.
            let reach = 1.5 * blur + 1.0;
            let x0 = left.min(left + dx) - reach;
            let y0 = top.min(top + dy) - reach;
            let x1 = right.max(right + dx) + reach;
            let y1 = bottom.max(bottom + dy) + reach;
            let id = *filter_idx;
            *filter_idx += 1;
            write!(
                s,
                r#"<filter id="ashadow{id}" filterUnits="userSpaceOnUse" x="{}" y="{}" width="{}" height="{}" color-interpolation-filters="sRGB">"#,
                fmt_num(x0),
                fmt_num(y0),
                fmt_num(x1 - x0),
                fmt_num(y1 - y0),
            )?;
            let source = if blur > 0.0 {
                write!(
                    s,
                    r#"<feGaussianBlur in="SourceAlpha" stdDeviation="{}" result="b"/>"#,
                    fmt_num(blur / 2.0)
                )?;
                "b"
            } else {
                "SourceAlpha"
            };
            write!(
                s,
                r#"<feOffset in="{source}" dx="{}" dy="{}" result="o"/><feFlood flood-color="{}"{}/><feComposite in2="o" operator="in"/></filter><g filter="url(#ashadow{id})">"#,
                fmt_num(dx),
                fmt_num(dy),
                color_hex(&shadow.color),
                opacity_attr("flood-opacity", shadow.color.a),
            )?;
            for child in &shadow.children {
                write_prim(
                    s,
                    child,
                    font_family,
                    gradients,
                    clip_ids,
                    filter_idx,
                    miter_limit,
                )?;
            }
            s.write_str("</g>")?;
        }
    }
    Ok(())
}

/// ` stroke-miterlimit="…"` when a stroke of `stroke_width` with these joins (each the
/// unit-free directions into and out of a corner) would draw some miter join differently
/// under `miter_limit` than under the SVG default, else nothing.
fn miter_limit_attr(
    miter_limit: f64,
    stroke_width: f64,
    joins: impl IntoIterator<Item = ((f64, f64), (f64, f64))>,
) -> String {
    if miter_limit <= SVG_MITER_LIMIT || stroke_width.is_nan() || stroke_width <= 0.0 {
        return String::new();
    }
    // A miter join whose corner angle is θ is ratio 1/sin(θ/2) long, so it
    // stays a miter under limit L when cos θ ≤ 1 − 2/L², with cos θ = −a·b/(|a||b|).
    let keeps = |limit: f64, cos: f64| cos <= 1.0 - 2.0 / (limit * limit);
    let differs = joins.into_iter().any(|(a, b)| {
        let lengths = a.0.hypot(a.1) * b.0.hypot(b.1);
        if !lengths.is_finite() || lengths <= 0.0 {
            return false;
        }
        let cos = -(a.0 * b.0 + a.1 * b.1) / lengths;
        keeps(miter_limit, cos) != keeps(SVG_MITER_LIMIT, cos)
    });
    if differs {
        format!(r#" stroke-miterlimit="{}""#, fmt_num(miter_limit))
    } else {
        String::new()
    }
}

/// The corners of an open polyline, as (direction in, direction out) pairs. Repeated
/// points draw nothing, so they are skipped.
fn polyline_joins(
    points: impl Iterator<Item = (f64, f64)>,
) -> impl Iterator<Item = ((f64, f64), (f64, f64))> {
    let mut previous: Option<(f64, f64)> = None;
    let mut incoming: Option<(f64, f64)> = None;
    points.filter_map(move |point| {
        let last = previous.replace(point)?;
        let direction = (point.0 - last.0, point.1 - last.1);
        if direction == (0.0, 0.0) {
            previous = Some(last);
            return None;
        }
        incoming.replace(direction).map(|into| (into, direction))
    })
}

/// The corners of the subpaths of SVG path data, as (direction in, direction out) pairs,
/// counting the corners a `Z` closes. Curves join along their end tangents; an elliptical
/// arc ends the run of joins on both sides, and unreadable data yields what came before.
fn path_joins(d: &str) -> Vec<((f64, f64), (f64, f64))> {
    let mut joins = Vec::new();
    let mut tokens = PathTokens { rest: d };
    let mut command = None;
    let mut current = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    // Direction leaving the subpath start, and the last direction drawn.
    let mut first: Option<(f64, f64)> = None;
    let mut last: Option<(f64, f64)> = None;
    let push = |joins: &mut Vec<_>,
                first: &mut Option<(f64, f64)>,
                last: &mut Option<(f64, f64)>,
                into: (f64, f64),
                out: (f64, f64)| {
        if into == (0.0, 0.0) {
            return;
        }
        match *last {
            Some(previous) => joins.push((previous, into)),
            None => {
                if first.is_none() {
                    *first = Some(into);
                }
            }
        }
        *last = Some(out);
    };
    let nonzero = |candidates: &[(f64, f64)]| {
        candidates
            .iter()
            .copied()
            .find(|v| *v != (0.0, 0.0))
            .unwrap_or((0.0, 0.0))
    };
    loop {
        if let Some(letter) = tokens.command() {
            command = Some(letter);
        }
        let Some(letter) = command else { break };
        let relative = letter.is_ascii_lowercase();
        let base = if relative { current } else { (0.0, 0.0) };
        let point = |tokens: &mut PathTokens| -> Option<(f64, f64)> {
            Some((tokens.number()? + base.0, tokens.number()? + base.1))
        };
        match letter.to_ascii_uppercase() {
            'M' => {
                let Some(to) = point(&mut tokens) else { break };
                current = to;
                start = to;
                first = None;
                last = None;
                // Coordinates after a moveto are linetos.
                command = Some(if relative { 'l' } else { 'L' });
            }
            'L' | 'H' | 'V' => {
                let to = match letter.to_ascii_uppercase() {
                    'L' => point(&mut tokens),
                    'H' => tokens.number().map(|x| (x + base.0, current.1)),
                    _ => tokens.number().map(|y| (current.0, y + base.1)),
                };
                let Some(to) = to else { break };
                let direction = (to.0 - current.0, to.1 - current.1);
                push(&mut joins, &mut first, &mut last, direction, direction);
                current = to;
            }
            'C' | 'S' | 'Q' | 'T' => {
                // Smooth curves reflect the previous control point, which only makes
                // their start tangent continue the last direction: no corner there.
                let upper = letter.to_ascii_uppercase();
                let controls = match upper {
                    'C' => 2,
                    'S' | 'Q' => 1,
                    _ => 0,
                };
                let mut points = Vec::with_capacity(3);
                for _ in 0..=controls {
                    match point(&mut tokens) {
                        Some(p) => points.push(p),
                        None => break,
                    }
                }
                if points.len() != controls + 1 {
                    break;
                }
                let to = points[controls];
                let relative_to = |p: (f64, f64)| (p.0 - current.0, p.1 - current.1);
                let into = match upper {
                    'C' | 'Q' => nonzero(&[
                        relative_to(points[0]),
                        relative_to(points[controls.saturating_sub(1)]),
                        relative_to(to),
                    ]),
                    _ => last.unwrap_or_else(|| relative_to(to)),
                };
                let out = match upper {
                    'T' => into,
                    _ => {
                        let from = |p: (f64, f64)| (to.0 - p.0, to.1 - p.1);
                        nonzero(&[from(points[controls - 1]), from(points[0]), from(current)])
                    }
                };
                push(&mut joins, &mut first, &mut last, into, out);
                current = to;
            }
            'A' => {
                let mut ok = true;
                for _ in 0..3 {
                    ok &= tokens.number().is_some();
                }
                ok &= tokens.flag().is_some() && tokens.flag().is_some();
                let to = if ok { point(&mut tokens) } else { None };
                let Some(to) = to else { break };
                if to != current {
                    first = first.or(Some((0.0, 0.0)));
                    last = None;
                }
                current = to;
            }
            'Z' => {
                let closing = (start.0 - current.0, start.1 - current.1);
                push(&mut joins, &mut first, &mut last, closing, closing);
                if let (Some(previous), Some(out)) = (last, first)
                    && out != (0.0, 0.0)
                {
                    joins.push((previous, out));
                }
                current = start;
                first = None;
                last = None;
                command = None;
                continue;
            }
            _ => break,
        }
    }
    joins
}

/// A cursor over SVG path data.
struct PathTokens<'a> {
    rest: &'a str,
}

impl PathTokens<'_> {
    fn skip_separators(&mut self) {
        self.rest = self
            .rest
            .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    }

    /// The next command letter, if one comes next.
    fn command(&mut self) -> Option<char> {
        self.skip_separators();
        let letter = self.rest.chars().next().filter(char::is_ascii_alphabetic)?;
        if matches!(letter, 'e' | 'E') {
            return None;
        }
        self.rest = &self.rest[1..];
        Some(letter)
    }

    fn number(&mut self) -> Option<f64> {
        self.skip_separators();
        let bytes = self.rest.as_bytes();
        let mut end = 0;
        if matches!(bytes.first(), Some(b'+' | b'-')) {
            end += 1;
        }
        let mut dot = false;
        while let Some(&b) = bytes.get(end) {
            if b.is_ascii_digit() || (b == b'.' && !dot) {
                dot |= b == b'.';
                end += 1;
            } else {
                break;
            }
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let mut exp = end + 1;
            if matches!(bytes.get(exp), Some(b'+' | b'-')) {
                exp += 1;
            }
            if bytes.get(exp).is_some_and(u8::is_ascii_digit) {
                end = exp;
                while bytes.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
            }
        }
        let value = self.rest[..end].parse::<f64>().ok()?;
        self.rest = &self.rest[end..];
        Some(value)
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip_separators();
        let flag = match self.rest.as_bytes().first()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.rest = &self.rest[1..];
        Some(flag)
    }
}

// Format variable-length values directly into the output, including XML entities.
struct Escaped<'a>(&'a str, bool);
fn xml_escape(s: &str) -> Escaped<'_> {
    Escaped(s, false)
}
fn xml_escape_attr(s: &str) -> Escaped<'_> {
    Escaped(s, true)
}
impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut start = 0;
        for (i, ch) in self.0.char_indices() {
            let entity = match ch {
                '&' => "&amp;",
                '<' => "&lt;",
                '>' => "&gt;",
                '"' if self.1 => "&quot;",
                _ => continue,
            };
            f.write_str(&self.0[start..i])?;
            f.write_str(entity)?;
            start = i + 1;
        }
        f.write_str(&self.0[start..])
    }
}

struct FontAttr<'a>(&'static str, Option<&'a str>);
impl fmt::Display for FontAttr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(value) = self.1 {
            write!(f, r#" {}="{}""#, self.0, xml_escape_attr(value))?;
        }
        Ok(())
    }
}

struct Points<'a>(&'a [(f64, f64)]);
impl fmt::Display for Points<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, (x, y)) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_char(' ')?;
            }
            write!(f, "{},{}", fmt_num(*x), fmt_num(*y))?;
        }
        Ok(())
    }
}

// Styled polylines historically emit the attribute even when the list is empty.
struct Dash<'a>(&'a [f64], bool);
impl fmt::Display for Dash<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() && !self.1 {
            return Ok(());
        }
        f.write_str(" stroke-dasharray=\"")?;
        for (i, value) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_char(' ')?;
            }
            f.write_str(&fmt_num(*value))?;
        }
        f.write_char('"')
    }
}

/// Count the UTF-8 bytes written by `xml_escape_attr` without allocating the escaped value.
pub(crate) fn xml_escape_attr_len(s: &str) -> usize {
    s.chars().fold(0usize, |total, ch| {
        total.saturating_add(match ch {
            '&' => 5,
            '<' | '>' => 4,
            '"' => 6,
            _ => ch.len_utf8(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Color;
    use crate::scene::*;

    #[test]
    fn bounded_writer_rejects_whole_utf8_chunk_before_appending() {
        let mut writer = BoundedSvgWriter {
            buf: String::new(),
            max_bytes: 4,
        };
        writer.write_str("円").unwrap();
        assert!(writer.write_str("ab").is_err());
        assert_eq!(writer.buf, "円");
        writer.write_char('!').unwrap();
        assert_eq!(writer.buf, "円!");
    }

    #[test]
    fn svg_limit_includes_definitions_nested_content_escaping_and_trailer() {
        let scene = Scene {
            width: 40.,
            height: 20.,
            items: vec![Prim::Group {
                translate_x: 1.,
                translate_y: 0.,
                clip: Some(Box::new(ClipRect {
                    x: 0.,
                    y: 0.,
                    w: 20.,
                    h: 20.,
                })),
                children: vec![Prim::Text {
                    x: 0.,
                    y: 10.,
                    anchor: Anchor::Start,
                    size: 10.,
                    fill: Color {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 1.,
                    },
                    content: "円&<>".into(),
                    rotate_deg: None,
                }],
            }],
        };
        let expected = render_svg(&scene, "A&B");
        assert!(expected.contains("円&amp;&lt;&gt;"));
        let render =
            |n| render_svg_with_miter_limit_and_max_bytes(&scene, "A&B", SVG_MITER_LIMIT, n);
        for n in [
            0,
            expected.find("clipPath").unwrap(),
            expected.find("円").unwrap() + 1,
            expected.len() - 1,
        ] {
            assert!(render(n).unwrap_err().contains("max_svg_bytes"));
        }
        assert_eq!(render(expected.len()).unwrap(), expected);
    }

    #[test]
    fn path_joins_follow_lines_curves_and_closed_corners() {
        // Lines: the corner at (10,0) and the two a Z closes.
        let joins = path_joins("M0 0 L10 0 L10 10 Z");
        assert_eq!(
            joins,
            vec![
                ((10.0, 0.0), (0.0, 10.0)),
                ((0.0, 10.0), (-10.0, -10.0)),
                ((-10.0, -10.0), (10.0, 0.0)),
            ]
        );
        // Relative and implicit linetos, H/V, and a curve joining along its tangents.
        assert_eq!(
            path_joins("m0,0 10,0 v10 C10 20 0 20 0 30"),
            vec![((10.0, 0.0), (0.0, 10.0)), ((0.0, 10.0), (0.0, 10.0))]
        );
        // Repeated points draw nothing; an arc breaks the run of joins.
        assert_eq!(
            path_joins("M0 0 L0 0 L5 0 L5 5"),
            vec![((5.0, 0.0), (0.0, 5.0))]
        );
        assert!(path_joins("M0 0 L5 0 A5 5 0 0 1 10 5 L10 10").is_empty());
        assert_eq!(
            polyline_joins([(0.0, 0.0), (1.0, 0.0), (1.0, 0.0), (1.0, 1.0)].into_iter())
                .collect::<Vec<_>>(),
            vec![((1.0, 0.0), (0.0, 1.0))]
        );
    }

    #[test]
    fn miter_limits_are_written_only_where_a_join_changes() {
        // A 20° corner: its miter (ratio ≈ 5.76) bevels under 4 but not under 10.
        let angle = 20f64.to_radians();
        let sharp = [((1.0, 0.0), (-angle.cos(), angle.sin()))];
        assert_eq!(
            miter_limit_attr(10.0, 2.0, sharp),
            r#" stroke-miterlimit="10""#
        );
        assert_eq!(miter_limit_attr(4.0, 2.0, sharp), "");
        assert_eq!(miter_limit_attr(10.0, 0.0, sharp), "");
        // A right angle is a miter under both, a 5° corner (ratio ≈ 23) a bevel under both.
        assert_eq!(miter_limit_attr(10.0, 2.0, [((1.0, 0.0), (0.0, 1.0))]), "");
        let needle = 5f64.to_radians();
        assert_eq!(
            miter_limit_attr(10.0, 2.0, [((1.0, 0.0), (-needle.cos(), needle.sin()))]),
            ""
        );
    }

    fn black() -> Color {
        Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        }
    }
    fn blue() -> Color {
        Color {
            r: 54,
            g: 162,
            b: 235,
            a: 1.0,
        }
    }

    #[test]
    fn svg_header_and_footer() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(svg.starts_with(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"50\" viewBox=\"0 0 100 50\">"
        ));
        assert!(svg.ends_with("</svg>\n"));
    }

    #[test]
    fn rect_uses_fmt_num_and_hex() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![Prim::Rect {
                x: 1.005,
                y: 2.0,
                w: 10.0,
                h: 20.0,
                fill: blue(),
            }],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(
            svg.contains(r##"<rect x="1" y="2" width="10" height="20" fill="#36a2eb"/>"##),
            "got: {svg}"
        );
    }

    #[test]
    fn rect_with_alpha_emits_fill_opacity() {
        let scene = Scene {
            width: 10.0,
            height: 10.0,
            items: vec![Prim::Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
                fill: Color {
                    r: 1,
                    g: 2,
                    b: 3,
                    a: 0.5,
                },
            }],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(
            svg.contains(r##"fill="#010203" fill-opacity="0.5"/>"##),
            "got: {svg}"
        );
    }

    #[test]
    fn text_anchor_family_and_escape() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![Prim::Text {
                x: 5.0,
                y: 10.0,
                size: 12.0,
                anchor: Anchor::Middle,
                fill: black(),
                content: "a<b & c>d".into(),
                rotate_deg: None,
            }],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(svg.contains(r#"font-family="Noto Sans JP, sans-serif""#));
        assert!(svg.contains(r#"font-size="12""#));
        assert!(svg.contains(r#"text-anchor="middle""#));
        assert!(svg.contains("a&lt;b &amp; c&gt;d</text>"));
    }

    #[test]
    fn text_anchor_start_and_end() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![
                Prim::Text {
                    x: 0.0,
                    y: 0.0,
                    size: 10.0,
                    anchor: Anchor::Start,
                    fill: black(),
                    content: "s".into(),
                    rotate_deg: None,
                },
                Prim::Text {
                    x: 0.0,
                    y: 0.0,
                    size: 10.0,
                    anchor: Anchor::End,
                    fill: black(),
                    content: "e".into(),
                    rotate_deg: None,
                },
            ],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(svg.contains(r#"text-anchor="start""#), "got: {svg}");
        assert!(svg.contains(r#"text-anchor="end""#), "got: {svg}");
    }

    #[test]
    fn line_and_polyline_and_circle() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![
                Prim::Line {
                    x1: 0.0,
                    y1: 0.0,
                    x2: 10.0,
                    y2: 20.0,
                    stroke: black(),
                    stroke_width: 1.0,
                    dash: Vec::new(),
                },
                Prim::Polyline {
                    points: vec![(0.0, 0.0), (5.0, 5.0), (10.0, 0.0)],
                    stroke: blue(),
                    stroke_width: 2.0,
                },
                Prim::Circle {
                    cx: 3.0,
                    cy: 4.0,
                    r: 2.5,
                    fill: blue(),
                    stroke: black(),
                    stroke_width: 0.0,
                },
            ],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(
            svg.contains(
                r##"<line x1="0" y1="0" x2="10" y2="20" stroke="#000000" stroke-width="1"/>"##
            ),
            "got: {svg}"
        );
        assert!(
            svg.contains(
                r##"<polyline points="0,0 5,5 10,0" fill="none" stroke="#36a2eb" stroke-width="2"/>"##
            ),
            "got: {svg}"
        );
        assert!(
            svg.contains(r##"<circle cx="3" cy="4" r="2.5" fill="#36a2eb"/>"##),
            "got: {svg}"
        );
    }

    #[test]
    fn polyline_with_stroke_alpha_emits_stroke_opacity() {
        let scene = Scene {
            width: 10.0,
            height: 10.0,
            items: vec![Prim::Polyline {
                points: vec![(0.0, 0.0), (1.0, 1.0)],
                stroke: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0.25,
                },
                stroke_width: 1.0,
            }],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(
            svg.contains(r#"stroke-width="1" stroke-opacity="0.25"/>"#),
            "got: {svg}"
        );
    }

    #[test]
    fn line_with_stroke_alpha_emits_stroke_opacity() {
        let scene = Scene {
            width: 10.0,
            height: 10.0,
            items: vec![Prim::Line {
                x1: 0.0,
                y1: 0.0,
                x2: 1.0,
                y2: 1.0,
                stroke: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0.75,
                },
                stroke_width: 2.0,
                dash: Vec::new(),
            }],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(
            svg.contains(r#"stroke-width="2" stroke-opacity="0.75"/>"#),
            "got: {svg}"
        );
    }

    #[test]
    fn clipped_path_emits_reusable_user_space_clip() {
        let scene = Scene {
            width: 40.0,
            height: 40.0,
            items: vec![Prim::ClippedPath {
                d: "M0 0 L20 0 L20 20 Z".into(),
                fill: Some(blue()),
                stroke: Some(black()),
                stroke_width: 8.0,
                clip: Box::new(crate::scene::ClipRect {
                    x: 10.0,
                    y: 12.0,
                    w: 20.0,
                    h: 18.0,
                }),
            }],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(svg.contains(
            r#"<clipPath id="clip0" clipPathUnits="userSpaceOnUse"><rect x="10" y="12" width="20" height="18"/></clipPath>"#
        ));
        assert!(svg.contains(
            r##"<path d="M0 0 L20 0 L20 20 Z" fill="#36a2eb" stroke="#000000" clip-path="url(#clip0)" stroke-width="8"/>"##
        ));
    }

    #[test]
    fn path_fill_only_and_stroke_only() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![
                Prim::Path {
                    d: "M0 0 L10 0 L10 10 Z".into(),
                    fill: Some(blue()),
                    stroke: None,
                    stroke_width: 0.0,
                },
                Prim::Path {
                    d: "M0 0 L10 10".into(),
                    fill: None,
                    stroke: Some(black()),
                    stroke_width: 3.0,
                },
            ],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(
            svg.contains(r##"<path d="M0 0 L10 0 L10 10 Z" fill="#36a2eb" stroke="none"/>"##),
            "got: {svg}"
        );
        assert!(
            svg.contains(
                r##"<path d="M0 0 L10 10" fill="none" stroke="#000000" stroke-width="3"/>"##
            ),
            "got: {svg}"
        );
    }

    #[test]
    fn path_with_both_fill_and_stroke_and_opacities() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![Prim::Path {
                d: "M0 0 L1 1".into(),
                fill: Some(Color {
                    r: 1,
                    g: 2,
                    b: 3,
                    a: 0.5,
                }),
                stroke: Some(Color {
                    r: 4,
                    g: 5,
                    b: 6,
                    a: 0.25,
                }),
                stroke_width: 2.0,
            }],
        };
        let svg = render_svg(&scene, "Noto Sans JP, sans-serif");
        assert!(
            svg.contains(
                r##"<path d="M0 0 L1 1" fill="#010203" stroke="#040506" stroke-width="2" fill-opacity="0.5" stroke-opacity="0.25"/>"##
            ),
            "got: {svg}"
        );
    }

    #[test]
    fn circle_with_stroke_emits_correct_svg() {
        let scene = Scene {
            width: 100.0,
            height: 100.0,
            items: vec![Prim::Circle {
                cx: 50.0,
                cy: 50.0,
                r: 10.0,
                fill: Color {
                    r: 153,
                    g: 102,
                    b: 255,
                    a: 0.5,
                },
                stroke: Color {
                    r: 153,
                    g: 102,
                    b: 255,
                    a: 1.0,
                },
                stroke_width: 1.0,
            }],
        };
        let svg = render_svg(&scene, "sans-serif");
        // stroke に alpha=1.0 のとき stroke-opacity は出ない
        assert!(
            svg.contains(r##"stroke="#9966ff" stroke-width="1""##),
            "stroke attrs missing or wrong: {svg}"
        );
        assert!(
            !svg.contains("stroke-opacity"),
            "stroke-opacity should be absent when alpha=1.0: {svg}"
        );
        // fill-opacity は fill の alpha=0.5 のとき出る
        assert!(
            svg.contains(r##"fill-opacity="0.5""##),
            "fill-opacity missing: {svg}"
        );
    }

    #[test]
    fn circle_with_zero_stroke_width_omits_stroke_attrs() {
        let scene = Scene {
            width: 100.0,
            height: 100.0,
            items: vec![Prim::Circle {
                cx: 10.0,
                cy: 10.0,
                r: 5.0,
                fill: Color {
                    r: 54,
                    g: 162,
                    b: 235,
                    a: 1.0,
                },
                stroke: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 1.0,
                },
                stroke_width: 0.0,
            }],
        };
        let svg = render_svg(&scene, "sans-serif");
        assert!(
            !svg.contains("stroke="),
            "stroke= should be absent when stroke_width=0: {svg}"
        );
    }

    #[test]
    fn deterministic_repeat() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![Prim::Rect {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
                fill: blue(),
            }],
        };
        assert_eq!(
            render_svg(&scene, "Noto Sans JP, sans-serif"),
            render_svg(&scene, "Noto Sans JP, sans-serif")
        );
    }

    #[test]
    fn full_output_is_byte_exact() {
        // 複数アイテムの完全出力を照合し、要素間にセパレータが入らないことと
        // ヘッダ・フッタの結合を固定する（byte-deterministic の確認）。
        let scene = Scene {
            width: 20.0,
            height: 10.0,
            items: vec![
                Prim::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 5.0,
                    h: 5.0,
                    fill: blue(),
                },
                Prim::Text {
                    x: 1.0,
                    y: 2.0,
                    size: 8.0,
                    anchor: Anchor::Start,
                    fill: black(),
                    content: "x".into(),
                    rotate_deg: None,
                },
            ],
        };
        let expected = concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 20 10">"##,
            r##"<rect x="0" y="0" width="5" height="5" fill="#36a2eb"/>"##,
            r##"<text x="1" y="2" font-family="Noto Sans JP, sans-serif" font-size="8" text-anchor="start" fill="#000000">x</text>"##,
            "</svg>\n",
        );
        assert_eq!(render_svg(&scene, "Noto Sans JP, sans-serif"), expected);
    }

    #[test]
    fn font_family_attribute_is_escaped() {
        // --font 由来の悪意ある family 名(二重引用符)が属性を破壊しないこと。
        let scene = Scene {
            width: 10.0,
            height: 10.0,
            items: vec![Prim::Text {
                x: 0.0,
                y: 0.0,
                size: 10.0,
                anchor: Anchor::Start,
                fill: black(),
                content: "x".into(),
                rotate_deg: None,
            }],
        };
        let svg = render_svg(&scene, r#"Evil" onload="boom"#);
        assert!(
            svg.contains("&quot;"),
            "二重引用符が実体参照化される: {svg}"
        );
        assert!(
            !svg.contains(r#"font-family="Evil" onload="#),
            "属性が早期終端していない: {svg}"
        );
    }

    #[test]
    fn path_data_is_attribute_escaped() {
        let evil = r#"M0 0"/><script>alert(1)</script><path d="M0 0"#;
        let d = || evil.to_string();
        let prims = [
            Prim::Path {
                d: d(),
                fill: None,
                stroke: None,
                stroke_width: 1.0,
            },
            Prim::ClippedPath {
                d: d(),
                fill: None,
                stroke: None,
                stroke_width: 1.0,
                clip: Box::new(ClipRect {
                    x: 0.0,
                    y: 0.0,
                    w: 10.0,
                    h: 10.0,
                }),
            },
            Prim::StyledPath {
                d: d(),
                stroke: black(),
                stroke_width: 1.0,
                dash: vec![],
                dash_offset: 0.0,
            },
            Prim::GradientPath {
                d: d(),
                x0: 0.0,
                x1: 10.0,
                stop0: black(),
                stop1: black(),
            },
        ];
        for prim in prims {
            let kind = format!("{prim:?}")
                .split([' ', '{'])
                .next()
                .unwrap()
                .to_string();
            let scene = Scene {
                width: 10.0,
                height: 10.0,
                items: vec![prim],
            };
            let svg = render_svg(&scene, "sans-serif");
            assert!(!svg.contains("<script>"), "{kind}: {svg}");
            assert!(svg.contains("&quot;/&gt;&lt;script&gt;"), "{kind}: {svg}");
        }
        // 通常のパスデータはそのまま。
        assert_eq!(xml_escape_attr("M0 0L10 10Z").to_string(), "M0 0L10 10Z");
    }

    #[test]
    fn escaped_attribute_length_matches_xml_escaping() {
        for value in ["", "plain", "<&>\"", "フォント& "] {
            assert_eq!(
                xml_escape_attr_len(value),
                xml_escape_attr(value).to_string().len()
            );
        }
    }

    #[test]
    fn gradient_path_emits_defs_and_url_ref() {
        let scene = Scene {
            width: 100.0,
            height: 100.0,
            items: vec![Prim::GradientPath {
                d: "M0 0L10 0L10 10Z".to_string(),
                x0: 0.0,
                x1: 10.0,
                stop0: Color {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 0.5,
                },
                stop1: Color {
                    r: 0,
                    g: 128,
                    b: 0,
                    a: 0.5,
                },
            }],
        };
        let svg = render_svg(&scene, "sans-serif");
        assert!(svg.contains("<defs>"), "must emit defs");
        assert!(
            svg.contains("<linearGradient id=\"grad0\""),
            "deterministic id"
        );
        assert!(svg.contains("gradientUnits=\"userSpaceOnUse\""));
        assert!(svg.contains("stop-color=\"#ff0000\""));
        assert!(svg.contains("stop-color=\"#008000\""));
        assert!(
            svg.contains(r##"stop-opacity="0.5""##),
            "alpha<1 stop must emit stop-opacity"
        );
        assert!(
            svg.contains(r##"fill="url(#grad0)""##),
            "path must ref gradient"
        );
    }

    #[test]
    fn gradient_path_is_byte_deterministic() {
        let scene = Scene {
            width: 50.0,
            height: 50.0,
            items: vec![Prim::GradientPath {
                d: "M0 0L5 0L5 5Z".into(),
                x0: 0.0,
                x1: 5.0,
                stop0: Color {
                    r: 1,
                    g: 2,
                    b: 3,
                    a: 1.0,
                },
                stop1: Color {
                    r: 4,
                    g: 5,
                    b: 6,
                    a: 1.0,
                },
            }],
        };
        assert_eq!(render_svg(&scene, "s"), render_svg(&scene, "s"));
    }

    #[test]
    fn line_with_dash_renders_stroke_dasharray() {
        let scene = Scene {
            width: 10.0,
            height: 10.0,
            items: vec![Prim::Line {
                x1: 0.0,
                y1: 0.0,
                x2: 10.0,
                y2: 0.0,
                stroke: black(),
                stroke_width: 1.0,
                dash: vec![4.0, 4.0],
            }],
        };
        let svg = render_svg(&scene, "sans-serif");
        assert!(
            svg.contains("stroke-dasharray"),
            "want stroke-dasharray in svg, got: {svg}"
        );
        assert!(svg.contains("4 4"), "want values 4 4, got: {svg}");
    }

    #[test]
    fn line_without_dash_omits_stroke_dasharray() {
        let scene = Scene {
            width: 10.0,
            height: 10.0,
            items: vec![Prim::Line {
                x1: 0.0,
                y1: 0.0,
                x2: 10.0,
                y2: 0.0,
                stroke: black(),
                stroke_width: 1.0,
                dash: Vec::new(),
            }],
        };
        let svg = render_svg(&scene, "sans-serif");
        assert!(
            !svg.contains("stroke-dasharray"),
            "unexpected stroke-dasharray: {svg}"
        );
    }

    #[test]
    fn text_with_rotate_deg_emits_transform() {
        let scene = Scene {
            width: 100.0,
            height: 50.0,
            items: vec![Prim::Text {
                x: 10.0,
                y: 20.0,
                size: 12.0,
                anchor: Anchor::Middle,
                fill: black(),
                content: "hello".into(),
                rotate_deg: Some(45.0),
            }],
        };
        let svg = render_svg(&scene, "sans-serif");
        assert!(
            svg.contains(r#"transform="rotate(45,10,20)""#),
            "got: {svg}"
        );
    }

    #[test]
    fn translated_group_moves_each_primitive_kind_in_svg() {
        let scene = Scene {
            width: 100.0,
            height: 80.0,
            items: vec![Prim::Group {
                translate_x: 13.0,
                translate_y: 7.0,
                clip: None,
                children: vec![
                    Prim::Rect {
                        x: 1.0,
                        y: 2.0,
                        w: 3.0,
                        h: 4.0,
                        fill: blue(),
                    },
                    Prim::Line {
                        x1: 1.0,
                        y1: 2.0,
                        x2: 3.0,
                        y2: 4.0,
                        stroke: black(),
                        stroke_width: 1.0,
                        dash: Vec::new(),
                    },
                    Prim::Polyline {
                        points: vec![(1.0, 2.0), (3.0, 4.0)],
                        stroke: blue(),
                        stroke_width: 2.0,
                    },
                    Prim::StyledPolyline {
                        points: vec![(1.0, 4.0), (3.0, 2.0)],
                        stroke: black(),
                        stroke_width: 1.0,
                        dash: vec![2.0, 1.0],
                        dash_offset: 0.5,
                    },
                    Prim::Path {
                        d: "M1 2 L3 2 L3 4 Z".into(),
                        fill: Some(blue()),
                        stroke: None,
                        stroke_width: 0.0,
                    },
                    Prim::ClippedPath {
                        d: "M1 2 L3 2 L3 4 Z".into(),
                        fill: Some(blue()),
                        stroke: None,
                        stroke_width: 0.0,
                        clip: Box::new(ClipRect {
                            x: 0.0,
                            y: 0.0,
                            w: 10.0,
                            h: 10.0,
                        }),
                    },
                    Prim::StyledPath {
                        d: "M1 2 L3 4".into(),
                        stroke: black(),
                        stroke_width: 1.0,
                        dash: vec![3.0, 2.0],
                        dash_offset: 1.0,
                    },
                    Prim::GradientPath {
                        d: "M1 2 L3 2 L3 4 Z".into(),
                        x0: 1.0,
                        x1: 3.0,
                        stop0: blue(),
                        stop1: black(),
                    },
                    Prim::Circle {
                        cx: 4.0,
                        cy: 5.0,
                        r: 2.0,
                        fill: blue(),
                        stroke: black(),
                        stroke_width: 1.0,
                    },
                    Prim::Text {
                        x: 1.0,
                        y: 20.0,
                        size: 10.0,
                        anchor: Anchor::Start,
                        fill: black(),
                        content: "text".into(),
                        rotate_deg: None,
                    },
                    Prim::StyledText(Box::new(StyledText {
                        x: 1.0,
                        y: 30.0,
                        size: 10.0,
                        anchor: Anchor::Start,
                        fill: blue(),
                        content: "styled".into(),
                        rotate_deg: None,
                        baseline: crate::ir::TextBaseline::Alphabetic,
                        font_family: Some("Test Sans".into()),
                        font_weight: Some("bold".into()),
                        font_style: Some("italic".into()),
                        stroke: None,
                        shadow: None,
                    })),
                ],
            }],
        };

        let svg = render_svg(&scene, "sans-serif");
        assert!(svg.contains(r#"<g transform="translate(13 7)">"#), "{svg}");
        assert!(
            svg.contains(r#"<rect x="1" y="2" width="3" height="4""#),
            "{svg}"
        );
        assert!(
            svg.contains(r#"<line x1="1" y1="2" x2="3" y2="4""#),
            "{svg}"
        );
        assert!(svg.contains(r#"<polyline points="1,2 3,4""#), "{svg}");
        assert!(svg.contains(r#"<path d="M1 2 L3 2 L3 4 Z""#), "{svg}");
        assert!(svg.contains(r#"<circle cx="4" cy="5" r="2""#), "{svg}");
        assert!(svg.contains(r#"<text x="1" y="20""#), "{svg}");
        assert!(svg.contains("font-family=\"Test Sans\""), "{svg}");
        assert!(svg.contains("stroke-dasharray=\"2 1\""), "{svg}");
        assert!(svg.contains("url(#grad0)"), "{svg}");
        assert!(svg.contains("</g></svg>"), "{svg}");
    }

    #[test]
    fn translated_group_moves_clipped_and_gradient_paths_in_svg() {
        let scene = Scene {
            width: 100.0,
            height: 80.0,
            items: vec![Prim::Group {
                translate_x: 13.0,
                translate_y: 7.0,
                clip: Some(Box::new(ClipRect {
                    x: 1.0,
                    y: 2.0,
                    w: 10.0,
                    h: 11.0,
                })),
                children: vec![
                    Prim::ClippedPath {
                        d: "M0 0 L5 0 L5 5 Z".into(),
                        fill: Some(blue()),
                        stroke: None,
                        stroke_width: 0.0,
                        clip: Box::new(ClipRect {
                            x: 3.0,
                            y: 4.0,
                            w: 5.0,
                            h: 6.0,
                        }),
                    },
                    Prim::GradientPath {
                        d: "M1 1 L5 1 L5 5 Z".into(),
                        x0: 1.0,
                        x1: 5.0,
                        stop0: blue(),
                        stop1: black(),
                    },
                ],
            }],
        };

        let svg = render_svg(&scene, "sans-serif");
        assert!(svg.contains(r#"<clipPath id="clip0" clipPathUnits="userSpaceOnUse"><rect x="1" y="2" width="10" height="11"/></clipPath>"#), "{svg}");
        assert!(svg.contains(r#"<clipPath id="clip1" clipPathUnits="userSpaceOnUse"><rect x="3" y="4" width="5" height="6"/></clipPath>"#), "{svg}");
        assert!(
            svg.contains(r#"<g transform="translate(13 7)" clip-path="url(#clip0)">"#),
            "{svg}"
        );
        assert!(svg.contains(r#"clip-path="url(#clip1)""#), "{svg}");
        assert!(svg.contains(r#"fill="url(#grad0)""#), "{svg}");
    }
}
