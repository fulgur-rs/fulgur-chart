//! chartjs-chart-treemap 5 layout and drawing.
//!
//! The rectangles come from the plugin's own squarify (`packInto` with `Rect.map` and
//! `compareAspectRatio`), level by level: a group's children fill the group's rectangle
//! below its caption band. Each node is drawn as `TreemapElement.draw` does it: a border
//! ring, the fill, then the group caption or (when `labels.display`) the leaf label.
//! Rectangles are placed on the plugin's hidden linear scales, which round every pixel to
//! the canvas pixel grid (`alignToPixels`), then shrunk by `spacing` on each side.

use super::common::{OUTER_PAD, TEXT_BASELINE_RATIO, TITLE_BAND, TITLE_FONT};
use crate::ir::{ChartKind, ChartSpec, Color, LegendPos, TreeNode, TreemapStyle, TreemapText};
use crate::scene::{Anchor, ClipRect, Prim, Scene};
use crate::text::TextMeasurer;

/// Chart.js's default `font.lineHeight`.
const LINE_HEIGHT: f64 = 1.2;
/// Default `captions.padding` / `labels.padding`.
const TEXT_PADDING: f64 = 3.0;

/// A rectangle in layout units (pixels from the chart area's top left corner).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TreemapRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A node placed by the layout, in the plugin's flattened order.
struct Placed<'a> {
    node: &'a TreeNode,
    rect: TreemapRect,
    leaf: bool,
}

/// The plugin's `Rect`: the free part of a rectangle while rows are laid into it.
struct PackRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    ix: f64,
    iy: f64,
}

impl PackRect {
    fn iw(&self) -> f64 {
        self.w - self.ix
    }
    fn ih(&self) -> f64 {
        self.h - self.iy
    }
    /// `dir`: `true` for `'y'` (a column down the free height).
    fn along_y(&self) -> bool {
        let ih = self.ih();
        ih <= self.iw() && ih > 0.0
    }
    fn side(&self) -> f64 {
        if self.along_y() { self.ih() } else { self.iw() }
    }
    /// `Rect.map`: lays out one row and moves past it.
    fn map(&mut self, row: &[(usize, f64)], nsum: f64, out: &mut [TreemapRect]) {
        let along_y = self.along_y();
        let side = self.side();
        let w2 = side * side;
        let s2 = nsum * nsum;
        let mut max_d2 = 0.0_f64;
        let mut total_d1 = 0.0;
        for &(index, a) in row {
            // `getDims`: `!a` (0 or NaN) gives an empty rectangle.
            let (d1, d2) = if a == 0.0 || a.is_nan() {
                (0.0, 0.0)
            } else {
                let ar = w2 * a / s2;
                let d1 = (a * ar).sqrt();
                (d1, a / d1)
            };
            total_d1 += d1;
            max_d2 = max_d2.max(d2);
            let (w, h) = if along_y { (d2, d1) } else { (d1, d2) };
            out[index] = TreemapRect {
                x: self.x + self.ix,
                y: self.y + self.iy,
                w,
                h,
            };
            if along_y {
                self.iy += d1;
            } else {
                self.ix += d1;
            }
        }
        if along_y {
            self.ix += max_d2;
            self.iy -= total_d1;
        } else {
            self.iy += max_d2;
            self.ix -= total_d1;
        }
    }
}

/// The running statistics of a row (`StatArray`), over normalized areas.
#[derive(Clone, Copy)]
struct RowStat {
    sum: f64,
    nsum: f64,
    nmin: f64,
    nmax: f64,
}

impl RowStat {
    const EMPTY: Self = Self {
        sum: 0.0,
        nsum: 0.0,
        nmin: f64::INFINITY,
        nmax: f64::NEG_INFINITY,
    };
    fn with(self, value: f64, normalized: f64) -> Self {
        Self {
            sum: self.sum + value,
            nsum: self.nsum + normalized,
            nmin: self.nmin.min(normalized),
            nmax: self.nmax.max(normalized),
        }
    }
}

/// `compareAspectRatio`: whether adding to the row keeps its worst aspect ratio.
fn keeps_aspect(old: RowStat, new: RowStat, length: f64) -> bool {
    if old.sum == 0.0 {
        return true;
    }
    let os2 = old.nsum * old.nsum;
    let ns2 = new.nsum * new.nsum;
    let l2 = length * length;
    let old_ratio = (l2 * old.nmax / os2).max(os2 / (l2 * old.nmin));
    let new_ratio = (l2 * new.nmax / ns2).max(ns2 / (l2 * new.nmin));
    new_ratio <= old_ratio
}

