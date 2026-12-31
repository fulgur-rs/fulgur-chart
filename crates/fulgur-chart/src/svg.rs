//! Scene → 決定的な SVG 文字列。座標・寸法・不透明度はすべて fmt_num を通す。

use crate::ir::Color;
use crate::num::fmt_num;
use crate::scene::{Anchor, ClipRect, LineCap, LineJoin, Prim, Scene, visit_prims};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

type ClipKey = (u64, u64, u64, u64);

pub fn render_svg(scene: &Scene, font_family: &str) -> String {
    let mut s = String::new();
    let w = fmt_num(scene.width);
    let h = fmt_num(scene.height);
    write!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    )
    .unwrap();

    let mut grad_defs = String::new();
    let mut gi = 0usize;
    let mut clip_defs = String::new();
    let mut clip_ids = HashMap::<ClipKey, usize>::new();
    let mut gradients = Gradients::default();
    visit_prims(&scene.items, 0.0, 0.0, &mut |item, _, _| match item {
        Prim::GradientPath {
            x0,
            x1,
            stop0,
            stop1,
            ..
        } => {
            let stops = [(0.0, stop0), (1.0, stop1)];
            write_linear_gradient(&mut grad_defs, gi, (*x0, 0.0), (*x1, 0.0), stops);
            gi += 1;
        }
        Prim::GradientRect(rect) => {
            let (from, to) = rect.ends();
            write_linear_gradient(&mut grad_defs, gi, from, to, rect.offsets());
            gi += 1;
        }
        Prim::GradientShape(shape) => {
            let index = gradients.fills.len();
            gradients
                .fills
                .entry(Arc::as_ptr(&shape.gradient))
                .or_insert_with(|| {
                    write_shape_gradient(&mut grad_defs, index, &shape.gradient);
                    index
                });
        }
        Prim::ClippedPath { clip, .. } | Prim::ClippedCircle { clip, .. } => {
            add_clip_def(clip, &mut clip_ids, &mut clip_defs)
        }
        Prim::Group {
            clip: Some(clip), ..
        } => add_clip_def(clip, &mut clip_ids, &mut clip_defs),
        _ => {}
    });
    if !grad_defs.is_empty() || !clip_ids.is_empty() {
        s.push_str("<defs>");
        s.push_str(&grad_defs);
        s.push_str(&clip_defs);
        s.push_str("</defs>");
    }

    // 各プリミティブの出力は write_prim が担う。GradientPath は出現順に grad{n} を
    // 参照する必要があるため、defs パスと同じ順序で採番するカウンタを渡す。
    let mut filter_idx = 0usize;
    for item in &scene.items {
        write_prim(
            &mut s,
            item,
            font_family,
            &mut gradients,
            &clip_ids,
            &mut filter_idx,
        );
    }
    s.push_str("</svg>\n");
    s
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
    s: &mut String,
    idx: usize,
    (x1, y1): (f64, f64),
    (x2, y2): (f64, f64),
    stops: impl IntoIterator<Item = (f64, &'a Color)>,
) {
    let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(fmt_num);
    write!(
        s,
        r#"<linearGradient id="grad{idx}" gradientUnits="userSpaceOnUse" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">"#
    )
    .unwrap();
    write_gradient_stops(s, stops);
    s.push_str("</linearGradient>");
}

/// A gradient between corners of the bounding box of each shape that it fills.
fn write_shape_gradient(s: &mut String, idx: usize, gradient: &crate::ir::VegaGradient) {
    let ((x1, y1), (x2, y2)) = (gradient.from, gradient.to);
    let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(fmt_num);
    write!(
        s,
        r#"<linearGradient id="fill{idx}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">"#
    )
    .unwrap();
    let stops = &gradient.stops;
    write_gradient_stops(s, stops.iter().map(|(offset, color)| (*offset, color)));
    s.push_str("</linearGradient>");
}

fn write_gradient_stops<'a>(s: &mut String, stops: impl IntoIterator<Item = (f64, &'a Color)>) {
    for (offset, color) in stops {
        let offset = fmt_num(offset);
        let opacity = opacity_attr("stop-opacity", color.a);
        let color = color_hex(color);
        write!(
            s,
            r#"<stop offset="{offset}" stop-color="{color}"{opacity}/>"#
        )
        .unwrap();
    }
}

fn clip_key(clip: &ClipRect) -> ClipKey {
    (
        clip.x.to_bits(),
        clip.y.to_bits(),
        clip.w.to_bits(),
        clip.h.to_bits(),
    )
}

