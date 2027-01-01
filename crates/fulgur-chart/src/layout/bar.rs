//! bar チャートのレイアウト: ChartSpec → Scene。
//! 縦棒・横棒に対応。決定的に組み立て、NaN/Inf/panic を出さない。

use super::vega_bar::StackShape;
use crate::ir::{BarBorderRadius, BarGeometryOptions, BarThickness, ChartSpec, VegaBarSize};
use crate::scale::NiceTicks;
use crate::scene::{ClipRect, Prim, Scene};
use crate::text::TextMeasurer;
use std::fmt::Write;

const DEFAULT_CATEGORY_PERCENTAGE: f64 = 0.8;
const DEFAULT_BAR_PERCENTAGE: f64 = 0.9;
const MAX_BAR_THICKNESS: f64 = 32768.0;
/// 極端に長い目盛ラベルでも LinearScale のプロット幅を 0 にしない下限。
pub(crate) const MIN_HORIZONTAL_PLOT_WIDTH: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BarSide {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BarBounds {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
}

#[derive(Clone, Copy)]
struct StackedHorizontalSegment {
    series_index: usize,
    stack_group: usize,
    value: f64,
    base: f64,
    head: f64,
    label_ends: Option<(f64, f64)>,
    bounds: BarBounds,
}

impl StackedHorizontalSegment {
    fn base_side(&self) -> BarSide {
        if self.base <= self.head {
            BarSide::Left
        } else {
            BarSide::Right
        }
    }
}

/// Where Vega paints the bar among all others: see [`ChartSpec::vega_bar_rows`].
fn vega_bar_row(spec: &ChartSpec, series: usize, index: usize) -> usize {
    let rows = spec.vega_bar_rows.get(series);
    rows.and_then(|rows| rows.get(index))
        .copied()
        .unwrap_or(usize::MAX)
}

/// Whether Vega-Lite rounds the corners of some bars.
fn has_rounded_vega_bars(spec: &ChartSpec) -> bool {
    spec.series
        .iter()
        .filter_map(|series| series.bar_geometry?.vega)
        .any(|look| look.is_rounded())
}

/// The outlines of rounded stacks, for the bars of which `series_bar_primitive` got them.
fn stack_outlines<'a>(
    spec: &ChartSpec,
    stacks: impl IntoIterator<Item = &'a Option<StackShape>>,
) -> Vec<Prim> {
    let look = spec
        .series
        .iter()
        .find_map(|series| series.bar_geometry?.vega);
    look.map_or_else(Vec::new, |look| {
        let stacks = stacks.into_iter().flatten();
        stacks
            .filter_map(|stack| super::vega_bar::outline(stack, &look))
            .collect()
    })
}

fn join_stack(stack: &mut Option<StackShape>, bar: StackShape) {
    match stack {
        Some(stack) => stack.join(bar),
        None => *stack = Some(bar),
    }
}

/// The edges of a bar that Chart.js leaves square (`borderSkipped`): no corner touching a
/// skipped edge is rounded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkippedEdges {
    pub(crate) top: bool,
    pub(crate) right: bool,
    pub(crate) bottom: bool,
    pub(crate) left: bool,
}

impl SkippedEdges {
    const ALL: Self = Self {
        top: true,
        right: true,
        bottom: true,
        left: true,
    };

    /// Only `side` is skipped.
    pub(crate) fn only(side: BarSide) -> Self {
        Self::default().with(side)
    }

    fn with(mut self, side: BarSide) -> Self {
        match side {
            BarSide::Top => self.top = true,
            BarSide::Right => self.right = true,
            BarSide::Bottom => self.bottom = true,
            BarSide::Left => self.left = true,
        }
        self
    }
}

/// Where a bar sits in its stack (Chart.js `stack._top` / `stack._bottom`), for
/// `borderSkipped: "middle"` (see [`MiddleStacks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StackPosition {
    /// The last dataset with a positive value in the stack.
    Top,
    /// The last dataset with a negative value in the stack.
    Bottom,
    /// Any other bar of the stack.
    Inner,
}

/// Stack ends for `borderSkipped: "middle"`, computed once per chart: each stack group's
/// Chart.js `stack._top` / `stack._bottom` (the last bar dataset with a positive / negative
/// value) per category.
pub(crate) struct MiddleStacks {
    groups: Vec<usize>,
    group_count: usize,
    /// `(top, bottom)` series per `category * group_count + group`.
    ends: Vec<(Option<usize>, Option<usize>)>,
}

impl MiddleStacks {
    /// `None` unless some bar dataset uses `"middle"` on a stacked value scale.
    pub(crate) fn of(spec: &ChartSpec) -> Option<Self> {
        let value_stacked = match spec.kind {
            crate::ir::ChartKind::Bar { value_stacked, .. }
            | crate::ir::ChartKind::Mixed { value_stacked, .. } => value_stacked,
            _ => false,
        };
        let uses_middle = spec.series.iter().any(|ser| {
            ser.bar_geometry
                .and_then(|geometry| geometry.border_skipped)
                == Some(crate::ir::BarBorderSkipped::Middle)
        });
        if !value_stacked || !uses_middle {
            return None;
        }
        let (groups, group_count) = super::common::stack_group_indices(spec);
        let mut ends = vec![(None, None); spec.categories.len() * group_count];
        for (index, ser) in spec.series.iter().enumerate() {
            if ser.series_type != crate::ir::SeriesType::Bar {
                continue;
            }
            for (category, &value) in ser.values.iter().enumerate().take(spec.categories.len()) {
                let end = &mut ends[category * group_count + groups[index]];
                if value > 0.0 {
                    end.0 = Some(index);
                } else if value < 0.0 {
                    end.1 = Some(index);
                }
            }
        }
        Some(Self {
            groups,
            group_count,
            ends,
        })
    }

    /// The stack position Chart.js `setBorderSkipped` gives bar `series` at `category`.
    /// `None` when the dataset uses another edge, or its scale does not stack it (Chart.js
    /// `isStacked`: with `stacked` unset only stack ids stack), where `"middle"` skips no edge.
    pub(crate) fn position(
        &self,
        spec: &ChartSpec,
        series: usize,
        category: usize,
    ) -> Option<StackPosition> {
        let ser = spec.series.get(series)?;
        let geometry = ser.bar_geometry?;
        if geometry.border_skipped != Some(crate::ir::BarBorderSkipped::Middle)
            || !spec.series_value_stacked(ser)
        {
            return None;
        }
        let (top, bottom) = *self
            .ends
            .get(category * self.group_count + self.groups[series])?;
        // Chart.js compares `(stack._top || 0) === index` with dataset indices, so with no
        // positive bar the first declared dataset counts as the top (likewise the bottom).
        let is = |end: Option<usize>| end.map_or(geometry.declared_first, |end| end == series);
        Some(if is(top) {
            StackPosition::Top
        } else if is(bottom) {
            StackPosition::Bottom
        } else {
            StackPosition::Inner
        })
    }
}

/// The edges Chart.js `setBorderSkipped` leaves square for a bar whose base touches
/// `base_side`, and whether `"middle"` forces `enableBorderRadius` on. `stack` is the bar's
/// position when its value scale stacks it (`None` otherwise, where `"middle"` skips nothing).
pub(crate) fn skipped_edges(
    skipped: Option<crate::ir::BarBorderSkipped>,
    base_side: BarSide,
    stack: Option<StackPosition>,
) -> (SkippedEdges, bool) {
    use crate::ir::BarBorderSkipped as Skip;
    let horizontal = matches!(base_side, BarSide::Left | BarSide::Right);
    // Chart.js `borderProps`: `start`/`end` are bottom/top (left/right when horizontal),
    // swapped when the base lies past the head (`reverse`).
    let (start, end) = if horizontal {
        (BarSide::Left, BarSide::Right)
    } else {
        (BarSide::Bottom, BarSide::Top)
    };
    let reverse = base_side == end;
    let swap = |side: BarSide| {
        if !reverse {
            side
        } else if side == start {
            end
        } else if side == end {
            start
        } else {
            side
        }
    };
    let base = swap(start);
    let head = swap(end);
    match skipped.unwrap_or(Skip::Start) {
        Skip::None => (SkippedEdges::default(), false),
        Skip::All => (SkippedEdges::ALL, false),
        Skip::Start => (SkippedEdges::only(base), false),
        Skip::End => (SkippedEdges::only(head), false),
        Skip::Bottom => (SkippedEdges::only(swap(BarSide::Bottom)), false),
        Skip::Top => (SkippedEdges::only(swap(BarSide::Top)), false),
        Skip::Left => (SkippedEdges::only(swap(BarSide::Left)), false),
        Skip::Right => (SkippedEdges::only(swap(BarSide::Right)), false),
        Skip::Middle => {
            let Some(position) = stack else {
                return (SkippedEdges::default(), false);
            };
            // Chart.js names the stack's top edge `start` (`end` when reversed) and its
            // bottom edge the other one, then resolves them like any edge.
            let (top, bottom) = if reverse { (head, base) } else { (base, head) };
            let edges = match position {
                StackPosition::Top => SkippedEdges::only(top),
                StackPosition::Bottom => SkippedEdges::only(bottom),
                StackPosition::Inner => SkippedEdges::only(top).with(bottom),
            };
            (edges, true)
        }
    }
}

/// [`bar_primitive_with_edges`] for one bar of `ser`, with its `borderSkipped` resolved
/// for a base at `base_side` and the bar's `stack` position.
pub(crate) fn series_bar_primitive(
    bounds: BarBounds,
    ser: &crate::ir::Series,
    index: usize,
    base_side: BarSide,
    uniform_enabled: bool,
    stack: Option<StackPosition>,
    vega_stack: Option<StackShape>,
) -> Prim {
    let bar = plain_bar_primitive(
        bounds,
        ser,
        index,
        base_side,
        uniform_enabled,
        stack,
        vega_stack,
    );
    super::common::with_gradient(bar, ser)
}

fn plain_bar_primitive(
    bounds: BarBounds,
    ser: &crate::ir::Series,
    index: usize,
    base_side: BarSide,
    uniform_enabled: bool,
    stack: Option<StackPosition>,
    vega_stack: Option<StackShape>,
) -> Prim {
    let geometry = ser.bar_geometry.unwrap_or_default();
    if let Some(look) = &geometry.vega {
        let moved = super::vega_bar::moved_along(bounds, base_side, look);
        let vega_stack = vega_stack.filter(|_| look.stacked);
        // An offset does not move the outline of a stack.
        let still = if look.stacked { bounds } else { moved };
        let whole = vega_stack.unwrap_or_else(|| StackShape::of(still, base_side));
        let bounds = moved;
        let outline = super::vega_bar::outline(&whole, look).filter(|_| vega_stack.is_none());
        let bar = super::vega_bar::primitive(
            bounds,
            whole,
            look,
            ser.point_fill_at(index),
            ser.point_stroke_at(index),
        );
        return match outline {
            Some(outline) => Prim::Group {
                translate_x: 0.0,
                translate_y: 0.0,
                clip: None,
                children: vec![bar, outline],
            },
            None => bar,
        };
    }
    let (edges, force_enabled) = skipped_edges(geometry.border_skipped, base_side, stack);
    if geometry.border_width > 0.0 || geometry.inflate_amount != 0.0 {
        return bordered_bar_primitive(
            bounds,
            ser.point_fill_at(index),
            ser.point_stroke_at(index),
            geometry.border_width,
            geometry.inflate_amount,
            geometry.border_radius,
            edges,
            uniform_enabled || force_enabled,
        );
    }
    bar_primitive_with_edges(
        bounds,
        ser.point_fill_at(index),
        geometry.border_radius,
        edges,
        uniform_enabled || force_enabled,
    )
}

/// Builds a bar rectangle or a path with Chart.js-style rounded corners.
/// `base_side` names the edge touching the bar's base; uniform radii only round the opposite edge.
#[cfg(test)]
pub(crate) fn bar_primitive(
    bounds: BarBounds,
    fill: crate::ir::Color,
    radius: Option<BarBorderRadius>,
    base_side: BarSide,
    uniform_enabled: bool,
) -> Prim {
    bar_primitive_with_edges(
        bounds,
        fill,
        radius,
        SkippedEdges::only(base_side),
        uniform_enabled,
    )
}

/// Corner radii `[top_left, top_right, bottom_right, bottom_left]` of a bar, Chart.js
/// `parseBorderRadius`: a corner is rounded unless an edge it touches is `skipped`, and a
/// uniform radius only when `uniform_enabled` (`enableBorderRadius`; corner objects always
/// apply). Each radius is clamped to half the bar's smaller side.
fn bar_corner_radii(
    bounds: BarBounds,
    radius: Option<BarBorderRadius>,
    skipped: SkippedEdges,
    uniform_enabled: bool,
) -> [f64; 4] {
    let BarBounds { w, h, .. } = bounds;
    let (top_left, top_right, bottom_left, bottom_right) = match radius {
        Some(BarBorderRadius::Uniform(value)) if uniform_enabled => (value, value, value, value),
        Some(BarBorderRadius::Uniform(_)) | None => (0.0, 0.0, 0.0, 0.0),
        Some(BarBorderRadius::Corners {
            top_left,
            top_right,
            bottom_left,
            bottom_right,
        }) => (
            top_left.unwrap_or(0.0),
            top_right.unwrap_or(0.0),
            bottom_left.unwrap_or(0.0),
            bottom_right.unwrap_or(0.0),
        ),
    };
    let keep = |value: f64, a: bool, b: bool| if a || b { 0.0 } else { value };
    let top_left = keep(top_left, skipped.top, skipped.left);
    let top_right = keep(top_right, skipped.top, skipped.right);
    let bottom_left = keep(bottom_left, skipped.bottom, skipped.left);
    let bottom_right = keep(bottom_right, skipped.bottom, skipped.right);
    let max_radius = w.min(h).max(0.0) / 2.0;
    let clamp_radius = |value: f64| {
        if value.is_finite() {
            value.clamp(0.0, max_radius)
        } else {
            0.0
        }
    };
    [
        clamp_radius(top_left),
        clamp_radius(top_right),
        clamp_radius(bottom_right),
        clamp_radius(bottom_left),
    ]
}

/// SVG path data of a rectangle with corner radii `[tl, tr, br, bl]`, clockwise from the
/// top-left corner (Chart.js `addRoundedRectPath`), or counter-clockwise when `reverse`,
/// so that it cuts a hole out of a clockwise path under the nonzero rule.
pub(crate) fn rounded_rect_path(
    bounds: BarBounds,
    [tl, tr, br, bl]: [f64; 4],
    reverse: bool,
) -> String {
    const KAPPA: f64 = 0.5522847498307936;
    let BarBounds { x, y, w, h } = bounds;
    // Each corner: where its arc starts, its two control points and where it ends, going
    // clockwise; a zero radius collapses the arc to the corner point.
    let corners = [
        // top right
        [
            (x + w - tr, y),
            (x + w - tr + KAPPA * tr, y),
            (x + w, y + tr - KAPPA * tr),
            (x + w, y + tr),
        ],
        // bottom right
        [
            (x + w, y + h - br),
            (x + w, y + h - br + KAPPA * br),
            (x + w - br + KAPPA * br, y + h),
            (x + w - br, y + h),
        ],
        // bottom left
        [
            (x + bl, y + h),
            (x + bl - KAPPA * bl, y + h),
            (x, y + h - bl + KAPPA * bl),
            (x, y + h - bl),
        ],
        // top left
        [
            (x, y + tl),
            (x, y + tl - KAPPA * tl),
            (x + tl - KAPPA * tl, y),
            (x + tl, y),
        ],
    ];
    let radii = [tr, br, bl, tl];
    let n = crate::num::fmt_num;
    let mut d = String::new();
    if reverse {
        // Counter-clockwise from the top-left arc's end: each corner walked backwards.
        let [_, _, _, start] = corners[3];
        write!(d, "M {} {}", n(start.0), n(start.1)).unwrap();
        for index in (0..4).rev() {
            let [a, c1, c2, b] = corners[index];
            if index != 3 {
                write!(d, " L {} {}", n(b.0), n(b.1)).unwrap();
            }
            if radii[index] > 0.0 {
                write!(
                    d,
                    " C {} {} {} {} {} {}",
                    n(c2.0),
                    n(c2.1),
                    n(c1.0),
                    n(c1.1),
                    n(a.0),
                    n(a.1)
                )
                .unwrap();
            }
        }
    } else {
        let [_, _, _, start] = corners[3];
        write!(d, "M {} {}", n(start.0), n(start.1)).unwrap();
        for index in 0..4 {
            let [a, c1, c2, b] = corners[index];
            write!(d, " L {} {}", n(a.0), n(a.1)).unwrap();
            if radii[index] > 0.0 {
                write!(
                    d,
                    " C {} {} {} {} {} {}",
                    n(c1.0),
                    n(c1.1),
                    n(c2.0),
                    n(c2.1),
                    n(b.0),
                    n(b.1)
                )
                .unwrap();
            }
        }
    }
    d.push_str(" Z");
    d
}

/// Builds a bar rectangle or a path with Chart.js-style rounded corners (`parseBorderRadius`):
/// a corner is rounded unless an edge it touches is `skipped`, and a uniform radius only when
/// `uniform_enabled` (Chart.js `enableBorderRadius`; corner objects always apply).
pub(crate) fn bar_primitive_with_edges(
    bounds: BarBounds,
    fill: crate::ir::Color,
    radius: Option<BarBorderRadius>,
    skipped: SkippedEdges,
    uniform_enabled: bool,
) -> Prim {
    let radii = bar_corner_radii(bounds, radius, skipped, uniform_enabled);
    rounded_bar_primitive(bounds, radii, fill)
}

fn rounded_bar_primitive(bounds: BarBounds, radii: [f64; 4], fill: crate::ir::Color) -> Prim {
    let BarBounds { x, y, w, h } = bounds;
    if radii == [0.0; 4] {
        return Prim::Rect { x, y, w, h, fill };
    }
    Prim::Path {
        d: rounded_rect_path(bounds, radii, false),
        fill: Some(fill),
        stroke: None,
        stroke_width: 0.0,
    }
}

/// Chart.js `inflateRect`: moves each edge of `rect` out by `amount` unless it lies on the
/// matching edge of `reference` (every edge moves without one).
fn inflate_bar_rect(rect: BarBounds, amount: f64, reference: Option<BarBounds>) -> BarBounds {
    let moves = |own: f64, other: Option<f64>| other.is_none_or(|other| own != other);
    let left = if moves(rect.x, reference.map(|r| r.x)) {
        -amount
    } else {
        0.0
    };
    let top = if moves(rect.y, reference.map(|r| r.y)) {
        -amount
    } else {
        0.0
    };
    let right = if moves(rect.x + rect.w, reference.map(|r| r.x + r.w)) {
        amount
    } else {
        0.0
    };
    let bottom = if moves(rect.y + rect.h, reference.map(|r| r.y + r.h)) {
        amount
    } else {
        0.0
    };
    BarBounds {
        x: rect.x + left,
        y: rect.y + top,
        w: rect.w + right - left,
        h: rect.h + bottom - top,
    }
}

/// Chart.js `BarElement.draw`: the border fills the ring between the bar's outer box and
/// its inner box (inset by `borderWidth` on the edges `borderSkipped` leaves, each capped
/// at half the bar), then the background fills the inner box; both grow by
/// `inflateAmount` on their free edges.
#[allow(clippy::too_many_arguments)]
fn bordered_bar_primitive(
    bounds: BarBounds,
    fill: crate::ir::Color,
    border_color: crate::ir::Color,
    border_width: f64,
    inflate: f64,
    radius: Option<BarBorderRadius>,
    skipped: SkippedEdges,
    uniform_enabled: bool,
) -> Prim {
    let outer = bounds;
    let limit = |skip: bool, max: f64| {
        if skip {
            0.0
        } else {
            border_width.clamp(0.0, max.max(0.0))
        }
    };
    let (half_w, half_h) = (outer.w / 2.0, outer.h / 2.0);
    let (t, r, b, l) = (
        limit(skipped.top, half_h),
        limit(skipped.right, half_w),
        limit(skipped.bottom, half_h),
        limit(skipped.left, half_w),
    );
    let inner = BarBounds {
        x: outer.x + l,
        y: outer.y + t,
        w: outer.w - l - r,
        h: outer.h - t - b,
    };
    let [tl, tr, br, bl] = bar_corner_radii(outer, radius, skipped, uniform_enabled);
    let inner_radii = [
        (tl - t.max(l)).max(0.0),
        (tr - t.max(r)).max(0.0),
        (br - b.max(r)).max(0.0),
        (bl - b.max(l)).max(0.0),
    ];
    let mut children = Vec::with_capacity(2);
    if outer.w != inner.w || outer.h != inner.h {
        // The evenodd ring: the outer path clockwise, the inner one counter-clockwise.
        let ring_outer = inflate_bar_rect(outer, inflate, Some(inner));
        let ring_inner = inflate_bar_rect(inner, -inflate, Some(outer));
        let mut d = rounded_rect_path(ring_outer, [tl, tr, br, bl], false);
        d.push(' ');
        d.push_str(&rounded_rect_path(ring_inner, inner_radii, true));
        children.push(Prim::Path {
            d,
            fill: Some(border_color),
            stroke: None,
            stroke_width: 0.0,
        });
    }
    let mut background = inflate_bar_rect(inner, inflate, None);
    if let Some(Prim::Path { .. }) = children.first() {
        // Chart.js keeps the ring's clip (the inflated outer box) for the background, which
        // cuts it flush with the edges the ring leaves uninflated (skipped ones).
        let clip = inflate_bar_rect(outer, inflate, Some(inner));
        let left = background.x.max(clip.x);
        let top = background.y.max(clip.y);
        let right = (background.x + background.w).min(clip.x + clip.w);
        let bottom = (background.y + background.h).min(clip.y + clip.h);
        background = BarBounds {
            x: left,
            y: top,
            w: (right - left).max(0.0),
            h: (bottom - top).max(0.0),
        };
    }
    children.push(rounded_bar_primitive(background, inner_radii, fill));
    if children.len() == 1 {
        return children.pop().expect("one child");
    }
    Prim::Group {
        translate_x: 0.0,
        translate_y: 0.0,
        clip: None,
        children,
    }
}

pub(crate) fn clip_bar_primitive_to_plot(primitive: Prim, frame: &super::common::Frame) -> Prim {
    clip_bar_primitive(
        primitive,
        ClipRect {
            x: frame.plot_left,
            y: frame.plot_top,
            w: frame.plot_right - frame.plot_left,
            h: frame.plot_bottom - frame.plot_top,
        },
    )
}

/// A bar primitive clipped to `clip` (Chart.js clips datasets to the chart area).
fn clip_bar_primitive(primitive: Prim, clip: ClipRect) -> Prim {
    let (d, fill, stroke, stroke_width) = match primitive {
        Prim::Rect { x, y, w, h, fill } => (
            format!(
                "M {} {} L {} {} L {} {} L {} {} Z",
                crate::num::fmt_num(x),
                crate::num::fmt_num(y),
                crate::num::fmt_num(x + w),
                crate::num::fmt_num(y),
                crate::num::fmt_num(x + w),
                crate::num::fmt_num(y + h),
                crate::num::fmt_num(x),
                crate::num::fmt_num(y + h)
            ),
            Some(fill),
            None,
            0.0,
        ),
        Prim::Path {
            d,
            fill,
            stroke,
            stroke_width,
        } => (d, fill, stroke, stroke_width),
        Prim::Group {
            translate_x,
            translate_y,
            clip: None,
            children,
        } if translate_x == 0.0 && translate_y == 0.0 => {
            return Prim::Group {
                translate_x,
                translate_y,
                clip: None,
                children: children
                    .into_iter()
                    .map(|child| clip_bar_primitive(child, clip))
                    .collect(),
            };
        }
        other => return other,
    };

    Prim::ClippedPath {
        d,
        fill,
        stroke,
        stroke_width,
        clip: Box::new(clip),
    }
}

/// 対数値軸では非正値を描画せず、線形軸では有限値をそのまま描画する。
fn is_renderable_value(value: f64, is_log: bool) -> bool {
    value.is_finite() && (!is_log || value > 0.0)
}

/// 縦棒1本のデータ矩形(ピクセル空間)。`series`=dataset index, `index`=category index。
/// `value` はラベル描画用に元値を保持する(geometry には出力しない)。
#[derive(Debug, Clone, PartialEq)]
pub struct BarBox {
    pub series: usize,
    pub index: usize,
    pub value: f64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Whether the bar's base is its bottom edge (it grows up from there).
    pub base_at_bottom: bool,
    /// The bar's unclipped `(base, head)` pixels when the value scale's hard bounds cut it
    /// (see [`unclipped_bar_ends`]); data labels anchor there.
    pub label_ends: Option<(f64, f64)>,
}

/// Finds later visible segments in one reverse pass over category-major bars with strictly
/// increasing series indices within each category. Tuples contain (category, stack group, finite
/// value, visible). A category stamp avoids clearing all groups between categories; signed zero
/// follows the existing `signum()` comparison.
fn stacked_bar_has_later_segments(
    segments: impl DoubleEndedIterator<Item = (usize, usize, f64, bool)> + ExactSizeIterator,
    stack_group_count: usize,
) -> Vec<bool> {
    let mut seen_at_category = vec![[None; 2]; stack_group_count];
    let mut result = vec![false; segments.len()];
    for (index, (category, group, value, visible)) in segments.enumerate().rev() {
        let sign = usize::from(value.is_sign_negative());
        let seen = &mut seen_at_category[group][sign];
        result[index] = *seen == Some(category);
        if visible {
            *seen = Some(category);
        }
    }
    result
}

/// Boxes ordered dataset by dataset from the last dataset to the first (Chart.js
/// `_drawDatasets`), keeping category order within a dataset.
fn by_series_last_to_first(boxes: &[BarBox]) -> Vec<&BarBox> {
    let mut ordered: Vec<&BarBox> = boxes.iter().collect();
    ordered.sort_by_key(|b| std::cmp::Reverse(b.series));
    ordered
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HorizontalBarBox {
    pub series: usize,
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// The bar's unclipped `(base, head)` x pixels when the value scale's hard bounds cut
    /// it (see [`unclipped_bar_ends`]); data labels anchor there.
    pub label_ends: Option<(f64, f64)>,
}

#[derive(Clone, Debug)]
pub(crate) struct HorizontalBarLayout {
    pub plot_left: f64,
    pub plot_right: f64,
    pub plot_top: f64,
    pub plot_bottom: f64,
    pub value_ticks: crate::scale::NiceTicks,
    pub value_scale: crate::scale::ValueScale,
    /// The unlabelled ticks of a logarithmic value scale.
    pub value_minor_ticks: Vec<f64>,
    pub value_temporal_ticks: Vec<crate::temporal::TemporalTick>,
    /// The ticks and the scale of a temporal index (y) axis.
    pub index_temporal: Option<(
        Vec<crate::temporal::TemporalTick>,
        crate::temporal::TemporalScale,
    )>,
    /// The bar band height of a Chart.js time index (y) axis, whose scale
    /// [`horizontal_category_bands`] cannot rebuild without measuring its labels.
    pub chartjs_index_band: Option<f64>,
    pub bars: Vec<HorizontalBarBox>,
    /// Where each series' primitives start in the scene's items when bars are painted
    /// dataset by dataset (empty otherwise). A mixed chart inserts its line datasets there.
    pub series_item_starts: Vec<usize>,
    /// Each stacked bar's visual value by `(series, category)`: its raw value, or the
    /// length `minBarLength` enlarged it to (Chart.js `_visualValues`). Only a mixed chart,
    /// whose lines stack on the bars, has them.
    pub stacked_visual_values: std::collections::HashMap<(usize, usize), f64>,
    /// The x (value) scale box's bottom edge: below its ticks, labels and title. Only a
    /// horizontal mixed chart reads it, whose x scale is always at the bottom.
    pub value_axis_bottom: f64,
    /// Where the datasets' primitives start and end in the scene's items (the bars; a
    /// mixed chart's lines go in between).
    pub datasets_start: usize,
    pub datasets_end: usize,
}

/// The plot area and value scale of horizontal bars, without the bars themselves.
#[derive(Clone, Debug)]
pub(crate) struct HorizontalBarFrame {
    pub plot_left: f64,
    pub plot_right: f64,
    pub plot_top: f64,
    pub plot_bottom: f64,
    pub value_ticks: crate::scale::NiceTicks,
    pub value_scale: crate::scale::ValueScale,
}

/// The data label targets of horizontal bars whose dataset draws labels.
pub(crate) fn horizontal_label_targets(
    spec: &ChartSpec,
    bars: &[HorizontalBarBox],
) -> Vec<super::datalabels::LabelTarget> {
    bars.iter()
        .filter(|bar| {
            spec.series
                .get(bar.series)
                .is_some_and(|series| series.data_label.is_some())
        })
        .map(|bar| super::datalabels::LabelTarget {
            series: bar.series,
            index: bar.index,
            geometry: {
                let (left, right) = bar
                    .label_ends
                    .map_or((bar.x, bar.x + bar.w), |(base, head)| {
                        (base.min(head), base.max(head))
                    });
                super::datalabels::LabelGeometry::Bar {
                    left,
                    top: bar.y,
                    right,
                    bottom: bar.y + bar.h,
                    horizontal: true,
                }
            },
        })
        .collect()
}

/// Computes the pixel bounds for one dataset's category-axis bar slot.
///
/// Numeric `barThickness` defines a fixed slot and ignores both percentage options. `flex`
/// reaches halfway to the neighbouring data: `category_size` on either side, or the
/// options' `flex_span` where the data skip or revisit categories.
pub(crate) fn category_bar_bounds(
    center: f64,
    category_size: f64,
    slot: usize,
    slot_count: usize,
    options: Option<BarGeometryOptions>,
) -> (f64, f64) {
    let mut options = options.unwrap_or_default();
    if let Some(look) = options.vega.take() {
        // Vega-Lite centers bars with a thickness of their own on the band they have
        // without one.
        let (start, band) =
            category_bar_bounds(center, category_size, slot, slot_count, Some(options));
        let has_band = options.bar_thickness.is_none();
        if let Some(VegaBarSize::Band(share)) = look.thickness
            && has_band
            && slot_count > 1
        {
            // Vega-Lite moves the bars of a group by a share of the whole band.
            let whole = band * slot_count as f64;
            let start = start + (1.0 - share) / 2.0 * whole;
            return (start + look.across, share * band);
        }
        let width = look.thickness.map_or(band, |size| {
            super::vega_bar::thickness(size, has_band.then_some(band)).clamp(0.0, MAX_BAR_THICKNESS)
        });
        return (start + (band - width) / 2.0 + look.across, width);
    }
    let slot_count = slot_count.max(1) as f64;
    let category_percentage = options
        .category_percentage
        .filter(|value| value.is_finite())
        .unwrap_or(DEFAULT_CATEGORY_PERCENTAGE)
        .max(0.0);
    let bar_percentage = options
        .bar_percentage
        .filter(|value| value.is_finite())
        .unwrap_or(DEFAULT_BAR_PERCENTAGE)
        .max(0.0);
    let max_bar_thickness = options
        .max_bar_thickness
        .filter(|value| value.is_finite())
        .unwrap_or(f64::INFINITY)
        .max(0.0);

    let (slot_size, fill_ratio, group_start) = match (options.bar_thickness, options.flex_span) {
        (Some(BarThickness::Pixels(value)), _) => (
            if value.is_finite() {
                value.clamp(0.0, MAX_BAR_THICKNESS)
            } else {
                0.0
            },
            1.0,
            None,
        ),
        // Chart.js `computeFlexCategoryTraits`: the group reaches halfway to the pixels
        // of the data before and after this one.
        (Some(BarThickness::Flex), Some((start, size))) => {
            let scale = category_size.max(0.0) * category_percentage;
            let group = (scale * size.abs()).min(MAX_BAR_THICKNESS);
            // The clamp keeps the group's place along the axis: shrink it about its middle.
            let middle = center + scale * (start + size.abs() / 2.0);
            (
                group / slot_count,
                bar_percentage,
                Some(middle - group / 2.0),
            )
        }
        (Some(BarThickness::Flex) | None, _) => (
            (category_size.max(0.0) * category_percentage).min(MAX_BAR_THICKNESS) / slot_count,
            bar_percentage,
            None,
        ),
    };
    let group_start = group_start.unwrap_or(center - slot_size * slot_count / 2.0);
    let slot_center = group_start + slot_size * (slot as f64 + 0.5);
    let natural_width = (slot_size * fill_ratio).min(MAX_BAR_THICKNESS);
    let width = natural_width.min(max_bar_thickness).max(0.0);
    (slot_center - width / 2.0, width)
}

/// The pixel direction (`-1.0` or `1.0`) in which values grow along `scale`: up (`-1.0`)
/// on a normal vertical axis, right (`1.0`) on a normal horizontal one, and the other way
/// on a reversed scale. `fallback` covers a degenerate scale whose ends coincide.
pub(crate) fn value_pixel_direction(
    scale: &crate::scale::ValueScale,
    ticks: &crate::scale::NiceTicks,
    fallback: f64,
) -> f64 {
    let delta = scale.map(ticks.max) - scale.map(ticks.min);
    if delta.is_finite() && delta != 0.0 {
        delta.signum()
    } else {
        fallback
    }
}

/// The direction `minBarLength` grows a `value` bar in: the way values grow on the scale,
/// and for a zero value Chart.js `barSign`'s direction, which follows the axis orientation
/// and whether the scale reaches below zero but not `reverse`.
pub(crate) fn min_bar_direction(
    value: f64,
    scale: &crate::scale::ValueScale,
    ticks: &crate::scale::NiceTicks,
    horizontal: bool,
) -> f64 {
    if value == 0.0 {
        zero_bar_direction(ticks, horizontal, 0.0)
    } else {
        value_pixel_direction(scale, ticks, if horizontal { 1.0 } else { -1.0 })
    }
}

/// The pixel direction Chart.js `barSign` gives a zero-length bar: the axis orientation,
/// flipped when the scale reaches below the bars' `actual_base` (`base`, or 0).
pub(crate) fn zero_bar_direction(
    ticks: &crate::scale::NiceTicks,
    horizontal: bool,
    actual_base: f64,
) -> f64 {
    let orientation = if horizontal { 1.0 } else { -1.0 };
    if ticks.min >= actual_base {
        orientation
    } else {
        -orientation
    }
}

/// Chart.js `actualBase` of a bar dataset: its `base` option, or 0.
pub(crate) fn actual_base(ser: &crate::ir::Series) -> f64 {
    ser.bar_geometry
        .and_then(|geometry| geometry.base)
        .unwrap_or(0.0)
}

/// Chart.js keeps a bar's real pixel ends and only clips the drawing to the chart area, and
/// the datalabels plugin anchors on those ends. `drawn` are the drawn `(base, head)` pixels of
/// a bar spanning the values `start..end`: each end that the scale's hard bounds cut goes
/// back to its unclipped pixel. When `minBarLength` (`minimum`) applies, Chart.js clamps the
/// base into the axis span (as drawn) and puts the head `minimum` pixels from it, unclamped,
/// where the drawn bar stops at the area edge. `None` when the drawn ends are the real ones.
/// Far away pixels are pulled in to stay finite (they stay off the canvas).
pub(crate) fn unclipped_bar_ends(
    (base, head): (f64, f64),
    (start, end): (f64, f64),
    minimum: Option<f64>,
    scale: &crate::scale::ValueScale,
    ticks: &crate::scale::NiceTicks,
) -> Option<(f64, f64)> {
    const FAR: f64 = 1e6;
    let (low, high) = {
        let (a, b) = (scale.map(ticks.min), scale.map(ticks.max));
        (a.min(b) - FAR, a.max(b) + FAR)
    };
    let real = |value: f64| {
        let pixel = scale.map_unfloored(value);
        (!pixel.is_nan()).then(|| pixel.clamp(low, high))
    };
    let (real_base, real_head) = (real(start)?, real(end)?);
    if let Some(minimum) = minimum.filter(|&minimum| (real_head - real_base).abs() < minimum) {
        let direction = [head - base, real_head - real_base]
            .into_iter()
            .find(|delta| *delta != 0.0 && delta.is_finite())?
            .signum();
        let ends = (base, (base + direction * minimum).clamp(low, high));
        return (ends != (base, head)).then_some(ends);
    }
    let unclip = |value: f64, pixel: f64| {
        (super::common::clip_axis_value(value, ticks) != value).then_some(pixel)
    };
    match (unclip(start, real_base), unclip(end, real_head)) {
        (None, None) => None,
        (new_base, new_head) => Some((new_base.unwrap_or(base), new_head.unwrap_or(head))),
    }
}

/// A bar's value span for [`span_bar_pixels`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BarSpan {
    /// Value at the bar's base (already stack-offset).
    pub(crate) start: f64,
    /// Value at the bar's head.
    pub(crate) end: f64,
    /// Whether `minBarLength` centres the bar on its base (Chart.js `value === actualBase`).
    pub(crate) centred: bool,
    /// Chart.js `actualBase`, which turns a zero-length bar (`barSign`).
    pub(crate) actual_base: f64,
}