/// `packInto`: the rectangles of `values` (already sorted) inside `rect`.
pub(crate) fn pack(values: &[f64], rect: TreemapRect) -> Vec<TreemapRect> {
    let mut out = vec![TreemapRect::default(); values.len()];
    if values.is_empty() {
        return out;
    }
    let mut free = PackRect {
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: rect.h,
        ix: 0.0,
        iy: 0.0,
    };
    let ratio = rect.w * rect.h / values.iter().sum::<f64>();
    let mut row: Vec<(usize, f64)> = Vec::new();
    let mut stat = RowStat::EMPTY;
    let mut length = free.side();
    for (index, &value) in values.iter().enumerate() {
        let normalized = value * ratio;
        let next = stat.with(value, normalized);
        if keeps_aspect(stat, next, length) {
            row.push((index, normalized));
            stat = next;
        } else {
            free.map(&row, stat.nsum, &mut out);
            length = free.side();
            row.clear();
            row.push((index, normalized));
            stat = RowStat::EMPTY.with(value, normalized);
        }
    }
    if !row.is_empty() {
        free.map(&row, stat.nsum, &mut out);
    }
    out
}

/// The nodes of one level, largest first (`sortNodes`; JavaScript's sort is stable).
fn sorted(nodes: &[TreeNode]) -> Vec<&TreeNode> {
    let mut order: Vec<&TreeNode> = nodes.iter().collect();
    order.sort_by(|a, b| b.value.total_cmp(&a.value));
    order
}

fn line_height(font: f64) -> f64 {
    font * LINE_HEIGHT
}

/// `shouldDrawCaption` for the default `containerBoxes` display mode.
fn caption_fits(display: bool, w: f64, h: f64, font: f64) -> bool {
    if !display {
        return false;
    }
    let min = line_height(font);
    let padding = (TEXT_PADDING * 2.0).min(w.min(h)).max(0.0);
    w - padding > min && h - padding > min
}

/// `layoutLevel`, collecting each level's nodes in the order `flattenNodes` lists them.
fn layout_level<'a>(
    nodes: &[&'a TreeNode],
    rect: TreemapRect,
    style: &TreemapStyle,
    font: f64,
    out: &mut Vec<Placed<'a>>,
) {
    let values: Vec<f64> = nodes.iter().map(|node| node.value).collect();
    let rects = pack(&values, rect);
    let start = out.len();
    for (node, rect) in nodes.iter().zip(&rects) {
        out.push(Placed {
            node,
            rect: *rect,
            leaf: node.children.is_empty(),
        });
    }
    // `flattenNodes` lists a level, then each node's descendants in turn.
    for index in start..start + nodes.len() {
        let Placed { node, rect, .. } = out[index];
        if node.children.is_empty() {
            continue;
        }
        let children = sorted(&node.children);
        layout_level(&children, sub_rect(rect, style, font), style, font, out);
    }
}

/// `getSubRect`: a group's rectangle less the dataset's spacing and border, and less the
/// caption band when a caption fits.
fn sub_rect(rect: TreemapRect, style: &TreemapStyle, font: f64) -> TreemapRect {
    let sp = style.layout_spacing;
    let bw_x = style.border_width.min(rect.w / 2.0).max(0.0);
    let bw_y = style.border_width.min(rect.h / 2.0).max(0.0);
    let mut sub = TreemapRect {
        x: rect.x + sp + bw_x,
        y: rect.y + sp + bw_y,
        w: rect.w - 2.0 * sp - 2.0 * bw_x,
        h: rect.h - 2.0 * sp - 2.0 * bw_y,
    };
    if caption_fits(style.captions.display, sub.w, sub.h, font) {
        let band = line_height(font) + TEXT_PADDING * 2.0;
        sub.y += band;
        sub.h -= band;
    }
    sub
}

/// JavaScript `Math.round` (halves up), as `_alignPixel` rounds. Compares the fraction
/// instead of computing `floor(value + 0.5)`, whose addition rounds up just below 0.5.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// The pixel of a value on one of the plugin's hidden scales: `start + value / range *
/// length`, rounded to the canvas grid, as `getPixelForDecimal` with `alignToPixels`.
fn pixel(value: f64, start: f64, length: f64, canvas_offset: f64) -> f64 {
    let decimal = if length != 0.0 { value / length } else { 0.0 };
    let canvas = canvas_offset + start + decimal * length;
    js_round(canvas).clamp(-32768.0, 32767.0) - canvas_offset
}