fn add_clip_def(clip: &ClipRect, clip_ids: &mut HashMap<ClipKey, usize>, clip_defs: &mut String) {
    let key = clip_key(clip);
    if clip_ids.contains_key(&key) {
        return;
    }
    let idx = clip_ids.len();
    clip_ids.insert(key, idx);
    write!(
        clip_defs,
        r#"<clipPath id="clip{idx}" clipPathUnits="userSpaceOnUse"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath>"#,
        fmt_num(clip.x),
        fmt_num(clip.y),
        fmt_num(clip.w),
        fmt_num(clip.h)
    )
    .unwrap();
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
    s: &mut String,
    prim: &Prim,
    font_family: &str,
    gradients: &mut Gradients,
    clip_ids: &HashMap<ClipKey, usize>,
    filter_idx: &mut usize,
) {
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
            )
            .unwrap();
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
            )
            .unwrap();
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
            let dash_attr = if dash.is_empty() {
                String::new()
            } else {
                let joined = dash
                    .iter()
                    .map(|v| fmt_num(*v))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(r#" stroke-dasharray="{joined}""#)
            };
            write!(
                s,
                r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{hex}" stroke-width="{sw}"{op}{dash_attr}/>"#
            )
            .unwrap();
        }
        Prim::Polyline {
            points,
            stroke,
            stroke_width,
        } => {
            let mut pts = String::new();
            for (i, (px, py)) in points.iter().enumerate() {
                if i > 0 {
                    pts.push(' ');
                }
                let px = fmt_num(*px);
                let py = fmt_num(*py);
                write!(pts, "{px},{py}").unwrap();
            }
            let hex = color_hex(stroke);
            let sw = fmt_num(*stroke_width);
            let op = opacity_attr("stroke-opacity", stroke.a);
            write!(
                s,
                r#"<polyline points="{pts}" fill="none" stroke="{hex}" stroke-width="{sw}"{op}/>"#
            )
            .unwrap();
        }
        Prim::StyledPolyline {
            points,
            stroke,
            stroke_width,
            dash,
            dash_offset,
        } => {
            let mut pts = String::new();
            for (i, (px, py)) in points.iter().enumerate() {
                if i > 0 {
                    pts.push(' ');
                }
                write!(pts, "{},{}", fmt_num(*px), fmt_num(*py)).unwrap();
            }
            let hex = color_hex(stroke);
            let sw = fmt_num(*stroke_width);
            let op = opacity_attr("stroke-opacity", stroke.a);
            let joined = dash
                .iter()
                .map(|value| fmt_num(*value))
                .collect::<Vec<_>>()
                .join(" ");
            let offset = if *dash_offset == 0.0 {
                String::new()
            } else {
                format!(r#" stroke-dashoffset="{}""#, fmt_num(*dash_offset))
            };
            write!(
                s,
                r#"<polyline points="{pts}" fill="none" stroke="{hex}" stroke-width="{sw}"{op} stroke-dasharray="{joined}"{offset}/>"#
            )
            .unwrap();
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
                write!(tail, r#" stroke-width="{sw}""#).unwrap();
            }
            if let Some(c) = fill {
                tail.push_str(&opacity_attr("fill-opacity", c.a));
            }
            if let Some(c) = stroke {
                tail.push_str(&opacity_attr("stroke-opacity", c.a));
            }
            let d = xml_escape_attr_cow(d);
            write!(
                s,
                r#"<path d="{d}" fill="{fill_attr}" stroke="{stroke_attr}"{tail}/>"#
            )
            .unwrap();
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
                write!(tail, r#" stroke-width="{}""#, fmt_num(*stroke_width)).unwrap();
            }
            if let Some(color) = fill {
                tail.push_str(&opacity_attr("fill-opacity", color.a));
            }
            if let Some(color) = stroke {
                tail.push_str(&opacity_attr("stroke-opacity", color.a));
            }
            let d = xml_escape_attr_cow(d);
            write!(
                s,
                r#"<path d="{d}" fill="{fill_attr}" stroke="{stroke_attr}"{tail}/>"#
            )
            .unwrap();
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
            let dasharray = if dash.is_empty() {
                String::new()
            } else {
                let joined = dash
                    .iter()
                    .map(|value| fmt_num(*value))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(r#" stroke-dasharray="{joined}""#)
            };
            let offset = if *dash_offset == 0.0 {
                String::new()
            } else {
                format!(r#" stroke-dashoffset="{}""#, fmt_num(*dash_offset))
            };
            let d = xml_escape_attr_cow(d);
            write!(
                s,
                r#"<path d="{d}" fill="none" stroke="{hex}" stroke-width="{sw}"{op}{dasharray}{offset}/>"#
            )
            .unwrap();
        }
        // GradientPath: render_svg の defs パスが出力した grad{n} を url() で参照する。
        // 採番は defs パスと同じ「出現順」で、`Gradients::take_next` で進める。
        Prim::GradientPath { d, .. } => {
            let d = xml_escape_attr_cow(d);
            let index = gradients.take_next();
            write!(
                s,
                r#"<path d="{d}" fill="url(#grad{index})" stroke="none"/>"#
            )
            .unwrap();
        }
        Prim::GradientRect(rect) => {
            let [x, y, w, h] = [rect.x, rect.y, rect.w, rect.h].map(fmt_num);
            let index = gradients.take_next();
            write!(
                s,
                r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="url(#grad{index})"/>"#
            )
            .unwrap();
        }
        Prim::GradientShape(shape) => {
            let d = xml_escape_attr_cow(&shape.d);
            let index = gradients.fills[&Arc::as_ptr(&shape.gradient)];
            let opacity = opacity_attr("fill-opacity", shape.opacity);
            write!(s, r#"<path d="{d}" fill="url(#fill{index})"{opacity}/>"#).unwrap();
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
            )
            .unwrap();
            if *stroke_width > 0.0 {
                let stroke_hex = color_hex(stroke);
                let sw = fmt_num(*stroke_width);
                write!(s, r#" stroke="{stroke_hex}" stroke-width="{sw}""#).unwrap();
            }
            s.push_str(&opacity_attr("fill-opacity", fill.a));
            if *stroke_width > 0.0 {
                s.push_str(&opacity_attr("stroke-opacity", stroke.a));
            }
            s.push_str("/>");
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
            )
            .unwrap();
            if *stroke_width > 0.0 {
                let stroke_hex = color_hex(stroke);
                let sw = fmt_num(*stroke_width);
                write!(s, r#" stroke="{stroke_hex}" stroke-width="{sw}""#).unwrap();
            }
            s.push_str(&opacity_attr("fill-opacity", fill.a));
            if *stroke_width > 0.0 {
                s.push_str(&opacity_attr("stroke-opacity", stroke.a));
            }
            s.push_str("/>");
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
            )
            .unwrap();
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
            let weight = text
                .font_weight
                .as_deref()
                .map(|weight| format!(" font-weight=\"{}\"", xml_escape_attr(weight)))
                .unwrap_or_default();
            let style = text
                .font_style
                .as_deref()
                .map(|style| format!(" font-style=\"{}\"", xml_escape_attr(style)))
                .unwrap_or_default();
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
                )
                .unwrap();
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
                )
                .unwrap();
            }
            write!(
                s,
                r#"<text x="{xv}" y="{yv}"{transform} font-family="{fam}" font-size="{size}"{weight}{style} text-anchor="{anchor}"{dominant_baseline} fill="{hex}"{op}{stroke}>{escaped}</text>"#
            )
            .unwrap();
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
            )
            .unwrap();
            if let Some(clip) = clip {
                let id = clip_ids
                    .get(&clip_key(clip))
                    .expect("group clip definition");
                write!(s, r#" clip-path="url(#clip{id})""#).unwrap();
            }
            s.push('>');
            for child in children {
                write_prim(s, child, font_family, gradients, clip_ids, filter_idx);
            }
            s.push_str("</g>");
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
            write!(s, r#"<g stroke-linecap="{cap}" stroke-linejoin="{join}">"#).unwrap();
            for child in children {
                write_prim(s, child, font_family, gradients, clip_ids, filter_idx);
            }
            s.push_str("</g>");
        }
    }
}

/// XML テキストエスケープ。`&` を最初に処理してから `<`、`>` の順。
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// XML 属性値用エスケープ。テキスト用に加えて二重引用符 `"` も実体参照化し、
/// 二重引用符属性の早期終端によるインジェクションを防ぐ。
fn xml_escape_attr(s: &str) -> String {
    xml_escape(s).replace('"', "&quot;")
}

/// 属性値用エスケープの借用版。パスデータのように通常はエスケープ不要な値で、
/// 特殊文字を含まないときはコピーせずにそのまま返す。`Prim::Path` 等の `d` は公開 API で
/// 任意の文字列を受け取れるため、`"` による属性の早期終端・要素注入をここで防ぐ。
fn xml_escape_attr_cow(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains(['&', '<', '>', '"']) {
        std::borrow::Cow::Owned(xml_escape_attr(s))
    } else {
        std::borrow::Cow::Borrowed(s)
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
        assert_eq!(xml_escape_attr_cow("M0 0L10 10Z"), "M0 0L10 10Z");
    }

    #[test]
    fn escaped_attribute_length_matches_xml_escaping() {
        for value in ["", "plain", "<&>\"", "フォント& "] {
            assert_eq!(xml_escape_attr_len(value), xml_escape_attr(value).len());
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