impl BarSpan {
    /// A floating bar `[raw_start, ..]` spanning `start..end`: Chart.js centres it when its
    /// raw start equals `actual_base`.
    pub(crate) fn floating(raw_start: f64, start: f64, end: f64, actual_base: f64) -> Self {
        Self {
            start,
            end,
            centred: raw_start == actual_base,
            actual_base,
        }
    }

    /// A bar of `value` drawn from its dataset's `base` option to `end` (its stacked end).
    pub(crate) fn from_base(base: f64, end: f64, value: f64) -> Self {
        Self {
            start: base,
            end,
            centred: value == base,
            actual_base: base,
        }
    }
}

/// Applies Chart.js `minBarLength` in pixel space while keeping both endpoints inside the value
/// axis span. `base` and `head` are ordered by data direction, including negative stacked bars.
/// `positive_direction` is the pixel direction positive values grow in (see
/// `value_pixel_direction`); for a zero value it is Chart.js `barSign`'s direction.
pub(crate) fn enforce_min_bar_length(
    base: f64,
    head: f64,
    value: f64,
    minimum: Option<f64>,
    positive_direction: f64,
    pixel_start: f64,
    pixel_end: f64,
) -> (f64, f64) {
    let (base, head, _) = min_bar_length_pixels(
        base,
        head,
        value,
        minimum,
        positive_direction,
        pixel_start,
        pixel_end,
    );
    (base, head)
}

/// [`enforce_min_bar_length`] plus, when the minimum applied, the unclipped `(base, head)`
/// pixels Chart.js reads its stack visual value from: `_calculateBarValuePixels` clamps only
/// the base into the axis and puts the head the full minimum away, past the plot if need be.
pub(crate) fn min_bar_length_pixels(
    mut base: f64,
    mut head: f64,
    value: f64,
    minimum: Option<f64>,
    positive_direction: f64,
    pixel_start: f64,
    pixel_end: f64,
) -> (f64, f64, Option<(f64, f64)>) {
    let Some(minimum) = minimum
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, (pixel_end - pixel_start).abs()))
    else {
        return (base, head, None);
    };
    if (head - base).abs() >= minimum {
        return (base, head, None);
    }

    let range_min = pixel_start.min(pixel_end);
    let range_max = pixel_start.max(pixel_end);
    let direction = positive_direction * if value >= 0.0 { 1.0 } else { -1.0 };
    if value == 0.0 {
        // Chart.js centers a zero bar on its base, clamps the base into the axis span and
        // grows the full length from there; the plot clip cuts what passes the far edge.
        let length = minimum.min(range_max - range_min);
        let visual_base = (base - direction * minimum / 2.0).clamp(range_min, range_max);
        let anchor = base.clamp(range_min, range_max);
        base = (anchor - direction * length / 2.0).clamp(range_min, range_max);
        head = (base + direction * length).clamp(range_min, range_max);
        let visual = (visual_base, visual_base + direction * minimum);
        return (base, head, Some(visual));
    }

    base = base.clamp(range_min, range_max);
    let available = if direction > 0.0 {
        range_max - base
    } else {
        base - range_min
    }
    .max(0.0);
    let length = minimum.min(available);
    head = base + direction * length;
    (base, head, Some((base, base + direction * minimum)))
}

/// The `minBarLength` that applies to a bar spanning `start..end`: none when the bar lies
/// wholly outside the scale, or when it is already at least that long before the plot clips
/// it (Chart.js `_calculateBarValuePixels` measures `head - base` from the unclipped pixels,
/// so a long bar whose visible part is short keeps its natural length).
pub(crate) fn min_bar_length_for_visible_interval(
    minimum: Option<f64>,
    start: f64,
    end: f64,
    ticks: &crate::scale::NiceTicks,
    scale: &crate::scale::ValueScale,
) -> Option<f64> {
    let unclipped = (scale.map(end) - scale.map(start)).abs();
    super::common::axis_interval_intersects_range(start.min(end), start.max(end), ticks)
        .then_some(minimum)
        .flatten()
        .filter(|&minimum| !(unclipped.is_finite() && unclipped >= minimum))
}

/// Where Chart.js `_calculateBarValuePixels` puts a floating bar's `[start, end]` value
/// span. `offset` is the stack offset under the bar (the stacked sum of earlier bars' ends,
/// 0 when not stacked); Chart.js drops it when the two ends lie on opposite sides of zero.
pub(crate) fn floating_bar_span(start: f64, end: f64, offset: f64) -> (f64, f64) {
    let offset = if start != 0.0 && start.signum() != end.signum() {
        0.0
    } else {
        offset
    };
    (offset + start, offset + end)
}

/// The pixel ends of a bar spanning `[start, end]` (already stack-offset), with Chart.js
/// `minBarLength` applied: the bar grows in its own `end - start` direction (`barSign` of the
/// pixel size, [`zero_bar_direction`] for a zero-length bar) and is centred on its base only
/// when `span.centred`. Floating bars and bars with a `base` option use it.
pub(crate) fn span_bar_pixels(
    span: BarSpan,
    minimum: Option<f64>,
    scale: &crate::scale::ValueScale,
    ticks: &crate::scale::NiceTicks,
    horizontal: bool,
    pixels: (f64, f64),
) -> (f64, f64) {
    let (base, head, _) =
        span_bar_pixels_with_visual(span, minimum, scale, ticks, horizontal, pixels);
    (base, head)
}

/// [`span_bar_pixels`] plus the unclipped pixels of the Chart.js visual value when
/// `minBarLength` applied (see [`min_bar_length_pixels`]).
pub(crate) fn span_bar_pixels_with_visual(
    span: BarSpan,
    minimum: Option<f64>,
    scale: &crate::scale::ValueScale,
    ticks: &crate::scale::NiceTicks,
    horizontal: bool,
    (pixel_start, pixel_end): (f64, f64),
) -> (f64, f64, Option<(f64, f64)>) {
    let BarSpan { start, end, .. } = span;
    let base = scale.map(super::common::clip_axis_value(start, ticks));
    let head = scale.map(super::common::clip_axis_value(end, ticks));
    let length = end - start;
    let direction = if length == 0.0 {
        zero_bar_direction(ticks, horizontal, span.actual_base)
    } else {
        min_bar_direction(length, scale, ticks, horizontal) * length.signum()
    };
    let minimum = min_bar_length_for_visible_interval(minimum, start, end, ticks, scale);
    // `enforce_min_bar_length` centres a zero value and grows any other value along
    // `direction` times its sign, so a positive stand-in keeps `direction` as it is.
    min_bar_length_pixels(
        base,
        head,
        if span.centred { 0.0 } else { 1.0 },
        minimum,
        direction,
        pixel_start,
        pixel_end,
    )
}

/// The pixel ends of a non-floating bar of `value` drawn from its dataset's `base` option to
/// `end` (its stacked end, or `value` itself unstacked), and its Chart.js visual value: the
/// drawn length converted back through the scale when `minBarLength` enlarged it.
fn based_bar_pixels(
    ser: &crate::ir::Series,
    base_value: f64,
    (end, value): (f64, f64),
    scale: &crate::scale::ValueScale,
    ticks: &crate::scale::NiceTicks,
    horizontal: bool,
    pixels: (f64, f64),
) -> (f64, f64, f64) {
    let (base, head, visual) = span_bar_pixels_with_visual(
        BarSpan::from_base(base_value, end, value),
        ser.bar_geometry
            .and_then(|geometry| geometry.min_bar_length),
        scale,
        ticks,
        horizontal,
        pixels,
    );
    let visual_value = visual.map_or(value, |(base, head)| scale.unmap(head) - scale.unmap(base));
    (base, head, visual_value)
}

/// Adds a visual value to the `(positive, negative)` sums of its stack, as Chart.js
/// `applyStack` sees it from a later value of either sign.
fn add_visual_sum(sums: &mut (f64, f64), value: f64) {
    if !value.is_finite() {
        return;
    }
    if value > 0.0 {
        sums.0 += value;
    } else if value < 0.0 {
        sums.1 += value;
    }
}

/// Replaces a stacked bar's raw `value` with its `visual` value in the visual offsets of the
/// positive and negative sums. Chart.js `applyStack` adds earlier visual values by their own
/// sign, so a positive datum that a `base` turned into a negative visual value leaves the
/// positive sum and joins the negative one.
fn carry_visual_value(positive: &mut f64, negative: &mut f64, value: f64, visual: f64) {
    if value > 0.0 {
        *positive -= value;
    } else if value < 0.0 {
        *negative -= value;
    }
    if visual > 0.0 {
        *positive += visual;
    } else if visual < 0.0 {
        *negative += visual;
    }
}

/// The values stacked so far in one stack at one category. Chart.js updates controllers
/// in declaration order, so `applyStack` sees the `minBarLength` visual value of an earlier
/// dataset only when it was declared earlier ([`ChartSpec::declared_before`]); otherwise it
/// still sees the raw value. Unless dataset `order` reordered the series, every earlier
/// dataset was declared earlier: then only the running `applyStack(0)` fold is kept, and
/// the `(series, raw, visual)` history stays empty.
#[derive(Clone, Default)]
struct StackSeen {
    reordered: bool,
    history: Vec<(usize, f64, f64)>,
    /// `applyStack(0)` over the earlier visual values (the unreordered case).
    zero_visual: f64,
}

impl StackSeen {
    /// A stack that starts at `start`, 0 for Chart.js.
    fn new(spec: &ChartSpec, start: f64) -> Self {
        Self {
            zero_visual: start,
            reordered: !spec.chartjs_declaration_indices.is_empty(),
            ..Self::default()
        }
    }

    fn push(&mut self, series: usize, raw: f64, visual: f64) {
        if self.reordered {
            self.history.push((series, raw, visual));
        } else {
            super::mixed::push_stack(&mut self.zero_visual, visual);
        }
    }

    /// The `(positive, negative)` growth of earlier visual values that series `later`
    /// does not see yet: take it off visual offsets that carry every earlier growth.
    fn unseen_growth(&self, spec: &ChartSpec, later: usize) -> (f64, f64) {
        let (mut positive, mut negative) = (0.0, 0.0);
        for &(earlier, raw, visual) in &self.history {
            if !spec.declared_before(earlier, later) {
                carry_visual_value(&mut positive, &mut negative, raw, visual);
            }
        }
        (positive, negative)
    }

    /// Where Chart.js `applyStack(0)` starts a zero value of series `later`.
    fn zero_start(&self, spec: &ChartSpec, later: usize) -> f64 {
        if !self.reordered {
            return self.zero_visual;
        }
        let mut sum = 0.0;
        for &(earlier, raw, visual) in &self.history {
            let value = if spec.declared_before(earlier, later) {
                visual
            } else {
                raw
            };
            super::mixed::push_stack(&mut sum, value);
        }
        sum
    }
}

struct StackedMinBarLength<'a> {
    minimum: Option<f64>,
    positive_direction: f64,
    zero_direction: f64,
    pixel_start: f64,
    pixel_end: f64,
    scale: &'a crate::scale::ValueScale,
}

fn enforce_stacked_min_bar_length(
    base: f64,
    head: f64,
    value: f64,
    context: StackedMinBarLength<'_>,
) -> (f64, f64, f64) {
    let minimum = context
        .minimum
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, (context.pixel_end - context.pixel_start).abs()));
    let positive_direction = if value == 0.0 {
        context.zero_direction
    } else {
        context.positive_direction
    };
    let (base, head, visual) = min_bar_length_pixels(
        base,
        head,
        value,
        minimum,
        positive_direction,
        context.pixel_start,
        context.pixel_end,
    );
    // Chart.js replaces the stack's visual value with the post-minimum pixel span converted
    // back through the value scale, before the plot clips the head, so following datasets
    // start where the full minimum ends.
    let visual_value = visual.map_or(value, |(base, head)| {
        context.scale.unmap(head) - context.scale.unmap(base)
    });
    (base, head, visual_value)
}

/// 縦棒の全データ矩形を build_vertical と同一の式で算出する単一の真実源。
/// レンダラ(`build_vertical`)とモデル(`model::Geometry`)の両方がこれを呼ぶ。
/// 出力はカテゴリ順で、同一カテゴリ内は系列順。
/// 非積み上げ (dodge): category 外側 × series 内側で有限値のみ box を生成する。
///   欠損値 (get() None) と非有限値 (NaN / ±∞) は skip され、box は emit されない。
/// 非積み上げ・積み上げともに hard y bound で各端点を clip し、描画と geometry の範囲を
/// 揃える。
pub fn vertical_bar_boxes(spec: &ChartSpec, frame: &super::common::Frame) -> Vec<BarBox> {
    let mut boxes = Vec::new();
    for_each_vertical_bar_box(spec, frame, |b| boxes.push(b));
    boxes
}

/// [`vertical_bar_boxes`] と同じ box を同じ順序で、`Vec` に溜めずに逐次 `emit` へ渡す。
/// 描画経路はこちらを使い、全 box の一時配列(最大で数十 MiB)を持たない。
pub(crate) fn for_each_vertical_bar_box(
    spec: &ChartSpec,
    frame: &super::common::Frame,
    mut emit: impl FnMut(BarBox),
) {
    let n = spec.categories.len().max(1);
    // Per value axis: its frame, whether it is logarithmic, and its zero baseline.
    let axes: Vec<(std::borrow::Cow<'_, super::common::Frame>, bool, f64)> = (0..spec
        .value_axis_count())
        .map(|index| {
            let axis_frame = frame.for_value_axis(index);
            let is_log = spec.value_axis(index).scale_kind == crate::ir::ScaleKind::Logarithmic;
            let base_v = super::common::clip_base_value(0.0, &axis_frame.ticks);
            let baseline_y = axis_frame.ys.map(base_v);
            (axis_frame, is_log, baseline_y)
        })
        .collect();
    let (stack_groups, stack_group_count) = super::common::stack_group_indices(spec);
    let slots = super::common::BarSlots::of(spec);
    let value_stacked = matches!(
        spec.kind,
        crate::ir::ChartKind::Bar {
            value_stacked: true,
            ..
        }
    );

    if value_stacked {
        // 各棒を自分のスロットに置き、値は stack ID ごとに正負別に累積する。Chart.js は
        // スロット(index 軸の stacked)と値の累積(値軸の stacked)を独立に決めるので、
        // 別スロットの棒でも同じ stack の値の上に浮いて描かれる。
        for i in 0..spec.categories.len() {
            let (center, _, band_w) = super::common::x_index_band(spec, frame, i, n);
            // Raw sums preserve data stacking. Visual offsets separately carry minBarLength
            // expansion into the starting value of each following segment.
            let mut pos_acc = super::common::stack_starts(
                spec,
                &spec.y_axis,
                &stack_groups,
                stack_group_count,
                i,
                true,
            );
            let mut neg_acc = vec![0.0_f64; stack_group_count];
            let mut pos_visual_offsets = vec![0.0_f64; stack_group_count];
            let mut neg_visual_offsets = vec![0.0_f64; stack_group_count];
            // Where a zero bar starts per stack, raw and visual: Chart.js `applyStack(0)`
            // folds the earlier values in dataset order, so keep that fold as it goes.
            let mut zero_raw = pos_acc.clone();
            let starts = pos_acc.iter();
            let mut seen: Vec<StackSeen> =
                starts.map(|start| StackSeen::new(spec, *start)).collect();
            for (sidx, ser) in spec.series.iter().enumerate() {
                let (frame, is_log, _) = {
                    let (axis_frame, is_log, baseline_y) =
                        &axes[ser.value_axis.min(axes.len() - 1)];
                    (&**axis_frame, *is_log, *baseline_y)
                };
                let Some(&v) = ser.values.get(i) else {
                    continue;
                };
                if !is_renderable_value(v, is_log) {
                    continue;
                }
                let stack_group = stack_groups[sidx];
                let (slot, slot_count) = slots.at(spec, sidx, i);
                let (bx, bar_width) = category_bar_bounds(
                    center,
                    band_w,
                    slot,
                    slot_count,
                    ser.bar_geometry_at(i, spec.categories.len()),
                );
                if let Some(start) = ser.bar_start(i) {
                    // A floating bar stacks its end like any bar; it floats `[start, end]`
                    // above the earlier bars' visual ends (Chart.js `applyStack` reads
                    // `_visualValues`), and never enlarges them itself (`!floating`).
                    let unseen = seen[stack_group].unseen_growth(spec, sidx);
                    let offset = if v > 0.0 {
                        pos_acc[stack_group] + pos_visual_offsets[stack_group] - unseen.0
                    } else if v < 0.0 {
                        neg_acc[stack_group] + neg_visual_offsets[stack_group] - unseen.1
                    } else {
                        seen[stack_group].zero_start(spec, sidx)
                    };
                    super::mixed::push_stack(&mut zero_raw[stack_group], v);
                    seen[stack_group].push(sidx, v, v);
                    if v > 0.0 {
                        pos_acc[stack_group] += v;
                    } else {
                        neg_acc[stack_group] += v;
                    }
                    let (start_v, end_v) = floating_bar_span(start, v, offset);
                    let (base, head) = span_bar_pixels(
                        BarSpan::floating(start, start_v, end_v, actual_base(ser)),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        &frame.ys,
                        &frame.ticks,
                        false,
                        (frame.plot_top, frame.plot_bottom),
                    );
                    emit(BarBox {
                        series: sidx,
                        index: i,
                        value: v,
                        x: bx,
                        y: base.min(head),
                        w: bar_width,
                        h: (head - base).abs(),

                        base_at_bottom: base > head,
                        label_ends: unclipped_bar_ends(
                            (base, head),
                            (start_v, end_v),
                            ser.bar_geometry
                                .and_then(|geometry| geometry.min_bar_length),
                            &frame.ys,
                            &frame.ticks,
                        ),
                    });
                    continue;
                }
                let (v0, v1) = if v > 0.0 {
                    let lo = pos_acc[stack_group];
                    pos_acc[stack_group] += v;
                    let sum = pos_acc[stack_group];
                    (lo, sum)
                } else if v < 0.0 {
                    let hi = neg_acc[stack_group];
                    neg_acc[stack_group] += v;
                    (neg_acc[stack_group], hi)
                } else {
                    let start = seen[stack_group].zero_start(spec, sidx);
                    (start, start)
                };
                let (visible_start, visible_end) = if v == 0.0 {
                    let raw_start = zero_raw[stack_group];
                    (raw_start, raw_start)
                } else {
                    (v0, v1)
                };
                let (mut base_v, mut head_v) = if v > 0.0 { (v0, v1) } else { (v1, v0) };
                let unseen = seen[stack_group].unseen_growth(spec, sidx);
                let visual_offset = if v > 0.0 {
                    pos_visual_offsets[stack_group] - unseen.0
                } else if v < 0.0 {
                    neg_visual_offsets[stack_group] - unseen.1
                } else {
                    0.0
                };
                base_v += visual_offset;
                head_v += visual_offset;
                let base = frame
                    .ys
                    .map(super::common::clip_base_value(base_v, &frame.ticks));
                let head = frame
                    .ys
                    .map(super::common::clip_axis_value(head_v, &frame.ticks));
                let based = ser.bar_geometry.and_then(|geometry| geometry.base);
                let (base, head, visual_value) = if let Some(base_value) = based {
                    // Chart.js draws the bar from `base` to its stacked end.
                    based_bar_pixels(
                        ser,
                        base_value,
                        (head_v, v),
                        &frame.ys,
                        &frame.ticks,
                        false,
                        (frame.plot_top, frame.plot_bottom),
                    )
                } else {
                    enforce_stacked_min_bar_length(
                        base,
                        head,
                        v,
                        StackedMinBarLength {
                            minimum: min_bar_length_for_visible_interval(
                                ser.bar_geometry
                                    .and_then(|geometry| geometry.min_bar_length),
                                visible_start,
                                visible_end,
                                &frame.ticks,
                                &frame.ys,
                            ),
                            positive_direction: value_pixel_direction(
                                &frame.ys,
                                &frame.ticks,
                                -1.0,
                            ),
                            // Chart.js `barSign` grows a zero bar by axis orientation, not by
                            // `reverse`.
                            zero_direction: if frame.ticks.min >= 0.0 { -1.0 } else { 1.0 },
                            pixel_start: frame.plot_top,
                            pixel_end: frame.plot_bottom,
                            scale: &frame.ys,
                        },
                    )
                };
                carry_visual_value(
                    &mut pos_visual_offsets[stack_group],
                    &mut neg_visual_offsets[stack_group],
                    v,
                    visual_value,
                );
                super::mixed::push_stack(&mut zero_raw[stack_group], v);
                seen[stack_group].push(sidx, v, visual_value);
                let y_top = base.min(head);
                let h = (head - base).abs();
                emit(BarBox {
                    series: sidx,
                    index: i,
                    value: v,
                    x: bx,
                    y: y_top,
                    w: bar_width,
                    h,
                    base_at_bottom: base > head,
                    label_ends: unclipped_bar_ends(
                        (base, head),
                        (based.unwrap_or(base_v), head_v),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        &frame.ys,
                        &frame.ticks,
                    ),
                });
            }
        }
    } else {
        // 積み上げなし: 各系列をスロット(dodge、または同じ stack ID の共有スロット)に
        // baseline から描く。非有限値(null→NaN も含む)はギャップとしてスキップ。
        for i in 0..spec.categories.len() {
            let (center, _, band_w) = super::common::x_index_band(spec, frame, i, n);
            for (sidx, ser) in spec.series.iter().enumerate() {
                let (frame, is_log, baseline_y) = {
                    let (axis_frame, is_log, baseline_y) =
                        &axes[ser.value_axis.min(axes.len() - 1)];
                    (&**axis_frame, *is_log, *baseline_y)
                };
                let (slot, slot_count) = slots.at(spec, sidx, i);
                let (bx, bar_width) = category_bar_bounds(
                    center,
                    band_w,
                    slot,
                    slot_count,
                    ser.bar_geometry_at(i, spec.categories.len()),
                );
                let Some(&v) = ser.values.get(i) else {
                    continue;
                };
                if !is_renderable_value(v, is_log) {
                    continue;
                }
                if let Some(start) = ser.bar_start(i) {
                    let (base, head) = span_bar_pixels(
                        BarSpan::floating(start, start, v, actual_base(ser)),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        &frame.ys,
                        &frame.ticks,
                        false,
                        (frame.plot_top, frame.plot_bottom),
                    );
                    emit(BarBox {
                        series: sidx,
                        index: i,
                        value: v,
                        x: bx,
                        y: base.min(head),
                        w: bar_width,
                        h: (head - base).abs(),

                        base_at_bottom: base > head,
                        label_ends: unclipped_bar_ends(
                            (base, head),
                            (start, v),
                            ser.bar_geometry
                                .and_then(|geometry| geometry.min_bar_length),
                            &frame.ys,
                            &frame.ticks,
                        ),
                    });
                    continue;
                }
                if let Some(base_value) = ser.bar_geometry.and_then(|geometry| geometry.base) {
                    let (base, head, _) = based_bar_pixels(
                        ser,
                        base_value,
                        (v, v),
                        &frame.ys,
                        &frame.ticks,
                        false,
                        (frame.plot_top, frame.plot_bottom),
                    );
                    emit(BarBox {
                        series: sidx,
                        index: i,
                        value: v,
                        x: bx,
                        y: base.min(head),
                        w: bar_width,
                        h: (head - base).abs(),

                        base_at_bottom: base > head,
                        label_ends: unclipped_bar_ends(
                            (base, head),
                            (base_value, v),
                            ser.bar_geometry
                                .and_then(|geometry| geometry.min_bar_length),
                            &frame.ys,
                            &frame.ticks,
                        ),
                    });
                    continue;
                }
                let vy = frame
                    .ys
                    .map(super::common::clip_axis_value(v, &frame.ticks));
                let (base, head) = enforce_min_bar_length(
                    baseline_y,
                    vy,
                    v,
                    min_bar_length_for_visible_interval(
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        0.0,
                        v,
                        &frame.ticks,
                        &frame.ys,
                    ),
                    min_bar_direction(v, &frame.ys, &frame.ticks, false),
                    frame.plot_top,
                    frame.plot_bottom,
                );
                let y_top = base.min(head);
                let h = (head - base).abs();
                emit(BarBox {
                    series: sidx,
                    index: i,
                    value: v,
                    x: bx,
                    y: y_top,
                    w: bar_width,
                    h,
                    base_at_bottom: base > head,
                    label_ends: unclipped_bar_ends(
                        (base, head),
                        (0.0, v),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        &frame.ys,
                        &frame.ticks,
                    ),
                });
            }
        }
    }
}

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    match spec.kind {
        crate::ir::ChartKind::Bar {
            horizontal: true, ..
        } => build_horizontal(spec, m),
        _ => build_vertical(spec, m),
    }
}

/// TextMeasurer が受け取れる有限なフォントサイズへ正規化する。
fn finite_measure_font_size(font_size: f64) -> f32 {
    if font_size.is_nan() {
        0.0
    } else if font_size.is_finite() {
        font_size.clamp(0.0, f32::MAX as f64) as f32
    } else if font_size.is_sign_positive() {
        f32::MAX
    } else {
        0.0
    }
}

/// 横棒レイアウト用の文字幅。非有限の計測結果は境界計算へ伝播させない。
fn finite_text_width(m: &TextMeasurer, text: &str, font_size: f64) -> f64 {
    let width = m.width(text, finite_measure_font_size(font_size));
    if width.is_finite() {
        (width as f64).max(0.0)
    } else {
        0.0
    }
}

/// 横棒の左右凡例帯幅。巨大な fontSize でも有限な境界を返す。
fn horizontal_legend_band_width(
    spec: &ChartSpec,
    m: &TextMeasurer,
    names: &[String],
    font_size: f64,
    options: &crate::ir::LegendOptions,
) -> f64 {
    match crate::layout::common::chartjs_series_legend(spec, m, spec.theme.font_size) {
        Some(placed) => placed.thickness(),
        None => {
            crate::layout::common::legend_band_width_vertical_styled(m, names, font_size, options)
        }
    }
}

/// 横棒の値軸端ラベル用のプロット境界を算出する。
///
/// 端のラベルは中央寄せなので、左端と右端を別々に余白化する。右端は最後の
/// tick の幅だけを使い、左端はラベルが canvas の左端を越える場合にだけ補う。
/// 基準境界は canvas 内へ正規化し、余白が大きすぎる有限値では比例縮小する。
/// LinearScale が全値を同一点へ写すのを防ぐため、最低限のプロット幅を残す。
/// 軸の実際のラベル形式で幅を測る。とくに log 軸を `fmt_num`(小数2桁丸め)で
/// 測ると、1e-15 のような端ラベルが実際より短く見積もられ、はみ出す。
struct HorizontalTickLabels<'a> {
    axis: &'a crate::ir::AxisSpec,
    temporal_ticks: Option<&'a [crate::temporal::TemporalTick]>,
    /// Room a Chart.js title or `layout.padding` already keeps outside the chart, which
    /// the edge labels may reach into.
    outside: crate::ir::LayoutPadding,
}

fn horizontal_plot_bounds(
    base_left: f64,
    base_right: f64,
    canvas_width: f64,
    ticks: &NiceTicks,
    m: &TextMeasurer,
    label_font: f64,
    labels: HorizontalTickLabels<'_>,
) -> (f64, f64) {
    let canvas_width = if canvas_width.is_finite() {
        canvas_width.max(MIN_HORIZONTAL_PLOT_WIDTH)
    } else {
        MIN_HORIZONTAL_PLOT_WIDTH
    };
    let mut base_left = if base_left.is_finite() {
        base_left
    } else if base_left.is_sign_positive() {
        canvas_width
    } else {
        0.0
    };
    let mut base_right = if base_right.is_finite() {
        base_right
    } else if base_right.is_sign_positive() {
        canvas_width
    } else {
        0.0
    };
    base_left = base_left.clamp(0.0, canvas_width - MIN_HORIZONTAL_PLOT_WIDTH);
    base_right = base_right.clamp(0.0, canvas_width);
    if base_right - base_left < MIN_HORIZONTAL_PLOT_WIDTH {
        base_right = base_left + MIN_HORIZONTAL_PLOT_WIDTH;
        if base_right > canvas_width {
            base_right = canvas_width;
            base_left = (base_right - MIN_HORIZONTAL_PLOT_WIDTH).max(0.0);
        }
    }
    let tick_width = |index: usize, tick: f64| {
        if labels.axis.ticks.hide_labels {
            return 0.0;
        }
        let label = labels
            .temporal_ticks
            .and_then(|ticks| ticks.get(index))
            .map(|tick| tick.label.clone())
            .unwrap_or_else(|| crate::layout::common::format_axis_tick(labels.axis, ticks, tick));
        finite_text_width(m, &label, label_font)
    };
    let first_w = ticks
        .ticks
        .first()
        .map(|&tick| tick_width(0, tick))
        .unwrap_or(0.0);
    let last_w = ticks
        .ticks
        .last()
        .map(|&tick| tick_width(ticks.ticks.len() - 1, tick))
        .unwrap_or(0.0);
    // A reversed value axis puts the last tick label on the left edge.
    let (left_w, right_w) = if labels.axis.ticks.reverse {
        (last_w, first_w)
    } else {
        (first_w, last_w)
    };
    // How far the edge labels reach past their ticks (centred, or by `ticks.align`).
    let count = ticks.ticks.len();
    let share = |visual: usize| {
        crate::layout::common::anchor_left_share(crate::layout::common::x_tick_label_anchor(
            labels.axis,
            visual,
            count,
        ))
    };
    // Chart.js `_calculatePadding` adds the tick padding to the edge labels' reach.
    let padding = labels
        .axis
        .ticks
        .label_padding
        .filter(|_| !labels.axis.ticks.hide_labels && count > 0)
        .unwrap_or(0.0);
    let left_half = left_w * share(0) + padding;
    let right_half = right_w * (1.0 - share(count.saturating_sub(1))) + padding;
    let left_pad = (left_half - labels.outside.left - base_left).max(0.0);
    let right_pad = (right_half - labels.outside.right).max(0.0);
    let available_width = (base_right - base_left).max(0.0);
    let max_edge_padding = (available_width - MIN_HORIZONTAL_PLOT_WIDTH).max(0.0);
    let edge_padding = left_pad + right_pad;
    let scale = if edge_padding > max_edge_padding && edge_padding > 0.0 {
        max_edge_padding / edge_padding
    } else {
        1.0
    };
    let plot_left = base_left + left_pad * scale;
    let plot_right = (base_right - right_pad * scale).max(plot_left);
    (plot_left, plot_right)
}