/// Shortens `text` with `...` to fit `width` (`sliceTextToFitWidth`); empty when even the
/// dots do not fit.
fn slice_to_width(text: &str, width: f64, font: f64, m: &TextMeasurer) -> String {
    let measure = |text: &str| m.width(text, font as f32) as f64;
    if measure("...") >= width {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lower, mut upper) = (1usize, chars.len());
    while lower <= upper {
        let mid = (lower + upper) / 2;
        let candidate: String = chars[..mid].iter().collect();
        if measure(&candidate) + measure("...") > width {
            upper = mid - 1;
        } else {
            lower = mid + 1;
        }
    }
    let kept: String = chars[..lower.saturating_sub(1)].iter().collect();
    if kept.is_empty() { kept } else { kept + "..." }
}

fn text_prim(x: f64, middle: f64, font: f64, anchor: Anchor, color: Color, text: String) -> Prim {
    Prim::Text {
        x,
        y: middle + font * TEXT_BASELINE_RATIO,
        size: font,
        anchor,
        fill: color,
        content: text,
        rotate_deg: None,
    }
}

/// Text clipped to the rectangle less `padding` on the sides and `clip_y` at the top and
/// bottom (`clipToPadding`).
fn clipped(rect: TreemapRect, padding: f64, clip_y: f64, children: Vec<Prim>) -> Prim {
    let x = padding.max(0.0);
    let y = clip_y.max(0.0);
    Prim::Group {
        translate_x: 0.0,
        translate_y: 0.0,
        clip: Some(Box::new(ClipRect {
            x: rect.x + x,
            y: rect.y + y,
            w: (rect.w - 2.0 * x).max(0.0),
            h: (rect.h - 2.0 * y).max(0.0),
        })),
        children,
    }
}

/// `captionBlock`: the group name at the top left of the group.
fn caption(
    rect: TreemapRect,
    node: &TreeNode,
    options: TreemapText,
    spacing: f64,
    font: f64,
    m: &TextMeasurer,
) -> Option<Prim> {
    let line_height = line_height(font);
    if line_height > rect.h || node.label.is_empty() {
        return None;
    }
    let text = if m.width(&node.label, font as f32) as f64 + 2.0 * TEXT_PADDING <= rect.w {
        node.label.clone()
    } else {
        slice_to_width(&node.label, rect.w - 2.0 * TEXT_PADDING, font, m)
    };
    let top = rect.y + TEXT_PADDING + spacing;
    Some(clipped(
        rect,
        TEXT_PADDING,
        TEXT_PADDING,
        vec![text_prim(
            rect.x + TEXT_PADDING,
            top + line_height / 2.0,
            font,
            Anchor::Start,
            options.color,
            text,
        )],
    ))
}

/// `labelBlock` with the default formatter (`[g, v]`, or `v` alone), centered, cut at
/// the padding.
fn label(rect: TreemapRect, node: &TreeNode, options: TreemapText, font: f64) -> Option<Prim> {
    let value = crate::frontend::chartjs::js_number_text(node.value);
    let lines: Vec<String> = if node.label.is_empty() {
        vec![value]
    } else {
        node.label
            .split('\n')
            .map(str::to_owned)
            .chain(std::iter::once(value))
            .collect()
    };
    let line_height = line_height(font);
    let height = line_height * lines.len() as f64;
    let top = rect.y + (rect.h - height) / 2.0 + TEXT_PADDING;
    let x = rect.x + rect.w / 2.0;
    let children = lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            text_prim(
                x,
                top + index as f64 * line_height + line_height / 2.0,
                font,
                Anchor::Middle,
                options.color,
                line,
            )
        })
        .collect();
    Some(clipped(rect, TEXT_PADDING, TEXT_PADDING, children))
}