fn build_vertical(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let frame = super::common::compute(spec, m);

    let mut items: Vec<Prim> = Vec::new();
    super::common::draw_frame(&mut items, spec, &frame, m);
    let datasets_start = items.len();
    let mut label_targets = Vec::new();

    // bar 本体: 矩形は共有 vertical_bar_boxes(単一真実源)から、値ラベルは box から導出。
    let value_stacked = matches!(
        spec.kind,
        crate::ir::ChartKind::Bar {
            value_stacked: true,
            ..
        }
    );
    let stacked = value_stacked;
    let series_is_log = |series: usize| {
        spec.value_axis(spec.series[series].value_axis).scale_kind
            == crate::ir::ScaleKind::Logarithmic
    };
    let (stack_groups, stack_group_count) = super::common::stack_group_indices(spec);
    // 箱は全件を Vec に溜めず逐次描画する。積み上げ時の「同じ stack・同符号の後続
    // セグメントがあるか」はカテゴリ内で完結するので、1 カテゴリ分(最大で系列数)だけ保持する。
    let middle = MiddleStacks::of(spec);
    // Vega-Lite rounds the corners of a whole stack.
    let mut vega_stacks: Vec<Option<StackShape>> = Vec::new();
    if value_stacked && has_rounded_vega_bars(spec) {
        vega_stacks = vec![None; spec.categories.len()];
        for_each_vertical_bar_box(spec, &frame, |b| {
            let bounds = BarBounds {
                x: b.x,
                y: b.y,
                w: b.w,
                h: b.h,
            };
            let base = if b.base_at_bottom {
                BarSide::Bottom
            } else {
                BarSide::Top
            };
            if let Some(stack) = vega_stacks.get_mut(b.index) {
                join_stack(stack, StackShape::of(bounds, base));
            }
        });
    }
    let mut render_box = |b: &BarBox, has_later_same_sign: bool| {
        let ser = &spec.series[b.series];
        if let Some(financial) = ser.financial.as_deref() {
            items.extend(super::chartjs_financial::primitives(
                financial, ser, b, &frame,
            ));
            if ser.data_label.is_some()
                && let Some(geometry) =
                    super::chartjs_financial::label_geometry(financial, ser, b, &frame)
            {
                label_targets.push(super::datalabels::LabelTarget {
                    series: b.series,
                    index: b.index,
                    geometry,
                });
            }
            return;
        }
        let (value_ticks, value_scale) = frame.value_axis_scale(ser.value_axis);
        // Each dataset's own value scale says which way it grows (a scale may be reversed).
        let positive_moves_up = value_pixel_direction(value_scale, value_ticks, -1.0) < 0.0;
        // A zero bar stretched by `minBarLength` grows the way Chart.js `barSign` points
        // (see `min_bar_direction`), which ignores `reverse`; other bars follow the scale.
        // A floating bar grows from its start towards its end.
        let growth = ser
            .bar_start(b.index)
            .map_or(b.value, |start| b.value - start);
        let based = ser
            .bar_geometry
            .and_then(|geometry| geometry.base)
            .filter(|_| ser.bar_start(b.index).is_none());
        let grows_up = if let Some(base_value) = based {
            // A bar with a `base` option grows from that value towards its (stacked) end,
            // which the box keeps even when `minBarLength` centres it on the base.
            if b.h > 0.0 {
                b.base_at_bottom
            } else {
                zero_bar_direction(value_ticks, false, base_value) < 0.0
            }
        } else if growth == 0.0 {
            zero_bar_direction(value_ticks, false, actual_base(ser)) < 0.0
        } else {
            (growth > 0.0) == positive_moves_up
        };
        let base_side = if grows_up {
            BarSide::Bottom
        } else {
            BarSide::Top
        };
        let primitive = series_bar_primitive(
            BarBounds {
                x: b.x,
                y: b.y,
                w: b.w,
                h: b.h,
            },
            ser,
            b.index,
            base_side,
            // Chart.js `enableBorderRadius` always rounds a floating bar.
            !has_later_same_sign || ser.bar_start(b.index).is_some(),
            middle
                .as_ref()
                .and_then(|middle| middle.position(spec, b.series, b.index)),
            vega_stacks.get(b.index).copied().flatten(),
        );
        let primitive = if matches!(spec.x_positions, crate::ir::XPositions::Category)
            && !spec.x_axis.offset
            && (b.x < frame.plot_left || b.x + b.w > frame.plot_right)
        {
            clip_bar_primitive_to_plot(primitive, &frame)
        } else {
            primitive
        };
        items.push(primitive);
        if ser.data_label.is_some() {
            label_targets.push(super::datalabels::LabelTarget {
                series: b.series,
                index: b.index,
                geometry: {
                    let (top, bottom) = b.label_ends.map_or((b.y, b.y + b.h), |(base, head)| {
                        (base.min(head), base.max(head))
                    });
                    super::datalabels::LabelGeometry::Bar {
                        left: b.x,
                        top,
                        right: b.x + b.w,
                        bottom,
                        horizontal: false,
                    }
                },
            });
        }
    };
    // Bars sharing a slot through Chart.js stack ids can overlap; Chart.js paints them
    // last to first.
    let overlapping_slots = super::common::bars_may_overlap(spec);
    // Chart.js paints whole datasets last to first, so where bars can overlap (a shared
    // slot, or wide bars reaching a neighbouring category, stacked or not) they are
    // collected for the whole chart and painted dataset by dataset.
    let paint_all_last_to_first = overlapping_slots;
    let has_rows = !spec.vega_bar_rows.is_empty();
    let mut pending: Vec<BarBox> = Vec::new();
    let mut flush = |pending: &mut Vec<BarBox>| {
        if pending.is_empty() {
            return;
        }
        if has_rows {
            pending.sort_by_key(|b| vega_bar_row(spec, b.series, b.index));
        }
        if !stacked {
            // Chart.js paints datasets last to first, so where bars share a slot without
            // stacking the first dataset ends on top.
            if overlapping_slots {
                for b in by_series_last_to_first(pending) {
                    render_box(b, false);
                }
            } else {
                for b in pending.iter() {
                    render_box(b, false);
                }
            }
            pending.clear();
            return;
        }
        let has_later_same_sign = stacked_bar_has_later_segments(
            pending.iter().map(|b| {
                (
                    b.index,
                    stack_groups[b.series],
                    b.value,
                    b.h > 0.0 && is_renderable_value(b.value, series_is_log(b.series)),
                )
            }),
            stack_group_count,
        );
        let boxes: Vec<(&BarBox, bool)> = pending.iter().zip(has_later_same_sign).collect();
        if paint_all_last_to_first {
            let mut boxes = boxes;
            boxes.sort_by_key(|(b, _)| std::cmp::Reverse(b.series));
            for (b, has_later) in boxes {
                render_box(b, has_later);
            }
        } else {
            for (b, has_later) in boxes {
                render_box(b, has_later);
            }
        }
        pending.clear();
    };
    for_each_vertical_bar_box(spec, &frame, |b| {
        // 非積み上げは 1 件ずつ、積み上げ(と重なりうる共有スロット)はカテゴリが
        // 変わった時点で描画する。
        if (!stacked && !overlapping_slots && !has_rows)
            || (!paint_all_last_to_first
                && !has_rows
                && pending.last().is_some_and(|last| last.index != b.index))
        {
            flush(&mut pending);
        }
        pending.push(b);
    });
    flush(&mut pending);
    items.extend(stack_outlines(spec, &vega_stacks));
    let datasets_end = items.len();
    items.extend(super::datalabels::draw(
        spec,
        &label_targets,
        super::datalabels::Area {
            left: frame.plot_left,
            top: frame.plot_top,
            right: frame.plot_right,
            bottom: frame.plot_bottom,
        },
        m,
    ));
    super::chartjs_annotation::draw_vertical(spec, &frame, m).insert_into(
        &mut items,
        datasets_start,
        datasets_end,
    );

    Scene {
        width: spec.width,
        height: spec.height,
        items,
    }
}

/// 横棒(indexAxis:"y"): 値軸=X(左→右非反転)、カテゴリ軸=Y(上→下)。
/// 縦向き前提の common::compute/draw_frame は使わず、転置レイアウトを自前で描く。
fn build_horizontal(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let (mut scene, layout) = build_horizontal_with_geometry(spec, m);
    horizontal_annotations(spec, &layout, m).insert_into(
        &mut scene.items,
        layout.datasets_start,
        layout.datasets_end,
    );
    scene
}

/// The chartjs-plugin-annotation layers of a horizontal bar or mixed chart.
pub(crate) fn horizontal_annotations(
    spec: &ChartSpec,
    layout: &HorizontalBarLayout,
    m: &TextMeasurer,
) -> super::chartjs_annotation::Layers {
    if spec.chartjs_annotations.is_empty() {
        return super::chartjs_annotation::Layers::default();
    }
    let index_pixel: Box<dyn Fn(f64) -> f64 + '_> =
        match (&layout.index_temporal, layout.chartjs_index_band) {
            (Some((_, scale)), Some(_)) => Box::new(move |value: f64| {
                scale.map_millis(value.clamp(i64::MIN as f64, i64::MAX as f64) as i64)
            }),
            _ => horizontal_index_pixel(spec, layout.plot_top, layout.plot_bottom),
        };
    super::chartjs_annotation::draw_horizontal(
        spec,
        super::chartjs_annotation::Area {
            left: layout.plot_left,
            top: layout.plot_top,
            right: layout.plot_right,
            bottom: layout.plot_bottom,
        },
        index_pixel.as_ref(),
        &layout.value_scale,
        m,
    )
}

pub(crate) fn horizontal_bar_layout(spec: &ChartSpec, m: &TextMeasurer) -> HorizontalBarLayout {
    build_horizontal_with_geometry(spec, m).1
}

/// The scales the axes of a horizontal bar chart stand for.
pub(crate) fn horizontal_axis_scales(
    spec: &ChartSpec,
    m: &TextMeasurer,
) -> super::vega_axes::ViewScales {
    use super::vega_axes::{AxisScale, ViewScales};
    let layout = lay_out_horizontal(spec, m, None, false).1;
    let (top, bottom) = (layout.plot_top, layout.plot_bottom);
    let y = match layout.index_temporal {
        Some((ticks, scale)) => AxisScale::temporal(ticks, scale),
        None => AxisScale::categories(&spec.categories, spec.y_axis.band_padding, |index| {
            horizontal_category_position(spec, index, spec.categories.len().max(1), top, bottom)
        }),
    };
    ViewScales {
        plot: super::vega_composition::PlotRect {
            left: layout.plot_left,
            top,
            right: layout.plot_right,
            bottom,
        },
        x: Some(AxisScale::Continuous {
            ticks: layout.value_ticks,
            minor: layout.value_minor_ticks,
            temporal: layout.value_temporal_ticks,
            scale: layout.value_scale,
        }),
        y: Some(y),
    }
}

/// The frame of [`horizontal_bar_layout`] at a cost that does not grow with the bars. Fitting
/// a view asks for it many times.
pub(crate) fn horizontal_bar_frame(
    spec: &ChartSpec,
    m: &TextMeasurer,
    temporal_values: Option<&[i64]>,
) -> HorizontalBarFrame {
    horizontal_frame_of(lay_out_horizontal(spec, m, temporal_values, false).1)
}

fn horizontal_frame_of(layout: HorizontalBarLayout) -> HorizontalBarFrame {
    HorizontalBarFrame {
        plot_left: layout.plot_left,
        plot_right: layout.plot_right,
        plot_top: layout.plot_top,
        plot_bottom: layout.plot_bottom,
        value_ticks: layout.value_ticks,
        value_scale: layout.value_scale,
    }
}

/// [`horizontal_bar_frame`] with each category's `(center, height)` band on the index
/// (y) scale, as the bars use them.
pub(crate) fn horizontal_bar_frame_and_bands(
    spec: &ChartSpec,
    m: &TextMeasurer,
    temporal_values: Option<&[i64]>,
) -> (HorizontalBarFrame, Vec<(f64, f64)>) {
    let layout = lay_out_horizontal(spec, m, temporal_values, false).1;
    let bands = horizontal_index_bands(spec, &layout);
    (horizontal_frame_of(layout), bands)
}

pub(crate) fn build_horizontal_with_temporal_values(
    spec: &ChartSpec,
    m: &TextMeasurer,
    temporal_values: &[i64],
) -> Scene {
    lay_out_horizontal(spec, m, Some(temporal_values), true).0
}

/// Whether the horizontal index (y) scale is offset by half a category, as Chart.js
/// `offset: true` (the bar default). Bar and mixed charts honor `offset: false`; a horizontal
/// line chart (a mixed chart without bars) defaults to it. Other horizontal layouts, and
/// Vega-Lite's bands, stay offset.
pub(crate) fn horizontal_index_offset(spec: &ChartSpec) -> bool {
    spec.y_axis.offset
        || !crate::layout::common::is_chartjs(spec)
        || !matches!(
            spec.kind,
            crate::ir::ChartKind::Mixed {
                horizontal: true,
                ..
            } | crate::ir::ChartKind::Bar {
                horizontal: true,
                ..
            }
        )
}

/// A category's `(center, spacing)` on the horizontal index (y) scale: band centers when
/// offset, otherwise edge to edge like Chart.js `offset: false`.
fn horizontal_category_position(
    spec: &ChartSpec,
    index: usize,
    count: usize,
    plot_top: f64,
    plot_bottom: f64,
) -> (f64, f64) {
    let height = plot_bottom - plot_top;
    if horizontal_index_offset(spec) {
        spec.y_axis
            .band_padding
            .position(index, count, plot_top, plot_bottom)
    } else if count <= 1 {
        // A lone category sits at the start of the scale, and its bar spans the whole scale.
        let start = if spec.y_axis.band_padding.reverse {
            plot_bottom
        } else {
            plot_top
        };
        (start, height)
    } else {
        let interval = height / (count - 1) as f64;
        // Chart.js `reverse` runs the categories up from the bottom edge.
        let index = if spec.y_axis.band_padding.reverse {
            count - 1 - index.min(count - 1)
        } else {
            index
        };
        (plot_top + index as f64 * interval, interval)
    }
}

/// The pixel of an index-scale value (a category index or epoch milliseconds) on a
/// horizontal chart: categories are spaced evenly, fractions in between.
pub(crate) fn horizontal_index_pixel(
    spec: &ChartSpec,
    plot_top: f64,
    plot_bottom: f64,
) -> Box<dyn Fn(f64) -> f64 + '_> {
    use crate::ir::XPositions;
    use crate::temporal::TemporalScale;
    match &spec.y_positions {
        XPositions::Category | XPositions::Linear { .. } => {
            let count = spec.categories.len().max(1);
            let (first, spacing) =
                horizontal_category_position(spec, 0, count, plot_top, plot_bottom);
            let step = if count <= 1 && !horizontal_index_offset(spec) {
                // Chart.js spans a lone category's scale over one value.
                if spec.y_axis.band_padding.reverse {
                    -spacing
                } else {
                    spacing
                }
            } else {
                horizontal_category_position(spec, 1, count, plot_top, plot_bottom).0 - first
            };
            Box::new(move |value: f64| first + value * step)
        }
        XPositions::Temporal { unix_millis } => {
            let (min, max) = crate::layout::common::temporal_index_domain(
                unix_millis,
                &spec.y_axis,
                horizontal_index_offset(spec),
            );
            let (start, end) =
                crate::layout::common::vega_time_range(&spec.y_axis, plot_top, plot_bottom);
            let scale = TemporalScale::with_domain(
                spec.y_axis.scale_kind,
                unix_millis,
                min,
                max,
                start,
                end,
            );
            Box::new(move |value: f64| {
                scale.map_millis(value.clamp(i64::MIN as f64, i64::MAX as f64) as i64)
            })
        }
    }
}

/// Each category's `(center, height)` band on the index (y) scale of a laid-out
/// horizontal chart.
pub(crate) fn horizontal_index_bands(
    spec: &ChartSpec,
    layout: &HorizontalBarLayout,
) -> Vec<(f64, f64)> {
    use crate::ir::XPositions;
    match (
        &spec.y_positions,
        &layout.index_temporal,
        layout.chartjs_index_band,
    ) {
        (XPositions::Temporal { unix_millis }, Some((_, scale)), Some(band_width)) => {
            let count = spec.categories.len();
            (0..count)
                .map(|index| {
                    let (center, _, height) = crate::layout::common::temporal_position_band(
                        unix_millis,
                        scale,
                        index,
                        count,
                        layout.plot_top,
                        layout.plot_bottom,
                        band_width,
                    );
                    (center, height)
                })
                .collect()
        }
        _ => horizontal_category_bands(spec, layout.plot_top, layout.plot_bottom),
    }
}

pub(crate) fn horizontal_category_bands(
    spec: &ChartSpec,
    plot_top: f64,
    plot_bottom: f64,
) -> Vec<(f64, f64)> {
    use crate::ir::XPositions;
    use crate::layout::common::{
        temporal_index_domain, temporal_position_band, temporal_position_band_width,
    };
    use crate::temporal::TemporalScale;

    let count = spec.categories.len().max(1);
    match &spec.y_positions {
        XPositions::Category | XPositions::Linear { .. } => (0..spec.categories.len())
            .map(|index| horizontal_category_position(spec, index, count, plot_top, plot_bottom))
            .collect(),
        XPositions::Temporal { unix_millis } => {
            let (min, max) =
                temporal_index_domain(unix_millis, &spec.y_axis, horizontal_index_offset(spec));
            let (start, end) =
                crate::layout::common::vega_time_range(&spec.y_axis, plot_top, plot_bottom);
            let scale = TemporalScale::with_domain(
                spec.y_axis.scale_kind,
                unix_millis,
                min,
                max,
                start,
                end,
            );
            let band_width = temporal_position_band_width(
                unix_millis,
                &scale,
                spec.categories.len(),
                plot_top,
                plot_bottom,
            );
            (0..spec.categories.len())
                .map(|index| {
                    let (center, _, height) = temporal_position_band(
                        unix_millis,
                        &scale,
                        index,
                        spec.categories.len(),
                        plot_top,
                        plot_bottom,
                        band_width,
                    );
                    (center, height)
                })
                .collect()
        }
    }
}

pub(crate) fn build_horizontal_with_geometry(
    spec: &ChartSpec,
    m: &TextMeasurer,
) -> (Scene, HorizontalBarLayout) {
    lay_out_horizontal(spec, m, None, true)
}

/// Tick pixel positions and their labels.
type TickPixels = Vec<(f64, String)>;

/// A value scale besides `x` of a horizontal bar chart, measured for its axis box.
struct HorizontalValueAxis {
    /// Its value axis index ([`crate::ir::Series::value_axis`]).
    index: usize,
    top: bool,
    /// The chart with this scale as its x axis.
    view: ChartSpec,
    ticks: crate::scale::NiceTicks,
    labels: Vec<String>,
    /// The axis box's height: labels band and title band.
    height: f64,
}

/// Lays out horizontal bars. Without `draw`, the scene and the layout's bars stay empty.
fn lay_out_horizontal(
    spec: &ChartSpec,
    m: &TextMeasurer,
    temporal_values: Option<&[i64]>,
    draw: bool,
) -> (Scene, HorizontalBarLayout) {
    use crate::ir::{ScaleKind, XPositions};
    use crate::layout::common::*;
    use crate::scale::{LinearScale, NiceTicks, ValueScale};
    use crate::scene::Anchor;
    use crate::temporal::TemporalScale;

    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    // 横棒は値軸が x のため x_axis を渡す（begin_at_zero/suggested も x_axis から読む）。
    let (dmin, dmax) = value_domain(spec, &spec.x_axis);
    let is_log = spec.x_axis.scale_kind == ScaleKind::Logarithmic;
    let is_temporal_x = is_temporal_scale(&spec.x_axis);
    let x_temporal_ticks = if is_temporal_x {
        temporal_axis_ticks(&spec.x_axis, dmin as i64, dmax as i64, spec.width)
    } else {
        Vec::new()
    };
    let (ticks, minor_ticks) = if is_temporal_x {
        (
            NiceTicks {
                min: dmin,
                max: dmax,
                step: 0.0,
                ticks: x_temporal_ticks
                    .iter()
                    .map(|tick| tick.unix_millis as f64)
                    .collect(),
                overflow: Default::default(),
            },
            Vec::new(),
        )
    } else if is_log {
        crate::scale::log_axis_ticks_oriented(
            dmin,
            dmax,
            spec.x_axis.min,
            spec.x_axis.max,
            spec.x_axis.ticks.reverse,
        )
    } else {
        (
            super::common::span_ungraced_range(
                configured_axis_ticks(dmin, dmax, &spec.x_axis),
                &spec.x_axis,
                |plain| value_domain(spec, plain),
            ),
            Vec::new(),
        )
    };

    // Value scales besides `x` (Chart.js `xAxisID`): axis boxes of their own below or above
    // the plot, in declaration order from the plot outwards.
    let extra_value_axes: Vec<HorizontalValueAxis> = spec
        .value_axes
        .iter()
        .flat_map(|axes| axes.extra.iter())
        .enumerate()
        .filter(|(_, extra)| {
            matches!(
                extra.side,
                crate::ir::AxisSide::Bottom | crate::ir::AxisSide::Top
            )
        })
        .map(|(position, extra)| {
            let index = position + 1;
            let view = x_axis_view(spec, &extra.axis, Vec::new());
            let (min, max) = value_domain_on(spec, &extra.axis, index);
            let ticks = span_ungraced_range(
                configured_axis_ticks(min, max, &extra.axis),
                &extra.axis,
                |plain| value_domain_on(spec, plain, index),
            );
            let labels = ticks
                .ticks
                .iter()
                .map(|&tick| format_axis_tick(&extra.axis, &ticks, tick))
                .collect();
            let height = x_label_band(&view) + x_axis_title_band(&view);
            HorizontalValueAxis {
                index,
                top: extra.side == crate::ir::AxisSide::Top,
                view,
                ticks,
                labels,
                height,
            }
        })
        .collect();
    let extra_band = |top: bool| -> f64 {
        extra_value_axes
            .iter()
            .filter(|axis| axis.top == top)
            .map(|axis| axis.height)
            .sum()
    };
    let (extra_top, extra_bottom) = (extra_band(true), extra_band(false));

    let y_temporal_positions = match &spec.y_positions {
        XPositions::Temporal { unix_millis } => Some(unix_millis.as_slice()),
        XPositions::Category | XPositions::Linear { .. } => None,
    };
    // Chart.js axes hold their tick marks inside the label gap; other front ends add them
    // outside (category y axes of those draw none).
    let y_tick_margin = if y_temporal_positions.is_some() {
        crate::layout::common::outside_tick_margin(&spec.y_axis)
    } else {
        0.0
    };
    let x_tick_margin = crate::layout::common::outside_tick_margin(&spec.x_axis);
    let y_temporal_domain = y_temporal_positions.map(|positions| {
        temporal_index_domain(positions, &spec.y_axis, horizontal_index_offset(spec))
    });
    let mut y_temporal_ticks = y_temporal_domain
        .map(|(min, max)| temporal_axis_ticks(&spec.y_axis, min, max, spec.height))
        .unwrap_or_default();

    let x_font = crate::layout::common::tick_label_font(spec, &spec.x_axis);
    let x_ink = crate::layout::common::tick_label_ink(spec, &spec.x_axis);
    let x_band = crate::layout::common::x_label_band(spec);

    let legend_title = crate::layout::common::legend_title(spec);
    // 凡例の有無(Top/Bottom/Left/Right かつ名前付き系列またはタイトルあり)。
    let has_legend = matches!(
        spec.legend,
        crate::ir::LegendPos::Top
            | crate::ir::LegendPos::Bottom
            | crate::ir::LegendPos::Left
            | crate::ir::LegendPos::Right
    ) && (crate::layout::common::has_named_legend_series(spec)
        || legend_title.is_some());

    let title_band = if spec.title.is_some() {
        TITLE_BAND
    } else {
        0.0
    };
    let legend_font = legend_label_font_size(&spec.legend_options, spec.theme.font_size);
    let legend_height = crate::layout::common::chartjs_series_legend(spec, m, spec.theme.font_size)
        .map_or_else(
            || {
                legend_horizontal_band_height(
                    &spec.legend_options,
                    spec.theme.font_size,
                    legend_title.is_some(),
                )
            },
            |placed| placed.thickness(),
        );
    let legend_top = if has_legend && spec.legend == crate::ir::LegendPos::Top {
        legend_height
    } else {
        0.0
    };
    let legend_bottom = if has_legend && spec.legend == crate::ir::LegendPos::Bottom {
        legend_height
    } else {
        0.0
    };
    // Left/Right の凡例帯幅(系列名から算出)。
    let mut series_names: Vec<String> = spec.series.iter().map(|s| s.name.clone()).collect();
    series_names.extend(legend_title.map(str::to_owned));
    let legend_left = if has_legend && spec.legend == crate::ir::LegendPos::Left {
        horizontal_legend_band_width(spec, m, &series_names, legend_font, &spec.legend_options)
    } else {
        0.0
    };
    let legend_right = if has_legend && spec.legend == crate::ir::LegendPos::Right {
        horizontal_legend_band_width(spec, m, &series_names, legend_font, &spec.legend_options)
    } else {
        0.0
    };

    // Y 軸タイトル(回転テキスト)の帯幅 / X 軸タイトルの帯高。title=None(既定)なら 0.0。
    let y_title_w = spec
        .y_axis
        .title
        .as_ref()
        .map(|title| crate::layout::common::y_axis_title_band(spec, title))
        .unwrap_or(0.0);
    let x_title_h = crate::layout::common::x_axis_title_band(spec);
    let x_top = spec.x_axis.top;
    let primary_box = x_band + x_tick_margin + x_title_h;
    let (plot_top, plot_bottom) = if x_top {
        crate::layout::common::plot_vertical_edges(
            spec,
            outer_pad(spec) + title_band + legend_top + extra_top + primary_box,
            outer_pad(spec) + legend_bottom + extra_bottom,
            legend_bottom,
            0.0,
        )
    } else {
        crate::layout::common::plot_vertical_edges(
            spec,
            outer_pad(spec) + title_band + legend_top + extra_top,
            outer_pad(spec) + x_band + legend_bottom + x_tick_margin + extra_bottom,
            legend_bottom,
            x_title_h,
        )
    };
    // A Chart.js time axis builds its ticks the way `TimeScale` does, over the plot's
    // height, which the y labels' width does not change: the labels are measured on them.
    let (chartjs_y_time, y_category_kept) = {
        let (_, top, _, bottom) = crate::layout::common::chartjs_auto_padded_edges(
            spec,
            (0.0, plot_top, spec.width, plot_bottom),
        );
        let time = crate::layout::common::chartjs_y_time(spec, m, bottom - top);
        // A Chart.js category index scale drops the labels that do not fit (`autoSkip`).
        let kept = (time.is_none() && y_temporal_positions.is_none())
            .then(|| {
                crate::layout::common::chartjs_y_category_kept(
                    spec,
                    m,
                    bottom - top,
                    horizontal_index_offset(spec),
                )
            })
            .flatten();
        (time, kept)
    };
    let y_category_shown = |index: usize| {
        y_category_kept
            .as_ref()
            .is_none_or(|kept| kept.binary_search(&index).is_ok())
    };
    if let Some(time) = &chartjs_y_time {
        y_temporal_ticks = time.kept_ticks();
    }
    // インデックス軸ラベル幅(左軸): category なら各ラベル、temporal なら表示 tick の最大幅。
    let mut max_cat_w = 0.0_f64;
    let index_labels = if y_temporal_positions.is_some() {
        y_temporal_ticks
            .iter()
            .map(|tick| tick.label.as_str())
            .collect::<Vec<_>>()
    } else {
        // `fit` measures the labels that auto-skip keeps.
        spec.categories
            .iter()
            .enumerate()
            .filter(|(index, _)| y_category_shown(*index))
            .map(|(_, label)| label.as_str())
            .collect()
    };
    let y_font = crate::layout::common::tick_label_font(spec, &spec.y_axis);
    let y_ink = crate::layout::common::tick_label_ink(spec, &spec.y_axis);
    let y_labels_shown = !spec.y_axis.ticks.hide_labels;
    match spec.y_axis.ticks.label_layout {
        // A Chart.js time axis measures its kept labels, or a sample of them.
        _ if chartjs_y_time.is_some() => {
            max_cat_w = chartjs_y_time.as_ref().map_or(0.0, |time| time.label_width);
        }
        // Chart.js `_getLabelSizes` measures a sample of the labels (`sampleSize`,
        // `maxTicksLimit`).
        Some(layout)
            if y_temporal_positions.is_none()
                && (layout.sample_size.is_some()
                    || spec.y_axis.ticks.auto_skip_limit.is_some()) =>
        {
            let ticks: Vec<usize> = (0..index_labels.len()).collect();
            max_cat_w = crate::layout::common::chartjs_label_sizes(
                m,
                &index_labels,
                &ticks,
                y_font,
                layout,
                &spec.y_axis,
            )
            .widest;
        }
        _ => {
            for c in index_labels {
                let w = finite_text_width(m, c, y_font);
                if w > max_cat_w {
                    max_cat_w = w;
                }
            }
        }
    }
    let cat_w = crate::layout::common::y_label_room(&spec.y_axis, max_cat_w);
    let base_left = outer_pad(spec) + cat_w + y_title_w + y_tick_margin + legend_left;
    // Tick label x relative to the plot's left edge, and its anchor.
    let (y_label_dx, y_label_anchor) = crate::layout::common::y_tick_label_anchor(
        &spec.y_axis,
        0.0,
        false,
        max_cat_w,
        cat_w + y_title_w + y_tick_margin,
    );
    let x_labels: Vec<String> = ticks
        .ticks
        .iter()
        .enumerate()
        .map(|(index, &tick)| {
            axis_temporal_tick_label(&spec.x_axis, &ticks, &x_temporal_ticks, index, tick)
        })
        .collect();
    let (plot_left, plot_right) = horizontal_plot_bounds(
        base_left,
        spec.width - outer_pad(spec) - legend_right,
        spec.width,
        &ticks,
        m,
        x_font,
        HorizontalTickLabels {
            axis: &spec.x_axis,
            temporal_ticks: is_temporal_x.then_some(x_temporal_ticks.as_slice()),
            outside: super::common::chartjs_outside(spec),
        },
    );
    // Chart.js pads the plot for the widest edge labels of any x scale.
    let (plot_left, plot_right) =
        extra_value_axes
            .iter()
            .fold((plot_left, plot_right), |(left, right), axis| {
                let (axis_left, axis_right) = horizontal_plot_bounds(
                    base_left,
                    spec.width - outer_pad(spec) - legend_right,
                    spec.width,
                    &axis.ticks,
                    m,
                    tick_label_font(&axis.view, &axis.view.x_axis),
                    HorizontalTickLabels {
                        axis: &axis.view.x_axis,
                        temporal_ticks: None,
                        outside: super::common::chartjs_outside(spec),
                    },
                );
                (
                    left.max(axis_left),
                    right.min(axis_right).max(left.max(axis_left)),
                )
            });
    // The category (or temporal) labels nearest the ends stay inside the canvas too.
    // Chart.js `position: "top"` puts the x axis box (labels and title) between the top
    // boxes and the plot.
    let (plot_left, plot_top, plot_right, plot_bottom) =
        crate::layout::common::chartjs_auto_padded_edges(
            spec,
            (plot_left, plot_top, plot_right, plot_bottom),
        );
    // The x axis line and which way its tick marks and labels go from it.
    let (x_edge, x_out) = if x_top {
        (plot_top, -1.0)
    } else {
        (plot_bottom, 1.0)
    };
    let y_temporal_scale = match &chartjs_y_time {
        Some(time) => Some(time.scale(spec.y_axis.scale_kind, plot_top, plot_bottom)),
        None => y_temporal_positions
            .zip(y_temporal_domain)
            .map(|(positions, (min, max))| {
                let (start, end) =
                    crate::layout::common::vega_time_range(&spec.y_axis, plot_top, plot_bottom);
                TemporalScale::with_domain(spec.y_axis.scale_kind, positions, min, max, start, end)
            }),
    };
    let y_temporal_band_width =
        y_temporal_positions
            .zip(y_temporal_scale.as_ref())
            .map(|(positions, scale)| {
                let width = temporal_position_band_width(
                    positions,
                    scale,
                    spec.categories.len(),
                    plot_top,
                    plot_bottom,
                );
                // Chart.js `computeMinSampleSize` also measures the gaps between the
                // ticks that auto-skip kept.
                let tick_gap = chartjs_y_time.as_ref().and_then(|_| {
                    y_temporal_ticks
                        .windows(2)
                        .map(|pair| {
                            (scale.map_millis(pair[1].unix_millis)
                                - scale.map_millis(pair[0].unix_millis))
                            .abs()
                        })
                        .filter(|gap| gap.is_finite() && *gap > 0.0)
                        .min_by(f64::total_cmp)
                });
                tick_gap.map_or(width, |gap| width.min(gap))
            });

    let (ticks, minor_ticks) = super::common::chartjs_log_horizontal_skip(
        spec,
        &spec.x_axis,
        ticks,
        minor_ticks,
        plot_right - plot_left,
        m,
    );
    // Auto-skip may drop log ticks: label the ones left.
    let x_labels: Vec<String> = if is_log {
        ticks
            .ticks
            .iter()
            .map(|&tick| super::common::format_axis_tick(&spec.x_axis, &ticks, tick))
            .collect()
    } else {
        x_labels
    };
    // 値→X(非反転)。対数軸は log10 空間の LinearScale を内側に持つ ValueScale::Log。
    // ticks.min/max は log_axis_ticks の戻り値で、Chart.js の bounds: 'ticks' と同じく
    // データドメインを最初と最後の生成目盛まで広げたもの(scale.min/max がそれ)。
    let (x_start, x_end) = super::common::oriented(&spec.x_axis, plot_left, plot_right);
    let xs = if is_temporal_x {
        let values = temporal_values.map_or_else(
            || {
                spec.series
                    .iter()
                    .filter(|series| series.value_axis == 0)
                    .flat_map(|series| &series.values)
                    .filter(|value| value.is_finite() && value.abs() <= 8.64e15)
                    .map(|value| value.trunc() as i64)
                    .collect::<Vec<_>>()
            },
            <[i64]>::to_vec,
        );
        ValueScale::Temporal(TemporalScale::with_domain(
            spec.x_axis.scale_kind,
            &values,
            dmin as i64,
            dmax as i64,
            x_start,
            x_end,
        ))
    } else if is_log {
        ValueScale::Log {
            inner: LinearScale::new(ticks.min.log10(), ticks.max.log10(), x_start, x_end),
            floor: ticks.min,
        }
    } else {
        ValueScale::Linear(LinearScale::of_axis(
            &spec.x_axis.ticks,
            (ticks.min, ticks.max),
            x_start,
            x_end,
        ))
    };
    // Each extra value scale's pixel scale, ticks and zero line.
    let extra_scales: Vec<(usize, ValueScale, NiceTicks, f64)> = extra_value_axes
        .iter()
        .map(|axis| {
            let (start, end) = oriented(&axis.view.x_axis, plot_left, plot_right);
            let scale =
                ValueScale::Linear(LinearScale::new(axis.ticks.min, axis.ticks.max, start, end));
            let base = scale.map(0.0_f64.clamp(axis.ticks.min, axis.ticks.max));
            (axis.index, scale, axis.ticks.clone(), base)
        })
        .collect();

    let mut layout = HorizontalBarLayout {
        plot_left,
        plot_right,
        plot_top,
        plot_bottom,
        value_ticks: ticks.clone(),
        value_scale: xs.clone(),
        value_minor_ticks: minor_ticks.clone(),
        value_temporal_ticks: x_temporal_ticks.clone(),
        index_temporal: y_temporal_scale
            .clone()
            .map(|scale| (y_temporal_ticks.clone(), scale)),
        chartjs_index_band: chartjs_y_time.as_ref().and(y_temporal_band_width),
        bars: Vec::new(),
        series_item_starts: Vec::new(),
        stacked_visual_values: std::collections::HashMap::new(),
        value_axis_bottom: spec.height - outer_pad(spec) - legend_bottom,
        datasets_start: 0,
        datasets_end: 0,
    };
    let mut items: Vec<Prim> = Vec::new();
    if !draw {
        let scene = Scene {
            width: spec.width,
            height: spec.height,
            items,
        };
        return (scene, layout);
    }
    let is_mixed = matches!(spec.kind, crate::ir::ChartKind::Mixed { .. });

    // 1. タイトル。
    if let Some(title) = &spec.title {
        items.push(Prim::Text {
            x: spec.width / 2.0,
            y: outer_pad(spec) + TITLE_FONT,
            size: TITLE_FONT,
            anchor: Anchor::Middle,
            fill: ink,
            content: title.clone(),
            rotate_deg: None,
        });
    }

    // 2. 縦グリッド + 値ラベル(下)。x_axis.grid が値軸(=X)のグリッドを支配する。
    // display=false のとき Prim::Line を落とすが、値ラベルは常に残す。
    let x_grid_cfg = &spec.x_axis.grid;
    let x_grid_color = x_grid_cfg.color.unwrap_or(spec.theme.grid_color);
    for (index, &t) in ticks.ticks.iter().enumerate() {
        let x = xs.map(t);
        if x_grid_cfg.display {
            items.push(Prim::Line {
                x1: x,
                y1: plot_top,
                x2: x,
                y2: plot_bottom,
                stroke: x_grid_color,
                stroke_width: x_grid_cfg.line_width,
                dash: Vec::new(),
            });
        }
        if !spec.x_axis.ticks.hide_labels {
            let visual = if spec.x_axis.ticks.reverse {
                ticks.ticks.len() - 1 - index
            } else {
                index
            };
            let anchor =
                crate::layout::common::x_tick_label_anchor(&spec.x_axis, visual, ticks.ticks.len());
            items.push(crate::layout::common::tick_label_text(
                &spec.x_axis,
                Prim::Text {
                    x,
                    y: crate::layout::common::x_tick_label_baseline(spec, x_edge),
                    size: x_font,
                    anchor,
                    fill: x_ink,
                    content: x_labels[index].clone(),
                    rotate_deg: None,
                },
            ));
        }
    }
    // 2b. 対数軸のラベルなし目盛のグリッド(Chart.js と同じくラベル付きと同じ色)。
    // 線形軸では minor_ticks が常に空なので no-op。
    if x_grid_cfg.display {
        let minor_grid_color = crate::ir::Color {
            a: x_grid_color.a,
            ..x_grid_color
        };
        for &t in &minor_ticks {
            let x = xs.map(t);
            items.push(Prim::Line {
                x1: x,
                y1: plot_top,
                x2: x,
                y2: plot_bottom,
                stroke: minor_grid_color,
                stroke_width: x_grid_cfg.line_width,
                dash: Vec::new(),
            });
        }
    }

    // 3c. tick 短線(値軸=X)。x_axis.grid.draw_ticks が true のとき軸線(上なら plot_top)から外側へ。
    // tick 専用値があれば優先し、未指定なら grid 値を継承する。カテゴリ軸(Y)側は描画しない。
    // 対数軸では major/minor のグリッド線に合わせて tick も両方描く。
    if x_grid_cfg.draws_tick_marks() {
        let tick_color = x_grid_cfg.resolved_tick_color(spec.theme.grid_color);
        let tick_width = x_grid_cfg.resolved_tick_width();
        for &t in ticks.ticks.iter().chain(minor_ticks.iter()) {
            let x = xs.map(t);
            items.push(Prim::Line {
                x1: x,
                y1: x_edge,
                x2: x,
                y2: x_edge + x_out * x_grid_cfg.tick_length,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }

    if let Some(scale) = &y_temporal_scale {
        let y_grid_cfg = &spec.y_axis.grid;
        let y_grid_color = y_grid_cfg.color.unwrap_or(spec.theme.grid_color);
        // Chart.js `grid.offset` (the bar default) puts the grid lines and tick marks
        // between the ticks: they are drawn on their own, before the labels.
        let offset_lines = (chartjs_y_time.is_some() && y_grid_cfg.offset).then(|| {
            let tick_ys: Vec<f64> = y_temporal_ticks
                .iter()
                .map(|tick| scale.map_millis(tick.unix_millis))
                .collect();
            crate::layout::common::chartjs_offset_grid_lines(&tick_ys, plot_top, plot_bottom)
        });
        for &y in offset_lines.iter().flatten() {
            if y_grid_cfg.display {
                items.push(Prim::Line {
                    x1: plot_left,
                    y1: y,
                    x2: plot_right,
                    y2: y,
                    stroke: y_grid_color,
                    stroke_width: y_grid_cfg.line_width,
                    dash: Vec::new(),
                });
            }
            if y_grid_cfg.draws_tick_marks() {
                items.push(Prim::Line {
                    x1: plot_left - y_grid_cfg.tick_length,
                    y1: y,
                    x2: plot_left,
                    y2: y,
                    stroke: y_grid_cfg.resolved_tick_color(spec.theme.grid_color),
                    stroke_width: y_grid_cfg.resolved_tick_width(),
                    dash: Vec::new(),
                });
            }
        }
        let on_ticks = offset_lines.is_none();
        for tick in &y_temporal_ticks {
            let y = scale.map_millis(tick.unix_millis);
            if on_ticks && y_grid_cfg.display {
                items.push(Prim::Line {
                    x1: plot_left,
                    y1: y,
                    x2: plot_right,
                    y2: y,
                    stroke: y_grid_color,
                    stroke_width: y_grid_cfg.line_width,
                    dash: Vec::new(),
                });
            }
            if y_labels_shown {
                items.push(crate::layout::common::tick_label_text(
                    &spec.y_axis,
                    Prim::Text {
                        x: plot_left + y_label_dx,
                        y: crate::layout::common::y_tick_label_baseline(&spec.y_axis, y, y_font),
                        size: y_font,
                        anchor: y_label_anchor,
                        fill: y_ink,
                        content: tick.label.clone(),
                        rotate_deg: None,
                    },
                ));
            }
            if on_ticks && y_grid_cfg.draws_tick_marks() {
                items.push(Prim::Line {
                    x1: plot_left - y_grid_cfg.tick_length,
                    y1: y,
                    x2: plot_left,
                    y2: y,
                    stroke: y_grid_cfg.resolved_tick_color(spec.theme.grid_color),
                    stroke_width: y_grid_cfg.resolved_tick_width(),
                    dash: Vec::new(),
                });
            }
        }
    }

    // 3d. Category grid lines and tick marks of the index (y) scale: between the categories
    // with Chart.js `grid.offset`, else on them.
    if y_temporal_positions.is_none()
        && (spec.y_axis.grid.draws_tick_marks() || spec.y_axis.grid.display)
        && spec.y_axis.ticks.label_padding.is_some()
        && !spec.categories.is_empty()
    {
        let count = spec.categories.len();
        let centers: Vec<f64> = (0..count)
            .filter(|&i| y_category_shown(i))
            .map(|i| horizontal_category_position(spec, i, count, plot_top, plot_bottom).0)
            .collect();
        let offset = spec.y_axis.grid.offset;
        let step = if crate::layout::common::is_chartjs(spec) {
            crate::layout::common::chartjs_grid_line_step(
                &spec.y_axis,
                centers.len() + usize::from(offset),
            )
        } else {
            1
        };
        let tick_ys = if offset {
            crate::layout::common::chartjs_offset_grid_lines_every(
                &centers,
                plot_top,
                plot_bottom,
                step,
            )
        } else {
            centers.into_iter().step_by(step).collect()
        };
        let y_grid_cfg = &spec.y_axis.grid;
        for y in tick_ys {
            if y_grid_cfg.display {
                items.push(Prim::Line {
                    x1: plot_left,
                    y1: y,
                    x2: plot_right,
                    y2: y,
                    stroke: y_grid_cfg.color.unwrap_or(spec.theme.grid_color),
                    stroke_width: y_grid_cfg.line_width,
                    dash: Vec::new(),
                });
            }
            if !y_grid_cfg.draws_tick_marks() {
                continue;
            }
            items.push(Prim::Line {
                x1: plot_left - y_grid_cfg.tick_length,
                y1: y,
                x2: plot_left,
                y2: y,
                stroke: y_grid_cfg.resolved_tick_color(spec.theme.grid_color),
                stroke_width: y_grid_cfg.resolved_tick_width(),
                dash: Vec::new(),
            });
        }
    }

    // 3b. The other value scales' axis boxes, below the primary box or above the plot:
    // their grid lines and tick marks under every border, the rest after the borders.
    let extra_axis_boxes: Vec<(&HorizontalValueAxis, f64, TickPixels)> = {
        let mut offsets = if x_top {
            (0.0, primary_box)
        } else {
            (primary_box, 0.0_f64)
        };
        extra_value_axes
            .iter()
            .zip(&extra_scales)
            .map(|(axis, (_, scale, ..))| {
                let offset = if axis.top {
                    &mut offsets.1
                } else {
                    &mut offsets.0
                };
                let at = *offset;
                *offset += axis.height;
                let ticks_px = axis
                    .ticks
                    .ticks
                    .iter()
                    .zip(&axis.labels)
                    .map(|(&tick, label)| (scale.map(tick), label.clone()))
                    .collect();
                (axis, at, ticks_px)
            })
            .collect()
    };
    let plot_box = (plot_left, plot_top, plot_right, plot_bottom);
    for (axis, offset, ticks_px) in &extra_axis_boxes {
        draw_x_value_axis(&mut items, &axis.view, plot_box, *offset, ticks_px, true);
    }

    // 3. Axis borders over the grid lines and tick marks, as Chart.js draws them.
    // 底辺の値軸線(X のボーダー)。x_axis.border が水平線を支配する。
    let x_border = &spec.x_axis.border;
    if x_border.display {
        let border_color = x_border.color.unwrap_or(ink);
        items.push(Prim::Line {
            x1: plot_left,
            y1: x_edge,
            x2: plot_right,
            y2: x_edge,
            stroke: border_color,
            stroke_width: x_border.width,
            dash: x_border.dash.clone(),
        });
    }

    // 3a. 左軸線(カテゴリ軸=Y のボーダー)。y_axis.border が縦のカテゴリ軸線を支配する。
    let y_border = &spec.y_axis.border;
    if y_border.display {
        let border_color = y_border.color.unwrap_or(ink);
        items.push(Prim::Line {
            x1: plot_left,
            y1: plot_top,
            x2: plot_left,
            y2: plot_bottom,
            stroke: border_color,
            stroke_width: y_border.width,
            dash: y_border.dash.clone(),
        });
    }

    for (axis, offset, ticks_px) in &extra_axis_boxes {
        draw_x_value_axis(&mut items, &axis.view, plot_box, *offset, ticks_px, false);
    }

    // 4. カテゴリ band と 横棒。
    layout.datasets_start = items.len();
    let n = spec.categories.len().max(1);
    let band_h = (plot_bottom - plot_top) / n as f64;
    let (stack_groups, stack_group_count) = stack_group_indices(spec);
    let placement_stacked = matches!(
        spec.kind,
        crate::ir::ChartKind::Bar {
            placement_stacked: true,
            ..
        }
    );
    let slots = super::common::BarSlots::of(spec);

    let base_v = super::common::clip_base_value(0.0, &ticks);
    let baseline_x = xs.map(base_v);
    // The scale a series is drawn against (Chart.js `xAxisID`).
    let scale_of = |series: &crate::ir::Series| -> (&ValueScale, &NiceTicks, f64) {
        extra_scales
            .iter()
            .find(|(index, ..)| *index == series.value_axis)
            .map_or((&xs, &ticks, baseline_x), |(_, scale, ticks, base)| {
                (scale, ticks, *base)
            })
    };

    let value_stacked = matches!(
        spec.kind,
        crate::ir::ChartKind::Bar {
            value_stacked: true,
            ..
        } | crate::ir::ChartKind::Mixed {
            value_stacked: true,
            ..
        }
    );
    // A mixed chart draws its line datasets separately (`mixed::build_horizontal`).
    let is_bar = |series: &crate::ir::Series| series.series_type == crate::ir::SeriesType::Bar;

    // Chart.js paints whole datasets last to first. Where stack ids make bars share a lane
    // they can overlap (wide bars across categories too, stacked or not), so bars are
    // gathered per dataset and painted after the category loop.
    let middle = MiddleStacks::of(spec);
    let paint_by_series = super::common::bars_may_overlap(spec) || is_mixed;
    // Without an index offset (a horizontal mixed chart's `y.offset: false`) the end
    // categories sit on the plot edges; like the vertical layout, their bars are clipped to
    // the plot area (Chart.js clips datasets to the chart area).
    let clip_edges = !horizontal_index_offset(spec);
    let clip_edge_bar = |primitive: Prim, bounds: BarBounds| {
        if clip_edges && (bounds.y < plot_top || bounds.y + bounds.h > plot_bottom) {
            clip_bar_primitive(
                primitive,
                ClipRect {
                    x: plot_left,
                    y: plot_top,
                    w: plot_right - plot_left,
                    h: plot_bottom - plot_top,
                },
            )
        } else {
            primitive
        }
    };
    let mut series_items: Vec<Vec<Prim>> = spec.series.iter().map(|_| Vec::new()).collect();
    let has_rows = !spec.vega_bar_rows.is_empty();
    let mut row_items: Vec<(usize, Prim)> = Vec::new();
    for i in 0..spec.categories.len() {
        let (_, center_y, band_h) = if let (Some(scale), Some(positions)) =
            (&y_temporal_scale, y_temporal_positions)
        {
            let (center, top, height) = temporal_position_band(
                positions,
                scale,
                i,
                n,
                plot_top,
                plot_bottom,
                y_temporal_band_width.unwrap_or(band_h),
            );
            (top, center, height)
        } else {
            let (center, spacing) = horizontal_category_position(spec, i, n, plot_top, plot_bottom);
            (center - spacing / 2.0, center, spacing)
        };

        // カテゴリラベル(左)。
        if y_labels_shown
            && y_temporal_positions.is_none()
            && y_category_shown(i)
            && !spec.categories[i].is_empty()
        {
            items.push(crate::layout::common::tick_label_text(
                &spec.y_axis,
                Prim::Text {
                    x: plot_left + y_label_dx,
                    y: crate::layout::common::y_tick_label_baseline(&spec.y_axis, center_y, y_font),
                    size: y_font,
                    anchor: y_label_anchor,
                    fill: y_ink,
                    content: spec.categories[i].clone(),
                    rotate_deg: None,
                },
            ));
        }

        if value_stacked {
            // 各棒を自分のレーンに置き、値は stack ID ごとに正負別に累積する。
            // Raw sums preserve data stacking; visual offsets carry minBarLength expansion
            // into the starting value of each following segment.
            let mut pos_acc = super::common::stack_starts(
                spec,
                &spec.x_axis,
                &stack_groups,
                stack_group_count,
                i,
                false,
            );
            let mut neg_acc = vec![0.0_f64; stack_group_count];
            let mut pos_visual_offsets = vec![0.0_f64; stack_group_count];
            let mut neg_visual_offsets = vec![0.0_f64; stack_group_count];
            let mut stacked_segments = Vec::new();
            // Where a zero bar starts per stack, raw and visual: Chart.js `applyStack(0)`
            // folds the earlier values in dataset order, so keep that fold as it goes. A
            // nonzero `applyStack(v)` sums the earlier visual values of v's sign.
            let mut zero_raw = pos_acc.clone();
            let starts = pos_acc.iter();
            let mut seen: Vec<StackSeen> =
                starts.map(|start| StackSeen::new(spec, *start)).collect();
            let mut visual_sums = vec![(0.0_f64, 0.0_f64); stack_group_count];
            for (series_index, ser) in spec.series.iter().enumerate() {
                let (xs, ticks, _) = scale_of(ser);
                // Extra value scales are linear.
                let is_log = is_log && ser.value_axis == 0;
                let Some(&v) = ser.values.get(i) else {
                    continue;
                };
                if !is_renderable_value(v, is_log) {
                    continue;
                }
                let stack_group = stack_groups[series_index];
                if !is_bar(ser) {
                    add_visual_sum(&mut visual_sums[stack_group], v);
                    super::mixed::push_stack(&mut zero_raw[stack_group], v);
                    seen[stack_group].push(series_index, v, v);
                    // A line sharing the stack key still adds to the sums (Chart.js
                    // `applyStack` reads every dataset of the stack); it just draws no bar.
                    if v > 0.0 {
                        pos_acc[stack_group] += v;
                    } else if v < 0.0 {
                        neg_acc[stack_group] += v;
                    }
                    continue;
                }
                let (slot, slot_count) = slots.at(spec, series_index, i);
                let (by, bar_height) = category_bar_bounds(
                    center_y,
                    band_h,
                    slot,
                    slot_count,
                    ser.bar_geometry_at(i, spec.categories.len()),
                );
                if let Some(start) = ser.bar_start(i) {
                    // A floating bar stacks its end like any bar; it floats `[start, end]`
                    // above the earlier bars' visual ends (Chart.js `applyStack` reads
                    // `_visualValues`), and never enlarges them itself (`!floating`).
                    let (positive, negative) = visual_sums[stack_group];
                    let unseen = seen[stack_group].unseen_growth(spec, series_index);
                    let offset = if v > 0.0 {
                        positive - unseen.0
                    } else if v < 0.0 {
                        negative - unseen.1
                    } else {
                        seen[stack_group].zero_start(spec, series_index)
                    };
                    if v > 0.0 {
                        pos_acc[stack_group] += v;
                    } else {
                        neg_acc[stack_group] += v;
                    }
                    let (start_v, end_v) = floating_bar_span(start, v, offset);
                    let (base, head) = span_bar_pixels(
                        BarSpan::floating(start, start_v, end_v, actual_base(ser)),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        xs,
                        ticks,
                        true,
                        (plot_left, plot_right),
                    );
                    if is_mixed {
                        layout.stacked_visual_values.insert((series_index, i), v);
                    }
                    add_visual_sum(&mut visual_sums[stack_group], v);
                    super::mixed::push_stack(&mut zero_raw[stack_group], v);
                    seen[stack_group].push(series_index, v, v);
                    stacked_segments.push(StackedHorizontalSegment {
                        series_index,
                        stack_group,
                        value: v,
                        base,
                        head,
                        label_ends: unclipped_bar_ends(
                            (base, head),
                            (start_v, end_v),
                            ser.bar_geometry
                                .and_then(|geometry| geometry.min_bar_length),
                            xs,
                            ticks,
                        ),
                        bounds: BarBounds {
                            x: base.min(head),
                            y: by,
                            w: (head - base).abs(),
                            h: bar_height,
                        },
                    });
                    continue;
                }
                let (v0, v1) = if v > 0.0 {
                    let lo = pos_acc[stack_group];
                    pos_acc[stack_group] += v;
                    (lo, pos_acc[stack_group])
                } else if v < 0.0 {
                    let hi = neg_acc[stack_group];
                    neg_acc[stack_group] += v;
                    (neg_acc[stack_group], hi)
                } else {
                    let start = seen[stack_group].zero_start(spec, series_index);
                    (start, start)
                };
                let (visible_start, visible_end) = if v == 0.0 {
                    let raw_start = zero_raw[stack_group];
                    (raw_start, raw_start)
                } else {
                    (v0, v1)
                };
                let (mut base_v, mut head_v) = if v > 0.0 { (v0, v1) } else { (v1, v0) };
                let unseen = seen[stack_group].unseen_growth(spec, series_index);
                let visual_offset = if v > 0.0 {
                    pos_visual_offsets[stack_group] - unseen.0
                } else if v < 0.0 {
                    neg_visual_offsets[stack_group] - unseen.1
                } else {
                    0.0
                };
                base_v += visual_offset;
                head_v += visual_offset;
                let base = xs.map(super::common::clip_base_value(base_v, ticks));
                let head = xs.map(super::common::clip_axis_value(head_v, ticks));
                let based = ser.bar_geometry.and_then(|geometry| geometry.base);
                let (base, head, visual_value) = if let Some(base_value) = based {
                    // Chart.js draws the bar from `base` to its stacked end.
                    based_bar_pixels(
                        ser,
                        base_value,
                        (head_v, v),
                        xs,
                        ticks,
                        true,
                        (plot_left, plot_right),
                    )
                } else {
                    enforce_stacked_min_bar_length(
                        base,
                        head,
                        v,
                        StackedMinBarLength {
                            minimum: min_bar_length_for_visible_interval(
                                ser.bar_geometry
                                    .and_then(|geometry| geometry.min_bar_length),
                                visible_start,
                                visible_end,
                                ticks,
                                xs,
                            ),
                            positive_direction: value_pixel_direction(xs, ticks, 1.0),
                            zero_direction: if ticks.min >= 0.0 { 1.0 } else { -1.0 },
                            pixel_start: plot_left,
                            pixel_end: plot_right,
                            scale: xs,
                        },
                    )
                };
                carry_visual_value(
                    &mut pos_visual_offsets[stack_group],
                    &mut neg_visual_offsets[stack_group],
                    v,
                    visual_value,
                );
                if is_mixed {
                    layout
                        .stacked_visual_values
                        .insert((series_index, i), visual_value);
                }
                add_visual_sum(&mut visual_sums[stack_group], visual_value);
                super::mixed::push_stack(&mut zero_raw[stack_group], v);
                seen[stack_group].push(series_index, v, visual_value);
                let x = base.min(head);
                let w = (head - base).abs();
                stacked_segments.push(StackedHorizontalSegment {
                    series_index,
                    stack_group,
                    value: v,
                    base,
                    head,
                    label_ends: unclipped_bar_ends(
                        (base, head),
                        (based.unwrap_or(base_v), head_v),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        xs,
                        ticks,
                    ),
                    bounds: BarBounds {
                        x,
                        y: by,
                        w,
                        h: bar_height,
                    },
                });
            }

            let has_later_same_sign = stacked_bar_has_later_segments(
                stacked_segments.iter().map(|segment| {
                    (
                        i,
                        segment.stack_group,
                        segment.value,
                        segment.bounds.w > 0.0,
                    )
                }),
                stack_group_count,
            );
            let mut vega_stack = None;
            if has_rounded_vega_bars(spec) {
                for segment in &stacked_segments {
                    let base = segment.base_side();
                    join_stack(&mut vega_stack, StackShape::of(segment.bounds, base));
                }
            }
            for (segment_index, segment) in stacked_segments.iter().enumerate() {
                let ser = &spec.series[segment.series_index];
                let sink = if paint_by_series {
                    &mut series_items[segment.series_index]
                } else {
                    &mut items
                };
                layout.bars.push(HorizontalBarBox {
                    series: segment.series_index,
                    index: i,
                    x: segment.bounds.x,
                    y: segment.bounds.y,
                    w: segment.bounds.w,
                    h: segment.bounds.h,
                    label_ends: segment.label_ends,
                });
                sink.push(clip_edge_bar(
                    series_bar_primitive(
                        segment.bounds,
                        ser,
                        i,
                        segment.base_side(),
                        // Chart.js `enableBorderRadius` always rounds a floating bar.
                        !has_later_same_sign[segment_index] || ser.bar_start(i).is_some(),
                        middle
                            .as_ref()
                            .and_then(|middle| middle.position(spec, segment.series_index, i)),
                        vega_stack,
                    ),
                    segment.bounds,
                ));
            }
            items.extend(stack_outlines(spec, [&vega_stack]));
        } else if placement_stacked {
            // stack ID ごとのレーンへ配置し、各系列を baseline から描画する。Chart.js では
            // 同じレーンで重なる棒を後ろの dataset から描くため、先頭が手前になる。
            for (series_index, ser) in spec.series.iter().enumerate() {
                let (xs, ticks, baseline_x) = scale_of(ser);
                // Extra value scales are linear.
                let is_log = is_log && ser.value_axis == 0;
                if !is_bar(ser) {
                    continue;
                }
                let sink = if paint_by_series {
                    &mut series_items[series_index]
                } else {
                    &mut items
                };
                let (slot, slot_count) = slots.at(spec, series_index, i);
                let (by, bar_height) = category_bar_bounds(
                    center_y,
                    band_h,
                    slot,
                    slot_count,
                    ser.bar_geometry_at(i, spec.categories.len()),
                );
                let Some(&v) = ser.values.get(i) else {
                    continue;
                };
                if !is_renderable_value(v, is_log) {
                    continue;
                }
                let (base, head) = if let Some(start) = ser.bar_start(i) {
                    span_bar_pixels(
                        BarSpan::floating(start, start, v, actual_base(ser)),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        xs,
                        ticks,
                        true,
                        (plot_left, plot_right),
                    )
                } else if let Some(base_value) = ser.bar_geometry.and_then(|geometry| geometry.base)
                {
                    let (base, head, _) = based_bar_pixels(
                        ser,
                        base_value,
                        (v, v),
                        xs,
                        ticks,
                        true,
                        (plot_left, plot_right),
                    );
                    (base, head)
                } else {
                    let vx = xs.map(super::common::clip_axis_value(v, ticks));
                    enforce_min_bar_length(
                        baseline_x,
                        vx,
                        v,
                        min_bar_length_for_visible_interval(
                            ser.bar_geometry
                                .and_then(|geometry| geometry.min_bar_length),
                            0.0,
                            v,
                            ticks,
                            xs,
                        ),
                        min_bar_direction(v, xs, ticks, true),
                        plot_left,
                        plot_right,
                    )
                };
                let label_ends = unclipped_bar_ends(
                    (base, head),
                    (
                        ser.bar_start(i)
                            .or(ser.bar_geometry.and_then(|geometry| geometry.base))
                            .unwrap_or(0.0),
                        v,
                    ),
                    ser.bar_geometry
                        .and_then(|geometry| geometry.min_bar_length),
                    xs,
                    ticks,
                );
                let x = base.min(head);
                let w = (head - base).abs();
                let bounds = BarBounds {
                    x,
                    y: by,
                    w,
                    h: bar_height,
                };
                layout.bars.push(HorizontalBarBox {
                    series: series_index,
                    index: i,
                    x: bounds.x,
                    y: bounds.y,
                    w: bounds.w,
                    h: bounds.h,
                    label_ends,
                });
                let bar = clip_edge_bar(
                    series_bar_primitive(
                        bounds,
                        ser,
                        i,
                        if base <= head {
                            BarSide::Left
                        } else {
                            BarSide::Right
                        },
                        true,
                        None,
                        None,
                    ),
                    bounds,
                );
                if has_rows {
                    row_items.push((vega_bar_row(spec, series_index, i), bar));
                } else {
                    sink.push(bar);
                }
            }
        } else {
            // dodge 配置(従来の stacked=false 挙動)
            // 非有限値(null→NaN も含む)はギャップとしてスキップ。Chart.js stack ids can
            // put unstacked bars in one slot; Chart.js paints datasets last to first, so
            // the first dataset ends on top there.
            for (sidx, ser) in spec.series.iter().enumerate() {
                if !is_bar(ser) {
                    continue;
                }
                let (xs, ticks, baseline_x) = scale_of(ser);
                // Extra value scales are linear.
                let is_log = is_log && ser.value_axis == 0;
                let sink = if paint_by_series {
                    &mut series_items[sidx]
                } else {
                    &mut items
                };
                let (slot, slot_count) = slots.at(spec, sidx, i);
                let (by, bar_height) = category_bar_bounds(
                    center_y,
                    band_h,
                    slot,
                    slot_count,
                    ser.bar_geometry_at(i, spec.categories.len()),
                );
                let Some(&v) = ser.values.get(i) else {
                    continue;
                };
                if !is_renderable_value(v, is_log) {
                    continue;
                }
                let (base, head) = if let Some(start) = ser.bar_start(i) {
                    span_bar_pixels(
                        BarSpan::floating(start, start, v, actual_base(ser)),
                        ser.bar_geometry
                            .and_then(|geometry| geometry.min_bar_length),
                        xs,
                        ticks,
                        true,
                        (plot_left, plot_right),
                    )
                } else if let Some(base_value) = ser.bar_geometry.and_then(|geometry| geometry.base)
                {
                    let (base, head, _) = based_bar_pixels(
                        ser,
                        base_value,
                        (v, v),
                        xs,
                        ticks,
                        true,
                        (plot_left, plot_right),
                    );
                    (base, head)
                } else {
                    let vx = xs.map(super::common::clip_axis_value(v, ticks));
                    enforce_min_bar_length(
                        baseline_x,
                        vx,
                        v,
                        min_bar_length_for_visible_interval(
                            ser.bar_geometry
                                .and_then(|geometry| geometry.min_bar_length),
                            0.0,
                            v,
                            ticks,
                            xs,
                        ),
                        min_bar_direction(v, xs, ticks, true),
                        plot_left,
                        plot_right,
                    )
                };
                let label_ends = unclipped_bar_ends(
                    (base, head),
                    (
                        ser.bar_start(i)
                            .or(ser.bar_geometry.and_then(|geometry| geometry.base))
                            .unwrap_or(0.0),
                        v,
                    ),
                    ser.bar_geometry
                        .and_then(|geometry| geometry.min_bar_length),
                    xs,
                    ticks,
                );
                let x = base.min(head);
                let w = (head - base).abs();
                let bounds = BarBounds {
                    x,
                    y: by,
                    w,
                    h: bar_height,
                };
                layout.bars.push(HorizontalBarBox {
                    series: sidx,
                    index: i,
                    x: bounds.x,
                    y: bounds.y,
                    w: bounds.w,
                    h: bounds.h,
                    label_ends,
                });
                sink.push(clip_edge_bar(
                    series_bar_primitive(
                        bounds,
                        ser,
                        i,
                        if base <= head {
                            BarSide::Left
                        } else {
                            BarSide::Right
                        },
                        true,
                        None,
                        None,
                    ),
                    bounds,
                ));
            }
        }
    }

    row_items.sort_by_key(|(row, _)| *row);
    items.extend(row_items.into_iter().map(|(_, bar)| bar));

    layout.series_item_starts = vec![
        items.len();
        if paint_by_series {
            spec.series.len()
        } else {
            0
        }
    ];
    for (series_index, bucket) in series_items.into_iter().enumerate().rev() {
        if let Some(start) = layout.series_item_starts.get_mut(series_index) {
            *start = items.len();
        }
        items.extend(bucket);
    }
    layout.datasets_end = items.len();
    // A mixed chart draws its labels after its line datasets (see `mixed::build_horizontal`).
    if !is_mixed {
        items.extend(super::datalabels::draw(
            spec,
            &horizontal_label_targets(spec, &layout.bars),
            super::datalabels::Area {
                left: plot_left,
                top: plot_top,
                right: plot_right,
                bottom: plot_bottom,
            },
            m,
        ));
    }

    // 5. Chart.js 凡例。
    if has_legend
        && let Some(placed) = crate::layout::common::chartjs_series_legend(spec, m, label_font)
    {
        crate::layout::common::draw_chartjs_legend(
            &mut items,
            spec,
            &placed,
            title_band,
            (plot_left, plot_top, plot_right, plot_bottom),
            ink,
            m,
        );
    }

    // 5. 凡例(Top/Bottom: common::draw_frame の配置を踏襲)。
    if has_legend
        && spec.legend_options.chartjs.is_none()
        && matches!(
            spec.legend,
            crate::ir::LegendPos::Top | crate::ir::LegendPos::Bottom
        )
    {
        let entries: Vec<(String, crate::ir::Color)> = spec
            .series
            .iter()
            .map(|series| (series.name.clone(), series.fill_at(0)))
            .collect();
        let legend_title = crate::layout::common::legend_title(spec);
        let legend_cy = if spec.legend == crate::ir::LegendPos::Top {
            outer_pad(spec) + title_band + legend_height / 2.0
        } else {
            spec.height - outer_pad(spec) - legend_height / 2.0
        };
        draw_horizontal_legend(
            &mut items,
            &entries,
            legend_title,
            spec.width,
            legend_cy,
            label_font,
            ink,
            m,
            &spec.legend_options,
        );
    }

    // 5b. 凡例(Left/Right: 縦並び)。
    if has_legend
        && spec.legend_options.chartjs.is_none()
        && matches!(
            spec.legend,
            crate::ir::LegendPos::Left | crate::ir::LegendPos::Right
        )
    {
        let entries: Vec<(String, crate::ir::Color)> = spec
            .series
            .iter()
            .map(|s| (s.name.clone(), s.fill_at(0)))
            .collect();
        let band_x = if spec.legend == crate::ir::LegendPos::Left {
            outer_pad(spec)
        } else {
            spec.width - outer_pad(spec) - legend_right
        };
        draw_vertical_legend_styled(
            &mut items,
            &entries,
            crate::layout::common::legend_title(spec),
            band_x,
            plot_top,
            plot_bottom,
            ink,
            label_font,
            &spec.legend_options,
            Some(m),
        );
    }

    // 6. Y 軸タイトル(-90deg 回転)。common::draw_frame と同じアンカー幾何:
    //   Start + -90deg → cy=plot_bottom(bottom-to-top 読みの起点)
    //   End   + -90deg → cy=plot_top
    if let Some(title) = &spec.y_axis.title {
        let cy_center = (plot_top + plot_bottom) / 2.0;
        let (cy, anchor) = match title.align {
            crate::ir::AxisTitleAlign::Start => (plot_bottom, Anchor::Start),
            crate::ir::AxisTitleAlign::End => (plot_top, Anchor::End),
            crate::ir::AxisTitleAlign::Center => (cy_center, Anchor::Middle),
        };
        let x = outer_pad(spec) + crate::layout::common::y_axis_title_offset(spec, title);
        items.push(crate::layout::common::axis_title_prim(
            spec,
            title,
            x,
            cy,
            anchor,
            Some(-90.0),
            ink,
        ));
    }

    // 7. X 軸タイトル(水平)。x ラベル帯のさらに下側に描く。
    // Chart.js の x 軸は Start=left / End=right。
    if let Some(title) = &spec.x_axis.title {
        let (cx, anchor) = match title.align {
            crate::ir::AxisTitleAlign::Start => (plot_left, Anchor::Start),
            crate::ir::AxisTitleAlign::End => (plot_right, Anchor::End),
            crate::ir::AxisTitleAlign::Center => ((plot_left + plot_right) / 2.0, Anchor::Middle),
        };
        // Scatter and horizontal bars always lay out on the canvas.
        let y = match title.chartjs {
            // On top the title sits above the labels, its last line `padding.bottom` above
            // them (`drawTitle`).
            Some(metrics) if x_top => {
                x_edge
                    - x_band
                    - x_tick_margin
                    - metrics.padding_bottom
                    - metrics.line_height / 2.0
                    - metrics.extra_lines()
            }
            _ => crate::layout::common::x_axis_title_y(
                spec,
                title,
                plot_bottom,
                x_band,
                spec.height,
                legend_bottom,
            ),
        };
        items.push(crate::layout::common::axis_title_prim(
            spec, title, cx, y, anchor, None, ink,
        ));
    }

    (
        Scene {
            width: spec.width,
            height: spec.height,
            items,
        },
        layout,
    )
}

#[cfg(test)]
mod geom_tests {
    use super::*;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;
    use crate::text::TextMeasurer;

    fn boxes_for(json: &str) -> Vec<BarBox> {
        let spec = chartjs::parse(json, false).unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        vertical_bar_boxes(&spec, &frame)
    }

    fn scene_for(json: &str) -> (ChartSpec, Scene) {
        let spec = chartjs::parse(json, false).unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = super::build(&spec, &m);
        (spec, scene)
    }

    #[test]
    fn stacked_endpoints_ignore_other_categories_groups_signs_and_clipped_segments() {
        // (category, stack group, value, visible). Each category is in series order.
        let segments = [
            (0, 0, 2.0, true),
            (0, 1, -3.0, true),
            (0, 0, -1.0, true),
            (0, 0, 0.0, true),
            (0, 0, -0.0, true),
            (0, 1, -7.0, false),
            (0, 0, 9.0, false),
            // Category 1 is empty; later categories must not affect category 0.
            (2, 0, 4.0, true),
            (2, 0, 5.0, true),
            (3, 0, -0.0, true),
            (3, 0, 2.0, true),
        ];
        assert_eq!(
            stacked_bar_has_later_segments(segments.into_iter(), 2),
            [
                true, false, true, false, false, false, false, true, false, false, false
            ]
        );
        assert!(stacked_bar_has_later_segments(std::iter::empty(), 0).is_empty());
    }

    /// 描画経路は box をカテゴリ単位で逐次処理する。全 box を一度に集めて後続セグメントを
    /// 判定する旧方式(vertical_bar_boxes + 全体逆走査)と同じ角丸結果になることを確かめる。
    #[test]
    fn streamed_stacked_bars_match_whole_sequence_rounding() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B","C","D"],
              "datasets":[
                {"data":[3,-2,0,4],"stack":"s1","borderRadius":4},
                {"data":[2,null,-0.0,-1],"stack":"s1","borderRadius":4},
                {"data":[-1,5,2,0],"stack":"s2","borderRadius":4},
                {"data":[4,-3,null,6],"stack":"s1","borderRadius":4}]},
              "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);

        let frame = super::super::common::compute(&spec, &m);
        let mut expected: Vec<Prim> = Vec::new();
        super::super::common::draw_frame(&mut expected, &spec, &frame, &m);
        let is_log = spec.y_axis.scale_kind == crate::ir::ScaleKind::Logarithmic;
        let positive_moves_up = frame.ys.map(frame.ticks.max) < frame.ys.map(frame.ticks.min);
        let (stack_groups, stack_group_count) = super::super::common::stack_group_indices(&spec);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let later = stacked_bar_has_later_segments(
            boxes.iter().map(|b| {
                (
                    b.index,
                    stack_groups[b.series],
                    b.value,
                    b.h > 0.0 && is_renderable_value(b.value, is_log),
                )
            }),
            stack_group_count,
        );
        assert!(
            later.iter().any(|v| *v),
            "テストは後続セグメントありの箱を含む"
        );
        let mut painted: Vec<(&BarBox, bool)> = boxes.iter().zip(later).collect();
        // Chart.js paints whole datasets last to first.
        if super::super::common::chartjs_shared_slots(&spec.kind) {
            painted.sort_by_key(|(b, _)| std::cmp::Reverse(b.series));
        }
        for (b, has_later) in painted {
            let ser = &spec.series[b.series];
            let base_side = if (b.value >= 0.0) == positive_moves_up {
                BarSide::Bottom
            } else {
                BarSide::Top
            };
            expected.push(bar_primitive(
                BarBounds {
                    x: b.x,
                    y: b.y,
                    w: b.w,
                    h: b.h,
                },
                ser.point_fill_at(b.index),
                ser.bar_geometry.and_then(|geometry| geometry.border_radius),
                base_side,
                !has_later,
            ));
        }
        assert_eq!(scene.items, expected);
    }

    #[test]
    fn visible_signed_zero_segments_preserve_rounded_stack_endpoints() {
        for index_axis in ["x", "y"] {
            for (zero, rounded) in [("0.0", false), ("-0.0", true)] {
                let json = format!(
                    r#"{{"type":"bar","data":{{"labels":["A"],"datasets":[{{"stack":"s","data":[2],"borderRadius":4}},{{"stack":"s","data":[{zero}],"borderRadius":4,"minBarLength":10}}]}},"options":{{"indexAxis":"{index_axis}","scales":{{"x":{{"stacked":true}},"y":{{"stacked":true}}}}}}}}"#
                );
                let (spec, scene) = scene_for(&json);
                let first_fill = spec.series[0].fill_at(0);
                assert_eq!(
                    scene.items.iter().any(|prim| matches!(
                        prim,
                        Prim::Path { fill: Some(fill), .. } if *fill == first_fill
                    )),
                    rounded,
                    "indexAxis={index_axis}, later value={zero}"
                );
            }
        }
    }

    fn path_bounds(data: &str) -> (f64, f64, f64, f64) {
        let mut tokens = data.split_ascii_whitespace();
        let mut points = Vec::new();
        while let Some(command) = tokens.next() {
            let count = match command {
                "M" | "L" => 1,
                "C" => 3,
                "Z" => 0,
                _ => panic!("unexpected path command: {command}"),
            };
            for _ in 0..count {
                let x = tokens.next().unwrap().parse::<f64>().unwrap();
                let y = tokens.next().unwrap().parse::<f64>().unwrap();
                points.push((x, y));
            }
        }
        let min_x = points.iter().map(|(x, _)| *x).fold(f64::INFINITY, f64::min);
        let max_x = points
            .iter()
            .map(|(x, _)| *x)
            .fold(f64::NEG_INFINITY, f64::max);
        let min_y = points.iter().map(|(_, y)| *y).fold(f64::INFINITY, f64::min);
        let max_y = points
            .iter()
            .map(|(_, y)| *y)
            .fold(f64::NEG_INFINITY, f64::max);
        (min_x, min_y, max_x, max_y)
    }

    #[test]
    fn temporal_vertical_bars_follow_irregular_timestamp_spacing() {
        let bars = boxes_for(
            r#"{"type":"bar","data":{"labels":["1970-01-01","1970-01-02","1970-01-05"],
            "datasets":[{"data":[1,2,3]}]},"options":{"scales":{"x":{"type":"time"}}}}"#,
        );

        assert_eq!(bars.len(), 3);
        let first_gap = bars[1].x + bars[1].w / 2.0 - (bars[0].x + bars[0].w / 2.0);
        let second_gap = bars[2].x + bars[2].w / 2.0 - (bars[1].x + bars[1].w / 2.0);
        assert!((second_gap / first_gap - 3.0).abs() < 1e-9);
        assert!((bars[1].w / bars[0].w - 1.0).abs() < 1e-9);
        assert!((bars[2].w / bars[0].w - 1.0).abs() < 1e-9);
    }

    #[test]
    fn vertical_bars_support_temporal_value_axis() {
        let json = r#"{"type":"bar","data":{"labels":["A","B","C"],
          "datasets":[{"data":["1970-01-02","1970-01-03","1970-01-05"]}]},
          "options":{"scales":{"y":{"type":"time","min":0,"max":345600000,
            "time":{"unit":"day","displayFormats":{"day":"%Y-%m-%d"}}}}}}"#;
        let (spec, scene) = scene_for(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let bars = vertical_bar_boxes(&spec, &frame);

        assert_eq!(bars.len(), 3);
        assert!((bars[1].h / bars[0].h - 2.0).abs() < 1e-9);
        assert!((bars[2].h / bars[0].h - 4.0).abs() < 1e-9);
        assert!(scene.items.iter().any(|item| matches!(item,
            crate::scene::Prim::Text { content, .. } if content == "1970-01-05")));
    }

    #[test]
    fn horizontal_bars_draw_extra_value_scales_as_their_own_axis_boxes() {
        // Chart.js 4.6.2 (800x450): `x2` on top takes a 50.8 px box (labels 28.4 +
        // title 22.4) above the plot, and its dataset is measured on it (0..60).
        // Chart.js chartArea: top 82.8 = 32 + 50.8, bottom 399.2; with `x2` at the
        // bottom instead, its box sits below `x`'s (x 348.4..399.2, x2 399.2..450).
        let chart = |position: &str| {
            format!(
                r#"{{"type":"bar","data":{{"labels":["A","B","C"],"datasets":[{{"label":"Count","data":[3,7,5]}},
                {{"label":"Share","data":[20,55,25],"xAxisID":"x2"}}]}},
                "options":{{"indexAxis":"y","scales":{{"x":{{"title":{{"display":true,"text":"count"}}}},
                "x2":{{"position":"{position}","title":{{"display":true,"text":"%"}},"grid":{{"drawOnChartArea":false}}}}}}}}}}"#
            )
        };
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let single = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"label":"Count","data":[3,7,5]},
            {"label":"Share","data":[20,55,25]}]},
            "options":{"indexAxis":"y","scales":{"x":{"title":{"display":true,"text":"count"}}}}}"#,
            true,
        )
        .unwrap();
        let base = super::horizontal_bar_layout(&single, &m);
        let text_y = |scene: &Scene, wanted: &str| -> Vec<f64> {
            scene
                .items
                .iter()
                .filter_map(|item| match item {
                    crate::scene::Prim::Text { content, y, .. } if content == wanted => Some(*y),
                    crate::scene::Prim::StyledText(text) if text.content == wanted => Some(text.y),
                    _ => None,
                })
                .collect()
        };

        let spec = chartjs::parse(&chart("top"), true).unwrap();
        let layout = super::horizontal_bar_layout(&spec, &m);
        assert!((layout.plot_top - base.plot_top - 50.8).abs() < 1e-9);
        assert!((layout.plot_bottom - base.plot_bottom).abs() < 1e-9);
        assert_eq!(spec.series[1].value_axis, 1);
        let width = |series: usize, category: usize| {
            layout
                .bars
                .iter()
                .find(|bar| bar.series == series && bar.index == category)
                .map(|bar| bar.w)
                .unwrap()
        };
        let plot_width = layout.plot_right - layout.plot_left;
        // Count 7 on x (0..7) spans the plot; Share 55 on x2 (0..60) spans 55/60.
        assert!((width(0, 1) - plot_width).abs() < 1e-6);
        assert!((width(1, 1) - plot_width * 55.0 / 60.0).abs() < 1e-6);
        let (_, scene) = scene_for(&chart("top"));
        // The top title sits 4 + 7.2 below the canvas side of its box.
        let title = text_y(&scene, "%");
        assert_eq!(title.len(), 1);
        assert!((title[0] - (layout.plot_top - 50.8 + 11.2)).abs() < 1e-9);
        // `x2` labels its ticks 0..60 by 10 above the plot.
        let sixty = text_y(&scene, "60");
        assert_eq!(sixty.len(), 1);
        assert!(sixty[0] < layout.plot_top);

        let spec = chartjs::parse(&chart("bottom"), true).unwrap();
        let layout = super::horizontal_bar_layout(&spec, &m);
        assert!((layout.plot_top - base.plot_top).abs() < 1e-9);
        assert!((base.plot_bottom - layout.plot_bottom - 50.8).abs() < 1e-9);
        let (_, scene) = scene_for(&chart("bottom"));
        let count = text_y(&scene, "count");
        let percent = text_y(&scene, "%");
        assert!((percent[0] - count[0] - 50.8).abs() < 1e-9);
    }

    #[test]
    fn a_log_x_scale_keeps_negative_bars_of_a_linear_extra_scale() {
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,100]},
                {"data":[-5,5],"xAxisID":"x2"}]},
              "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic"},"x2":{"position":"top"}}}}"#,
            true,
        )
        .unwrap();
        let layout = super::horizontal_bar_layout(&spec, &m);
        assert_eq!(layout.bars.iter().filter(|bar| bar.series == 1).count(), 2);
    }

    #[test]
    fn horizontal_bar_frame_matches_the_drawn_layout() {
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        for options in [
            r#""indexAxis":"y""#,
            r#""indexAxis":"y","scales":{"x":{"stacked":true},"y":{"stacked":true}},"plugins":{"legend":{"position":"right"}}"#,
            r#""indexAxis":"y","scales":{"x":{"type":"logarithmic","title":{"display":true,"text":"value"}}}"#,
            r#""indexAxis":"y","scales":{"x2":{"position":"top","title":{"display":true,"text":"%"}}}"#,
        ] {
            let json = format!(
                r#"{{"type":"bar","data":{{"labels":["a","long label"],"datasets":[{{"label":"s","data":[3,40]}},{{"label":"t","data":[null,7]}}]}},"options":{{{options}}}}}"#
            );
            let spec = crate::frontend::chartjs::parse(&json, false).unwrap();
            let layout = super::horizontal_bar_layout(&spec, &m);
            assert!(!layout.bars.is_empty());
            let frame = super::horizontal_bar_frame(&spec, &m, None);
            assert_eq!(
                [
                    frame.plot_left,
                    frame.plot_right,
                    frame.plot_top,
                    frame.plot_bottom
                ],
                [
                    layout.plot_left,
                    layout.plot_right,
                    layout.plot_top,
                    layout.plot_bottom
                ]
            );
            assert_eq!(frame.value_ticks.ticks, layout.value_ticks.ticks);
            assert_eq!(frame.value_scale.map(5.0), layout.value_scale.map(5.0));
        }
    }

    #[test]
    fn horizontal_bars_support_temporal_index_and_value_axes() {
        let json = r#"{"type":"bar","data":{"labels":["1970-01-01","1970-01-02","1970-01-05"],
          "datasets":[{"data":["1970-01-02","1970-01-03","1970-01-05"]}]},
          "options":{"indexAxis":"y","scales":{
            "x":{"type":"time","min":0,"max":345600000,"time":{"unit":"day","displayFormats":{"day":"%Y-%m-%d"}}},
            "y":{"type":"time","time":{"unit":"day","displayFormats":{"day":"%Y-%m-%d"}}}}}}"#;
        let (spec, scene) = scene_for(json);
        let bars = scene
            .items
            .iter()
            .filter_map(|item| match item {
                crate::scene::Prim::Rect { x, y, w, h, .. } => Some((*x, *y, *x + *w, *y + *h)),
                crate::scene::Prim::Path { d, .. } => Some(path_bounds(d)),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(bars.len(), 3);
        let centers = bars
            .iter()
            .map(|(_, top, _, bottom)| (top + bottom) / 2.0)
            .collect::<Vec<_>>();
        let first_gap = centers[1] - centers[0];
        let second_gap = centers[2] - centers[1];
        assert!((second_gap / first_gap - 3.0).abs() < 1e-9);
        let first_height = bars[0].3 - bars[0].1;
        assert!(((bars[1].3 - bars[1].1) / first_height - 1.0).abs() < 1e-9);
        assert!(((bars[2].3 - bars[2].1) / first_height - 1.0).abs() < 1e-9);
        assert!(matches!(
            spec.y_positions,
            crate::ir::XPositions::Temporal { .. }
        ));
        assert!(scene.items.iter().any(|item| matches!(item,
            crate::scene::Prim::Text { content, .. } if content == "1970-01-02")));
        assert!(scene.items.iter().any(|item| matches!(item,
            crate::scene::Prim::Text { content, .. } if content == "1970-01-05")));
    }

    #[test]
    fn bar_primitive_rounds_only_value_end_corners() {
        for (value, expected_commands) in [
            (4, vec!["M", "L", "C", "L", "L", "L", "C", "Z"]),
            (-4, vec!["M", "L", "L", "C", "L", "C", "L", "Z"]),
        ] {
            let json = format!(
                r#"{{"type":"bar","data":{{"labels":["A"],"datasets":[{{"data":[{value}],"borderRadius":3}}]}}}}"#
            );
            let (spec, scene) = scene_for(&json);
            let fill = spec.series[0].fill_at(0);
            let path = scene
                .items
                .iter()
                .find_map(|prim| match prim {
                    Prim::Path {
                        d,
                        fill: Some(path_fill),
                        ..
                    } if *path_fill == fill => Some(d),
                    _ => None,
                })
                .expect("bar radius should produce a path");
            let commands: Vec<_> = path
                .split_ascii_whitespace()
                .filter(|token| matches!(*token, "M" | "L" | "C" | "Z"))
                .collect();
            assert_eq!(commands, expected_commands, "value={value}: {path}");
        }

        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[4],"borderRadius":{"topLeft":3}}]}}"#,
        );
        let fill = spec.series[0].fill_at(0);
        let path = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path {
                    d,
                    fill: Some(path_fill),
                    ..
                } if *path_fill == fill => Some(d),
                _ => None,
            })
            .expect("one rounded corner should produce a path");
        assert_eq!(
            path.split_ascii_whitespace()
                .filter(|token| *token == "C")
                .count(),
            1,
            "only topLeft is rounded: {path}"
        );
    }

    #[test]
    fn bar_primitive_clamps_radii_and_keeps_zero_square() {
        for radius in ["0", "-5"] {
            let json = format!(
                r#"{{"type":"bar","data":{{"labels":["A"],"datasets":[{{"data":[4],"borderRadius":{radius}}}]}}}}"#
            );
            let (spec, scene) = scene_for(&json);
            let fill = spec.series[0].fill_at(0);
            assert!(scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Rect { fill: rect_fill, .. } if *rect_fill == fill
            )));
            assert!(!scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Path { fill: Some(path_fill), .. } if *path_fill == fill
            )));
        }

        let oversized = r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[4],"borderRadius":10000}]}}"#;
        let (spec, scene) = scene_for(oversized);
        let fill = spec.series[0].fill_at(0);
        let path = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path {
                    d,
                    fill: Some(path_fill),
                    ..
                } if *path_fill == fill => Some(d),
                _ => None,
            })
            .expect("oversized radius should be clamped into a path");
        let bar = boxes_for(oversized).pop().unwrap();
        let coordinates: Vec<_> = path
            .split_ascii_whitespace()
            .filter_map(|token| token.parse::<f64>().ok())
            .collect();
        assert_eq!(coordinates.len() % 2, 0, "path coordinates must be pairs");
        for (index, coordinate) in coordinates.into_iter().enumerate() {
            assert!(coordinate.is_finite(), "{path}");
            let (min, max) = if index % 2 == 0 {
                (bar.x, bar.x + bar.w)
            } else {
                (bar.y, bar.y + bar.h)
            };
            assert!(
                coordinate >= min - 0.01 && coordinate <= max + 0.01,
                "{path}"
            );
        }
    }

    #[test]
    fn bar_primitive_radius_only_preserves_vertical_bar_geometry() {
        let square =
            boxes_for(r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[4]}]}}"#);
        let rounded = boxes_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[4],"borderRadius":3}]}}"#,
        );
        assert_eq!(rounded, square);
    }

    #[test]
    fn vertical_bar_border_radius_rounds_stack_ends_and_mixed_bars() {
        let stack_json = r#"{
          "type":"bar",
          "data":{"labels":["A"],"datasets":[
            {"stack":"s","data":[2],"borderRadius":4},
            {"stack":"s","data":[3],"borderRadius":4},
            {"stack":"s","data":[-2],"borderRadius":4},
            {"stack":"s","data":[-3],"borderRadius":4}
          ]},
          "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}
        }"#;
        let (spec, scene) = scene_for(stack_json);
        let has_primitive = |series_index: usize, path: bool| {
            scene.items.iter().any(|prim| match prim {
                Prim::Path {
                    fill: Some(fill), ..
                } if path => *fill == spec.series[series_index].fill_at(0),
                Prim::Rect { fill, .. } if !path => *fill == spec.series[series_index].fill_at(0),
                _ => false,
            })
        };
        assert!(
            has_primitive(0, false),
            "first positive segment is the base"
        );
        assert!(
            has_primitive(1, true),
            "last positive segment is the stack end"
        );
        assert!(
            has_primitive(2, false),
            "first negative segment is the base"
        );
        assert!(
            has_primitive(3, true),
            "last negative segment is the stack end"
        );

        let square_json = stack_json.replace(",\"borderRadius\":4", "");
        let (square_spec, square_scene) = scene_for(&square_json);
        for series in &square_spec.series {
            let fill = series.fill_at(0);
            assert!(square_scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Rect { fill: rect_fill, .. } if *rect_fill == fill
            )));
            assert!(!square_scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Path { fill: Some(path_fill), .. } if *path_fill == fill
            )));
        }

        let (mixed_spec, mixed_scene) = scene_for(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"type":"bar","data":[2],"borderRadius":4},{"data":[3]}]}}"#,
        );
        let bar_fill = mixed_spec.series[0].fill_at(0);
        assert!(mixed_scene.items.iter().any(|prim| matches!(
            prim,
            Prim::Path { fill: Some(fill), .. } if *fill == bar_fill
        )));
    }

    #[test]
    fn vertical_bar_value_axis_only_stacked_floats_bars_in_their_own_slots() {
        // Chart.js 4.6.2: with `x.stacked: false` each bar keeps its own slot, but `y.stacked`
        // still stacks the values, so the second bar floats on the first one's total and only
        // the outermost segment of the stack is rounded (`enableBorderRadius`).
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[2],"borderRadius":4},{"data":[3],"borderRadius":4}]},"options":{"scales":{"x":{"stacked":false},"y":{"stacked":true}}}}"#,
        );
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[2],"borderRadius":4},{"data":[3],"borderRadius":4}]},"options":{"scales":{"x":{"stacked":false},"y":{"stacked":true}}}}"#,
        );
        assert_eq!(boxes.len(), 2);
        assert!(
            boxes[0].x + boxes[0].w <= boxes[1].x,
            "bars keep separate slots"
        );
        assert!(
            (boxes[1].y + boxes[1].h - boxes[0].y).abs() < 1e-6,
            "the second bar starts at the first bar's top"
        );
        let is_rounded = |series: usize| {
            let fill = spec.series[series].fill_at(0);
            scene.items.iter().any(|prim| {
                matches!(
                    prim,
                    Prim::Path { fill: Some(path_fill), .. } if *path_fill == fill
                )
            })
        };
        assert!(!is_rounded(0), "an inner stack segment is square");
        assert!(is_rounded(1), "the stack's top segment is rounded");
    }

    #[test]
    fn unset_index_stacking_shares_slots_only_for_explicit_stack_ids() {
        // Chart.js 4.6.2 `_getStacks` with `x.stacked` unset: the two bars without a stack id
        // keep their own slots, the two "s" bars share one, and `y.stacked` sums every
        // dataset in the same `stack || type` group (the second bar floats at 5..9).
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[5]},{"data":[4]},{"data":[2],"stack":"s"},{"data":[3],"stack":"s"}]},"options":{"scales":{"y":{"stacked":true}}}}"#,
        );
        assert_eq!(boxes.len(), 4);
        assert!(boxes[0].x + boxes[0].w <= boxes[1].x);
        assert!(boxes[1].x + boxes[1].w <= boxes[2].x);
        assert_eq!(boxes[2].x, boxes[3].x, "explicit ids share a slot");
        assert!((boxes[1].y + boxes[1].h - boxes[0].y).abs() < 1e-6);
        assert!((boxes[3].y + boxes[3].h - boxes[2].y).abs() < 1e-6);
        assert!(
            (boxes[2].y + boxes[2].h - (boxes[0].y + boxes[0].h)).abs() < 1e-6,
            "the s stack starts from zero"
        );

        // `x.stacked: false` counts a slot per dataset, but `_getStackIndex` puts the bars
        // naming "s" in the first one (Chromium: both at x 211.25, the third at 620.82, all
        // 184.30 wide).
        let separate = boxes_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[2],"stack":"s"},{"data":[3],"stack":"s"},{"data":[4]}]},"options":{"scales":{"x":{"stacked":false},"y":{"stacked":true}}}}"#,
        );
        assert_eq!(separate.len(), 3);
        assert_eq!(separate[0].x, separate[1].x, "one stack id, one slot");
        assert_eq!(separate[0].w, separate[2].w);
        // The third slot: two slot widths past the first.
        assert!((separate[2].x - separate[0].x - 2.0 * separate[0].w / 0.9).abs() < 1.0);
    }

    #[test]
    fn unset_value_stacking_stacks_only_datasets_with_a_stack_id() {
        // Chart.js 4.6.2 `isStacked`: with `y.stacked` unset the two "s" bars stack (0..2 and
        // 2..5, one slot) while the unnamed bars each start from zero in their own slots.
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[2],"stack":"s"},{"data":[3],"stack":"s"},{"data":[4]},{"data":[1]}]}}"#,
        );
        assert_eq!(boxes.len(), 4);
        assert_eq!(boxes[0].x, boxes[1].x);
        assert!((boxes[1].y + boxes[1].h - boxes[0].y).abs() < 1e-6);
        let zero = boxes[0].y + boxes[0].h;
        assert!((boxes[2].y + boxes[2].h - zero).abs() < 1e-6);
        assert!((boxes[3].y + boxes[3].h - zero).abs() < 1e-6);
        assert!(boxes[2].x > boxes[1].x && boxes[3].x > boxes[2].x);
        // The summed stack (5) reaches the top of the plot: the domain covers it.
        assert!(boxes[1].y < boxes[2].y);
        assert!((boxes[1].h / boxes[0].h - 1.5).abs() < 1e-6);
    }

    #[test]
    fn unstacked_bars_sharing_a_stack_slot_paint_the_first_dataset_on_top() {
        // Chart.js draws datasets last to first: with `y.stacked: false` the two "s" bars
        // overlap in one slot and the first dataset stays visible on top.
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[2],"stack":"s"},{"data":[3],"stack":"s"}]},"options":{"scales":{"y":{"stacked":false}}}}"#,
        );
        let position = |series: usize| {
            let fill = spec.series[series].fill_at(0);
            scene
                .items
                .iter()
                .position(|prim| matches!(prim, Prim::Rect { fill: f, .. } if *f == fill))
                .unwrap()
        };
        assert!(position(1) < position(0));
    }

    #[test]
    fn bar_datasets_follow_chartjs_order() {
        // Chart.js 4.6.2 sorts bar datasets by `order`: the order-1 dataset takes the first
        // slot and the bottom of the stack (x 105 vs 217, base of the order-2 bar = its top).
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"label":"two","data":[2],"order":2},{"label":"one","data":[3],"order":1}]},"options":{"scales":{"y":{"stacked":true}}}}"#,
        );
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0].value, 3.0, "the order-1 dataset comes first");
        assert!(boxes[0].x < boxes[1].x);
        assert!((boxes[1].y + boxes[1].h - boxes[0].y).abs() < 1e-6);
    }

    #[test]
    fn shared_slot_stacks_on_separate_axes_paint_the_first_dataset_on_top() {
        // Same stack id on two stacked value axes: one slot, independent sums, so the bars
        // overlap from zero and Chart.js leaves the first dataset on top.
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[2],"stack":"s"},{"data":[3],"stack":"s","yAxisID":"y1"}]},"options":{"scales":{"y":{"stacked":true,"min":0,"max":5},"y1":{"stacked":true,"position":"right","min":0,"max":5}}}}"#,
        );
        let position = |series: usize| {
            let fill = spec.series[series].fill_at(0);
            scene
                .items
                .iter()
                .position(|prim| matches!(prim, Prim::Rect { fill: f, .. } if *f == fill))
                .unwrap()
        };
        assert!(position(1) < position(0));
    }

    #[test]
    fn placement_stacked_overlap_paints_the_lowest_order_on_top() {
        // `x.stacked` without value stacking overlaps the bars from zero; Chart.js paints the
        // sorted datasets last to first, so the order-1 bar (value 3) ends on top.
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[2],"order":2},{"data":[3],"order":1}]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":false}}}}"#,
        );
        assert_eq!(spec.series[0].values[0], 3.0);
        let position = |series: usize| {
            let fill = spec.series[series].fill_at(0);
            scene
                .items
                .iter()
                .position(|prim| matches!(prim, Prim::Rect { fill: f, .. } if *f == fill))
                .unwrap()
        };
        assert!(position(1) < position(0));
    }

    #[test]
    fn shared_slot_bars_paint_dataset_by_dataset_across_categories() {
        // Chart.js `_drawDatasets` paints whole datasets last to first, so a wide bar of the
        // first dataset stays on top of a later dataset's bar in the next category too.
        for (index_axis, value_axis) in [("x", "y"), ("y", "x")] {
            let (spec, scene) = scene_for(&format!(
                r#"{{"type":"bar","data":{{"labels":["a","b"],"datasets":[{{"data":[2,null],"stack":"s","barThickness":300}},{{"data":[3,3],"stack":"s","barThickness":300}}]}},"options":{{"indexAxis":"{index_axis}","scales":{{"{value_axis}":{{"stacked":false}}}}}}}}"#
            ));
            let positions = |series: usize| -> Vec<usize> {
                let fill = spec.series[series].fill_at(0);
                scene
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, prim)| matches!(prim, Prim::Rect { fill: f, .. } if *f == fill))
                    .map(|(position, _)| position)
                    .collect()
            };
            let first = positions(0);
            let later = positions(1);
            assert_eq!((first.len(), later.len()), (1, 2), "{index_axis}");
            assert!(
                later.iter().all(|position| *position < first[0]),
                "indexAxis {index_axis}: every later bar is painted before the first dataset"
            );
        }
    }

    #[test]
    fn wide_stacked_bars_paint_dataset_by_dataset_across_categories() {
        // Implicit stacking on one axis: wide bars of different categories still overlap,
        // and Chart.js paints dataset 1 before dataset 0, for either index axis.
        for index_axis in ["x", "y"] {
            let (spec, scene) = scene_for(&format!(
                r#"{{"type":"bar","data":{{"labels":["a","b"],"datasets":[{{"data":[2,null],"stack":"s","barThickness":300}},{{"data":[null,3],"stack":"s","barThickness":300}}]}},"options":{{"indexAxis":"{index_axis}"}}}}"#
            ));
            let position = |series: usize| {
                let fill = spec.series[series].fill_at(0);
                scene
                .items
                .iter()
                .position(|prim| {
                    matches!(prim, Prim::Rect { fill: f, .. } | Prim::Path { fill: Some(f), .. } if *f == fill)
                })
                .unwrap()
            };
            assert!(position(1) < position(0), "indexAxis {index_axis}");
        }
    }

    #[test]
    fn unstacked_value_scale_keeps_stack_id_bars_from_zero() {
        // `y` leaves `stacked` unset but `y1` sets it to false: Chart.js `isStacked` keeps
        // both "s" bars on `y1` from zero instead of stacking 3 on top of 2.
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]},{"data":[2],"stack":"s","yAxisID":"y1"},{"data":[3],"stack":"s","yAxisID":"y1"}]},"options":{"scales":{"y":{},"y1":{"stacked":false,"position":"right"}}}}"#,
        );
        assert_eq!(boxes.len(), 3);
        let bottom = |b: &BarBox| b.y + b.h;
        assert!((bottom(&boxes[1]) - bottom(&boxes[2])).abs() < 1e-6);
        assert!(boxes[2].h > boxes[1].h);
    }

    #[test]
    fn unused_unstacked_value_scale_keeps_implicit_stacking() {
        // A `stacked: false` scale that no dataset draws on stacks nothing, so the two "s"
        // bars on `y` still stack (0..2 and 2..5) as in Chart.js.
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[2],"stack":"s"},{"data":[3],"stack":"s"}]},"options":{"scales":{"y":{},"y1":{"position":"right","stacked":false}}}}"#,
        );
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0].x, boxes[1].x);
        assert!((boxes[1].y + boxes[1].h - boxes[0].y).abs() < 1e-6);
        let json = r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[2],"stack":"s"},{"data":[3],"stack":"s"}]},"options":{"scales":{"y":{},"y1":{"position":"right","stacked":false}}}}"#;
        chartjs::parse(json, true).expect("strict accepts an unused unstacked scale");
    }

    #[test]
    fn vertical_zero_stack_value_does_not_hide_rounded_endpoint() {
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"stack":"s","data":[5],"borderRadius":4},{"stack":"s","data":[0],"borderRadius":4}]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
        );
        let first_fill = spec.series[0].fill_at(0);
        assert!(
            scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Path { fill: Some(fill), .. } if *fill == first_fill
            )),
            "zero-length later segment must not hide the visible stack endpoint"
        );
    }

    #[test]
    fn vertical_clipped_stack_segment_does_not_hide_visible_endpoint() {
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"stack":"s","data":[2],"borderRadius":4},{"stack":"s","data":[3],"borderRadius":4}]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":0,"max":2}}}}"#,
        );
        let first_fill = spec.series[0].fill_at(0);
        assert!(
            scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Path { fill: Some(fill), .. } if *fill == first_fill
            )),
            "fully clipped later stack segment must not hide the visible endpoint"
        );
    }

    #[test]
    fn horizontal_zero_stack_value_does_not_hide_rounded_endpoint() {
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"stack":"s","data":[5],"borderRadius":4},{"stack":"s","data":[0],"borderRadius":4}]},"options":{"indexAxis":"y","scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
        );
        let first_fill = spec.series[0].fill_at(0);
        assert!(
            scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Path { fill: Some(fill), .. } if *fill == first_fill
            )),
            "zero-length later segment must not hide the visible stack endpoint"
        );
    }

    #[test]
    fn horizontal_clipped_stack_segment_does_not_hide_visible_endpoint() {
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"stack":"s","data":[2],"borderRadius":4},{"stack":"s","data":[3],"borderRadius":4}]},"options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":0,"max":2},"y":{"stacked":true}}}}"#,
        );
        let first_fill = spec.series[0].fill_at(0);
        assert!(
            scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Path { fill: Some(fill), .. } if *fill == first_fill
            )),
            "fully clipped later stack segment must not hide the visible endpoint"
        );
    }

    #[test]
    fn vertical_clipped_negative_stack_rounds_the_value_end() {
        let (spec, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"stack":"s","data":[-3],"borderRadius":4},{"stack":"s","data":[-4],"borderRadius":4}]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":-10,"max":-5}}}}"#,
        );
        let second_fill = spec.series[1].fill_at(0);
        let path = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path {
                    d,
                    fill: Some(fill),
                    ..
                } if *fill == second_fill => Some(d),
                _ => None,
            })
            .expect("visible clipped stack segment should be rounded at its value end");
        let commands: Vec<_> = path
            .split_ascii_whitespace()
            .filter(|token| matches!(*token, "M" | "L" | "C" | "Z"))
            .collect();
        assert_eq!(commands, ["M", "L", "L", "C", "L", "C", "L", "Z"]);
    }

    #[test]
    fn one_box_per_category_series_grouped() {
        // 3 カテゴリ × 2 系列 = 6 矩形。
        let bs = boxes_for(
            r#"{"type":"bar","data":{"labels":["A","B","C"],
              "datasets":[{"data":[10,20,30]},{"data":[5,15,25]}]}}"#,
        );
        assert_eq!(bs.len(), 6);
        // (series,index) が全組み合わせ網羅。
        for s in 0..2 {
            for i in 0..3 {
                assert!(bs.iter().any(|b| b.series == s && b.index == i));
            }
        }
    }

    #[test]
    fn boxes_left_to_right_by_category() {
        // 単系列: カテゴリ順に x が増加する。
        let bs = boxes_for(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"data":[10,20,30]}]}}"#,
        );
        assert!(bs[0].x < bs[1].x && bs[1].x < bs[2].x);
        // 幅は正。
        assert!(bs.iter().all(|b| b.w > 0.0));
    }

    #[test]
    fn default_bar_geometry_centers_bars_in_their_slot() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],
              "datasets":[{"data":[10,20,30]}]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let band = super::super::common::band_width(&frame, spec.categories.len());
        let center = super::super::common::category_center(&frame, 0, spec.categories.len());

        // Chart.js `_calculateBarIndexPixels`: one dataset's bar is centered on its tick.
        assert!((boxes[0].w - band * 0.8 * 0.9).abs() < 1e-9);
        assert!((boxes[0].x + boxes[0].w / 2.0 - center).abs() < 1e-9);
    }

    #[test]
    fn offset_false_vertical_bars_use_edge_categories_and_interval_width() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],
              "datasets":[{"data":[10,20,30]}]},
              "options":{"scales":{"x":{"offset":false}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let interval = (frame.plot_right - frame.plot_left) / 2.0;

        assert_eq!(boxes.len(), 3);
        for (index, bar) in boxes.iter().enumerate() {
            let expected_center = frame.plot_left + index as f64 * interval;
            assert!(
                (bar.x + bar.w / 2.0 - expected_center).abs() < 1e-9,
                "offset:false の棒はカテゴリ位置を中心にする: index={index}, center={}, expected={expected_center}",
                bar.x + bar.w / 2.0
            );
            assert!(
                (bar.w - interval * DEFAULT_CATEGORY_PERCENTAGE * DEFAULT_BAR_PERCENTAGE).abs()
                    < 1e-9,
                "offset:false の棒幅はカテゴリ間隔を基準にする: index={index}, width={}, interval={interval}",
                bar.w
            );
        }
    }

    #[test]
    fn offset_false_vertical_bar_labels_and_grid_use_category_edges() {
        let json = r#"{"type":"bar","data":{"labels":["A","B","C"],
          "datasets":[{"data":[10,20,30]}]},
          "options":{"scales":{"x":{"offset":false,"grid":{"display":true}}}}}"#;
        let (spec, scene) = scene_for(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let interval = (frame.plot_right - frame.plot_left) / 2.0;
        let labels: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Text { x, content, .. } if ["A", "B", "C"].contains(&content.as_str()) => {
                    Some((content.as_str(), *x))
                }
                _ => None,
            })
            .collect();

        assert_eq!(labels.len(), 3);
        for (index, (content, x)) in labels.iter().enumerate() {
            let expected = frame.plot_left + index as f64 * interval;
            assert!(
                (*x - expected).abs() < 1e-9,
                "offset:false のカテゴリラベルは棒位置に揃える: {content} x={x} expected={expected}"
            );
        }

        // The bar type's `grid.offset` still puts the grid half way between the ticks
        // (Chart.js `getPixelForGridLine`), dropping the lines past both edges.
        let expected_grid = (0..2)
            .map(|index| {
                let x = frame.plot_left + (index as f64 + 0.5) * interval;
                format!(
                    "M {} {} L {} {}",
                    crate::num::fmt_num(x),
                    crate::num::fmt_num(frame.plot_top),
                    crate::num::fmt_num(x),
                    crate::num::fmt_num(frame.plot_bottom)
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            scene.items.iter().any(|item| matches!(
                item,
                Prim::Path { d, .. } if d == &expected_grid
            )),
            "offset:false + grid.offset のカテゴリ grid はティックの中間"
        );
    }

    #[test]
    fn grid_offset_false_puts_the_bar_category_grid_on_the_categories() {
        let json = r#"{"type":"bar","data":{"labels":["A","B","C"],
          "datasets":[{"data":[10,20,30]}]},
          "options":{"scales":{"x":{"grid":{"offset":false}}}}}"#;
        let (spec, scene) = scene_for(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let slot = (frame.plot_right - frame.plot_left) / 3.0;
        let expected_grid = (0..3)
            .map(|index| {
                let x = frame.plot_left + (index as f64 + 0.5) * slot;
                format!(
                    "M {} {} L {} {}",
                    crate::num::fmt_num(x),
                    crate::num::fmt_num(frame.plot_top),
                    crate::num::fmt_num(x),
                    crate::num::fmt_num(frame.plot_bottom)
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(scene.items.iter().any(|item| matches!(
            item,
            Prim::Path { d, .. } if d == &expected_grid
        )));
    }

    #[test]
    fn bar_category_grid_sits_between_the_categories_by_default() {
        let json = r#"{"type":"bar","data":{"labels":["A","B","C"],
          "datasets":[{"data":[10,20,30]}]}}"#;
        let (spec, scene) = scene_for(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let slot = (frame.plot_right - frame.plot_left) / 3.0;
        // Chart.js 4.6.2 bar overrides: `scales._index_.grid.offset: true`, so four lines
        // on the category edges, plot edges included; the tick marks follow them.
        let edges: Vec<f64> = (0..4).map(|i| frame.plot_left + i as f64 * slot).collect();
        let expected_grid = edges
            .iter()
            .map(|x| {
                format!(
                    "M {} {} L {} {}",
                    crate::num::fmt_num(*x),
                    crate::num::fmt_num(frame.plot_top),
                    crate::num::fmt_num(*x),
                    crate::num::fmt_num(frame.plot_bottom)
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(scene.items.iter().any(|item| matches!(
            item,
            Prim::Path { d, .. } if d == &expected_grid
        )));
        let tick_xs: Vec<f64> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Line { x1, x2, y1, y2, .. }
                    if (x1 - x2).abs() < 1e-9
                        && (*y1 - frame.plot_bottom).abs() < 1e-9
                        && (*y2 - frame.plot_bottom - spec.x_axis.grid.tick_length).abs()
                            < 1e-9 =>
                {
                    Some(*x1)
                }
                _ => None,
            })
            .collect();
        assert_eq!(tick_xs.len(), 4);
        for (x, edge) in tick_xs.iter().zip(&edges) {
            assert!((x - edge).abs() < 1e-9);
        }
        // The axis borders take the grid color.
        assert_eq!(spec.x_axis.border.color, Some(spec.theme.grid_color));
        assert_eq!(spec.y_axis.border.color, Some(spec.theme.grid_color));
    }

    /// The `(ring, fill)` pairs of bordered bars: the ring path data and the inner fill box.
    fn bordered_bars(scene: &Scene) -> Vec<(String, crate::ir::Color, BarBounds)> {
        scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Group { children, .. } => match children.as_slice() {
                    [
                        Prim::Path {
                            d,
                            fill: Some(ring),
                            ..
                        },
                        Prim::Rect { x, y, w, h, .. },
                    ] => Some((
                        d.clone(),
                        *ring,
                        BarBounds {
                            x: *x,
                            y: *y,
                            w: *w,
                            h: *h,
                        },
                    )),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    fn path_numbers(d: &str) -> Vec<f64> {
        d.split(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
            .filter_map(|token| token.parse().ok())
            .collect()
    }

    #[test]
    fn bar_border_is_drawn_inside_the_bar_except_on_its_base() {
        // Chart.js `BarElement.draw`: a 4 px ring in `borderColor` on every edge but the
        // skipped `start` (the base), then the background inside it.
        let json = r##"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[3,5],
          "borderWidth":4,"borderColor":"#ff0000","backgroundColor":"#00ff00"}]}}"##;
        let (spec, scene) = scene_for(json);
        let bars = bordered_bars(&scene);
        assert_eq!(bars.len(), 2, "{:?}", scene.items);
        for (d, ring, inner) in &bars {
            assert_eq!(*ring, spec.series[0].stroke_at(0));
            let numbers = path_numbers(d);
            let xs: Vec<f64> = numbers.iter().step_by(2).copied().collect();
            let ys: Vec<f64> = numbers.iter().skip(1).step_by(2).copied().collect();
            let left = xs.iter().copied().fold(f64::INFINITY, f64::min);
            let right = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let top = ys.iter().copied().fold(f64::INFINITY, f64::min);
            let bottom = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            assert!((inner.x - (left + 4.0)).abs() < 0.01, "{d} {inner:?}");
            assert!(
                (inner.x + inner.w - (right - 4.0)).abs() < 0.01,
                "{d} {inner:?}"
            );
            assert!((inner.y - (top + 4.0)).abs() < 0.01, "{d} {inner:?}");
            // The base edge is skipped: the fill reaches the bottom.
            assert!((inner.y + inner.h - bottom).abs() < 0.01, "{d} {inner:?}");
        }
    }

    #[test]
    fn horizontal_bar_border_skips_the_left_base_and_caps_at_half_the_bar() {
        // A 200 px border is limited to half the bar's 256 px thickness on the top and bottom
        // edges; the left (base) edge is skipped.
        let json = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[5],
          "borderWidth":200}]},"options":{"indexAxis":"y","scales":{"x":{"max":5}}}}"#;
        let (_, scene) = scene_for(json);
        let bars = bordered_bars(&scene);
        let [(d, _, inner)] = bars.as_slice() else {
            panic!("{:?}", scene.items);
        };
        let numbers = path_numbers(d);
        let xs: Vec<f64> = numbers.iter().step_by(2).copied().collect();
        let left = xs.iter().copied().fold(f64::INFINITY, f64::min);
        assert!((inner.x - left).abs() < 0.01, "{d} {inner:?}");
        // Top and bottom insets meet in the middle: no height left.
        assert!(inner.h.abs() < 0.01, "{inner:?}");
    }

    #[test]
    fn bar_without_border_width_draws_a_plain_box() {
        let json = r##"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[3],
          "borderColor":"#ff0000"}]}}"##;
        let (spec, scene) = scene_for(json);
        assert!(bordered_bars(&scene).is_empty());
        let fill = spec.series[0].fill_at(0);
        assert!(
            scene
                .items
                .iter()
                .any(|prim| matches!(prim, Prim::Rect { fill: f, .. } if *f == fill))
        );
    }

    #[test]
    fn bordered_bar_with_a_pixel_thickness_inflates_but_stays_flush_with_its_base() {
        // `barThickness` makes `inflateAmount: "auto"` 0.33: the ring grows 0.33 px on its
        // three free edges, and the background, clipped to it, stops at the skipped base.
        let json = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[3],
          "borderWidth":2,"barThickness":20}]}}"#;
        let (_, scene) = scene_for(json);
        let bars = bordered_bars(&scene);
        let [(d, _, fill_box)] = bars.as_slice() else {
            panic!("{:?}", scene.items);
        };
        let numbers = path_numbers(d);
        let xs: Vec<f64> = numbers.iter().step_by(2).copied().collect();
        let ys: Vec<f64> = numbers.iter().skip(1).step_by(2).copied().collect();
        let left = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let right = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let bottom = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((right - left - 20.66).abs() < 0.01, "{d}");
        // The inner box (inset 2) grows 0.33 on every side; the base stays at the bar's.
        assert!((fill_box.w - (16.0 + 0.66)).abs() < 0.01, "{fill_box:?}");
        assert!(
            (fill_box.y + fill_box.h - bottom).abs() < 0.01,
            "{fill_box:?} {d}"
        );
    }

    #[test]
    fn user_grid_color_leaves_the_border_on_the_global_border_color() {
        // Chart.js routes `scale.border.color` to the global `borderColor`, not to the
        // scale's own `grid.color`.
        let json = r#"{"type":"bar","data":{"labels":["A","B"],
          "datasets":[{"data":[1,2]}]},
          "options":{"scales":{"x":{"grid":{"color":"rgb(255,0,0)"}},
            "y":{"grid":{"color":"rgb(0,0,255)"}}}}}"#;
        let (spec, _) = scene_for(json);
        assert_eq!(spec.x_axis.border.color, Some(spec.theme.grid_color));
        assert_eq!(spec.y_axis.border.color, Some(spec.theme.grid_color));
    }

    #[test]
    fn horizontal_bar_category_grid_sits_between_the_categories() {
        let json = r#"{"type":"bar","data":{"labels":["A","B","C"],
          "datasets":[{"data":[10,20,30]}]},"options":{"indexAxis":"y"}}"#;
        let (spec, scene) = scene_for(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = super::horizontal_bar_layout(&spec, &m);
        let slot = (layout.plot_bottom - layout.plot_top) / 3.0;
        let grid_ys: Vec<f64> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (y1 - y2).abs() < 1e-9
                    && (*x1 - layout.plot_left).abs() < 1e-9
                    && (*x2 - layout.plot_right).abs() < 1e-9
                    && *stroke == spec.theme.grid_color =>
                {
                    Some(*y1)
                }
                _ => None,
            })
            .collect();
        // Four category edges, then the x border on the bottom edge.
        assert_eq!(grid_ys.len(), 5, "{grid_ys:?}");
        for (i, y) in grid_ys.iter().take(4).enumerate() {
            assert!((y - (layout.plot_top + i as f64 * slot)).abs() < 1e-9);
        }
    }

    #[test]
    fn offset_false_vertical_bars_are_clipped_to_the_plot_area() {
        let json = r#"{"type":"bar","data":{"labels":["A","B","C"],
          "datasets":[{"data":[10,20,30]}]},
          "options":{"scales":{"x":{"offset":false}}}}"#;
        let (spec, scene) = scene_for(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let clips: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::ClippedPath { clip, .. } => Some(clip.as_ref()),
                _ => None,
            })
            .collect();

        assert_eq!(clips.len(), 2);
        assert!(clips.iter().all(|clip| {
            (clip.x - frame.plot_left).abs() < 1e-9
                && (clip.y - frame.plot_top).abs() < 1e-9
                && (clip.w - (frame.plot_right - frame.plot_left)).abs() < 1e-9
                && (clip.h - (frame.plot_bottom - frame.plot_top)).abs() < 1e-9
        }));
    }

    #[test]
    fn box_height_tracks_value_magnitude() {
        // 値が大きいほど高い矩形(baseline=0)。
        let bs = boxes_for(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,100]}]}}"#,
        );
        assert!(bs[1].h > bs[0].h);
    }

    #[test]
    fn per_dataset_thickness_overrides_percentages_and_honors_maximum() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1],"barThickness":20,"barPercentage":0.1,"categoryPercentage":0.1,"maxBarThickness":12},
              {"data":[1],"barPercentage":0.5,"categoryPercentage":0.6}
            ]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        assert_eq!(boxes.len(), 2);
        assert!((boxes[0].w - 12.0).abs() < 1e-9);
        let band = super::super::common::band_width(&frame, 1);
        assert!((boxes[1].w - band * 0.6 / 2.0 * 0.5).abs() < 1e-9);
    }

    #[test]
    fn min_bar_length_applies_to_positive_negative_and_zero_values() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["positive","zero","negative"],"datasets":[
              {"data":[1,0,-1],"minBarLength":12}
            ]},"options":{"scales":{"y":{"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        assert_eq!(boxes.len(), 3);
        assert!(boxes.iter().all(|bar| (bar.h - 12.0).abs() < 1e-9));
        let baseline = frame.ys.map(0.0);
        let zero = boxes.iter().find(|bar| bar.index == 1).unwrap();
        assert!((zero.y + zero.h / 2.0 - baseline).abs() < 1e-9);
    }

    #[test]
    fn min_bar_length_skips_vertical_intervals_outside_hard_bounds() {
        let assert_heights = |json: &str| {
            let boxes = boxes_for(json);
            assert_eq!(boxes.len(), 2);
            assert_eq!(boxes[0].h, 0.0, "fully out-of-range value: {boxes:?}");
            // Chart.js measures 0..11 before clipping at 10, so the bar is long enough
            // and keeps its visible 10..11 part.
            assert!(
                boxes[1].h > 0.0 && boxes[1].h < 20.0,
                "boundary-intersecting value: {boxes:?}"
            );
        };

        assert_heights(
            r#"{"type":"bar","data":{"labels":["below","inside"],"datasets":[
              {"data":[5,11],"minBarLength":20}
            ]},"options":{"scales":{"y":{"min":10,"max":100}}}}"#,
        );
        assert_heights(
            r#"{"type":"bar","data":{"labels":["below","inside"],"datasets":[
              {"data":[5,11],"minBarLength":20}
            ]},"options":{"scales":{"x":{"stacked":true},
              "y":{"stacked":true,"min":10,"max":100}}}}"#,
        );
    }

    #[test]
    fn stacked_min_bar_visibility_uses_raw_value_intervals() {
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["stacked"],"datasets":[
              {"data":[11],"minBarLength":20},
              {"data":[1],"minBarLength":20}
            ]},"options":{"scales":{"x":{"stacked":true},
              "y":{"stacked":true,"min":10,"max":100}}}}"#,
        );

        assert_eq!(boxes.len(), 2);
        // Chart.js 4.6.2: the first bar measures 0..11 unclipped and is not enlarged; the
        // second (11..12) is.
        assert!(boxes[0].h > 0.0 && boxes[0].h < 20.0, "{boxes:?}");
        assert!((boxes[1].h - 20.0).abs() < 1e-9, "{boxes:?}");
    }

    #[test]
    fn stacked_datasets_keep_geometry_inside_their_stack_slot() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
            {"stack":"first","data":[1],"barThickness":10,"minBarLength":8},
            {"stack":"first","data":[1],"barThickness":10,"minBarLength":8},
            {"stack":"second","data":[1],"barThickness":6,"minBarLength":8}
            ]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":0,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        assert_eq!(boxes.len(), 3);
        assert!((boxes[0].w - 10.0).abs() < 1e-9);
        assert!((boxes[1].w - 10.0).abs() < 1e-9);
        assert!((boxes[2].w - 6.0).abs() < 1e-9);
        assert!((boxes[0].x - boxes[1].x).abs() < 1e-9);
        assert_ne!(boxes[0].x, boxes[2].x);
        assert!(boxes.iter().all(|bar| (bar.h - 8.0).abs() < 1e-9));
    }

    #[test]
    fn stacked_segments_share_a_slot_when_only_one_dataset_has_geometry_options() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"stack":"same","data":[1]},
              {"stack":"same","data":[1],"minBarLength":8}
            ]},"options":{"scales":{"x":{"stacked":true},
              "y":{"stacked":true,"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);

        assert_eq!(boxes.len(), 2);
        assert!(
            (boxes[0].x - boxes[1].x).abs() < 1e-9,
            "stacked segments must share one x slot: {boxes:?}"
        );
    }

    #[test]
    fn dodge_slots_are_even_when_only_one_dataset_has_geometry_options() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1]},
              {"data":[2],"barPercentage":0.9}
            ]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let band = super::super::common::band_width(&frame, 1);
        let expected_center_distance = band * DEFAULT_CATEGORY_PERCENTAGE / 2.0;

        assert_eq!(boxes.len(), 2);
        let center_distance = (boxes[1].x + boxes[1].w / 2.0) - (boxes[0].x + boxes[0].w / 2.0);
        assert!(
            (center_distance - expected_center_distance).abs() < 1e-9,
            "dodge slot centers should be evenly spaced: {boxes:?}"
        );
    }

    #[test]
    fn flex_thickness_uses_category_intervals_and_dataset_percentages() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[
              {"data":[1,2,3],"barThickness":"flex","categoryPercentage":0.5,"barPercentage":0.4}
            ]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let expected = super::super::common::band_width(&frame, 3) * 0.5 * 0.4;
        assert_eq!(boxes.len(), 3);
        assert!(boxes.iter().all(|bar| (bar.w - expected).abs() < 1e-9));
    }

    #[test]
    fn explicitly_configured_flex_bars_are_centered_in_their_slots() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1],"barThickness":"flex"},
              {"data":[1],"categoryPercentage":0.8,"barPercentage":0.9}
            ]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let center = super::super::common::category_center(&frame, 0, 1);
        let band = super::super::common::band_width(&frame, 1);
        let slot_size = band * DEFAULT_CATEGORY_PERCENTAGE / 2.0;

        assert_eq!(boxes.len(), 2);
        for (slot, bar) in boxes.iter().enumerate() {
            let slot_center = center - slot_size + slot_size * (slot as f64 + 0.5);
            assert!(
                (bar.x + bar.w / 2.0 - slot_center).abs() < 1e-9,
                "explicit geometry should be centered in its slot: {bar:?}, slot_center={slot_center}"
            );
        }
    }

    #[test]
    fn min_bar_length_keeps_negative_vertical_stack_base() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[-40],"minBarLength":15},
              {"data":[-1],"minBarLength":15}
            ]},"options":{"scales":{"x":{"stacked":true},
              "y":{"stacked":true,"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let second = boxes.iter().find(|bar| bar.series == 1).unwrap();
        let stack_base = frame.ys.map(-40.0);

        assert!((second.y - stack_base).abs() < 1e-9);
        assert!((second.h - 15.0).abs() < 1e-9);
    }

    #[test]
    fn min_bar_length_does_not_extend_vertical_stacks_past_hard_bounds() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[99],"minBarLength":20},
              {"data":[1],"minBarLength":20},
              {"data":[-99],"minBarLength":20},
              {"data":[-1],"minBarLength":20}
            ]},"options":{"scales":{"x":{"stacked":true},
              "y":{"stacked":true,"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);

        for bar in boxes {
            assert!(
                bar.y >= frame.plot_top - 1e-9,
                "bar top escaped plot: {bar:?}"
            );
            assert!(
                bar.y + bar.h <= frame.plot_bottom + 1e-9,
                "bar bottom escaped plot: {bar:?}"
            );
        }
    }

    #[test]
    fn min_bar_length_stacked_vertical_segments_follow_visual_endpoints() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1],"minBarLength":20},
              {"data":[1],"minBarLength":20},
              {"data":[-1],"minBarLength":20},
              {"data":[-1],"minBarLength":20}
            ]},"options":{"scales":{"x":{"stacked":true},
              "y":{"stacked":true,"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let first_positive = boxes.iter().find(|bar| bar.series == 0).unwrap();
        let second_positive = boxes.iter().find(|bar| bar.series == 1).unwrap();
        let first_negative = boxes.iter().find(|bar| bar.series == 2).unwrap();
        let second_negative = boxes.iter().find(|bar| bar.series == 3).unwrap();

        assert!(
            (second_positive.y + second_positive.h - first_positive.y).abs() < 1e-9,
            "the upper positive segment should begin where the extended lower segment ends: {boxes:?}"
        );
        assert!(
            (second_negative.y - (first_negative.y + first_negative.h)).abs() < 1e-9,
            "the lower negative segment should begin where the extended upper segment ends: {boxes:?}"
        );
    }

    #[test]
    fn min_bar_length_stacked_vertical_zero_uses_prior_negative_visual_stack() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[-1],"minBarLength":20},
              {"data":[0],"minBarLength":20},
              {"data":[-1],"minBarLength":20}
            ]},"options":{"scales":{"x":{"stacked":true},
              "y":{"stacked":true,"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let first_negative = boxes.iter().find(|bar| bar.series == 0).unwrap();
        let zero = boxes.iter().find(|bar| bar.series == 1).unwrap();
        let last_negative = boxes.iter().find(|bar| bar.series == 2).unwrap();
        let zero_center = zero.y + zero.h / 2.0;

        assert!(
            (zero_center - (first_negative.y + first_negative.h)).abs() < 1e-9,
            "zero should be centered at the endpoint of the prior negative stack: {boxes:?}"
        );
        assert!(
            (last_negative.y - (zero_center + 20.0)).abs() < 1e-9,
            "the later negative bar should include zero's negative visual extent: {boxes:?}"
        );
    }

    #[test]
    fn horizontal_min_bar_length_preserves_direction_and_centers_zero() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["positive","zero","negative"],"datasets":[
              {"data":[1,0,-1],"minBarLength":12}
            ]},"options":{"indexAxis":"y","scales":{"x":{"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let bars: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, w, fill, .. } if *fill == spec.series[0].fill_at(0) => {
                    Some((*x, *w))
                }
                _ => None,
            })
            .collect();
        assert_eq!(bars.len(), 3);
        assert!(bars.iter().all(|(_, width)| (*width - 12.0).abs() < 1e-9));
        let baseline = bars[0].0;
        assert!((bars[1].0 + bars[1].1 / 2.0 - baseline).abs() < 1e-9);
        assert!((bars[2].0 + bars[2].1 - baseline).abs() < 1e-9);
    }

    #[test]
    fn horizontal_zero_floating_bars_start_at_the_ordered_stack() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
              {"data":[2],"backgroundColor":"red"},{"data":[-3],"backgroundColor":"blue"},
              {"data":[[0,0]],"minBarLength":20,"backgroundColor":"green"}
            ]},"options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":-10,"max":10},
              "y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rect = |series: usize| {
            scene
                .items
                .iter()
                .find_map(|item| match item {
                    Prim::Rect { x, w, fill, .. } if *fill == spec.series[series].fill_at(0) => {
                        Some((*x, *w))
                    }
                    _ => None,
                })
                .expect("bar rect")
        };
        // Chart.js `applyStack(0)` takes the first earlier value (2) and skips the -3, so
        // the zero floating bar centres on the positive bar's end.
        let (x, w) = rect(0);
        let (zx, zw) = rect(2);
        assert!((zw - 20.0).abs() < 1e-9, "{zw}");
        assert!(
            (zx + zw / 2.0 - (x + w)).abs() < 1e-6,
            "{zx} {zw} vs {}",
            x + w
        );
    }

    #[test]
    fn min_bar_length_skips_horizontal_intervals_outside_hard_bounds() {
        let assert_widths = |json: &str| {
            let spec = chartjs::parse(json, false).unwrap();
            let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
            let scene = build(&spec, &m);
            let fills = [spec.series[0].fill_at(0), spec.series[0].fill_at(1)];
            let widths: Vec<_> = scene
                .items
                .iter()
                .filter_map(|item| match item {
                    Prim::Rect { w, fill, .. } if fills.contains(fill) => Some(*w),
                    _ => None,
                })
                .collect();
            assert_eq!(widths.len(), 2);
            assert_eq!(widths[0], 0.0, "fully out-of-range value: {widths:?}");
            // Measured unclipped (0..11) the bar is long enough: no minimum.
            assert!(
                widths[1] > 0.0 && widths[1] < 20.0,
                "boundary-intersecting value: {widths:?}"
            );
        };

        assert_widths(
            r#"{"type":"bar","data":{"labels":["below","inside"],"datasets":[
              {"data":[5,11],"minBarLength":20}
            ]},"options":{"indexAxis":"y","scales":{"x":{"min":10,"max":100}}}}"#,
        );
        assert_widths(
            r#"{"type":"bar","data":{"labels":["below","inside"],"datasets":[
              {"data":[5,11],"minBarLength":20}
            ]},"options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":10,"max":100},
              "y":{"stacked":true}}}}"#,
        );
    }

    #[test]
    fn horizontal_stacked_min_bar_visibility_uses_raw_value_intervals() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["stacked"],"datasets":[
              {"data":[11],"minBarLength":20},
              {"data":[1],"minBarLength":20}
            ]},"options":{"indexAxis":"y","scales":{"x":{"stacked":true,
              "min":10,"max":100},"y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let fills = [spec.series[0].fill_at(0), spec.series[1].fill_at(0)];
        let scene = build(&spec, &m);
        let widths: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { w, fill, .. } if fills.contains(fill) => Some(*w),
                _ => None,
            })
            .collect();

        // Painted last to first: the second bar (11..12) is enlarged, the first (0..11
        // unclipped) is not.
        assert_eq!(widths.len(), 2);
        assert_eq!(widths[0], 20.0);
        assert!(widths[1] > 0.0 && widths[1] < 20.0, "{widths:?}");
    }

    #[test]
    fn horizontal_dodge_slots_are_consistent_when_only_one_dataset_has_geometry_options() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1]},
              {"data":[2],"barPercentage":0.9}
            ]},"options":{"indexAxis":"y","scales":{"x":{"min":0,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rect_for = |series_index: usize| {
            scene
                .items
                .iter()
                .find_map(|item| match item {
                    Prim::Rect { y, h, fill, .. }
                        if *fill == spec.series[series_index].fill_at(0) =>
                    {
                        Some((*y, *h))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (first_y, first_h) = rect_for(0);
        let (second_y, second_h) = rect_for(1);
        let center_distance = (second_y + second_h / 2.0) - (first_y + first_h / 2.0);
        let expected_center_distance = first_h / DEFAULT_BAR_PERCENTAGE;

        assert!((first_h - second_h).abs() < 1e-9);
        assert!(
            (center_distance - expected_center_distance).abs() < 1e-9,
            "horizontal dodge lane centers should be evenly spaced"
        );
    }

    #[test]
    fn horizontal_min_bar_length_datalabels_follow_adjusted_bar_endpoints() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["positive","negative"],"datasets":[
              {"data":[0.1,-0.1],"minBarLength":15}
            ]},"options":{"indexAxis":"y","scales":{"x":{"min":-100,"max":100}},
              "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rects: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, w, fill, .. } if *fill == spec.series[0].fill_at(0) => {
                    Some((*x, *w))
                }
                _ => None,
            })
            .collect();
        let label_x = |value: &str| {
            super::super::datalabels::label_at(&scene.items, value)
                .unwrap_or_else(|| panic!("missing data label {value}"))
                .0
        };

        // The plugin centers labels on the drawn (length-adjusted) bar by default.
        assert_eq!(rects.len(), 2);
        assert!((label_x("0.1") - (rects[0].0 + rects[0].1 / 2.0)).abs() < 1e-9);
        assert!((label_x("-0.1") - (rects[1].0 + rects[1].1 / 2.0)).abs() < 1e-9);
    }

    #[test]
    fn vertical_min_bar_length_label_follows_negative_bar_at_axis_edge() {
        let json = r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[-1],"minBarLength":15}
            ]},"options":{"scales":{"y":{"min":-100,"max":-1}},
              "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#;
        let spec = chartjs::parse(json, false).unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let bar = &vertical_bar_boxes(&spec, &frame)[0];
        let scene = build(&spec, &m);
        let (label_x, label_y) = super::super::datalabels::label_at(&scene.items, "-1")
            .expect("missing data label for -1");

        assert!((label_x - (bar.x + bar.w / 2.0)).abs() < 1e-9);
        let expected_y = bar.y + bar.h / 2.0;
        assert!(
            (label_y - expected_y).abs() < 1e-9,
            "negative bar label should follow its adjusted bar: label={label_y}, expected={expected_y}"
        );
    }

    #[test]
    fn horizontal_min_bar_length_label_follows_negative_bar_at_axis_edge() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[-1],"minBarLength":15}
            ]},"options":{"indexAxis":"y","scales":{"x":{"min":-100,"max":-1}},
              "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (bar_x, bar_w) = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Rect { x, w, .. } => Some((*x, *w)),
                _ => None,
            })
            .expect("missing bar rectangle");
        let (label_x, _) = super::super::datalabels::label_at(&scene.items, "-1")
            .expect("missing data label for -1");

        assert!((label_x - (bar_x + bar_w / 2.0)).abs() < 1e-9);
    }

    #[test]
    fn horizontal_placement_stacked_min_bar_length_datalabels_follow_adjusted_endpoints() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["positive","negative"],"datasets":[
              {"data":[0.1,-0.1],"minBarLength":15},
              {"data":[0.2,-0.2],"minBarLength":15}
            ]},"options":{"indexAxis":"y","scales":{"x":{"min":-100,"max":100},
              "y":{"stacked":true}},"plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        for (series_index, values) in [(0, ["0.1", "-0.1"]), (1, ["0.2", "-0.2"])] {
            let rects: Vec<(f64, f64)> = scene
                .items
                .iter()
                .filter_map(|item| match item {
                    Prim::Rect { x, w, fill, .. }
                        if *fill == spec.series[series_index].fill_at(0) =>
                    {
                        Some((*x, *w))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(rects.len(), 2);

            for (index, value) in values.into_iter().enumerate() {
                let (label_x, _) = super::super::datalabels::label_at(&scene.items, value)
                    .unwrap_or_else(|| panic!("missing data label {value}"));
                let expected = rects[index].0 + rects[index].1 / 2.0;
                assert!(
                    (label_x - expected).abs() < 1e-9,
                    "label {value} at {label_x}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn min_bar_length_keeps_negative_horizontal_stack_base() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[-40],"minBarLength":15},
              {"data":[-1],"minBarLength":15}
            ]},"options":{"indexAxis":"y","scales":{"y":{"stacked":true},
              "x":{"stacked":true,"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rects: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, w, fill, .. } if *fill == spec.series[1].fill_at(0) => {
                    Some((*x, *w))
                }
                _ => None,
            })
            .collect();
        let previous = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Rect { x, fill, .. } if *fill == spec.series[0].fill_at(0) => Some(*x),
                _ => None,
            })
            .unwrap();

        assert_eq!(rects.len(), 1);
        assert!((rects[0].0 + rects[0].1 - previous).abs() < 1e-9);
        assert!((rects[0].1 - 15.0).abs() < 1e-9);
    }

    #[test]
    fn min_bar_length_does_not_extend_horizontal_stacks_past_hard_bounds() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[99],"minBarLength":20},
              {"data":[1],"minBarLength":20},
              {"data":[-99],"minBarLength":20},
              {"data":[-1],"minBarLength":20}
            ]},"options":{"indexAxis":"y","scales":{"y":{"stacked":true},
              "x":{"stacked":true,"min":-100,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let left = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Text { x, content, .. } if content == "-100" => Some(*x),
                _ => None,
            })
            .unwrap();
        let right = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Text { x, content, .. } if content == "100" => Some(*x),
                _ => None,
            })
            .unwrap();
        let rects: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, w, fill, .. }
                    if spec.series.iter().any(|series| series.fill_at(0) == *fill) =>
                {
                    Some((*x, *w))
                }
                _ => None,
            })
            .collect();

        assert_eq!(rects.len(), 4);
        for (x, width) in rects {
            assert!(x >= left, "bar left escaped plot: x={x}, left={left}");
            assert!(
                x + width <= right,
                "bar right escaped plot: x={x}, width={width}, right={right}"
            );
        }
    }

    #[test]
    fn min_bar_length_stacked_horizontal_segments_follow_visual_endpoints() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[1],"minBarLength":20},
              {"data":[1],"minBarLength":20},
              {"data":[-1],"minBarLength":20},
              {"data":[-1],"minBarLength":20}
            ]},"options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":-100,"max":100},
              "y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rect_for = |series_index: usize| {
            scene
                .items
                .iter()
                .find_map(|item| match item {
                    Prim::Rect { x, w, fill, .. }
                        if *fill == spec.series[series_index].fill_at(0) =>
                    {
                        Some((*x, *w))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (first_x, first_w) = rect_for(0);
        let (second_x, _) = rect_for(1);
        let (first_negative_x, _) = rect_for(2);
        let (second_negative_x, second_negative_w) = rect_for(3);

        assert!(
            (second_x - (first_x + first_w)).abs() < 1e-9,
            "the later segment should begin where the visually extended earlier segment ends"
        );
        assert!(
            (second_negative_x + second_negative_w - first_negative_x).abs() < 1e-9,
            "the later negative segment should begin where the extended earlier segment ends"
        );
    }

    #[test]
    fn min_bar_length_stacked_horizontal_zero_uses_prior_negative_visual_stack() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[-1],"minBarLength":20},
              {"data":[0],"minBarLength":20},
              {"data":[-1],"minBarLength":20}
            ]},"options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":-100,"max":100},
              "y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rect_for = |series_index: usize| {
            scene
                .items
                .iter()
                .find_map(|item| match item {
                    Prim::Rect { x, w, fill, .. }
                        if *fill == spec.series[series_index].fill_at(0) =>
                    {
                        Some((*x, *w))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (first_x, _) = rect_for(0);
        let (zero_x, zero_w) = rect_for(1);
        let (last_x, last_w) = rect_for(2);
        let zero_center = zero_x + zero_w / 2.0;

        assert!(
            (zero_center - first_x).abs() < 1e-9,
            "zero should be centered at the endpoint of the prior negative stack"
        );
        assert!(
            ((last_x + last_w) - (zero_center - 20.0)).abs() < 1e-9,
            "the later negative bar should include zero's negative visual extent"
        );
    }

    fn floating_boxes(json: &str) -> (Vec<BarBox>, super::super::common::Frame) {
        let spec = chartjs::parse(json, false).unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &measurer);
        (vertical_bar_boxes(&spec, &frame), frame)
    }

    fn assert_spans(bar: &BarBox, frame: &super::super::common::Frame, lo: f64, hi: f64) {
        let top = frame.ys.map(hi);
        let bottom = frame.ys.map(lo);
        assert!(
            (bar.y - top).abs() < 1e-9 && (bar.y + bar.h - bottom).abs() < 1e-9,
            "{bar:?} should span {lo}..{hi} ({top}..{bottom})"
        );
    }

    #[test]
    fn floating_bars_span_their_start_and_end_and_widen_the_axis() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[[1,5],[-2,8]]}]}}"#,
        );
        // Chart.js `updateRangeFromParsed` widens the range to both ends.
        assert_eq!((frame.ticks.min, frame.ticks.max), (-2.0, 8.0));
        assert_spans(&boxes[0], &frame, 1.0, 5.0);
        assert_spans(&boxes[1], &frame, -2.0, 8.0);
    }

    #[test]
    fn stacked_floating_bars_float_above_earlier_ends() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
                 {"data":[2,3,-1]},{"data":[[1,3],[-2,2],[-3,-1]]},{"data":[1,1,1]}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
        );
        let at = |series: usize, index: usize| {
            boxes
                .iter()
                .find(|bar| bar.series == series && bar.index == index)
                .unwrap()
        };
        // Same-sign ends: offset by the earlier positive sum (2).
        assert_spans(at(1, 0), &frame, 3.0, 5.0);
        // The stack sums the floating bar's end (3), so the next bar starts at 2 + 3.
        assert_spans(at(2, 0), &frame, 5.0, 6.0);
        // Ends on both sides of zero: Chart.js drops the stack offset.
        assert_spans(at(1, 1), &frame, -2.0, 2.0);
        // Negative ends stack on the earlier negative sum (-1).
        assert_spans(at(1, 2), &frame, -4.0, -2.0);
    }

    #[test]
    fn floating_min_bar_length_centres_only_a_zero_start() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
                 {"data":[[5,5],[0,-1]],"minBarLength":20}]},
               "options":{"scales":{"y":{"min":-100,"max":6}}}}"#,
        );
        // `[5, 5]`: grows from its start, not around it (`barSign` of a zero size on a
        // vertical scale reaching below zero points down in pixels).
        assert!((boxes[0].h - 20.0).abs() < 1e-9, "{:?}", boxes[0]);
        assert!(
            (boxes[0].y - frame.ys.map(5.0)).abs() < 1e-9,
            "{:?}",
            boxes[0]
        );
        // `[0, -1]`: centred on zero, the full length kept.
        let zero = frame.ys.map(0.0);
        assert!((boxes[1].h - 20.0).abs() < 1e-9, "{:?}", boxes[1]);
        assert!(
            (boxes[1].y + boxes[1].h / 2.0 - zero).abs() < 1e-9,
            "{:?}",
            boxes[1]
        );
    }

    #[test]
    fn stacked_floating_bars_sit_on_enlarged_earlier_bars() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[1],"minBarLength":30},{"data":[[1,2]]}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":-100,"max":100}}}}"#,
        );
        // Chart.js `applyStack` reads the first bar's enlarged visual value.
        let first_top = boxes[0].y;
        let visual = frame.ys.unmap(first_top);
        assert_spans(&boxes[1], &frame, visual + 1.0, visual + 2.0);
    }

    #[test]
    fn zero_ended_floating_bars_follow_the_ordered_stack() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[-2]},{"data":[3]},{"data":[[0,0]],"minBarLength":20}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":-10,"max":10}}}}"#,
        );
        // Chart.js `applyStack(0)` takes the -2 and then skips the opposite-sign 3.
        let bar = &boxes[2];
        assert!(
            (bar.y + bar.h / 2.0 - frame.ys.map(-2.0)).abs() < 1e-9,
            "{bar:?}"
        );
    }

    #[test]
    fn horizontal_floating_bars_span_their_ends() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[[2,7]]}]},
               "options":{"indexAxis":"y"}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = horizontal_bar_layout(&spec, &measurer);
        let bar = &layout.bars[0];
        let xs = &layout.value_scale;
        assert!((bar.x - xs.map(2.0)).abs() < 1e-9, "{bar:?}");
        assert!((bar.x + bar.w - xs.map(7.0)).abs() < 1e-9, "{bar:?}");
    }

    #[test]
    fn base_option_starts_bars_at_that_value() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
                 {"data":[5,1,-2],"base":2}]}}"#,
        );
        // Chart.js `_calculateBarValuePixels`: `startValue = base` for non-floating bars;
        // the axis range still comes from the values alone.
        assert_eq!((frame.ticks.min, frame.ticks.max), (-2.0, 5.0));
        assert_spans(&boxes[0], &frame, 2.0, 5.0);
        assert_spans(&boxes[1], &frame, 1.0, 2.0);
        assert_spans(&boxes[2], &frame, -2.0, 2.0);
    }

    #[test]
    fn base_option_keeps_floating_bars_on_their_own_start() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[[3,4]],"base":1}]}}"#,
        );
        assert_spans(&boxes[0], &frame, 3.0, 4.0);
    }

    #[test]
    fn stacked_bars_with_base_run_from_base_to_their_stacked_end() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[2]},{"data":[3],"base":1},{"data":[1]}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
        );
        assert_spans(&boxes[1], &frame, 1.0, 5.0);
        // The stack still sums raw values: the next bar starts at 2 + 3.
        assert_spans(&boxes[2], &frame, 5.0, 6.0);
    }

    #[test]
    fn base_min_bar_length_centres_only_a_value_equal_to_base() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
                 {"data":[2,2.01],"base":2,"minBarLength":20}]},
               "options":{"scales":{"y":{"min":0,"max":10}}}}"#,
        );
        let base = frame.ys.map(2.0);
        // `value === actualBase`: centred on the base pixel, growing up (`barSign`).
        assert!((boxes[0].h - 20.0).abs() < 1e-9, "{:?}", boxes[0]);
        assert!((boxes[0].y - (base - 10.0)).abs() < 1e-9, "{:?}", boxes[0]);
        // Any other value grows from the base.
        assert!((boxes[1].h - 20.0).abs() < 1e-9, "{:?}", boxes[1]);
        assert!(
            (boxes[1].y + boxes[1].h - base).abs() < 1e-9,
            "{:?}",
            boxes[1]
        );
    }

    #[test]
    fn horizontal_bars_start_at_the_base_option() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[5,-1],"base":2}]},
               "options":{"indexAxis":"y"}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = horizontal_bar_layout(&spec, &measurer);
        let xs = &layout.value_scale;
        let [a, b] = [&layout.bars[0], &layout.bars[1]];
        assert!((a.x - xs.map(2.0)).abs() < 1e-9, "{a:?}");
        assert!((a.x + a.w - xs.map(5.0)).abs() < 1e-9, "{a:?}");
        assert!((b.x - xs.map(-1.0)).abs() < 1e-9, "{b:?}");
        assert!((b.x + b.w - xs.map(2.0)).abs() < 1e-9, "{b:?}");
    }

    #[test]
    fn border_skipped_names_edges_relative_to_the_bar() {
        use crate::ir::BarBorderSkipped as Skip;
        let only = SkippedEdges::only;
        let edges = |skip, base, stack| skipped_edges(Some(skip), base, stack).0;
        // `start` is the base, `end` the head, whichever way the bar grows.
        assert_eq!(
            edges(Skip::Start, BarSide::Bottom, None),
            only(BarSide::Bottom)
        );
        assert_eq!(edges(Skip::Start, BarSide::Top, None), only(BarSide::Top));
        assert_eq!(edges(Skip::End, BarSide::Left, None), only(BarSide::Right));
        assert_eq!(
            skipped_edges(None, BarSide::Right, None).0,
            only(BarSide::Right)
        );
        // Edges along the value axis swap with a bar growing the other way (`parseEdge`);
        // edges across it stay.
        assert_eq!(edges(Skip::Bottom, BarSide::Top, None), only(BarSide::Top));
        assert_eq!(edges(Skip::Top, BarSide::Bottom, None), only(BarSide::Top));
        assert_eq!(edges(Skip::Left, BarSide::Top, None), only(BarSide::Left));
        assert_eq!(
            edges(Skip::Right, BarSide::Right, None),
            only(BarSide::Left)
        );
        assert_eq!(edges(Skip::Top, BarSide::Right, None), only(BarSide::Top));
        assert_eq!(
            edges(Skip::None, BarSide::Bottom, None),
            SkippedEdges::default()
        );
        assert_eq!(edges(Skip::All, BarSide::Bottom, None), SkippedEdges::ALL);
    }

    #[test]
    fn border_skipped_middle_skips_edges_inside_the_stack() {
        use crate::ir::BarBorderSkipped as Skip;
        let skip = |base, stack| skipped_edges(Some(Skip::Middle), base, stack);
        let only = SkippedEdges::only;
        // Unstacked: no edge is skipped and the radius is not forced on.
        assert_eq!(
            skip(BarSide::Bottom, None),
            (SkippedEdges::default(), false)
        );
        assert_eq!(
            skip(BarSide::Bottom, Some(StackPosition::Top)),
            (only(BarSide::Bottom), true)
        );
        // A negative bar (base on top) at the bottom of the stack keeps its head round.
        assert_eq!(
            skip(BarSide::Top, Some(StackPosition::Bottom)),
            (only(BarSide::Top), true)
        );
        assert_eq!(
            skip(BarSide::Bottom, Some(StackPosition::Inner)),
            (only(BarSide::Bottom).with(BarSide::Top), true)
        );
    }

    #[test]
    fn middle_stack_position_follows_chartjs_top_and_bottom() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
                 {"data":[3,-2],"borderSkipped":"middle"},
                 {"data":[2,-3],"borderSkipped":"middle"},
                 {"data":[4,-1]},
                 {"data":[1,2],"borderSkipped":"middle"}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let middle = MiddleStacks::of(&spec).unwrap();
        let middle_stack_position =
            |spec: &ChartSpec, series, category| middle.position(spec, series, category);
        // Category a: all positive, so `stack._bottom` is null and `(null || 0) === 0` makes
        // the first dataset the bottom.
        assert_eq!(
            middle_stack_position(&spec, 0, 0),
            Some(StackPosition::Bottom)
        );
        assert_eq!(
            middle_stack_position(&spec, 1, 0),
            Some(StackPosition::Inner)
        );
        assert_eq!(middle_stack_position(&spec, 3, 0), Some(StackPosition::Top));
        // Category b: the last negative dataset (2) is the bottom.
        assert_eq!(
            middle_stack_position(&spec, 0, 1),
            Some(StackPosition::Inner)
        );
        // Datasets without "middle" get none.
        assert_eq!(middle_stack_position(&spec, 2, 0), None);
    }

    #[test]
    fn middle_stack_position_uses_declared_dataset_indices() {
        // `order` sorts B before A, but Chart.js still compares `(stack._bottom || 0)` with
        // declared dataset indices: B (declared second) is not the missing bottom.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"label":"A","order":2,"data":[3],"borderSkipped":"middle"},
                 {"label":"B","order":1,"data":[2],"borderSkipped":"middle"}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        assert_eq!(spec.series[0].name, "B");
        let middle = MiddleStacks::of(&spec).unwrap();
        assert_eq!(middle.position(&spec, 0, 0), Some(StackPosition::Inner));
        assert_eq!(middle.position(&spec, 1, 0), Some(StackPosition::Top));
    }

    #[test]
    fn centred_stacked_bars_with_base_keep_their_growth_direction() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[0.01]},{"data":[2],"base":2,"minBarLength":20}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":0,"max":10}}}}"#,
        );
        // The bar would run 2 -> 2.01 (up); `minBarLength` centres it on 2 and it still
        // grows up, so its base is the bottom edge.
        let bar = &boxes[1];
        assert!((bar.h - 20.0).abs() < 1e-9, "{bar:?}");
        assert!((bar.y + 10.0 - frame.ys.map(2.0)).abs() < 1e-9, "{bar:?}");
        assert!(bar.base_at_bottom, "{bar:?}");
    }

    #[test]
    fn based_bars_pass_their_visual_sign_to_the_stack() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[2],"base":2.01,"minBarLength":20},{"data":[3]}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":0,"max":10}}}}"#,
        );
        // The first bar grows down from 2.01, so its visual value is negative and Chart.js
        // leaves it out of the positive sum: the second bar runs 0 -> 3.
        assert_spans(&boxes[1], &frame, 0.0, 3.0);
    }

    #[test]
    fn based_bars_measure_their_unclipped_span_for_the_minimum() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[0.01],"base":-20,"minBarLength":20}]},
               "options":{"scales":{"y":{"min":0,"max":10}}}}"#,
        );
        // The bar runs from -20 to 0.01, far longer than 20px, so only its clipped tip shows.
        let bar = &boxes[0];
        assert!((bar.y - frame.ys.map(0.01)).abs() < 1e-6, "{bar:?}");
        assert!(bar.h < 1.0, "{bar:?}");
    }

    #[test]
    fn clipped_minimum_bars_pass_their_full_length_to_the_stack() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[2],"base":1.99,"minBarLength":20},{"data":[3]}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":0,"max":2}}}}"#,
        );
        // The first bar grows 20px up from 1.99 past the plot top. Chart.js reads its visual
        // value from the unclipped head, so the second bar starts at that value, not at 2.
        let visual = frame.ys.unmap(frame.ys.map(1.99) - 20.0) - 1.99;
        let second = &boxes[1];
        assert!(
            (second.y + second.h - frame.ys.map(visual)).abs() < 1e-6,
            "{second:?} vs {visual}"
        );
        assert!(second.h > 100.0, "{second:?}");
    }

    #[test]
    fn zero_bars_start_at_the_ordered_visual_stack() {
        let (boxes, frame) = floating_boxes(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[2],"base":2.01,"minBarLength":20},{"data":[3]},
                 {"data":[0],"minBarLength":20}]},
               "options":{"scales":{"x":{"stacked":true},
                 "y":{"stacked":true,"min":-10,"max":10}}}}"#,
        );
        // The first bar's visual value is 20px below zero. Chart.js `applyStack(0)` adds it
        // first, then skips the positive 3, so the zero bar centres on that negative value.
        let first = &boxes[0];
        assert!((first.h - 20.0).abs() < 1e-9, "{first:?}");
        let zero = &boxes[2];
        let centre = zero.y + zero.h / 2.0;
        assert!(
            (centre - (frame.ys.map(0.0) + 20.0)).abs() < 1e-6,
            "{zero:?}"
        );
    }

    #[test]
    fn border_skipped_false_rounds_every_corner() {
        let (_, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[5],"borderRadius":6,"borderSkipped":false}]}}"#,
        );
        let path = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path {
                    d, fill: Some(_), ..
                } => Some(d.clone()),
                _ => None,
            })
            .expect("a rounded bar path");
        assert_eq!(path.matches(" C ").count(), 4, "{path}");
    }

    #[test]
    fn border_skipped_true_keeps_every_corner_square() {
        let (_, scene) = scene_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[5],"borderRadius":{"topLeft":6,"topRight":6},"borderSkipped":true}]}}"#,
        );
        assert!(
            !scene
                .items
                .iter()
                .any(|prim| matches!(prim, Prim::Path { d, .. } if d.contains(" C "))),
            "no corner may be rounded"
        );
    }

    #[test]
    fn skip_null_leaves_no_slot_for_missing_values() {
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
                 {"data":[5,null],"skipNull":true},
                 {"data":[4,3],"skipNull":true},
                 {"data":[2,5]}]}}"#,
        );
        let at = |series: usize, index: usize| {
            boxes
                .iter()
                .find(|bar| bar.series == series && bar.index == index)
                .unwrap()
        };
        // Category a: three slots of equal width.
        let width = at(0, 0).w;
        assert!((at(1, 0).w - width).abs() < 1e-9);
        // Category b: dataset 1 skips the missing dataset 0, so it takes the first of two
        // slots, wider than a third; dataset 2 (no skipNull) keeps its third of the band.
        assert!((at(1, 1).w - width * 1.5).abs() < 1e-9, "{:?}", at(1, 1));
        // Its slot is the left half of the bars' share of the band.
        let band = at(2, 1).x - at(2, 0).x;
        let centre = at(1, 1).x + at(1, 1).w / 2.0;
        let band_centre = at(1, 0).x + at(1, 0).w / 2.0 + band;
        assert!(
            (band_centre - centre - band * 0.2).abs() < 1e-6,
            "{:?}",
            at(1, 1)
        );
        assert!((at(2, 1).w - width).abs() < 1e-9);
    }

    #[test]
    fn ungrouped_bars_fill_the_category_and_free_their_slot() {
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[8],"grouped":false},
                 {"data":[5]},
                 {"data":[4]}]}}"#,
        );
        // The ungrouped bar is centred and as wide as one bar alone; the other two split
        // the band between them.
        let [wide, left, right] = [&boxes[0], &boxes[1], &boxes[2]];
        let centre = |bar: &BarBox| bar.x + bar.w / 2.0;
        assert!((left.w - wide.w / 2.0).abs() < 1e-9, "{wide:?} {left:?}");
        assert!((right.w - left.w).abs() < 1e-9);
        assert!((centre(wide) - (centre(left) + centre(right)) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn ungrouped_bars_paint_under_the_first_datasets() {
        let (spec, scene) = scene_for(
            r##"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[5],"backgroundColor":"#112233"},
                 {"data":[8],"grouped":false,"backgroundColor":"#445566"}]}}"##,
        );
        let position = |series: usize| {
            let fill = spec.series[series].point_fill_at(0);
            scene
                .items
                .iter()
                .position(|prim| matches!(prim, Prim::Rect { fill: f, .. } if *f == fill))
                .unwrap()
        };
        // Chart.js paints datasets last to first.
        assert!(position(1) < position(0));
    }

    #[test]
    fn skip_null_bars_paint_under_the_first_datasets() {
        let (spec, scene) = scene_for(
            r##"{"type":"bar","data":{"labels":["a"],"datasets":[
                 {"data":[5],"skipNull":true,"backgroundColor":"#112233"},
                 {"data":[8],"backgroundColor":"#445566"},
                 {"data":[null]},{"data":[null]}]}}"##,
        );
        let position = |series: usize| {
            let fill = spec.series[series].point_fill_at(0);
            scene
                .items
                .iter()
                .position(|prim| matches!(prim, Prim::Rect { fill: f, .. } if *f == fill))
                .unwrap()
        };
        // The skipNull bar takes half the category and overlaps the second bar's quarter
        // slot; Chart.js paints datasets last to first, so the first stays on top.
        assert!(position(1) < position(0));
    }

    #[test]
    fn each_value_scale_keeps_its_own_stacked_setting() {
        // Chart.js 4.6.2: `y` stacks a and b; `y1` sets `stacked: false`, so c and d both
        // stand on the baseline (both scales span 0..5).
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[3]},{"data":[2]},
              {"data":[5],"yAxisID":"y1"},{"data":[1],"yAxisID":"y1"}]},
              "options":{"scales":{"y":{"stacked":true},
              "y1":{"position":"right","stacked":false}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        let by_series = |series: usize| boxes.iter().find(|b| b.series == series).unwrap();
        let (a, b, c, d) = (by_series(0), by_series(1), by_series(2), by_series(3));
        let bottom = |bar: &BarBox| bar.y + bar.h;
        assert!((bottom(b) - a.y).abs() < 1e-9, "b stacks on a");
        assert!(
            (bottom(c) - bottom(a)).abs() < 1e-9,
            "c stands on the baseline"
        );
        assert!(
            (bottom(d) - bottom(a)).abs() < 1e-9,
            "d stands on the baseline"
        );
        assert!((d.h * 5.0 - c.h).abs() < 1e-6, "d is not lifted by c");
    }

    #[test]
    fn vertical_bar_boxes_clip_out_of_range_values_to_hard_bounds() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"data":[1,50,100]}]},
               "options":{"scales":{"y":{"min":13,"max":87}}}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &measurer);

        let boxes = vertical_bar_boxes(&spec, &frame);

        assert_eq!(boxes.len(), 3);
        for bar in boxes {
            assert!(
                bar.y >= frame.plot_top - 1e-9,
                "bar top escaped plot: {bar:?}"
            );
            assert!(
                bar.y + bar.h <= frame.plot_bottom + 1e-9,
                "bar bottom escaped plot: {bar:?}"
            );
        }
    }

    #[test]
    fn vertical_stacked_log_bars_fit_the_sum_domain() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[10]},{"data":[10]}]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"type":"logarithmic"}}}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &measurer);

        assert_eq!(
            frame.ticks.max, 20.0,
            "domain must include the 10 + 10 stack"
        );
        let boxes = vertical_bar_boxes(&spec, &frame);
        assert_eq!(boxes.len(), 2);
        for bar in boxes {
            assert!(
                bar.y >= frame.plot_top - 1e-9,
                "bar top escaped plot: {bar:?}"
            );
            assert!(
                bar.y + bar.h <= frame.plot_bottom + 1e-9,
                "bar bottom escaped plot: {bar:?}"
            );
        }
    }

    #[test]
    fn stacked_collapses_to_one_column_per_category() {
        // 積み上げ: 2 カテゴリ × 2 系列、各カテゴリの 2 矩形は同じ x・同じ幅(縦に積む)。
        let bs = boxes_for(
            r#"{"type":"bar","data":{"labels":["A","B"],
              "datasets":[{"data":[10,20]},{"data":[30,40]}]},
              "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
        );
        assert_eq!(bs.len(), 4);
        let cat0: Vec<&BarBox> = bs.iter().filter(|b| b.index == 0).collect();
        assert_eq!(cat0.len(), 2);
        assert_eq!(cat0[0].x, cat0[1].x);
        assert_eq!(cat0[0].w, cat0[1].w);
    }

    #[test]
    fn stacked_bar_stack_ids_create_parallel_columns_and_independent_totals() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[2]},
              {"data":[3],"stack":"bar"},
              {"data":[7],"stack":"fruit"}
            ]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);

        let boxes = vertical_bar_boxes(&spec, &frame);
        assert_eq!(boxes.len(), 3);
        // Chart.js 4.6.2: `_getStacks` compares the raw `meta.stack`, so the implicit bar and
        // the explicit "bar" take separate columns, while `getStackKey` (`stack || type`)
        // still adds the explicit bar onto the implicit one.
        assert_ne!(boxes[0].x, boxes[1].x, "raw stack ids place separately");
        assert_ne!(
            boxes[0].x, boxes[2].x,
            "a different stack gets a parallel column"
        );
        let baseline_y = frame.ys.map(0.0);
        assert!((boxes[0].y + boxes[0].h - baseline_y).abs() < 1e-9);
        assert!((boxes[1].y + boxes[1].h - boxes[0].y).abs() < 1e-9);
        assert!((boxes[2].y + boxes[2].h - baseline_y).abs() < 1e-9);
    }

    #[test]
    fn index_axis_stacking_uses_parallel_slots_without_value_stacking() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[2]},{"data":[2],"stack":"fruit"}
            ]},"options":{"scales":{"x":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);

        let boxes = vertical_bar_boxes(&spec, &frame);
        assert_eq!(boxes.len(), 2);
        assert_ne!(boxes[0].x, boxes[1].x);
        assert_eq!(boxes[0].y, boxes[1].y);
        assert_eq!(boxes[0].h, boxes[1].h);
    }

    #[test]
    fn vertical_dodge_skips_nan_value() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10, null, 30]}]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = super::super::common::compute(&spec, &m);
        let boxes = vertical_bar_boxes(&spec, &frame);
        assert!(
            !boxes.iter().any(|b| b.index == 1),
            "NaN category should have no BarBox: {:?}",
            boxes
        );
        assert!(boxes.iter().any(|b| b.index == 0));
        assert!(boxes.iter().any(|b| b.index == 2));
    }

    #[test]
    fn vertical_log_dodge_skips_non_positive_values() {
        let boxes = boxes_for(
            r#"{"type":"bar","data":{"labels":["a","b","c"],
               "datasets":[{"data":[-5,0,10]}]},
               "options":{"scales":{"y":{"type":"logarithmic"}}}}"#,
        );
        assert_eq!(boxes.len(), 1, "対数軸の非正値は BarBox を生成しない");
        assert_eq!(boxes[0].index, 2);
    }

    #[test]
    fn vertical_stacked_data_label_midpoint_uses_pixel_space_under_log_scale() {
        // 積み上げ縦棒 + 対数 y 軸、2 系列 [10, 90](単一カテゴリ)。
        // 系列2のセグメントは値空間で [10, 100]。対数写像では、値空間の中点 55 を
        // map した位置と、描画済みセグメントのピクセル中点は一致しない。
        let json = r##"{"type":"bar","data":{"labels":["A"],
            "datasets":[{"data":[10],"backgroundColor":"#1f77b4"},
                {"data":[90],"backgroundColor":"#ff7f0e"}]},
            "options":{"scales":{"x":{"stacked":true},
                "y":{"stacked":true,"type":"logarithmic","min":1,"max":100,"beginAtZero":false}},
                "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"##;
        let mut spec = chartjs::parse(json, false).unwrap();
        spec.height = 800.0;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = super::build_vertical(&spec, &m);

        assert!(
            scene.items.iter().any(|item| matches!(item,
                Prim::Text { content, .. } if content == "100"
            )),
            "the explicitly bounded log y axis should render its 100 tick"
        );

        // 第2系列の Rect が値空間 [10, 100] のセグメント。
        let second_fill = spec.series[1].fill_at(0);
        let (bar_x, bar_y, bar_w, bar_h) = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Rect { x, y, w, h, fill } if *fill == second_fill => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .expect("missing second stacked bar segment");
        let pixel_mid = bar_y + bar_h / 2.0;

        // 誤った値空間 midpoint (55) を対数写像した位置を、Rect の両端から独立に再現。
        // y 座標は値が大きいほど小さくなる。
        let t = (55.0_f64.log10() - 10.0_f64.log10()) / (100.0_f64.log10() - 10.0_f64.log10());
        let buggy_y = bar_y + bar_h * (1.0 - t);

        // Data labels are drawn with a middle baseline at the segment's pixel center.
        let (label_x, label_mid) = super::super::datalabels::label_at(&scene.items, "90")
            .unwrap_or_else(|| panic!("missing data label for value 90"));
        assert!((label_x - (bar_x + bar_w / 2.0)).abs() < 0.5);

        assert!(
            (buggy_y - pixel_mid).abs() > 50.0,
            "test scenario should separate value-space and pixel-space midpoints: \
             buggy_y={buggy_y} pixel_mid={pixel_mid}"
        );
        assert!(
            (label_mid - pixel_mid).abs() < 0.5,
            "label center y={label_mid} should match pixel-space segment midpoint={pixel_mid}"
        );
        assert!(
            (label_mid - buggy_y).abs() > 50.0,
            "label center y={label_mid} should differ from the value-space midpoint={buggy_y}"
        );
    }

    #[test]
    fn horizontal_dodge_skips_nan_value() {
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10, null, 30]}]},
               "options":{"indexAxis":"y"}}"#,
            false,
        )
        .unwrap();
        let scene = super::build(&spec, &m);
        let rects: Vec<_> = scene
            .items
            .iter()
            .filter(|p| matches!(p, crate::scene::Prim::Rect { .. }))
            .collect();
        let spec_no_null = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10, 20, 30]}]},
               "options":{"indexAxis":"y"}}"#,
            false,
        )
        .unwrap();
        let scene_full = super::build(&spec_no_null, &m);
        let rects_full: Vec<_> = scene_full
            .items
            .iter()
            .filter(|p| matches!(p, crate::scene::Prim::Rect { .. }))
            .collect();
        assert_eq!(
            rects_full.len() - rects.len(),
            1,
            "NaN カテゴリで rect が 1 個減るはず"
        );
    }

    #[test]
    fn horizontal_log_dodge_skips_non_positive_values() {
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],
               "datasets":[{"data":[-5,0,10]}]},
               "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic"}}}}"#,
            false,
        )
        .unwrap();
        let scene = super::build(&spec, &m);
        let rects: Vec<_> = scene
            .items
            .iter()
            .filter(|p| matches!(p, crate::scene::Prim::Rect { .. }))
            .collect();
        assert_eq!(rects.len(), 1, "対数軸の非正値は横棒を生成しない");
    }
}