/// `TreemapElement.draw`: border ring, fill, then text.
fn draw_node(
    items: &mut Vec<Prim>,
    placed: &Placed<'_>,
    outer: TreemapRect,
    style: &TreemapStyle,
    font: f64,
    m: &TextMeasurer,
) {
    let bw_x = style.border_width.min(outer.w / 2.0).max(0.0);
    let bw_y = style.border_width.min(outer.h / 2.0).max(0.0);
    let inner = TreemapRect {
        x: outer.x + bw_x,
        y: outer.y + bw_y,
        w: outer.w - 2.0 * bw_x,
        h: outer.h - 2.0 * bw_y,
    };
    if bw_x > 0.0 || bw_y > 0.0 {
        // The ring between the outer and the inner rectangle, as four strips.
        let strips = [
            (outer.x, outer.y, outer.w, bw_y),
            (outer.x, inner.y + inner.h, outer.w, bw_y),
            (outer.x, inner.y, bw_x, inner.h),
            (inner.x + inner.w, inner.y, bw_x, inner.h),
        ];
        for (x, y, w, h) in strips {
            if w > 0.0 && h > 0.0 {
                items.push(Prim::Rect {
                    x,
                    y,
                    w,
                    h,
                    fill: style.border,
                });
            }
        }
    }
    if inner.w > 0.0 && inner.h > 0.0 {
        items.push(Prim::Rect {
            x: inner.x,
            y: inner.y,
            w: inner.w,
            h: inner.h,
            fill: style.background,
        });
    }
    let text = if placed.leaf {
        style
            .labels
            .display
            .then(|| label(inner, placed.node, style.labels, font))
            .flatten()
    } else if caption_fits(style.captions.display, inner.w, inner.h, font) {
        caption(inner, placed.node, style.captions, style.spacing, font, m)
    } else {
        None
    };
    items.extend(text);
}

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let ChartKind::Treemap(style) = &spec.kind else {
        unreachable!("treemap layout for a treemap chart")
    };
    let ink = spec.theme.text_color;
    let font = spec.theme.font_size;
    let mut items: Vec<Prim> = Vec::new();

    // Only specs built by hand have a plain title; Chart.js's are drawn around the chart.
    let title_band = match &spec.title {
        Some(title) => {
            items.push(Prim::Text {
                x: spec.width / 2.0,
                y: OUTER_PAD + TITLE_FONT,
                size: TITLE_FONT,
                anchor: Anchor::Middle,
                fill: ink,
                content: title.clone(),
                rotate_deg: None,
            });
            OUTER_PAD + TITLE_BAND
        }
        None => 0.0,
    };
    // The plugin has no axes, so the legend touches the canvas edge.
    let legend = (spec.legend != LegendPos::None
        && (super::common::has_named_legend_series(spec)
            || super::common::legend_title(spec).is_some()))
    .then(|| super::common::chartjs_series_legend(spec, m, font))
    .flatten();
    let (mut left, mut top, mut right, mut bottom) = (0.0, title_band, spec.width, spec.height);
    if let Some(legend) = &legend {
        let thickness = legend.thickness();
        let (inset_left, inset_top, inset_right, inset_bottom) = spec
            .legend_options
            .chartjs
            .as_deref()
            .filter(|_| legend.full_size())
            .map_or((0.0, 0.0, 0.0, 0.0), |options| options.canvas_inset);
        let across = (-inset_left, spec.width + inset_right);
        let down = (title_band - inset_top, spec.height + inset_bottom);
        let (start, span) = match spec.legend {
            LegendPos::Bottom => {
                bottom -= thickness;
                (bottom, across)
            }
            LegendPos::Left => {
                left = thickness;
                (0.0, down)
            }
            LegendPos::Right => {
                right -= thickness;
                (right, down)
            }
            LegendPos::Top | LegendPos::None => {
                top += thickness;
                (title_band, across)
            }
        };
        legend.draw(&mut items, start, span, ink, m);
    }

    let (width, height) = ((right - left).max(0.0), (bottom - top).max(0.0));
    let forest: &[TreeNode] = spec
        .series
        .first()
        .map(|series| series.tree.as_slice())
        .unwrap_or(&[]);
    let mut placed = Vec::new();
    layout_level(
        &sorted(forest),
        TreemapRect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        },
        style,
        font,
        &mut placed,
    );

    let (offset_x, offset_y) = style.canvas_offset;
    let sp = style.spacing;
    let mut cells = Vec::new();
    for node in &placed {
        // `scaleRect`.
        let x = pixel(node.rect.x, left, width, offset_x);
        let y = pixel(node.rect.y, top, height, offset_y);
        let w = pixel(node.rect.x + node.rect.w, left, width, offset_x) - x;
        let h = pixel(node.rect.y + node.rect.h, top, height, offset_y) - y;
        // Canvas draws nothing for a NaN rectangle (sums that underflow or overflow).
        if 2.0 * sp > w || 2.0 * sp > h || ![x, y, w, h].iter().all(|v| v.is_finite()) {
            continue;
        }
        let outer = TreemapRect {
            x: x + sp,
            y: y + sp,
            w: w - 2.0 * sp,
            h: h - 2.0 * sp,
        };
        draw_node(&mut cells, node, outer, style, font, m);
    }
    // The controller clips its drawing to the chart area.
    items.push(Prim::Group {
        translate_x: 0.0,
        translate_y: 0.0,
        clip: Some(Box::new(ClipRect {
            x: left,
            y: top,
            w: width,
            h: height,
        })),
        children: cells,
    });

    Scene {
        width: spec.width,
        height: spec.height,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;

    fn treemap_spec(json: &str) -> ChartSpec {
        chartjs::parse(json, false).expect("parse error")
    }

    fn cells(scene: &Scene) -> Vec<(f64, f64, f64, f64)> {
        let Some(Prim::Group { children, .. }) = scene.items.last() else {
            panic!("treemap cells group");
        };
        children
            .iter()
            .filter_map(|prim| match prim {
                Prim::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect()
    }

    /// Node rectangles read from chartjs-chart-treemap 5.0.2 (`meta._parsed`) for the
    /// gallery sample on an 800 × 333.6 chart area.
    #[test]
    fn pack_matches_the_plugin() {
        let rects = pack(
            &[29.0, 22.0, 20.0],
            TreemapRect {
                x: 0.0,
                y: 0.0,
                w: 800.0,
                h: 333.6,
            },
        );
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(rects[0].w, 326.76056338028167));
        assert!(close(rects[1].x, 326.76056338028167) && close(rects[1].w, 247.8873239436619));
        assert!(close(rects[2].x, 574.6478873239436));
        assert!(rects.iter().all(|rect| close(rect.h, 333.6)));

        // APAC's children below its 20.4 px caption band.
        let rects = pack(
            &[15.0, 7.0],
            TreemapRect {
                x: 326.76056338028167,
                y: 20.4,
                w: 247.8873239436619,
                h: 313.2000000000001,
            },
        );
        assert!(close(rects[0].h, 213.54545454545462));
        assert!(close(rects[1].y, 233.94545454545462));
    }

    /// Element rectangles read from the plugin in Chromium (800 × 400 canvas, 66.4 px of
    /// title and legend): the pixels are rounded, then spacing 0.5 comes off each side.
    #[test]
    fn gallery_sample_matches_plugin_pixels() {
        let spec = treemap_spec(
            r#"{"type":"treemap","width":800,"height":400,"data":{"datasets":[{
                "label":"Revenue by region","key":"value","groups":["region","product"],
                "data":[{"region":"EMEA","product":"Widgets","value":12},
                        {"region":"EMEA","product":"Gadgets","value":8},
                        {"region":"APAC","product":"Widgets","value":7},
                        {"region":"APAC","product":"Gadgets","value":15},
                        {"region":"AMER","product":"Widgets","value":20},
                        {"region":"AMER","product":"Gadgets","value":9}]}]},
               "options":{"plugins":{"title":{"display":true,"text":"Revenue Treemap"}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = crate::layout::build_scene(&spec, &m);
        fn walk(items: &[Prim], dx: f64, dy: f64, out: &mut Vec<(f64, f64, f64, f64)>) {
            for prim in items {
                match prim {
                    // The legend box is far smaller than any cell.
                    Prim::Rect { x, y, w, h, .. } if *w > 50.0 => {
                        out.push((x + dx, y + dy, *w, *h))
                    }
                    Prim::Group {
                        translate_x,
                        translate_y,
                        children,
                        ..
                    } => walk(children, dx + translate_x, dy + translate_y, out),
                    _ => {}
                }
            }
        }
        let mut got = Vec::new();
        walk(&scene.items, 0.0, 0.0, &mut got);
        let expected = [
            (0.5, 66.5, 326.0, 333.0),
            (327.5, 66.5, 247.0, 333.0),
            (575.5, 66.5, 224.0, 333.0),
            (0.5, 87.5, 224.0, 312.0),
            (225.5, 87.5, 101.0, 312.0),
            (327.5, 87.5, 247.0, 212.0),
            (327.5, 300.5, 247.0, 99.0),
            (575.5, 87.5, 224.0, 187.0),
            (575.5, 275.5, 224.0, 124.0),
        ];
        assert_eq!(got.len(), expected.len(), "{got:?}");
        for (got, want) in got.iter().zip(expected) {
            assert!(
                (got.0 - want.0).abs() < 1e-6
                    && (got.1 - want.1).abs() < 1e-6
                    && (got.2 - want.2).abs() < 1e-6
                    && (got.3 - want.3).abs() < 1e-6,
                "{got:?} vs {want:?}"
            );
        }
    }

    #[test]
    fn defaults_fill_with_the_first_palette_color_and_hide_leaf_labels() {
        let spec = treemap_spec(
            r#"{"type":"treemap","data":{"datasets":[{"key":"v","groups":["a"],
                "tree":[{"a":"X","v":8},{"a":"Y","v":4}]}]}}"#,
        );
        let ChartKind::Treemap(style) = &spec.kind else {
            panic!()
        };
        assert_eq!(
            style.background,
            Color {
                r: 54,
                g: 162,
                b: 235,
                a: 0.5
            }
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let text = format!("{:?}", scene.items);
        // One level of groups: the groups are the leaves, so nothing is written.
        assert!(!text.contains("content: \"X\""), "{text}");
        assert_eq!(cells(&scene).len(), 2);
    }

    #[test]
    fn groups_get_captions_and_labels_can_be_turned_on() {
        let json = |labels: &str| {
            format!(
                r#"{{"type":"treemap","data":{{"datasets":[{{"key":"v","groups":["a","b"],
                "labels":{{"display":{labels}}},
                "tree":[{{"a":"X","b":"p","v":8}},{{"a":"X","b":"q","v":4}},{{"a":"Y","b":"r","v":6}}]}}]}}}}"#
            )
        };
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let hidden = format!("{:?}", build(&treemap_spec(&json("false")), &m).items);
        assert!(hidden.contains("content: \"X\"") && hidden.contains("content: \"Y\""));
        assert!(!hidden.contains("content: \"p\""));
        let shown = format!("{:?}", build(&treemap_spec(&json("true")), &m).items);
        assert!(shown.contains("content: \"p\"") && shown.contains("content: \"8\""));
    }

    #[test]
    fn border_width_draws_a_ring_in_the_border_color() {
        let spec = treemap_spec(
            r#"{"type":"treemap","data":{"datasets":[{"tree":[3,1],
                "backgroundColor":"red","borderColor":"blue","borderWidth":2}]}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let Some(Prim::Group { children, .. }) = scene.items.last() else {
            panic!()
        };
        let blue = children
            .iter()
            .filter(|p| matches!(p, Prim::Rect { fill, .. } if fill.b == 255 && fill.r == 0))
            .count();
        assert_eq!(blue, 8, "four strips per rectangle");
    }

    #[test]
    fn non_finite_sums_draw_nothing_instead_of_nan() {
        // As in the plugin: `[1e308, 1e308]` sums to Infinity (every rectangle empty) and
        // subnormal values make the ratio infinite (NaN rectangles, which canvas skips).
        for tree in ["[1e308, 1e308]", "[1e-320, 1e-320]"] {
            let spec = treemap_spec(&format!(
                r#"{{"type":"treemap","data":{{"datasets":[{{"tree":{tree}}}]}}}}"#
            ));
            let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
            let scene = build(&spec, &m);
            assert!(!format!("{:?}", scene.items).contains("NaN"), "{tree}");
            assert!(cells(&scene).is_empty(), "{tree}");
        }
    }

    #[test]
    fn js_round_matches_math_round() {
        assert_eq!(js_round(0.49999999999999994), 0.0);
        assert_eq!(js_round(0.5), 1.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-2.5000000000000004), -3.0);
        assert_eq!(js_round(66.4), 66.0);
    }

    #[test]
    fn build_is_deterministic() {
        let json = r#"{
            "type": "treemap",
            "data": { "datasets": [{ "tree": [5, 5, 3, 3, 2] }] }
        }"#;
        let spec = treemap_spec(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        assert_eq!(build(&spec, &m), build(&spec, &m));
    }

    #[test]
    fn scene_dims_match_spec() {
        let json = r#"{"type":"treemap","data":{"datasets":[{"tree":[1,2,3]}]}}"#;
        let spec = treemap_spec(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        assert_eq!(scene.width, spec.width);
        assert_eq!(scene.height, spec.height);
    }
}