#[cfg(test)]
mod horizontal_axis_style_tests {
    //! 横棒(indexAxis:"y") のグリッド/ボーダー/軸タイトル反映テスト。
    //! ChartJS フロントエンドを経由して spec を組む(scales.x/y と options.plugins.title を直に指定できる)。

    use super::{
        HorizontalTickLabels, MIN_HORIZONTAL_PLOT_WIDTH, build, finite_text_width,
        horizontal_legend_band_width, horizontal_plot_bounds,
    };
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;
    use crate::ir::{ChartSpec, Color, ScaleKind, TimeOptions, XPositions};
    use crate::layout::common::value_domain;
    use crate::num::fmt_num;
    use crate::scale::{NiceTicks, nice_ticks};
    use crate::scene::{Anchor, Prim, Scene};
    use crate::text::TextMeasurer;

    fn parse(json: &str) -> ChartSpec {
        chartjs::parse(json, false).expect("parse")
    }

    fn scene_for(json: &str) -> Scene {
        let spec = parse(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        build(&spec, &m)
    }

    #[test]
    fn horizontal_stacked_bar_stack_ids_create_parallel_lanes() {
        let scene = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"data":[2]},
              {"data":[3],"stack":"bar"},
              {"data":[7],"stack":"fruit"}
            ]},"options":{"indexAxis":"y","scales":{"y":{"stacked":true},"x":{"stacked":true}}}}"#,
        );
        let mut rects: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, y, .. } => Some((*x, *y)),
                _ => None,
            })
            .collect();
        // Chart.js paints datasets last to first; restore dataset order.
        rects.reverse();

        // Chart.js 4.6.2 places by the raw stack id, so the omitted id and "bar" take
        // separate lanes, while the sums key by `stack || type`: the "bar" bar continues
        // from the implicit one.
        assert_eq!(rects.len(), 3);
        assert!(
            rects[0].1 < rects[1].1 && rects[1].1 < rects[2].1,
            "three lanes"
        );
        assert!(
            rects[1].0 > rects[0].0,
            "the explicit bar stack continues the implicit bar's total"
        );
        assert_eq!(
            rects[0].0, rects[2].0,
            "each stack starts its own accumulation"
        );
    }

    fn horizontal_plot_right(spec: &ChartSpec, m: &TextMeasurer<'_>) -> f64 {
        let (dmin, dmax) = value_domain(spec, &spec.x_axis);
        let ticks = crate::layout::common::configured_axis_ticks(dmin, dmax, &spec.x_axis);
        let max_cat_w = spec
            .categories
            .iter()
            .map(|category| finite_text_width(m, category, spec.theme.font_size))
            .fold(0.0, f64::max);
        let cat_w = max_cat_w + 10.0;
        let y_title_w = spec
            .y_axis
            .title
            .as_ref()
            .map(|title| crate::layout::common::y_axis_title_band(spec, title))
            .unwrap_or(0.0);
        let has_legend = spec.series.iter().any(|series| !series.name.is_empty());
        let series_names: Vec<String> = spec
            .series
            .iter()
            .map(|series| series.name.clone())
            .collect();
        let legend_left = if has_legend && spec.legend == crate::ir::LegendPos::Left {
            horizontal_legend_band_width(
                spec,
                m,
                &series_names,
                spec.theme.font_size,
                &spec.legend_options,
            )
        } else {
            0.0
        };
        let legend_right = if has_legend && spec.legend == crate::ir::LegendPos::Right {
            horizontal_legend_band_width(
                spec,
                m,
                &series_names,
                spec.theme.font_size,
                &spec.legend_options,
            )
        } else {
            0.0
        };
        let pad = crate::layout::common::outer_pad(spec);
        let base_left = pad + cat_w + y_title_w + legend_left;
        let base_right = spec.width - pad - legend_right;
        horizontal_plot_bounds(
            base_left,
            base_right,
            spec.width,
            &ticks,
            m,
            spec.theme.font_size,
            HorizontalTickLabels {
                axis: &spec.x_axis,
                temporal_ticks: None,
                outside: crate::ir::LayoutPadding::default(),
            },
        )
        .1
    }

    /// 実機バグ回帰テスト: `horizontal_plot_bounds` は端ラベル幅を測って
    /// プロット境界の余白を決めるが、以前は対数軸でも常に `fmt_num`(小数2桁丸め)
    /// を使っていた。1e-15 のような極端な桁の tick は `fmt_num` だと "0" に潰れて
    /// ほぼ幅ゼロと見積もられ、実際に `fmt_num_log` で描画されるラベル
    /// ("1e-15" 相当)がプロット外へはみ出す(自動レビュー指摘)。
    /// log 軸 spec を渡すと `fmt_num_log` の(より長い)ラベル幅を反映し、
    /// 同じ tick・同じ base_right でも右端の余白がより広く確保される
    /// (=plot_right がより小さくなる)ことを固定する。
    #[test]
    fn horizontal_plot_bounds_reserves_more_space_for_extreme_log_labels() {
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let ticks = NiceTicks {
            min: 1e-15,
            max: 1.0,
            step: 0.0,
            ticks: vec![1e-15],
            overflow: Default::default(),
        };
        let linear = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[1]}]},"options":{"indexAxis":"y"}}"#,
        );
        let logarithmic = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[1]}]},"options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic"}}}}"#,
        );
        let (_, plot_right_linear) = horizontal_plot_bounds(
            50.0,
            700.0,
            800.0,
            &ticks,
            &m,
            12.0,
            HorizontalTickLabels {
                axis: &linear.x_axis,
                temporal_ticks: None,
                outside: crate::ir::LayoutPadding::default(),
            },
        );
        let (_, plot_right_log) = horizontal_plot_bounds(
            50.0,
            700.0,
            800.0,
            &ticks,
            &m,
            12.0,
            HorizontalTickLabels {
                axis: &logarithmic.x_axis,
                temporal_ticks: None,
                outside: crate::ir::LayoutPadding::default(),
            },
        );
        // A one-character label ("1") as the baseline: neither axis may collapse the
        // 1e-15 label to "0" (Chart.js numeric labels a lone tick with all its decimals).
        let short_ticks = NiceTicks {
            ticks: vec![1.0],
            ..ticks.clone()
        };
        let (_, plot_right_short) = horizontal_plot_bounds(
            50.0,
            700.0,
            800.0,
            &short_ticks,
            &m,
            12.0,
            HorizontalTickLabels {
                axis: &linear.x_axis,
                temporal_ticks: None,
                outside: crate::ir::LayoutPadding::default(),
            },
        );
        assert!(
            plot_right_log < plot_right_short && plot_right_linear < plot_right_short,
            "極端な桁のラベル分だけ右余白が広く (plot_right が小さく)なるはず: \
             log={plot_right_log} linear={plot_right_linear} short={plot_right_short}"
        );
    }

    /// 値軸(=X)のグリッド線を検出: y1!=y2 かつ x1==x2(垂直線)で grid_color。
    fn count_vertical_gridlines(scene: &Scene, spec: &ChartSpec) -> usize {
        scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, stroke, .. }
                        if (x1 - x2).abs() < 0.01
                            // Longer than a tick mark below the axis.
                            && (y1 - y2).abs() > spec.x_axis.grid.tick_length + 1.0
                            && stroke.r == spec.theme.grid_color.r
                            && stroke.g == spec.theme.grid_color.g
                            && stroke.b == spec.theme.grid_color.b
                )
            })
            .count()
            // The left border shares the grid color (Chart.js `border.color` default).
            - usize::from(spec.y_axis.border.display)
    }

    #[test]
    fn horizontal_x_grid_display_false_drops_vertical_gridlines() {
        // grid.display=false → 縦グリッド 0 本。カテゴリラベル(左)は残る。
        let scene = scene_for(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"data":[10,20,30]}]},
                "options":{"indexAxis":"y","scales":{"x":{"grid":{"display":false}}}}}"#,
        );
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"data":[10,20,30]}]},
                "options":{"indexAxis":"y","scales":{"x":{"grid":{"display":false}}}}}"#,
        );
        assert_eq!(
            count_vertical_gridlines(&scene, &spec),
            0,
            "x_axis.grid.display=false → 縦グリッド 0 本"
        );
        // カテゴリラベル(A/B/C, anchor=End)は残る。
        let labels = scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Text { content, anchor: Anchor::End, .. }
                        if content == "A" || content == "B" || content == "C"
                )
            })
            .count();
        assert_eq!(labels, 3, "カテゴリラベルは grid を消しても残る");
    }

    #[test]
    fn horizontal_y_border_display_false_drops_left_baseline() {
        // 既定では左のカテゴリ軸線を描く。border.display=false で消える。
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y","scales":{"y":{"border":{"display":false}}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let ink = spec.theme.text_color;
        // 左辺垂直ベースライン: x1==x2, ink 色, y は plot_top..plot_bottom を張る。
        // grid の垂直線は色が grid_color なので識別可能。
        let baseline = scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, stroke, .. }
                        if (x1 - x2).abs() < 0.01
                            && (y1 - y2).abs() > 1.0
                            && stroke.r == ink.r && stroke.g == ink.g && stroke.b == ink.b
                )
            })
            .count();
        assert_eq!(
            baseline, 0,
            "y_axis.border.display=false → 左辺ベースライン無し"
        );
    }

    #[test]
    fn horizontal_x_border_style_reaches_bottom_baseline() {
        let spec = parse(
            r##"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y","theme":{"textColor":"#123456"},"scales":{"x":{"border":{
                    "width":3,"dash":[5,2]
                }}}}}"##,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = super::horizontal_bar_layout(&spec, &m);
        let (plot_left, plot_right, plot_bottom) =
            (layout.plot_left, layout.plot_right, layout.plot_bottom);
        let scene = build(&spec, &m);
        // The border comes after the grid line that the offset category grid puts there.
        let baseline = scene.items.iter().rev().find_map(|p| match p {
            Prim::Line {
                x1,
                x2,
                y1,
                y2,
                stroke,
                stroke_width,
                dash,
            } if (*x1 - plot_left).abs() < 0.01
                && (*x2 - plot_right).abs() < 0.01
                && (*y1 - plot_bottom).abs() < 0.01
                && (*y2 - plot_bottom).abs() < 0.01 =>
            {
                Some((*stroke, *stroke_width, dash.as_slice()))
            }
            _ => None,
        });
        let (stroke, width, dash) =
            baseline.expect("x_axis.border should span the bottom plot baseline");
        // Chart.js `border.color` defaults to the grid color.
        assert_eq!(stroke, spec.theme.grid_color);
        assert!((width - 3.0).abs() < 1e-9);
        assert_eq!(dash, &[5.0, 2.0]);
    }

    #[test]
    fn horizontal_x_border_display_controls_bottom_baseline() {
        fn count_bottom_baseline(
            scene: &Scene,
            plot_left: f64,
            plot_right: f64,
            plot_bottom: f64,
        ) -> usize {
            scene
                .items
                .iter()
                .filter(|p| {
                    matches!(p,
                        Prim::Line { x1, x2, y1, y2, .. }
                            if (*x1 - plot_left).abs() < 0.01
                                && (*x2 - plot_right).abs() < 0.01
                                && (*y1 - plot_bottom).abs() < 0.01
                                && (*y2 - plot_bottom).abs() < 0.01
                    )
                })
                .count()
        }

        let visible_spec = parse(
            r##"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y","scales":{"x":{"border":{
                    "display":true
                }}}}}"##,
        );
        let hidden_spec = parse(
            r##"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y","scales":{"x":{"border":{
                    "display":false
                }}}}}"##,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = super::horizontal_bar_layout(&visible_spec, &m);
        let (plot_left, plot_right, plot_bottom) =
            (layout.plot_left, layout.plot_right, layout.plot_bottom);
        let visible = build(&visible_spec, &m);
        let hidden = build(&hidden_spec, &m);

        // The offset category grid's last line also lies on the bottom edge.
        assert_eq!(
            count_bottom_baseline(&visible, plot_left, plot_right, plot_bottom),
            2
        );
        assert_eq!(
            count_bottom_baseline(&hidden, plot_left, plot_right, plot_bottom),
            1
        );
    }

    #[test]
    fn horizontal_linear_baseline_stays_at_plot_left_when_zero_is_outside_domain() {
        let spec = parse(
            r##"{"type":"bar","data":{"labels":["A"],
                "datasets":[{"data":[50],"backgroundColor":"#ff7f0e"}]},
                "options":{"indexAxis":"y","scales":{"x":{
                    "min":13,"max":87,"beginAtZero":false
                }}}}"##,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let bar_fill = spec.series[0].fill_at(0);
        let bar_left = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Rect { x, fill, .. } if *fill == bar_fill => Some(*x),
                _ => None,
            })
            .expect("missing horizontal bar");
        let plot_left = scene
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (*x1 - *x2).abs() < 1e-9
                    && (*y2 - *y1).abs() > 10.0
                    && *stroke == spec.y_axis.border.color.unwrap() =>
                {
                    Some(*x1)
                }
                _ => None,
            })
            .expect("missing left category-axis border");
        let axis_labels: Vec<&str> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Text { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect();

        assert!(
            axis_labels.contains(&"13"),
            "hard x-axis minimum should render"
        );
        assert!(
            axis_labels.contains(&"87"),
            "hard x-axis maximum should render"
        );
        assert!(
            (bar_left - plot_left).abs() < 0.5,
            "positive horizontal bar should start at the plot's left border: \
             bar_left={bar_left} plot_left={plot_left}"
        );
    }

    #[test]
    fn horizontal_x_grid_draw_ticks_true_adds_bottom_tick_marks() {
        let spec = parse(
            r##"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y","scales":{"x":{"grid":{"drawTicks":true,"tickColor":"#123456","tickWidth":2.75,"tickLength":9}}}}}"##,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        // tick 短線: x1==x2, y2-y1==9.0。色と線幅は grid から独立して反映される。
        let ticks = scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, stroke, stroke_width, .. }
                        if (x1 - x2).abs() < 0.01
                            && ((*y2 - *y1) - 9.0).abs() < 1e-9
                            && stroke.r == 0x12 && stroke.g == 0x34 && stroke.b == 0x56
                            && (*stroke_width - 2.75).abs() < 1e-9
                )
            })
            .count();
        assert!(
            ticks > 0,
            "x_axis.grid.draw_ticks=true → 値軸 tick 短線が出る: 実際 {ticks}"
        );
    }

    #[test]
    fn horizontal_temporal_y_axis_uses_independent_tick_style() {
        let mut spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y"}}"#,
        );
        spec.y_positions = XPositions::Temporal {
            unix_millis: vec![0, 86_400_000],
        };
        spec.y_axis.scale_kind = ScaleKind::Time;
        spec.y_axis.time = Some(TimeOptions::default());
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_color = Some(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 1.0,
        });
        spec.y_axis.grid.tick_width = Some(2.5);
        spec.y_axis.grid.tick_length = 7.0;

        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let has_tick_style = scene.items.iter().any(|item| {
            matches!(item,
                Prim::Line { x1, x2, y1, y2, stroke, stroke_width, .. }
                    if (y1 - y2).abs() < 0.01
                        && ((*x2 - *x1) - 7.0).abs() < 1e-9
                        && stroke.r == 255
                        && (*stroke_width - 2.5).abs() < 1e-9
            )
        });
        assert!(has_tick_style);
    }

    #[test]
    fn horizontal_tick_lengths_are_reserved_in_fixed_canvas_margins() {
        let mut spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y"}}"#,
        );
        spec.y_positions = XPositions::Temporal {
            unix_millis: vec![0, 86_400_000],
        };
        spec.y_axis.scale_kind = ScaleKind::Time;
        spec.y_axis.time = Some(TimeOptions::default());
        spec.y_axis.grid.draw_ticks = false;
        spec.x_axis.grid.draw_ticks = false;
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let before = super::horizontal_bar_layout(&spec, &measurer);
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_length = 11.0;
        spec.x_axis.grid.draw_ticks = true;
        spec.x_axis.grid.tick_length = 16.0;
        let after = super::horizontal_bar_layout(&spec, &measurer);

        assert!((after.plot_left - before.plot_left - 11.0).abs() < 1e-9);
        assert!((before.plot_bottom - after.plot_bottom - 16.0).abs() < 1e-9);
        assert_eq!(
            after.plot_right - after.plot_left,
            before.plot_right - before.plot_left - 11.0
        );
        assert_eq!(
            after.plot_bottom - after.plot_top,
            before.plot_bottom - before.plot_top - 16.0
        );
    }

    #[test]
    fn horizontal_y_axis_title_renders_rotated() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y","scales":{"y":{"title":{"display":true,"text":"地域"}}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rotated = scene.items.iter().any(|p| {
            matches!(p,
                Prim::StyledText(text)
                    if text.content == "地域"
                        && text.rotate_deg.is_some_and(|deg| (deg.abs() - 90.0).abs() < 0.1)
            )
        });
        assert!(rotated, "y_axis.title は -90deg 回転で描画");
    }

    #[test]
    fn horizontal_x_axis_title_renders_horizontal() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[10,20]}]},
                "options":{"indexAxis":"y","scales":{"x":{"title":{"display":true,"text":"売上"}}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let has_x_title = scene.items.iter().any(|p| {
            matches!(p,
                Prim::StyledText(text) if text.content == "売上" && text.rotate_deg.is_none()
            )
        });
        assert!(has_x_title, "x_axis.title は水平テキストで描画");
    }

    #[test]
    fn horizontal_rightmost_tick_label_fits_inside_canvas() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"data":[5,500,95000]}]},
                 "options":{"indexAxis":"y"}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (x, size) = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Text {
                    x,
                    size,
                    anchor: Anchor::Middle,
                    content,
                    ..
                } if content == "100,000" => Some((*x, *size)),
                _ => None,
            })
            .expect("最大 x 軸目盛 100000 が描画される");
        let half_width = m.width("100,000", size as f32) as f64 / 2.0;
        assert!(
            x + half_width <= scene.width + 1e-9,
            "右端目盛ラベルが canvas 外へ出ている: x={x}, half_width={half_width}, width={}",
            scene.width
        );
    }

    #[test]
    fn horizontal_right_edge_padding_uses_terminal_tick_width() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[-1000,-500]}]},
                 "options":{"indexAxis":"y"}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, plot_right) = scene
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (*x2 - *x1) > 1.0
                    && (*y1 - *y2).abs() < 1e-9
                    && *stroke == spec.x_axis.border.color.unwrap() =>
                {
                    Some((*x1, *x2))
                }
                _ => None,
            })
            .expect("x 軸の下辺が描画される");
        let ticks = {
            let (dmin, dmax) = value_domain(&spec, &spec.x_axis);
            nice_ticks(dmin, dmax, 10)
        };
        let first_width = m.width(&fmt_num(ticks.ticks[0]), spec.theme.font_size as f32);
        let last_width = m.width(
            &fmt_num(*ticks.ticks.last().expect("目盛がある")),
            spec.theme.font_size as f32,
        );
        assert!(
            first_width > last_width,
            "左端の負値目盛が右端の 0 より幅広い入力であること"
        );
        // Chart.js keeps no outer margin; the tick padding adds to the label's half width.
        let padding = spec.x_axis.ticks.label_padding.unwrap_or(0.0);
        let expected = spec.width - padding - last_width as f64 / 2.0;
        assert!(
            (plot_right - expected).abs() < 1e-9,
            "右端の余白は終端目盛幅だけで決める: actual={plot_right}, expected={expected}"
        );
    }

    #[test]
    fn horizontal_extreme_tick_labels_keep_nonzero_plot_width() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1e308,5e307]}]},
                 "options":{"indexAxis":"y"}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (plot_left, plot_right) = scene
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (*y1 - *y2).abs() < 1e-9
                    && *x1 != *x2
                    && *stroke == spec.x_axis.border.color.unwrap() =>
                {
                    Some((*x1, *x2))
                }
                _ => None,
            })
            .expect("x 軸の下辺が描画される");
        assert!(
            plot_right > plot_left,
            "極端に幅広い目盛ラベルでもプロット領域を潰さない: left={plot_left}, right={plot_right}"
        );
    }

    #[test]
    fn horizontal_plot_right_includes_right_legend_width() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"label":"売上","data":[10,20]}]},
                 "options":{"indexAxis":"y","plugins":{"legend":{"position":"right"}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, plot_right) = scene
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (*x2 - *x1) > 1.0
                    && (*y1 - *y2).abs() < 1e-9
                    && *stroke == spec.x_axis.border.color.unwrap() =>
                {
                    Some((*x1, *x2))
                }
                _ => None,
            })
            .expect("x 軸の下辺が描画される");
        let expected = horizontal_plot_right(&spec, &m);
        assert!(
            (plot_right - expected).abs() < 1e-9,
            "テスト用 plot_right は右凡例帯を本体と同じく考慮する: actual={plot_right}, expected={expected}"
        );
    }

    #[test]
    fn horizontal_narrow_canvas_preserves_minimum_plot_width() {
        let spec = parse(
            r#"{"type":"bar","width":30,"data":{"labels":["長いカテゴリラベル"],"datasets":[{"label":"右凡例","data":[10]}]},
                 "options":{"indexAxis":"y","plugins":{"legend":{"position":"right"}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (plot_left, plot_right) = scene
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (*y1 - *y2).abs() < 1e-9
                    && *x1 != *x2
                    && *stroke == spec.x_axis.border.color.unwrap() =>
                {
                    Some((*x1, *x2))
                }
                _ => None,
            })
            .expect("x 軸の下辺が描画される");
        assert!(plot_left.is_finite() && plot_right.is_finite());
        assert!(
            plot_right - plot_left >= MIN_HORIZONTAL_PLOT_WIDTH - 1e-9,
            "狭い canvas でも最小プロット幅を確保する: left={plot_left}, right={plot_right}"
        );
        assert!(
            plot_left >= 0.0 && plot_right <= scene.width + 1e-9,
            "最小プロット幅を canvas 内に収める: left={plot_left}, right={plot_right}, width={}",
            scene.width
        );
    }

    #[test]
    fn horizontal_extreme_y_axis_title_preserves_minimum_plot_width() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[10]}]},
                 "options":{"indexAxis":"y","scales":{"y":{"title":{"display":true,"text":"カテゴリ","font":{"size":1e308}}}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (plot_left, plot_right) = scene
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (*y1 - *y2).abs() < 1e-9
                    && *x1 != *x2
                    && *stroke == spec.x_axis.border.color.unwrap() =>
                {
                    Some((*x1, *x2))
                }
                _ => None,
            })
            .expect("x 軸の下辺が描画される");
        assert!(plot_left.is_finite() && plot_right.is_finite());
        assert!(
            plot_right - plot_left >= MIN_HORIZONTAL_PLOT_WIDTH - 1e-9,
            "巨大な y 軸タイトルでも最小プロット幅を確保する: left={plot_left}, right={plot_right}"
        );
        assert!(plot_left >= 0.0 && plot_right <= scene.width + 1e-9);
    }

    #[test]
    fn horizontal_font_size_above_f32_range_keeps_layout_finite() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":[""],"datasets":[{"data":[10]}]},
                 "options":{"indexAxis":"y","theme":{"fontSize":1e40}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (plot_left, plot_right) = scene
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (*y1 - *y2).abs() < 1e-9
                    && *x1 != *x2
                    && *stroke == spec.x_axis.border.color.unwrap() =>
                {
                    Some((*x1, *x2))
                }
                _ => None,
            })
            .expect("x 軸の下辺が描画される");
        assert!(plot_left.is_finite() && plot_right.is_finite());
        assert!(
            plot_right - plot_left >= MIN_HORIZONTAL_PLOT_WIDTH - 1e-9,
            "巨大 fontSize でもプロット境界を有限かつ非縮退にする: left={plot_left}, right={plot_right}"
        );
    }

    #[test]
    fn nonfinite_text_measurements_fall_back_to_zero() {
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let long_text = "A".repeat(1024);
        assert!(
            !m.width(&long_text, f32::MAX).is_finite(),
            "極端な有限フォントサイズでも計測結果が非有限になり得ること"
        );
        assert!(
            m.width("A", f32::NAN).is_nan(),
            "NaN のフォントサイズは計測結果を NaN にすること"
        );
        assert_eq!(finite_text_width(&m, &long_text, f64::INFINITY), 0.0);
        assert_eq!(finite_text_width(&m, "A", f64::NAN), 0.0);
    }
}

#[cfg(test)]
mod horizontal_log_scale_tests {
    //! 横棒(indexAxis:"y")の対数 X 軸: major/minor grid, log-aware ラベル, tick 刻み,
    //! baseline(bar が軸下端から生える)を検証する。Task 9(common.rs::compute()/draw_frame(),
    //! 縦軸)と対になる、build_horizontal 専用の対数分岐テスト。

    use super::build;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;
    use crate::ir::{ChartSpec, ScaleKind};
    use crate::scene::{Anchor, Prim, Scene};
    use crate::text::TextMeasurer;

    fn parse(json: &str) -> ChartSpec {
        chartjs::parse(json, false).expect("parse")
    }

    fn scene_for(json: &str) -> Scene {
        let spec = parse(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        build(&spec, &m)
    }

    /// 3カテゴリ、値は各 decade の中央(mantissa=5)を跨ぐ: 5(1..10圏)/500(100..1000圏)/50000(10000..100000圏)。
    const LOG_JSON: &str = r#"{"type":"bar","data":{"labels":["A","B","C"],
        "datasets":[{"data":[5, 500, 50000]}]},
        "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic"}}}}"#;

    /// 値軸(=X)のグリッド線を検出: y1!=y2 かつ x1==x2(垂直線)で grid_color。
    /// (horizontal_axis_style_tests::count_vertical_gridlines と同じ判定。テストモジュールを跨いで
    /// private fn を共有できないため複製する。)
    fn count_vertical_gridlines(scene: &Scene, spec: &ChartSpec) -> usize {
        scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, stroke, .. }
                        if (x1 - x2).abs() < 0.01
                            // Longer than a tick mark below the axis.
                            && (y1 - y2).abs() > spec.x_axis.grid.tick_length + 1.0
                            && stroke.r == spec.theme.grid_color.r
                            && stroke.g == spec.theme.grid_color.g
                            && stroke.b == spec.theme.grid_color.b
                )
            })
            .count()
            // The left border shares the grid color (Chart.js `border.color` default).
            - usize::from(spec.y_axis.border.display)
    }

    #[test]
    fn scale_kind_is_logarithmic_and_scoped_to_x_axis_only() {
        let spec = parse(LOG_JSON);
        assert!(matches!(spec.x_axis.scale_kind, ScaleKind::Logarithmic));
        // カテゴリ軸(=Y)は値軸ではないので Linear のまま(scale_kind に意味を持たないが、
        // 誤って y_axis 側を対数化していないことを確認する)。
        assert!(matches!(spec.y_axis.scale_kind, ScaleKind::Linear));
    }

    #[test]
    fn horizontal_linear_axis_renders_hard_min_max_ticks() {
        let scene = scene_for(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[20,80]}]},
               "options":{"indexAxis":"y","scales":{"x":{"min":13,"max":87}}}}"#,
        );
        let labels: Vec<&str> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Text { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect();

        assert!(
            labels.contains(&"13"),
            "hard x-axis min should be labeled: {labels:?}"
        );
        assert!(
            labels.contains(&"87"),
            "hard x-axis max should be labeled: {labels:?}"
        );
        assert!(!labels.contains(&"10") && !labels.contains(&"90"));
    }

    #[test]
    fn horizontal_bars_stay_within_hard_bounds_and_center_labels_on_spanning_bars() {
        let scene = scene_for(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"data":[1,50,100]}]},
               "options":{"indexAxis":"y","scales":{"x":{"min":13,"max":87}},
               "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#,
        );
        let tick_x = |label: &str| {
            scene
                .items
                .iter()
                .find_map(|item| match item {
                    Prim::Text { content, x, .. } if content == label => Some(*x),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing hard-bound tick label {label}"))
        };
        let left = tick_x("13");
        let right = tick_x("87");
        let bars: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, w, .. } => Some((*x, *w)),
                _ => None,
            })
            .collect();

        assert_eq!(bars.len(), 3);
        // The 100 bar runs from 0 past both bounds; the plugin centers its label on the
        // whole bar (0..100), which is also the middle of the visible 13..87 span.
        let (label_x, _) = crate::layout::datalabels::label_at(&scene.items, "100")
            .expect("label of the bar spanning the plot");
        let (bar_x, bar_w) = bars[2];
        assert!(
            (label_x - (bar_x + bar_w / 2.0)).abs() < 1e-9,
            "label x {label_x}"
        );
        for (x, width) in bars {
            assert!(x >= left, "bar left escaped plot: x={x}, left={left}");
            assert!(
                x + width <= right,
                "bar right escaped plot: x={x}, width={width}, right={right}"
            );
        }
    }

    #[test]
    fn horizontal_stacked_segment_spanning_the_plot_centers_its_label() {
        let scene = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[100]}]},
               "options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":13,"max":87},
               "y":{"stacked":true}},"plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#,
        );

        let (bar_x, bar_w) = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Rect { x, w, .. } if *w > 13.0 => Some((*x, *w)),
                _ => None,
            })
            .expect("stacked segment");
        let (label_x, _) = crate::layout::datalabels::label_at(&scene.items, "100")
            .expect("a segment spanning the hard bounds keeps its label");
        assert!(
            (label_x - (bar_x + bar_w / 2.0)).abs() < 1e-9,
            "label x {label_x}"
        );
    }

    /// Value-axis labels (drawn with `Anchor::Middle`) left to right.
    fn value_labels_by_x(scene: &Scene) -> Vec<String> {
        let mut labels: Vec<(f64, String)> = scene
            .items
            .iter()
            .filter_map(|p| match p {
                Prim::Text {
                    x,
                    content,
                    anchor: Anchor::Middle,
                    ..
                } => Some((*x, content.clone())),
                _ => None,
            })
            .collect();
        labels.sort_by(|a, b| a.0.total_cmp(&b.0));
        labels.into_iter().map(|(_, label)| label).collect()
    }

    #[test]
    fn log_labels_match_chartjs() {
        // The logarithmic formatter's labels with en-US grouping. Chart.js 4.6.2 also
        // rotates these labels (calculateLabelRotation), which shrinks the tick size so
        // autoSkip keeps every second tick (1, 3, 10, 20, …). Horizontal log-axis labels
        // are not rotated here yet, so autoSkip spaces them by the unrotated label width.
        let scene = scene_for(LOG_JSON);
        assert_eq!(
            value_labels_by_x(&scene),
            [
                "1", "10", "30", "100", "300", "1,000", "3,000", "10,000", "30,000"
            ]
        );
        let sub_one_scene = scene_for(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[0.0003]}]},
                "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic"}}}}"#,
        );
        assert_eq!(
            value_labels_by_x(&sub_one_scene),
            // V8's `Math.pow(10, -4)` is 0.00009999999999999999, so Chart.js doesn't
            // treat the first tick (0.0001) as a power of ten and blanks its label.
            [
                "0.00011", "0.00012", "0.00013", "0.00015", "0.00020", "0.00025", "0.00030"
            ]
        );
    }

    #[test]
    fn grid_lines_count_covers_major_and_minor_ticks() {
        // 2 decade ドメイン [1,100] → Chart.js generateTicks の 20 本(1..9, 10, 15,
        // 20..90, 100)すべてに縦グリッドを引く。
        // beginAtZero:false を明示: 横棒の値軸は既定 beginAtZero:true で、
        // 最小値 1 はちょうど decade 境界(10^0)なので既定のままだと
        // log_value_domain の beginAtZero 特例でドメインが [0.1,100] に広がり
        // (major/minor 本数が変わる)、このテストの主眼(グリッド本数の集計)から
        // 逸れてしまう。beginAtZero の対数軸特例自体は layout/common.rs 側の
        // log_value_domain_begin_at_zero_widens_by_one_decade_when_min_is_exact_boundary
        // で個別に検証済み。
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,100]}]},
                "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic","beginAtZero":false}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        assert_eq!(
            count_vertical_gridlines(&scene, &spec),
            20,
            "Chart.js と同じ 20 本の縦グリッド線"
        );
    }

    #[test]
    fn grid_display_false_drops_both_major_and_minor_gridlines() {
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,100]}]},
                "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic","beginAtZero":false,"grid":{"display":false}}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        assert_eq!(
            count_vertical_gridlines(&scene, &spec),
            0,
            "grid.display=false → major/minor とも縦グリッド 0 本"
        );
        // ラベルは display とは独立に残る(既存の線形パスと同じ挙動)。
        let label_count = scene
            .items
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    Prim::Text {
                        anchor: Anchor::Middle,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            label_count, 12,
            "Chart.js のラベル (1,2,3,5,10,15,20,30,50,80,90,100) は grid.display と無関係に残る"
        );
    }

    #[test]
    fn draw_ticks_true_covers_major_and_minor_tick_marks() {
        // gridline は major+minor 両方に描く一方、tick 刻みが major だけだと
        // 「グリッド線はあるのに対応する軸の刻みが無い」という見た目の不整合が生じる
        // (Task 9 で common.rs::compute()/draw_frame() に施したのと同じ修正を横棒にも適用)。
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,100]}]},
                "options":{"indexAxis":"y","scales":{"x":{"type":"logarithmic","beginAtZero":false,"grid":{"drawTicks":true}}}}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        // tick 短線: x1==x2, y2-y1==4.0 (プロット下側 plot_bottom→plot_bottom+4)。
        let tick_count = scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, .. }
                        if (x1 - x2).abs() < 0.01
                            && ((*y2 - *y1) - spec.x_axis.grid.tick_length).abs() < 1e-9
                )
            })
            .count();
        assert_eq!(tick_count, 20, "log 軸の tick 刻みはグリッド線と同じ 20 本");
    }

    #[test]
    fn bars_grow_from_axis_floor_not_zero() {
        // base_v = 0.0.clamp(ticks.min, ticks.max) は対数軸でも ticks.min(常に正の
        // tight ドメイン下端)に評価される(0.0 は決して正のドメインに含まれないため)。
        // よって全ての bar は左端(plot_left = xs.map(ticks.min))から生える。
        // この行は変更していないので、その挙動を実測で確認する。
        //
        // 実装内部の ValueScale を直接使わず、描画済みの major ラベル("1"/"10")の
        // x 座標だけから期待値を導出する(log10 補間)。これにより「対数写像そのもの」を
        // 独立に検証できる(単に3本の bar の x が互いに一致するだけの弱い保証ではない)。
        let spec = parse(LOG_JSON);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);

        let label_x = |wanted: &str| -> f64 {
            scene
                .items
                .iter()
                .find_map(|p| match p {
                    Prim::Text {
                        x,
                        content,
                        anchor: Anchor::Middle,
                        ..
                    } if content == wanted => Some(*x),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing major tick label {wanted:?}"))
        };
        let x_at_1 = label_x("1");
        let x_at_10 = label_x("10");

        let rects: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|p| match p {
                Prim::Rect { x, w, .. } => Some((*x, *w)),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), 3, "3 カテゴリ分の bar (A=5, B=500, C=50000)");

        // 0. 独立した基準点: Y 軸(カテゴリ軸)ボーダー線(build_horizontal の "3a" で
        //    plot_left 変数を直接使って描く、xs/ValueScale::Log を一切経由しない線)。
        //    x_at_1 も bar の左端も xs.map() 経由で計算されるため、xs の構築自体
        //    (例えば plot_left/plot_right に誤ったオフセットを混入させるバグ)が
        //    壊れていても、それらは「お互いに」自己無矛盾のままズレて test をすり抜け
        //    得る(mutation testing で実証済み: xs 構築時の plot_left/plot_right への
        //    オフセット注入も、base_v の .clamp(...) 削除も、旧テストは検出できなかった)。
        //    border_x は xs を経由しない独立した描画経路なので、これを ground truth
        //    にすることで「x_at_1 や bar 左端が"本当に"正しい plot_left にあるか」を
        //    内部的な自己無矛盾ではなく検証できる。
        let border_x = scene
            .items
            .iter()
            .rev()
            .find_map(|p| match p {
                Prim::Line {
                    x1,
                    x2,
                    y1,
                    y2,
                    stroke,
                    ..
                } if (x1 - x2).abs() < 1e-9
                    && (y2 - y1).abs() > 10.0
                    && *stroke == spec.y_axis.border.color.unwrap() =>
                {
                    Some(*x1)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing y-axis (category axis) border line"));
        assert!(
            (x_at_1 - border_x).abs() < 0.5,
            "major tick \"1\" の x={x_at_1} は Y 軸ボーダー線(独立した plot_left 基準)の \
             x={border_x} と一致すべき"
        );

        // 1. 全 bar の左端(baseline)は decade 境界 "1" の x、かつ独立基準の border_x
        //    にも一致する(0 ではない)。
        for &(x, _) in &rects {
            assert!(
                (x - x_at_1).abs() < 0.5,
                "bar の左端 {x} は major tick \"1\" の x={x_at_1} に一致すべき"
            );
            assert!(
                (x - border_x).abs() < 0.5,
                "bar の左端 {x} は Y 軸ボーダー線(独立基準)の x={border_x} に一致すべき"
            );
        }

        // 2. bar A(値=5)の右端は、"1"/"10" ラベル間を log10(5)≈0.69897 で内分した
        //    位置(= mantissa=5 の minor gridline)に一致する。対数写像自体のピン留め。
        let expected_x_at_5 = x_at_1 + (x_at_10 - x_at_1) * 5.0_f64.log10();
        let (bar_a_x, bar_a_w) = rects[0];
        assert!(
            (bar_a_x + bar_a_w - expected_x_at_5).abs() < 0.5,
            "bar A の右端 {} should land on log10-interpolated x={expected_x_at_5}",
            bar_a_x + bar_a_w
        );

        assert!(rects.iter().all(|&(_, w)| w > 0.0 && w.is_finite()));
    }

    #[test]
    fn stacked_data_label_midpoint_uses_pixel_space_not_value_space_under_log_scale() {
        // 積み上げ横棒 + 対数 x 軸、2系列 [10, 90](単一カテゴリ)。
        // 系列2 のセグメントは値空間で [10, 100]。対数軸では log10 が非アフィンなため、
        // 「値空間の中点 (10+100)/2=55 を map したピクセル位置」(旧実装のバグ)と
        // 「セグメント両端を先に map してからピクセル空間で平均する中点」(正しい)は
        // 一致しない。コードレビューで実測: 800px canvas 上で ~184px の誤差。
        let json = r#"{"type":"bar","data":{"labels":["A"],
            "datasets":[{"data":[10]},{"data":[90]}]},
            "options":{"indexAxis":"y",
                "scales":{"x":{"stacked":true,"type":"logarithmic"},"y":{"stacked":true}},
                "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#;
        let spec = parse(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);

        assert!(
            scene.items.iter().any(|item| matches!(item,
                Prim::Text { content, .. } if content == "100"
            )),
            "the horizontal log domain should include the stacked total"
        );

        // 2 系列 × 1 カテゴリ → Rect は 2 本。x 昇順に並べると
        // [0]=系列1(値空間 [0,10])、[1]=系列2(値空間 [10,100])。
        let mut rects: Vec<(f64, f64, f64, f64)> = scene
            .items
            .iter()
            .filter_map(|p| match p {
                Prim::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        rects.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        assert_eq!(rects.len(), 2, "1 カテゴリ × 2 系列で 2 本の Rect");
        let (seg2_x, seg2_y, seg2_w, seg2_h) = rects[1];
        let pixel_mid = seg2_x + seg2_w / 2.0; // 修正後の正しい中点(ピクセル空間で平均)

        // 旧実装(バグ)が出す位置を独立に再現する: map(10)/map(100) は既に描画済みの
        // Rect 端から読み取り、その2点間を log10(55) で内分する(map 自体は
        // bars_grow_from_axis_floor_not_zero と同じ log10-補間手法で独立に検証済み)。
        let map10 = seg2_x;
        let map100 = seg2_x + seg2_w;
        let t = (55.0_f64.log10() - 10.0_f64.log10()) / (100.0_f64.log10() - 10.0_f64.log10());
        let buggy_x = map10 + t * (map100 - map10);

        // 実際に描画されたデータラベル("90")の x 座標。x 軸の major tick ラベルにも
        // 偶然 "90" が現れうる(線形軸の nice_ticks 次第)ため、セグメント2の行の
        // 縦範囲 [seg2_y, seg2_y+seg2_h] 内にあるものだけをデータラベルとみなす
        // (軸目盛ラベルは常にプロット領域の外側・下端の固定 y に描かれるため区別できる)。
        let (label_x, label_y) = super::super::datalabels::label_at(&scene.items, "90")
            .unwrap_or_else(|| panic!("missing data label for value 90"));
        assert!((label_y - (seg2_y + seg2_h / 2.0)).abs() < 0.5);

        // このシナリオでは buggy_x と pixel_mid が有意に(50px 以上)乖離する
        // ことをまず確認する(対数軸で非アフィンなズレが実際に起きる設定であることの担保)。
        assert!(
            (buggy_x - pixel_mid).abs() > 50.0,
            "test scenario should reproduce a large value-space-vs-pixel-space gap: \
             buggy_x={buggy_x} pixel_mid={pixel_mid}"
        );

        // 修正後の実装はピクセル空間中点に一致し、旧バグの位置には一致しない。
        assert!(
            (label_x - pixel_mid).abs() < 0.5,
            "label x={label_x} should match pixel-space segment midpoint={pixel_mid}"
        );
        assert!(
            (label_x - buggy_x).abs() > 50.0,
            "label x={label_x} should NOT match the old value-space-then-map midpoint={buggy_x}"
        );
    }

    #[test]
    fn stacked_data_label_midpoint_unaffected_by_fix_under_linear_scale() {
        // Issue 1 の修正(値空間の中点を map → 先に map してからピクセル空間で平均)は、
        // 線形軸では数学的に無演算(LinearScale.map はアフィン写像なので
        // map((v0+v1)/2) == (map(v0)+map(v1))/2 が常に成立)。
        // 対数軸版のテストと全く同じ構造(同じ値 [10,90]、同じ判定手法)で、
        // 「新実装(pixel_mid)」と「旧実装が出していたはずの位置(buggy_x)」が
        // 線形軸では一致することを直接示す(= 修正が線形パスの挙動を変えていない証明)。
        let json = r#"{"type":"bar","data":{"labels":["A"],
            "datasets":[{"data":[10]},{"data":[90]}]},
            "options":{"indexAxis":"y",
                "scales":{"x":{"stacked":true},"y":{"stacked":true}},
                "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#;
        let spec = parse(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);

        let mut rects: Vec<(f64, f64, f64, f64)> = scene
            .items
            .iter()
            .filter_map(|p| match p {
                Prim::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        rects.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        assert_eq!(rects.len(), 2, "1 カテゴリ × 2 系列で 2 本の Rect");
        let (seg2_x, seg2_y, seg2_w, seg2_h) = rects[1];
        let pixel_mid = seg2_x + seg2_w / 2.0;

        // 線形軸での「値空間の中点を map した位置」(旧実装相当)。map10/map100 は
        // 線形なので単純な線形補間で独立に再現できる。
        let map10 = seg2_x;
        let map100 = seg2_x + seg2_w;
        let t = (55.0 - 10.0) / (100.0 - 10.0);
        let buggy_x = map10 + t * (map100 - map10);

        // "90" は線形軸の nice_ticks 目盛りラベルとしても現れうる(このケースで実際に
        // 衝突する)ため、セグメント2の行の縦範囲で絞り込んでデータラベルだけを拾う。
        let (label_x, label_y) = super::super::datalabels::label_at(&scene.items, "90")
            .unwrap_or_else(|| panic!("missing data label for value 90"));
        assert!((label_y - (seg2_y + seg2_h / 2.0)).abs() < 0.5);

        // 線形軸では pixel_mid と buggy_x が(浮動小数点誤差の範囲で)完全に一致する。
        assert!(
            (buggy_x - pixel_mid).abs() < 1e-6,
            "linear scale: value-space-then-map should equal pixel-space midpoint exactly \
             (affine map): buggy_x={buggy_x} pixel_mid={pixel_mid}"
        );
        assert!(
            (label_x - pixel_mid).abs() < 0.5,
            "label x={label_x} should match pixel-space segment midpoint={pixel_mid}"
        );
    }

    /// 実機バグ回帰テスト: データラベルは `common::value_label` を経由するが、
    /// 対数軸フラグを渡していなかったため常に `fmt_num`(小数2桁丸め)で
    /// フォーマットされ、0.0003 のような対数軸上の正当な小さい値が "0" という
    /// 誤ったラベルになっていた(PR #144 の自動レビューで指摘)。
    #[test]
    fn data_label_uses_fmt_num_log_precision_on_horizontal_log_axis() {
        let json = r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[0.0003]}]},
            "options":{"indexAxis":"y",
                "scales":{"x":{"type":"logarithmic"}},
                "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#;
        let spec = parse(json);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);

        // The plugin's default formatter writes the raw value as JavaScript prints it.
        assert!(
            super::super::datalabels::label_at(&scene.items, "0.0003").is_some(),
            "a small value on a log axis keeps its full text"
        );
    }

    #[test]
    fn linear_x_axis_has_no_minor_gridlines_regression() {
        // type 未指定(既定 Linear)では従来通り minor グリッドは出ない(is_log 分岐が
        // 誤って常時発火していないことの回帰確認)。
        let spec = parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,100]}]},
                "options":{"indexAxis":"y"}}"#,
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        // nice_ticks(1,100,10) は 10 刻み程度の major のみで、log の 19 本には遠く及ばない。
        assert!(count_vertical_gridlines(&scene, &spec) < 19);
    }
}
