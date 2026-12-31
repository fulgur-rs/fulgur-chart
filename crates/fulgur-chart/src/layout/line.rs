//! line / area チャート。共有フレーム(common)の上に折れ線・面・マーカーを重ねる。

use super::chartjs_spline::CapArea;
use super::common::Frame;
use super::{common, monotone::monotone_path};
use crate::ir::{AreaFillTarget, ChartKind, ChartSpec, Color, LineInterpolation, StepMode};
use crate::num::fmt_num;
use crate::scene::{ClipRect, Prim, Scene};
use crate::text::TextMeasurer;
use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fmt::Write;

type AreaPoint = (f64, f64);
type LinePoint = (f64, f64, usize);
type LineSegments = Vec<Vec<LinePoint>>;

fn source_segments_have_area_edge(segments: &[Vec<LinePoint>]) -> bool {
    segments.iter().any(|segment| segment.len() >= 2)
}

#[derive(Clone, Copy)]
struct AreaInterval {
    source: [AreaPoint; 2],
    target: [AreaPoint; 2],
}

#[derive(Clone, Copy)]
struct AreaEdge {
    point_index: usize,
    min_x: f64,
    max_x: f64,
}

struct AreaLineShape {
    points: Vec<AreaPoint>,
    bounds: Option<(f64, f64)>,
    monotonic_x: bool,
    edges: Vec<AreaEdge>,
    edge_index: Option<AreaXIntervalIndex>,
}

struct AreaXRange {
    min_x: f64,
    max_x: f64,
    index: usize,
}

struct AreaXIntervalIndex {
    ranges: Vec<AreaXRange>,
    max_x_tree: Vec<f64>,
    leaf_count: usize,
}

impl AreaXIntervalIndex {
    fn new(bounds: &[(f64, f64)]) -> Self {
        let mut ranges: Vec<AreaXRange> = bounds
            .iter()
            .enumerate()
            .map(|(index, &(min_x, max_x))| AreaXRange {
                min_x,
                max_x,
                index,
            })
            .collect();
        ranges.sort_by(|a, b| {
            a.min_x
                .total_cmp(&b.min_x)
                .then_with(|| a.index.cmp(&b.index))
        });

        let leaf_count = ranges.len().next_power_of_two().max(1);
        let mut max_x_tree = vec![f64::NEG_INFINITY; leaf_count * 2];
        for (index, range) in ranges.iter().enumerate() {
            max_x_tree[leaf_count + index] = range.max_x;
        }
        for index in (1..leaf_count).rev() {
            max_x_tree[index] = max_x_tree[index * 2].max(max_x_tree[index * 2 + 1]);
        }

        Self {
            ranges,
            max_x_tree,
            leaf_count,
        }
    }

    fn overlapping_indices(&self, min_x: f64, max_x: f64) -> Vec<usize> {
        self.overlapping_indices_limited(min_x, max_x, usize::MAX)
            .expect("unbounded overlap result limit")
    }

    fn overlapping_indices_limited(
        &self,
        min_x: f64,
        max_x: f64,
        max_results: usize,
    ) -> Result<Vec<usize>, ()> {
        if min_x >= max_x || self.ranges.is_empty() {
            return Ok(Vec::new());
        }

        let mut indices = Vec::new();
        self.collect_overlapping_limited(
            1,
            0,
            self.leaf_count,
            (min_x, max_x),
            max_results,
            &mut indices,
        )?;
        indices.sort_unstable();
        Ok(indices)
    }

    fn collect_overlapping_limited(
        &self,
        node: usize,
        start: usize,
        end: usize,
        query: (f64, f64),
        max_results: usize,
        indices: &mut Vec<usize>,
    ) -> Result<(), ()> {
        let (min_x, max_x) = query;
        if start >= self.ranges.len()
            || self.ranges[start].min_x >= max_x
            || self.max_x_tree[node] <= min_x
        {
            return Ok(());
        }
        if end - start == 1 {
            if indices.len() >= max_results {
                return Err(());
            }
            indices.push(self.ranges[start].index);
            return Ok(());
        }

        let middle = start + (end - start) / 2;
        self.collect_overlapping_limited(node * 2, start, middle, query, max_results, indices)?;
        self.collect_overlapping_limited(node * 2 + 1, middle, end, query, max_results, indices)
    }
}

impl AreaLineShape {
    fn new(points: Vec<AreaPoint>) -> Self {
        let bounds = area_x_bounds(&points);
        let monotonic_x = area_points_have_monotonic_x(&points);
        let edges: Vec<AreaEdge> = if monotonic_x {
            Vec::new()
        } else {
            points
                .windows(2)
                .enumerate()
                .filter_map(|(point_index, pair)| {
                    let [start, end] = [pair[0], pair[1]];
                    (start.0 != end.0).then_some(AreaEdge {
                        point_index,
                        min_x: start.0.min(end.0),
                        max_x: start.0.max(end.0),
                    })
                })
                .collect()
        };
        let edge_index = (!monotonic_x).then(|| {
            let edge_bounds: Vec<(f64, f64)> =
                edges.iter().map(|edge| (edge.min_x, edge.max_x)).collect();
            AreaXIntervalIndex::new(&edge_bounds)
        });

        Self {
            points,
            bounds,
            monotonic_x,
            edges,
            edge_index,
        }
    }

    fn overlapping_edge_indices(&self, min_x: f64, max_x: f64) -> Vec<usize> {
        if min_x >= max_x {
            return Vec::new();
        }
        if let Some(index) = &self.edge_index {
            return index.overlapping_indices(min_x, max_x);
        }

        let start = first_area_segment_near_x(&self.points, min_x);
        let end = self.points.partition_point(|point| point.0 < max_x);
        (start.min(end)..end.min(self.points.len().saturating_sub(1)))
            .filter(|&index| self.points[index].0 != self.points[index + 1].0)
            .collect()
    }

    fn edge_points(&self, index: usize) -> [AreaPoint; 2] {
        let point_index = if self.monotonic_x {
            index
        } else {
            self.edges[index].point_index
        };
        [self.points[point_index], self.points[point_index + 1]]
    }

    fn edge_bounds(&self, index: usize) -> (f64, f64) {
        if self.monotonic_x {
            let [start, end] = self.edge_points(index);
            (start.0, end.0)
        } else {
            let edge = self.edges[index];
            (edge.min_x, edge.max_x)
        }
    }
}

struct ColoredAreaRun {
    color: crate::ir::Color,
    source: Vec<AreaPoint>,
    target: Vec<AreaPoint>,
}

#[derive(Clone, Copy)]
enum AreaLinePath {
    Full,
    FastForward,
    FastReverse,
}

#[derive(Clone, Copy)]
struct AreaFillStyle {
    source_interpolation: LineInterpolation,
    target_interpolation: LineInterpolation,
    source_step: Option<StepMode>,
    target_step: Option<StepMode>,
    /// Steps run along frame y (a transposed chart's canvas x), see [`transposed_step_points`].
    step_transposed: bool,
    source_path: AreaLinePath,
    target_path: AreaLinePath,
    above: crate::ir::Color,
    below: crate::ir::Color,
    preserve_singleton: bool,
    /// Where `capBezierPoints` keeps tension curves.
    cap_area: CapArea,
}

const AREA_CURVE_SAMPLES: usize = 16;

/// マーカー（点）の半径。
const MARKER_R: f64 = 3.0;

/// Chart.js 4.5.1 LineElement.fastPathSegment の描画専用の省略処理。
/// https://github.com/chartjs/Chart.js/blob/v4.5.1/src/elements/element.line.js
/// Adapted under the MIT license; see LICENSE-Chart.js in this crate.
/// 元データ・マーカー・ラベルは変更しない。同じ整数 x 列に収まる線を
/// 平均 x の maxY → minY → lastY で描く(極値の元インデックス順ではない)。
/// Chart.js と同じく平均から列の最初の点を除き、負の x はゼロ方向へ切り捨てる。
pub(super) fn chartjs_fast_path(points: &[(f64, f64)], reverse: bool) -> Vec<(f64, f64)> {
    let mut ordered = (0..points.len()).map(|index| {
        points[if reverse {
            points.len() - 1 - index
        } else {
            index
        }]
    });
    let Some((first_x, first_y)) = ordered.next() else {
        return Vec::new();
    };
    let mut output = vec![(first_x, first_y)];
    let (mut column, mut average_x, mut count) = (first_x.trunc(), 0.0, 0.0);
    let (mut min_y, mut max_y, mut last_y) = (first_y, first_y, first_y);
    let push = |output: &mut Vec<(f64, f64)>, point| {
        // 同じ座標への lineTo は描画に影響しないので省く。
        if output.last() != Some(&point) {
            output.push(point);
        }
    };
    let flush = |output: &mut Vec<(f64, f64)>, x, min_y, max_y, last_y| {
        if min_y != max_y {
            push(output, (x, max_y));
            push(output, (x, min_y));
            push(output, (x, last_y));
        }
    };
    for (x, y) in ordered {
        if x.trunc() == column {
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            average_x = (count * average_x + x) / (count + 1.0);
            count += 1.0;
        } else {
            flush(&mut output, average_x, min_y, max_y, last_y);
            push(&mut output, (x, y));
            column = x.trunc();
            count = 0.0;
            min_y = y;
            max_y = y;
        }
        last_y = y;
    }
    flush(&mut output, average_x, min_y, max_y, last_y);
    output
}

pub(super) fn chartjs_fast_path_enabled(series: &crate::ir::Series, decimated: bool) -> bool {
    !decimated
        && matches!(series.interpolation, LineInterpolation::Linear)
        && series.step_mode.is_none()
        && series
            .line_style
            .as_ref()
            .is_some_and(|style| style.chartjs && style.border_dash.is_empty())
}

/// 欠損を除いた点列を、元カテゴリの不連続箇所で線分へ分割する。
/// `span_gaps` 時は不連続をまたいで 1 本の線分として扱う。
/// Categories marked in `absent` have no datum at all (Chart.js object data), so the line
/// passes over them rather than breaking.
pub(super) fn segments_for_valid_points(
    valid: &[(f64, f64, usize)],
    span_gaps: bool,
    absent: &[bool],
) -> Vec<Vec<(f64, f64, usize)>> {
    if span_gaps {
        return (!valid.is_empty())
            .then(|| valid.to_vec())
            .into_iter()
            .collect();
    }

    let mut segments = Vec::new();
    let mut current = Vec::new();
    let mut previous_category = None;
    for &(x, y, category) in valid {
        let broken = previous_category.is_some_and(|previous: usize| {
            category != previous + 1
                && !(previous + 1..category)
                    .all(|between| absent.get(between).copied().unwrap_or(false))
        });
        if broken && !current.is_empty() {
            segments.push(std::mem::take(&mut current));
        }
        current.push((x, y, category));
        previous_category = Some(category);
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

/// Cut `segments` where the next path of a series of several paths starts
/// ([`crate::ir::DatasetLineStyle::path_groups`]).
fn split_paths(segments: LineSegments, series: &crate::ir::Series) -> LineSegments {
    let groups = series
        .line_style
        .as_deref()
        .map_or(&[][..], |style| style.path_groups.as_slice());
    if groups.is_empty() {
        return segments;
    }
    segments
        .iter()
        .flat_map(|segment| segment.chunk_by(|a, b| groups.get(a.2) == groups.get(b.2)))
        .map(<[_]>::to_vec)
        .collect()
}

/// Whether the series has no datum for this category. A Vega-Lite stacked area still passes
/// through the zero imputed there, but draws no point.
fn is_absent(series: &crate::ir::Series, category: usize) -> bool {
    common::absent_categories(series).get(category) == Some(&true)
}

/// The axis spec of value axis `index`. On a horizontal mixed chart the value scale is
/// `x` (`ChartSpec::value_axis` gives `y_axis` for index 0).
fn value_axis_spec(spec: &ChartSpec, index: usize) -> &crate::ir::AxisSpec {
    match spec.kind {
        ChartKind::Mixed {
            horizontal: true, ..
        } if index == 0 => &spec.x_axis,
        _ => spec.value_axis(index),
    }
}

/// The stack offsets that apply to one dataset: none when its value scale does not stack
/// it (Chart.js `isStacked` is per scale), so it keeps its own values, gaps and spanGaps.
fn own_offsets<'a>(
    spec: &ChartSpec,
    series_index: usize,
    offsets: Option<&'a [Vec<(f64, f64)>]>,
) -> Option<&'a [Vec<(f64, f64)>]> {
    offsets.filter(|_| {
        spec.series
            .get(series_index)
            .is_some_and(|series| spec.series_value_stacked(series))
    })
}

fn stacked_source_value_is_valid(
    spec: &ChartSpec,
    series: &crate::ir::Series,
    category: usize,
) -> bool {
    let is_log =
        value_axis_spec(spec, series.value_axis).scale_kind == crate::ir::ScaleKind::Logarithmic;
    // Chart.js skips a missing point of a stacked line (mixed charts included).
    let missing_values_are_gaps = matches!(
        spec.kind,
        ChartKind::Line {
            stacked_missing_values_are_gaps: true,
            ..
        } | ChartKind::Mixed { .. }
    );
    if !is_log && !missing_values_are_gaps {
        return true;
    }
    series
        .values
        .get(category)
        .is_some_and(|value| value.is_finite() && (!is_log || *value > 0.0))
}

/// `index_position` overrides where each category sits along the index axis (a mixed
/// chart's own geometry, e.g. temporal bands on a horizontal chart).
fn rendered_line_segments(
    spec: &ChartSpec,
    frame: &common::Frame,
    series_index: usize,
    offsets: Option<&[Vec<(f64, f64)>]>,
    index_position: Option<&dyn Fn(usize) -> f64>,
) -> (LineSegments, bool) {
    let Some(series) = spec.series.get(series_index) else {
        return (Vec::new(), false);
    };
    if series.series_type != crate::ir::SeriesType::Line {
        return (Vec::new(), false);
    }

    let axis_frame = frame.for_value_axis(series.value_axis);
    let frame: &common::Frame = &axis_frame;
    let is_log =
        value_axis_spec(spec, series.value_axis).scale_kind == crate::ir::ScaleKind::Logarithmic;
    let own = own_offsets(spec, series_index, offsets);
    let valid: Vec<(f64, f64, usize)> = (0..spec.categories.len())
        .filter_map(|category| {
            if own.is_some() && !stacked_source_value_is_valid(spec, series, category) {
                return None;
            }
            let x = if let Some(index_position) = index_position {
                index_position(category)
            } else if matches!(spec.kind, ChartKind::Mixed { .. }) {
                common::category_center(frame, category, spec.categories.len().max(1))
            } else {
                common::line_x(spec, frame, category)
            };
            let y = if let Some(offsets) = own {
                plotted_pixel(
                    series,
                    offsets.get(series_index)?.get(category)?.1,
                    &frame.ticks,
                    &frame.ys,
                )
            } else {
                let value = series.values.get(category).copied()?;
                if !value.is_finite() || (is_log && value <= 0.0) {
                    return None;
                }
                plotted_pixel(series, value, &frame.ticks, &frame.ys)
            };
            Some((x, y, category))
        })
        .collect();

    // Like the stroke (`mixed::draw_line_dataset`), a fill target bridges gaps on spanGaps.
    let segments =
        segments_for_valid_points(&valid, series.span_gaps, common::absent_categories(series));
    let decimation = if matches!(spec.kind, ChartKind::Mixed { .. }) || offsets.is_some() {
        None
    } else {
        crate::layout::decimate::resolve(
            &spec.decimation,
            frame.plot_right - frame.plot_left,
            valid.len(),
        )
    };
    let decimated = decimation.is_some();
    let segments = if let Some((algorithm, samples)) = decimation {
        crate::layout::decimate::decimate_segments(&segments, algorithm, samples)
    } else {
        segments
    };
    (segments, decimated)
}

/// 隣接する点の間に階段状の折れ点を追加する。
fn step_capacity(point_count: usize, mode: StepMode) -> usize {
    let intermediate_per_segment = match mode {
        StepMode::Before | StepMode::After => 1,
        StepMode::Middle => 2,
    };
    point_count.saturating_add(
        point_count
            .saturating_sub(1)
            .saturating_mul(intermediate_per_segment),
    )
}

pub(super) fn step_points(
    points: impl ExactSizeIterator<Item = (f64, f64)> + Clone,
    mode: StepMode,
) -> Vec<(f64, f64)> {
    let point_count = points.len();
    let Some(first) = points.clone().next() else {
        return Vec::new();
    };

    let mut stepped = Vec::with_capacity(step_capacity(point_count, mode));
    stepped.push(first);
    let mut push_if_new = |point| {
        if stepped.last() != Some(&point) {
            stepped.push(point);
        }
    };
    for (previous, target) in points.clone().zip(points.skip(1)) {
        let (x0, y0) = previous;
        let (x1, y1) = target;
        match mode {
            StepMode::Before => push_if_new((x1, y0)),
            StepMode::After => push_if_new((x0, y1)),
            StepMode::Middle => {
                let middle_x = (x0 + x1) / 2.0;
                push_if_new((middle_x, y0));
                push_if_new((middle_x, y1));
            }
        }
        push_if_new((x1, y1));
    }
    stepped
}

/// [`step_points`] for a transposed (horizontal) frame: Chart.js `_steppedLineTo` steps
/// along canvas x, which such a frame holds in y.
pub(super) fn transposed_step_points(
    points: impl ExactSizeIterator<Item = (f64, f64)> + Clone,
    mode: StepMode,
) -> Vec<(f64, f64)> {
    step_points(points.map(|(x, y)| (y, x)), mode)
        .into_iter()
        .map(|(x, y)| (y, x))
        .collect()
}

enum AreaPoints<'a> {
    Borrowed(&'a [(f64, f64, usize)]),
    Stepped(Vec<(f64, f64)>),
}

fn area_points(segment: &[(f64, f64, usize)], step_mode: Option<StepMode>) -> AreaPoints<'_> {
    step_mode
        .map(|step_mode| {
            AreaPoints::Stepped(step_points(
                segment.iter().map(|&(x, y, _)| (x, y)),
                step_mode,
            ))
        })
        .unwrap_or(AreaPoints::Borrowed(segment))
}

fn append_area_points(d: &mut String, points: impl IntoIterator<Item = (f64, f64)>) -> (f64, f64) {
    let mut points = points.into_iter();
    let (first_x, first_y) = points.next().expect("area segment is non-empty");
    write!(d, "M {} {} ", fmt_num(first_x), fmt_num(first_y)).unwrap();

    let mut last_x = first_x;
    for (x, y) in points {
        write!(d, "L {} {} ", fmt_num(x), fmt_num(y)).unwrap();
        last_x = x;
    }
    (first_x, last_x)
}

/// line チャートのモデル幾何用の全マーカー点（`model::build_model` が参照）。
/// レンダリング経路の `build()` は点を独立に計算しデシメーションするため、巨大データでは
/// この全点列と実際の描画点は乖離する（モデルは chart.js 数値照合用＝間引きなしが正しい）。
/// 非stacked: 欠損値 (get() None) と非有限値 (NaN / ±∞) は skip し point は emit しない
/// (bar の `vertical_bar_boxes` と同じ null 挙動)。対数y軸では非正値も `build()` と同じく
/// skip する(chart.js は log 軸上の非正値を欠損として扱うため)。hard y bound の範囲外も
/// marker geometry から除外する(描画用の線分は axis edge で clamp する)。
/// stacked: `stack_offsets` は欠損/非有限を 0 として他系列の累積計算を続ける。
/// Chart.js stacked line は欠損した系列自身の点を skip して gap にする。対数軸では元データの
/// 非正値も skip する。
pub fn line_points(
    spec: &crate::ir::ChartSpec,
    frame: &common::Frame,
) -> Vec<crate::layout::scatter::PointBox> {
    if matches!(spec.kind, ChartKind::Trail) {
        return Vec::new();
    }
    let stacked = matches!(spec.kind, ChartKind::Line { stacked: true, .. });
    let offsets = stacked.then(|| stack_offsets(spec));
    let mut pts = Vec::new();
    for (sidx, ser) in spec.series.iter().enumerate() {
        let axis_frame = frame.for_value_axis(ser.value_axis);
        let frame: &common::Frame = &axis_frame;
        let is_log =
            spec.value_axis(ser.value_axis).scale_kind == crate::ir::ScaleKind::Logarithmic;
        // Chart.js keeps PointElements even when pointRadius hides their markers.
        // Other frontends retain their historical visible-marker geometry.
        let chartjs = ser.line_style.as_ref().is_some_and(|style| style.chartjs);
        if !chartjs && ser.point_radius.is_some_and(|radius| radius <= 0.0) {
            continue;
        }
        // Visible markers of other frontends report the radius they are drawn with.
        let marker_r = if chartjs {
            MARKER_R
        } else {
            ser.point_radius.unwrap_or(MARKER_R)
        };
        for i in 0..ser.expected_values(spec.categories.len()) {
            let x = common::line_x(spec, frame, ser.category_of(i));
            let offsets = own_offsets(spec, sidx, offsets.as_deref());
            if offsets.is_some() && !stacked_source_value_is_valid(spec, ser, i) {
                continue;
            }
            if is_absent(ser, i) {
                continue;
            }
            let plot_y = if let Some(offsets) = offsets {
                offsets[sidx][i].1 // far
            } else {
                let Some(&v) = ser.values.get(i) else {
                    continue;
                };
                if !v.is_finite() {
                    continue;
                }
                if is_log && v <= 0.0 {
                    continue;
                }
                v
            };
            if !common::axis_value_in_bounds(plot_y, &frame.ticks) {
                continue;
            }
            pts.push(crate::layout::scatter::PointBox {
                series: sidx,
                index: i,
                kind: "line",
                cx: x,
                cy: frame.ys.map(plot_y),
                r: marker_r,
            });
        }
    }
    pts
}

/// 積み上げ area のカテゴリ・系列ごとの (near, far) オフセットを計算する。
/// 正値は正側の running total、負値は負側の running total に独立で積む
/// (Vega-Lite の stack:"zero" と同じ; `value_domain` の正負サム分離と対応する)。
/// near = この系列を足す前の running total(baseline 側/隣接帯との共有辺)、
/// far = 足した後の running total(stroke/marker を置く辺)。非有限値は 0 として扱う
/// (積み上げ上の欠損補完; Vega-Lite の stack transform と同じ)。
fn stack_offsets(spec: &ChartSpec) -> Vec<Vec<(f64, f64)>> {
    let n = spec.categories.len();
    let (stack_groups, group_count) = common::stack_group_indices(spec);
    // Path rows of an IR without categories still need a slot to stack in.
    let mut pos_running = vec![vec![0.0_f64; n.max(1)]; group_count];
    let mut neg_running = vec![vec![0.0_f64; n.max(1)]; group_count];
    // Sign of the first non-zero value stacked so far: a Chart.js zero (`applyStack`) sits
    // on the running total of that sign, not on the positive one.
    let mut first_sign = vec![vec![0.0_f64; n.max(1)]; group_count];
    if spec.y_axis.ticks.vega_stack.is_some() {
        for category in 0..n.max(1) {
            let axis = &spec.y_axis;
            let starts =
                common::stack_starts(spec, axis, &stack_groups, group_count, category, true);
            for (running, start) in pos_running.iter_mut().zip(starts) {
                running[category] = start;
            }
        }
    }
    let is_share = spec.y_axis.ticks.vega_stack == Some(crate::ir::VegaStack::Shares);
    spec.series
        .iter()
        .enumerate()
        .map(|(series_index, ser)| {
            let stack_group = stack_groups[series_index];
            let chartjs = spec.value_axis(ser.value_axis).ticks.vega.is_none();
            (0..ser.expected_values(n))
                .map(|i| {
                    // Records of one category stack on each other too.
                    let category = ser.category_of(i).min(n.saturating_sub(1));
                    let value = ser.values.get(i).copied().filter(|v| v.is_finite());
                    let v = value.unwrap_or(0.0);
                    let sign = &mut first_sign[stack_group][category];
                    if *sign == 0.0 && v != 0.0 {
                        *sign = v.signum();
                    }
                    if chartjs && value == Some(0.0) && *sign < 0.0 {
                        let near = neg_running[stack_group][category];
                        return (near, near);
                    }
                    let running = if v >= 0.0 {
                        &mut pos_running[stack_group][category]
                    } else {
                        &mut neg_running[stack_group][category]
                    };
                    let near = *running;
                    *running += v;
                    if is_share {
                        // Rounded shares stay on the scale.
                        *running = running.min(1.0);
                    }
                    (near, *running)
                })
                .collect()
        })
        .collect()
}

/// Where a mixed chart puts its line geometry, for area fills.
#[derive(Clone, Copy, Default)]
pub(crate) struct FillGeometry<'a> {
    /// Overrides where each category sits along the index axis (e.g. temporal bands).
    pub index_position: Option<&'a dyn Fn(usize) -> f64>,
    /// On a transposed (horizontal) frame, the frame-y pixels Chart.js `_getTargetPixel`
    /// uses for `"start"` and `"end"`: the value scale box's `bottom` and `top`.
    pub transposed_boundaries: Option<(f64, f64)>,
    /// On a transposed frame, the frame-x of the boundary line Chart.js `_buildStackLine`
    /// adds below every `fill: "stack"` source: `{y: scale.bottom}` of the value scale.
    pub stack_bottom: Option<f64>,
}

/// Builds Chart.js area fills to another dataset or axis boundary.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chartjs_area_fill_primitives(
    spec: &ChartSpec,
    frame: &common::Frame,
    source_index: usize,
    source_segments: &[Vec<(f64, f64, usize)>],
    offsets: Option<&[Vec<(f64, f64)>]>,
    source_decimated: bool,
    work_limit: usize,
    span_gap_cache: &SpanGapCache,
    geometry: FillGeometry<'_>,
) -> Result<Vec<Prim>, String> {
    let index_position = geometry.index_position;
    let transposed = geometry.transposed_boundaries.is_some();
    let transposed_stack = transposed
        && spec
            .series
            .get(source_index)
            .and_then(|source| source.area_fill.as_ref())
            .is_some_and(|fill| matches!(fill.target, AreaFillTarget::Stack));
    // 塗る点が無い source では target 探索も不要(FCHART-13)。
    if source_segments.iter().all(|segment| segment.is_empty()) {
        return Ok(Vec::new());
    }
    let Some(source) = spec.series.get(source_index) else {
        return Ok(Vec::new());
    };
    let Some(area_fill) = source.area_fill.as_ref() else {
        return Ok(Vec::new());
    };
    if matches!(area_fill.target, AreaFillTarget::Dataset(_))
        && !source_segments_have_area_edge(source_segments)
    {
        return Ok(Vec::new());
    }
    // Dataset target は source の欠損/間引きに依存せず、target 自身の描画点列を使う。
    let dataset_target_segments = match area_fill.target {
        AreaFillTarget::Dataset(target_index) => Some(rendered_line_segments(
            spec,
            frame,
            target_index,
            offsets,
            index_position,
        )),
        _ => None,
    };
    // span-gap 補間済み target は source に依存しないため、描画全体で共有する
    // 遅延キャッシュを使う。source ごとに全先行系列を再計算すると O(S²C) になる(FCHART-13)。
    let span_gap_targets = match area_fill.target {
        AreaFillTarget::Stack => Some(span_gap_cache),
        _ => None,
    };
    let base_color = source.fill_at(0);
    let mut above = area_fill.above.unwrap_or(base_color);
    let mut below = area_fill.below.unwrap_or(base_color);
    if transposed {
        // The frame's y runs along the real x axis, where Chart.js fills `below` to the
        // left of the target and `above` to the right (`clipHorizontal`).
        std::mem::swap(&mut above, &mut below);
    }
    let preserve_singleton = matches!(area_fill.target, AreaFillTarget::Origin);
    let target_step_mode = match area_fill.target {
        AreaFillTarget::Dataset(target_index) => spec
            .series
            .get(target_index)
            .and_then(|target| target.step_mode),
        // The stack line is a plain `LineElement` with no options: straight, unstepped.
        AreaFillTarget::Stack => None,
        _ => source.step_mode,
    };
    let target_interpolation = match area_fill.target {
        AreaFillTarget::Dataset(target_index) => spec
            .series
            .get(target_index)
            .map(|target| target.interpolation)
            .unwrap_or(source.interpolation),
        AreaFillTarget::Stack => LineInterpolation::Linear,
        _ => source.interpolation,
    };
    let style = AreaFillStyle {
        // Fills curve like their strokes.
        source_interpolation: source.interpolation,
        target_interpolation,
        // Fills step like their strokes (Chart.js `_steppedLineTo` in the fill path).
        source_step: source.step_mode,
        target_step: target_step_mode,
        step_transposed: transposed,
        source_path: if chartjs_fast_path_enabled(source, source_decimated) {
            AreaLinePath::FastForward
        } else {
            AreaLinePath::Full
        },
        target_path: match area_fill.target {
            AreaFillTarget::Dataset(index)
                if spec.series.get(index).is_some_and(|target| {
                    dataset_target_segments
                        .as_ref()
                        .is_some_and(|(_, decimated)| chartjs_fast_path_enabled(target, *decimated))
                }) =>
            {
                AreaLinePath::FastReverse
            }
            _ => AreaLinePath::Full,
        },
        above,
        below,
        preserve_singleton,
        cap_area: CapArea::new(
            frame.plot_left,
            frame.plot_right,
            frame.plot_top,
            frame.plot_bottom,
        ),
    };
    let dataset_target_shapes = dataset_target_segments.map(|(segments, _)| {
        segments
            .into_iter()
            .filter_map(|segment| {
                if segment.len() < 2 {
                    return None;
                }
                let points: Vec<AreaPoint> = segment.iter().map(|&(x, y, _)| (x, y)).collect();
                Some(AreaLineShape::new(area_line_points(
                    &points,
                    style.target_interpolation,
                    style.target_step,
                    style.step_transposed,
                    style.cap_area,
                    style.target_path,
                )))
            })
            .collect::<Vec<_>>()
    });
    let dataset_target_index = dataset_target_shapes.as_ref().map(|shapes| {
        let bounds: Vec<(f64, f64)> = shapes
            .iter()
            .map(|shape| shape.bounds.unwrap_or((f64::INFINITY, f64::NEG_INFINITY)))
            .collect();
        AreaXIntervalIndex::new(&bounds)
    });
    let mut output = Vec::new();
    let mut fill_work = 0usize;

    // Chart.js `_buildStackLine` looks source points up by their `x`, which on a
    // horizontal chart is the value (frame y), so its target is a line of its own that
    // `_segments` then fills against piece by piece along the index axis.
    // Chart.js `clipToIndexBounds`: the fill stays between the first and last index
    // pixels (category centres when the scale is offset).
    let index_bounds = match (index_position, spec.categories.len()) {
        (Some(position), count) if count > 0 => {
            let (a, b) = (position(0), position(count - 1));
            if a.is_finite() && b.is_finite() {
                (
                    a.min(b).max(frame.plot_left),
                    a.max(b).min(frame.plot_right),
                )
            } else {
                (frame.plot_left, frame.plot_right)
            }
        }
        _ => (frame.plot_left, frame.plot_right),
    };
    let stack_line = if transposed_stack {
        Some(transposed_stack_line(
            spec,
            frame,
            source_index,
            source_segments,
            offsets,
            index_position,
            geometry.stack_bottom.unwrap_or(frame.plot_right),
            work_limit,
        )?)
    } else {
        None
    };
    for segment in source_segments {
        if let Some(stack_line) = &stack_line {
            fill_work = emit_transposed_stack_fill(
                &mut output,
                frame,
                index_bounds,
                segment,
                stack_line,
                style,
                fill_work,
                work_limit,
            )?;
            continue;
        }
        if let (Some(target_shapes), Some(target_index)) =
            (&dataset_target_shapes, &dataset_target_index)
        {
            let source_points: Vec<AreaPoint> = segment.iter().map(|&(x, y, _)| (x, y)).collect();
            let source_shape = AreaLineShape::new(area_line_points(
                &source_points,
                style.source_interpolation,
                style.source_step,
                style.step_transposed,
                style.cap_area,
                style.source_path,
            ));
            if let Some((min_x, max_x)) = source_shape.bounds {
                let minimum_pair_work = source_shape.points.len().saturating_add(2);
                let remaining_work = work_limit.saturating_sub(fill_work);
                let max_overlaps = remaining_work / minimum_pair_work;
                let overlapping_targets = target_index
                    .overlapping_indices_limited(min_x, max_x, max_overlaps)
                    .map_err(|()| {
                        format!(
                            "Chart.js area fill work exceeds max_categorical_primitives limit {work_limit}"
                        )
                    })?;
                for target_index in overlapping_targets {
                    if let Some(target_shape) = target_shapes.get(target_index) {
                        fill_work = fill_work.saturating_add(
                            source_shape
                                .points
                                .len()
                                .saturating_add(target_shape.points.len()),
                        );
                        if fill_work > work_limit {
                            return Err(format!(
                                "Chart.js area fill work {fill_work} exceeds max_categorical_primitives limit {work_limit}"
                            ));
                        }
                        emit_dataset_area_shapes(&mut output, &source_shape, target_shape, style);
                    }
                }
            }
            continue;
        }

        let mut source_run = Vec::new();
        let mut target_run = Vec::new();
        for &(x, source_y, category) in segment {
            if let Some(target_y) = area_target_y(
                spec,
                frame,
                source_index,
                category,
                offsets,
                span_gap_targets,
                geometry.transposed_boundaries,
            ) {
                source_run.push((x, source_y));
                target_run.push((x, target_y));
            } else {
                emit_area_run(&mut output, &source_run, &target_run, style);
                source_run.clear();
                target_run.clear();
            }
        }
        emit_area_run(&mut output, &source_run, &target_run, style);
    }

    Ok(output)
}

/// Chart.js `_isBetween` with its default epsilon.
fn js_between(value: f64, start: f64, end: f64) -> bool {
    value >= start.min(end) - 1e-6 && value <= start.max(end) + 1e-6
}

/// Chart.js `_boundSegment` of one segment `[0, values.len())` with bounds
/// `start..end`: the `(start, end)` index pairs of its pieces. `None` is a point whose
/// coordinate is `undefined`.
fn js_bound_segment(values: &[Option<f64>], start: f64, end: f64) -> Vec<(usize, usize)> {
    let between = |value: Option<f64>, a: Option<f64>, b: Option<f64>| match (value, a, b) {
        (Some(value), Some(a), Some(b)) => js_between(value, a, b),
        _ => false,
    };
    let mut pieces = Vec::new();
    let mut sub_start: Option<usize> = None;
    let mut prev = 0usize;
    let mut prev_value: Option<f64> = None;
    for (i, &value) in values.iter().enumerate() {
        // JavaScript `undefined === undefined` also skips repeated undefined points.
        if value == prev_value {
            continue;
        }
        let inside = between(value, Some(start), Some(end));
        let start_is_before = between(Some(start), prev_value, value) && prev_value != Some(start);
        let end_is_before = value == Some(end) || between(Some(end), prev_value, value);
        if sub_start.is_none() && (inside || start_is_before) {
            sub_start = Some(if value == Some(start) { i } else { prev });
        }
        if let Some(from) = sub_start
            && (!inside || end_is_before)
        {
            pieces.push((from, i));
            sub_start = None;
        }
        prev = i;
        prev_value = value;
    }
    if let Some(from) = sub_start {
        pieces.push((from, values.len().saturating_sub(1)));
    }
    pieces
}

/// Chart.js `LineElement.interpolate` (linear) of one segment at `value` along x
/// (`along_x`) or y: one entry per piece, `None` where a piece ends on an undefined point.
fn js_interpolate(
    points: &[Option<AreaPoint>],
    value: f64,
    along_x: bool,
) -> Vec<Option<AreaPoint>> {
    let coordinate = |point: AreaPoint| if along_x { point.0 } else { point.1 };
    let values: Vec<Option<f64>> = points.iter().map(|point| point.map(coordinate)).collect();
    js_bound_segment(&values, value, value)
        .into_iter()
        .map(|(start, end)| {
            let p1 = points[start]?;
            if start == end {
                return Some(p1);
            }
            let p2 = points[end]?;
            let t = ((value - coordinate(p1)) / (coordinate(p2) - coordinate(p1))).abs();
            let x = p1.0 + (p2.0 - p1.0) * t;
            let y = p1.1 + (p2.1 - p1.1) * t;
            Some(if along_x { (value, y) } else { (x, value) })
        })
        .collect()
}

/// Chart.js `_buildStackLine` on a horizontal chart, in the transposed frame.
///
/// For each source point it walks the earlier lines on the same value scale, nearest
/// first, then a boundary line at `bottom` (`findPoint(line, point, 'x')`): a line that
/// does not reach the point's value is passed over, one that reaches it only at its
/// first point is postponed, and the first other match ends the walk unless it is that
/// line's last point.
#[allow(clippy::too_many_arguments)]
fn transposed_stack_line(
    spec: &ChartSpec,
    frame: &common::Frame,
    source_index: usize,
    source_segments: &[Vec<(f64, f64, usize)>],
    offsets: Option<&[Vec<(f64, f64)>]>,
    index_position: Option<&dyn Fn(usize) -> f64>,
    bottom: f64,
    work_limit: usize,
) -> Result<Vec<Option<AreaPoint>>, String> {
    let Some(source) = spec.series.get(source_index) else {
        return Ok(Vec::new());
    };
    let mut lines_below: Vec<Vec<Vec<AreaPoint>>> = (0..source_index)
        .rev()
        .filter(|&index| {
            spec.series.get(index).is_some_and(|series| {
                series.series_type == crate::ir::SeriesType::Line
                    && series.value_axis == source.value_axis
            })
        })
        .map(|index| {
            rendered_line_segments(spec, frame, index, offsets, index_position)
                .0
                .into_iter()
                .map(|segment| segment.iter().map(|&(x, y, _)| (x, y)).collect())
                .filter(|segment: &Vec<AreaPoint>| !segment.is_empty())
                .collect()
        })
        .collect();
    // `_createBoundaryLine({x: null, y: scale.bottom}, line)`: one line through the first
    // and last point of every source segment, moved to `bottom`.
    let boundary: Vec<AreaPoint> = source_segments
        .iter()
        .filter_map(|segment| Some([segment.first()?, segment.last()?]))
        .flat_map(|ends| ends.map(|&(_, y, _)| (bottom, y)))
        .collect();
    lines_below.push(vec![boundary]);
    // Every source point may scan every point of every line below it.
    let source_len: usize = source_segments.iter().map(Vec::len).sum();
    let below_len: usize = lines_below.iter().flatten().map(Vec::len).sum();
    let work = source_len.saturating_mul(below_len);
    if work > work_limit {
        return Err(format!(
            "Chart.js stack fill work {work} exceeds max_categorical_primitives limit {work_limit}"
        ));
    }
    let mut points = Vec::new();
    for &(_, value, _) in source_segments.iter().flatten() {
        let mut postponed = Vec::new();
        for line in &lines_below {
            let found: Vec<Option<AreaPoint>> = line
                .iter()
                .flat_map(|segment| {
                    let segment: Vec<Option<AreaPoint>> =
                        segment.iter().copied().map(Some).collect();
                    js_interpolate(&segment, value, false)
                })
                .collect();
            let point = match found.as_slice() {
                [] => continue,
                [Some(point)] => *point,
                // Chart.js returns an array of points here and pushes it as one point
                // whose `x` and `y` are undefined; that ends the walk.
                _ => {
                    points.push(None);
                    break;
                }
            };
            let mut first = false;
            let mut last = false;
            for segment in line {
                let (first_value, last_value) = (segment[0].1, segment[segment.len() - 1].1);
                if js_between(value, first_value, last_value) {
                    first = value == first_value;
                    last = value == last_value;
                    break;
                }
            }
            if first && last {
                continue;
            }
            if first {
                postponed.insert(0, Some(point));
            } else {
                points.push(Some(point));
                if !last {
                    break;
                }
            }
        }
        points.extend(postponed);
    }
    Ok(points)
}

/// Chart.js `_fill` of a `fill: "stack"` source segment on a horizontal chart, in the
/// transposed frame: `_segments` splits the stack line into pieces along the index axis
/// (frame x) and the source into the parts each piece covers; every part is the source
/// path, the piece walked backwards, closed, filled (nonzero) inside `clipBounds`, the
/// band between the two `_getEdge` edges. A piece that starts or ends on an undefined
/// point gets a NaN edge, an empty clip, and draws nothing. Returns the work done.
#[allow(clippy::too_many_arguments)]
fn emit_transposed_stack_fill(
    output: &mut Vec<Prim>,
    frame: &common::Frame,
    index_bounds: (f64, f64),
    segment: &[(f64, f64, usize)],
    stack_line: &[Option<AreaPoint>],
    style: AreaFillStyle,
    mut fill_work: usize,
    work_limit: usize,
) -> Result<usize, String> {
    let (Some(first), Some(last)) = (segment.first(), segment.last()) else {
        return Ok(fill_work);
    };
    let mut charge = |work: usize| {
        fill_work = fill_work.saturating_add(work);
        if fill_work > work_limit {
            Err(format!(
                "Chart.js area fill work {fill_work} exceeds max_categorical_primitives limit {work_limit}"
            ))
        } else {
            Ok(())
        }
    };
    let source_x: Vec<Option<f64>> = segment.iter().map(|&(x, _, _)| Some(x)).collect();
    let target_x: Vec<Option<f64>> = stack_line.iter().map(|point| point.map(|p| p.0)).collect();
    let interpolated_target = |x: f64| match js_interpolate(stack_line, x, true).as_slice() {
        // Several pieces make an array, and `lineTo` of `undefined` draws nothing.
        [Some(point)] => Some(*point),
        _ => None,
    };
    charge(stack_line.len())?;
    for (target_start, target_end) in js_bound_segment(&target_x, first.0, last.0) {
        // Splitting the source and the two lookups on the stack line scan both in full.
        charge(
            segment
                .len()
                .saturating_add(stack_line.len().saturating_mul(2)),
        )?;
        let (Some(piece_first), Some(piece_last)) =
            (stack_line[target_start], stack_line[target_end])
        else {
            continue;
        };
        let edge_start = first.0.max(piece_first.0);
        let edge_end = last.0.min(piece_last.0);
        // `clipBounds` clamps each edge to the dataset clip, then the index-bounds clip
        // (the chart area) applies.
        let clip_a = edge_start.max(frame.plot_left);
        let clip_b = edge_end.min(frame.plot_right);
        let low = clip_a.min(clip_b).max(index_bounds.0);
        let high = clip_a.max(clip_b).min(index_bounds.1);
        if low.partial_cmp(&high) != Some(std::cmp::Ordering::Less) {
            continue;
        }
        for (source_start, source_end) in js_bound_segment(&source_x, piece_first.0, piece_last.0) {
            charge(
                (source_end - source_start + 1).saturating_add(stack_line.len().saturating_mul(3)),
            )?;
            let source_points: Vec<AreaPoint> = segment[source_start..=source_end]
                .iter()
                .map(|&(x, y, _)| (x, y))
                .collect();
            let mut path = area_line_points(
                &source_points,
                style.source_interpolation,
                style.source_step,
                style.step_transposed,
                style.cap_area,
                style.source_path,
            );
            path.extend(interpolated_target(edge_end));
            path.extend(
                stack_line[target_start..=target_end]
                    .iter()
                    .rev()
                    .flatten()
                    .copied(),
            );
            path.extend(interpolated_target(edge_start));
            if path.len() < 3 {
                continue;
            }
            let mut d = String::new();
            for (index, (x, y)) in path.iter().enumerate() {
                let command = if index == 0 { "M" } else { " L" };
                let _ = write!(d, "{command} {} {}", fmt_num(*x), fmt_num(*y));
            }
            d.push_str(" Z");
            output.push(Prim::ClippedPath {
                d,
                fill: Some(style.above),
                stroke: None,
                stroke_width: 0.0,
                clip: Box::new(crate::scene::ClipRect {
                    x: low,
                    y: frame.plot_top,
                    w: high - low,
                    h: frame.plot_bottom - frame.plot_top,
                }),
            });
        }
    }
    Ok(fill_work)
}

fn area_target_y(
    spec: &ChartSpec,
    frame: &common::Frame,
    source_index: usize,
    category: usize,
    offsets: Option<&[Vec<(f64, f64)>]>,
    span_gap_targets: Option<&SpanGapCache>,
    transposed_boundaries: Option<(f64, f64)>,
) -> Option<f64> {
    let source = spec.series.get(source_index)?;
    let fill = source.area_fill.as_ref()?;
    if let Some((start, end)) = transposed_boundaries {
        match fill.target {
            AreaFillTarget::Start => return Some(start),
            AreaFillTarget::End => return Some(end),
            _ => {}
        }
    }
    match fill.target {
        AreaFillTarget::Origin => {
            let value = common::clip_base_value(0.0, &frame.ticks);
            Some(frame.ys.map(value))
        }
        AreaFillTarget::Start => Some(frame.plot_bottom),
        AreaFillTarget::End => Some(frame.plot_top),
        AreaFillTarget::Value(value) => {
            if !value.is_finite()
                || (value_axis_spec(spec, source.value_axis).scale_kind
                    == crate::ir::ScaleKind::Logarithmic
                    && value <= 0.0)
            {
                None
            } else {
                Some(frame.ys.map(common::clip_axis_value(value, &frame.ticks)))
            }
        }
        AreaFillTarget::Dataset(target_index) => cached_series_y_at(
            spec,
            frame,
            span_gap_targets,
            target_index,
            category,
            offsets,
        )
        .or_else(|| series_y_at(spec, frame, target_index, category, offsets)),
        AreaFillTarget::Stack => stack_target_y(
            spec,
            frame,
            source_index,
            category,
            span_gap_targets,
            offsets,
        ),
    }
}

/// span-gap / 欠損カテゴリ補間済みの系列 y 値を、系列ごとに初回参照時だけ計算して共有する
/// キャッシュ。Stack fill 専用で、1 回の描画では常に同じ `offsets` と組で使う。
pub(crate) type SpanGapCache = [OnceCell<Option<Vec<Option<f64>>>>];

pub(crate) fn new_span_gap_cache(spec: &ChartSpec) -> Vec<OnceCell<Option<Vec<Option<f64>>>>> {
    (0..spec.series.len()).map(|_| OnceCell::new()).collect()
}

fn span_gap_target_values(
    spec: &ChartSpec,
    frame: &common::Frame,
    series_index: usize,
    offsets: Option<&[Vec<(f64, f64)>]>,
) -> Option<Vec<Option<f64>>> {
    let series = spec.series.get(series_index)?;
    let absent = common::absent_categories(series);
    // A value-stacked line also passes over categories it has no datum for, so its
    // drawn (stacked) points are bridged there too.
    let span_gaps = series.span_gaps && own_offsets(spec, series_index, offsets).is_none();
    if series.series_type != crate::ir::SeriesType::Line || !(span_gaps || absent.contains(&true)) {
        return None;
    }
    let mut values: Vec<Option<f64>> = (0..spec.categories.len())
        .map(|category| series_y_at(spec, frame, series_index, category, offsets))
        .collect();
    if span_gaps {
        interpolate_span_gap_values(&mut values, series.step_mode);
    } else {
        interpolate_absent_values(&mut values, absent, series.step_mode);
    }
    Some(values)
}

/// Bridges runs of categories the dataset has no datum for (the line passes over them),
/// keeping explicit null gaps.
fn interpolate_absent_values(
    values: &mut [Option<f64>],
    absent: &[bool],
    step_mode: Option<crate::ir::StepMode>,
) {
    let mut previous: Option<(usize, f64)> = None;
    for index in 0..values.len() {
        let Some(current_y) = values[index] else {
            if !absent.get(index).copied().unwrap_or(false) {
                previous = None;
            }
            continue;
        };
        if let Some(previous) = previous {
            bridge_values(values, previous, (index, current_y), step_mode);
        }
        previous = Some((index, current_y));
    }
}

/// Fills the categories strictly between two drawn points the way Chart.js
/// `LineElement.interpolate` reads the target line for a fill: linear (`_pointInLine`) or,
/// for a stepped line, `_steppedInterpolation` (`before` takes the next value, `after`
/// the previous one, `middle` whichever half the category falls in).
fn bridge_values(
    values: &mut [Option<f64>],
    (previous_index, previous_y): (usize, f64),
    (index, current_y): (usize, f64),
    step_mode: Option<crate::ir::StepMode>,
) {
    use crate::ir::StepMode;
    let span = (index - previous_index) as f64;
    for (offset, value) in values[previous_index + 1..index].iter_mut().enumerate() {
        let ratio = (offset + 1) as f64 / span;
        *value = Some(match step_mode {
            None => previous_y + (current_y - previous_y) * ratio,
            Some(StepMode::Before) => current_y,
            Some(StepMode::After) => previous_y,
            Some(StepMode::Middle) if ratio < 0.5 => previous_y,
            Some(StepMode::Middle) => current_y,
        });
    }
}

fn cached_series_y_at(
    spec: &ChartSpec,
    frame: &common::Frame,
    cache: Option<&SpanGapCache>,
    series_index: usize,
    category: usize,
    offsets: Option<&[Vec<(f64, f64)>]>,
) -> Option<f64> {
    cache?
        .get(series_index)?
        .get_or_init(|| span_gap_target_values(spec, frame, series_index, offsets))
        .as_ref()?
        .get(category)
        .copied()
        .flatten()
}

fn stack_target_y(
    spec: &ChartSpec,
    frame: &common::Frame,
    source_index: usize,
    category: usize,
    span_gap_targets: Option<&SpanGapCache>,
    offsets: Option<&[Vec<(f64, f64)>]>,
) -> Option<f64> {
    let source_axis = spec.series.get(source_index)?.value_axis;
    let find_target = |index: usize| {
        let series = spec.series.get(index)?;
        // Chart.js looks for lines below only among those on the source's value scale.
        if series.series_type != crate::ir::SeriesType::Line || series.value_axis != source_axis {
            return None;
        }
        // Chart.js `getLinesBelow` takes the drawn (stacked) points of every earlier line,
        // whatever its stack; bars never bound the fill.
        cached_series_y_at(spec, frame, span_gap_targets, index, category, offsets)
            .or_else(|| series_y_at(spec, frame, index, category, offsets))
    };
    for index in (0..source_index).rev() {
        if let Some(y) = find_target(index) {
            return Some(y);
        }
    }
    Some(frame.plot_bottom)
}

fn series_y_at(
    spec: &ChartSpec,
    frame: &common::Frame,
    series_index: usize,
    category: usize,
    offsets: Option<&[Vec<(f64, f64)>]>,
) -> Option<f64> {
    let series = spec.series.get(series_index)?;
    if series.series_type != crate::ir::SeriesType::Line {
        return None;
    }
    let value = if let Some(offsets) = own_offsets(spec, series_index, offsets) {
        if !stacked_source_value_is_valid(spec, series, category) {
            return None;
        }
        offsets.get(series_index)?.get(category)?.1
    } else {
        series.values.get(category).copied()?
    };
    let axis = value_axis_spec(spec, series.value_axis);
    if !value.is_finite() || (axis.scale_kind == crate::ir::ScaleKind::Logarithmic && value <= 0.0)
    {
        return None;
    }
    // A fill target maps through its own value axis, which may differ from the source's.
    let (ticks, ys) = frame.value_axis_scale(series.value_axis);
    Some(plotted_pixel(series, value, ticks, ys))
}

fn interpolate_span_gap_values(values: &mut [Option<f64>], step_mode: Option<crate::ir::StepMode>) {
    let mut previous = None;
    for index in 0..values.len() {
        let Some(current_y) = values[index] else {
            continue;
        };
        if let Some(previous) = previous {
            bridge_values(values, previous, (index, current_y), step_mode);
        }
        previous = Some((index, current_y));
    }
}

fn emit_dataset_area_shapes(
    output: &mut Vec<Prim>,
    source: &AreaLineShape,
    target: &AreaLineShape,
    style: AreaFillStyle,
) {
    let mut current = None;
    for interval in area_intervals_between_shapes(source, target) {
        if style.above == style.below {
            append_colored_area_segment(
                output,
                &mut current,
                style.above,
                &interval.source,
                &interval.target,
            );
        } else {
            emit_colored_area_interval(output, &mut current, interval, style.above, style.below);
        }
    }
    flush_colored_area_run(output, &mut current);
}

fn emit_area_run(
    output: &mut Vec<Prim>,
    source_points: &[AreaPoint],
    target_points: &[AreaPoint],
    style: AreaFillStyle,
) {
    if style.preserve_singleton && source_points.len() == 1 && style.above == style.below {
        let (x, source_y) = source_points[0];
        let (_, target_y) = target_points[0];
        let d = format!(
            "M {} {} L {} {} L {} {} Z",
            fmt_num(x),
            fmt_num(source_y),
            fmt_num(x),
            fmt_num(target_y),
            fmt_num(x),
            fmt_num(target_y)
        );
        output.push(Prim::Path {
            d,
            fill: Some(style.above),
            stroke: None,
            stroke_width: 0.0,
        });
        return;
    }
    if source_points.len() < 2 || target_points.len() < 2 {
        return;
    }
    let source_shape = area_line_points(
        source_points,
        style.source_interpolation,
        style.source_step,
        style.step_transposed,
        style.cap_area,
        style.source_path,
    );
    let target_shape = area_line_points(
        target_points,
        style.target_interpolation,
        style.target_step,
        style.step_transposed,
        style.cap_area,
        style.target_path,
    );
    if style.above == style.below {
        if let Some(d) = area_path_between(&source_shape, &target_shape) {
            output.push(Prim::Path {
                d,
                fill: Some(style.above),
                stroke: None,
                stroke_width: 0.0,
            });
        }
        return;
    }

    let source_shape = AreaLineShape::new(source_shape);
    let target_shape = AreaLineShape::new(target_shape);
    // Partition both independently shaped lines at the union of their x coordinates. This
    // keeps curve samples and differing step modes aligned before checking for crossings.
    let mut colored_run = None;
    for interval in area_intervals_between_shapes(&source_shape, &target_shape) {
        emit_colored_area_interval(output, &mut colored_run, interval, style.above, style.below);
    }
    flush_colored_area_run(output, &mut colored_run);
}

#[allow(clippy::too_many_arguments)]
fn area_line_points(
    points: &[AreaPoint],
    interpolation: LineInterpolation,
    step_mode: Option<StepMode>,
    step_transposed: bool,
    cap_area: CapArea,
    path: AreaLinePath,
) -> Vec<AreaPoint> {
    if let Some(mode) = step_mode {
        return if step_transposed {
            transposed_step_points(points.iter().copied(), mode)
        } else {
            step_points(points.iter().copied(), mode)
        };
    }
    match interpolation {
        LineInterpolation::Linear => match path {
            AreaLinePath::Full => points.to_vec(),
            AreaLinePath::FastForward => chartjs_fast_path(points, false),
            AreaLinePath::FastReverse => {
                // Filler walks the target backwards; reversing a forward fast path
                // would use different column averages and extrema ordering.
                let mut shape = chartjs_fast_path(points, true);
                shape.reverse();
                shape
            }
        },
        LineInterpolation::CatmullRom { tension } => spline_samples(points, tension, cap_area),
        LineInterpolation::Monotone => {
            super::monotone::monotone_samples(points, AREA_CURVE_SAMPLES)
        }
        LineInterpolation::Vega(curve) => super::d3_curve::line_samples(points, curve),
    }
}

fn spline_samples(points: &[AreaPoint], tension: f64, cap_area: CapArea) -> Vec<AreaPoint> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut sampled = vec![points[0]];
    let controls = super::chartjs_spline::spline_controls(points, tension, Some(cap_area));
    for (index, &(cp1, cp2)) in controls.iter().enumerate() {
        for step in 1..=AREA_CURVE_SAMPLES {
            sampled.push(cubic_point(
                points[index],
                cp1,
                cp2,
                points[index + 1],
                step as f64 / AREA_CURVE_SAMPLES as f64,
            ));
        }
    }
    sampled
}

fn cubic_point(p0: AreaPoint, cp1: AreaPoint, cp2: AreaPoint, p1: AreaPoint, t: f64) -> AreaPoint {
    let one_minus_t = 1.0 - t;
    let a = one_minus_t * one_minus_t * one_minus_t;
    let b = 3.0 * one_minus_t * one_minus_t * t;
    let c = 3.0 * one_minus_t * t * t;
    let d = t * t * t;
    (
        a * p0.0 + b * cp1.0 + c * cp2.0 + d * p1.0,
        a * p0.1 + b * cp1.1 + c * cp2.1 + d * p1.1,
    )
}

fn area_points_have_monotonic_x(points: &[AreaPoint]) -> bool {
    points.windows(2).all(|pair| pair[0].0 <= pair[1].0)
}

fn first_area_segment_near_x(points: &[AreaPoint], x: f64) -> usize {
    points
        .partition_point(|point| point.0 <= x)
        .saturating_sub(1)
}

fn area_x_bounds(points: &[AreaPoint]) -> Option<(f64, f64)> {
    let &(first_x, _) = points.first()?;
    let (min_x, max_x) = points
        .iter()
        .fold((first_x, first_x), |(min_x, max_x), point| {
            (min_x.min(point.0), max_x.max(point.0))
        });
    Some((min_x, max_x))
}

fn area_intervals_between_shapes(
    source: &AreaLineShape,
    target: &AreaLineShape,
) -> Vec<AreaInterval> {
    let (Some((source_min, source_max)), Some((target_min, target_max))) =
        (source.bounds, target.bounds)
    else {
        return Vec::new();
    };
    let min_x = source_min.max(target_min);
    let max_x = source_max.min(target_max);
    if min_x >= max_x {
        return Vec::new();
    }

    if source.monotonic_x && target.monotonic_x {
        area_intervals_for_monotonic_x(source, target, min_x, max_x)
    } else {
        area_intervals_for_unordered_shapes(source, target, min_x, max_x)
    }
}

fn area_intervals_for_monotonic_x(
    source: &AreaLineShape,
    target: &AreaLineShape,
    min_x: f64,
    max_x: f64,
) -> Vec<AreaInterval> {
    let mut source_index = first_area_segment_near_x(&source.points, min_x);
    let mut target_index = first_area_segment_near_x(&target.points, min_x);
    let mut source_segment = next_area_segment_before_x(&source.points, &mut source_index, max_x);
    let mut target_segment = next_area_segment_before_x(&target.points, &mut target_index, max_x);
    let mut intervals = Vec::new();

    while let (Some(source_edge), Some(target_edge)) = (source_segment, target_segment) {
        let x0 = source_edge[0].0.max(target_edge[0].0);
        let x1 = source_edge[1].0.min(target_edge[1].0);
        if x0 < x1 {
            intervals.push(AreaInterval {
                source: [
                    point_on_segment(source_edge, x0),
                    point_on_segment(source_edge, x1),
                ],
                target: [
                    point_on_segment(target_edge, x0),
                    point_on_segment(target_edge, x1),
                ],
            });
        }

        if source_edge[1].0 <= target_edge[1].0 {
            source_segment = next_area_segment_before_x(&source.points, &mut source_index, max_x);
        }
        if target_edge[1].0 <= source_edge[1].0 {
            target_segment = next_area_segment_before_x(&target.points, &mut target_index, max_x);
        }
    }
    intervals
}

fn area_intervals_for_unordered_shapes(
    source: &AreaLineShape,
    target: &AreaLineShape,
    min_x: f64,
    max_x: f64,
) -> Vec<AreaInterval> {
    let source_indices = source.overlapping_edge_indices(min_x, max_x);
    let target_indices = target.overlapping_edge_indices(min_x, max_x);
    let mut xs = vec![min_x, max_x];
    for edge in source_indices
        .iter()
        .map(|&index| source.edge_points(index))
        .chain(
            target_indices
                .iter()
                .map(|&index| target.edge_points(index)),
        )
    {
        for x in [edge[0].0, edge[1].0] {
            if x > min_x && x < max_x {
                xs.push(x);
            }
        }
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| *a == *b);

    let source_starts = unordered_edge_starts(source, &source_indices);
    let target_starts = unordered_edge_starts(target, &target_indices);
    let mut source_start_index = 0;
    let mut target_start_index = 0;
    let mut active_source = BinaryHeap::new();
    let mut active_target = BinaryHeap::new();
    let mut intervals = Vec::new();

    // x 区間ごとに全線分を再走査せず、元の順で最初の有効線分を選ぶ。
    for pair in xs.windows(2) {
        let [x0, x1] = [pair[0], pair[1]];
        let source_segment = active_unordered_segment(
            source,
            &source_starts,
            &mut source_start_index,
            &mut active_source,
            x0,
        );
        let target_segment = active_unordered_segment(
            target,
            &target_starts,
            &mut target_start_index,
            &mut active_target,
            x0,
        );
        if let (Some(source_segment), Some(target_segment)) = (source_segment, target_segment) {
            intervals.push(AreaInterval {
                source: [
                    point_on_segment(source_segment, x0),
                    point_on_segment(source_segment, x1),
                ],
                target: [
                    point_on_segment(target_segment, x0),
                    point_on_segment(target_segment, x1),
                ],
            });
        }
    }
    intervals
}

fn unordered_edge_starts(shape: &AreaLineShape, indices: &[usize]) -> Vec<(f64, usize)> {
    let mut starts: Vec<(f64, usize)> = indices
        .iter()
        .map(|&index| (shape.edge_bounds(index).0, index))
        .collect();
    starts.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    starts
}

fn active_unordered_segment(
    shape: &AreaLineShape,
    starts: &[(f64, usize)],
    start_index: &mut usize,
    active: &mut BinaryHeap<Reverse<usize>>,
    x: f64,
) -> Option<[AreaPoint; 2]> {
    while starts
        .get(*start_index)
        .is_some_and(|(start, _)| *start <= x)
    {
        active.push(Reverse(starts[*start_index].1));
        *start_index += 1;
    }
    while let Some(Reverse(index)) = active.peek().copied() {
        if shape.edge_bounds(index).1 <= x {
            active.pop();
        } else {
            break;
        }
    }
    let index = active.peek()?.0;
    Some(shape.edge_points(index))
}

fn next_area_segment_before_x(
    points: &[AreaPoint],
    index: &mut usize,
    max_x: f64,
) -> Option<[AreaPoint; 2]> {
    while *index + 1 < points.len() {
        let segment = [points[*index], points[*index + 1]];
        if segment[0].0 >= max_x {
            return None;
        }
        *index += 1;
        if segment[0].0 < segment[1].0 {
            return Some(segment);
        }
    }
    None
}

fn point_on_segment(segment: [AreaPoint; 2], x: f64) -> AreaPoint {
    let [start, end] = segment;
    let ratio = (x - start.0) / (end.0 - start.0);
    (x, start.1 + (end.1 - start.1) * ratio)
}

fn emit_colored_area_interval(
    output: &mut Vec<Prim>,
    current: &mut Option<ColoredAreaRun>,
    interval: AreaInterval,
    above: crate::ir::Color,
    below: crate::ir::Color,
) {
    let [source_start, source_end] = interval.source;
    let [target_start, target_end] = interval.target;
    let delta_start = source_start.1 - target_start.1;
    let delta_end = source_end.1 - target_end.1;
    if delta_start == 0.0 && delta_end == 0.0 {
        return;
    }
    if (delta_start < 0.0 && delta_end > 0.0) || (delta_start > 0.0 && delta_end < 0.0) {
        let ratio = delta_start / (delta_start - delta_end);
        let crossing = (
            source_start.0 + (source_end.0 - source_start.0) * ratio,
            source_start.1 + (source_end.1 - source_start.1) * ratio,
        );
        let first_color = if delta_start < 0.0 { above } else { below };
        let second_color = if delta_end < 0.0 { above } else { below };
        append_colored_area_segment(
            output,
            current,
            first_color,
            &[source_start, crossing],
            &[target_start, crossing],
        );
        append_colored_area_segment(
            output,
            current,
            second_color,
            &[crossing, source_end],
            &[crossing, target_end],
        );
    } else {
        let color = if delta_start + delta_end < 0.0 {
            above
        } else {
            below
        };
        append_colored_area_segment(
            output,
            current,
            color,
            &[source_start, source_end],
            &[target_start, target_end],
        );
    }
}

fn append_colored_area_segment(
    output: &mut Vec<Prim>,
    current: &mut Option<ColoredAreaRun>,
    color: crate::ir::Color,
    source: &[AreaPoint; 2],
    target: &[AreaPoint; 2],
) {
    let disconnected = current.as_ref().is_some_and(|run| {
        run.color != color
            || run.source.last().is_none_or(|point| point.0 != source[0].0)
            || run.target.last().is_none_or(|point| point.0 != target[0].0)
    });
    if disconnected {
        flush_colored_area_run(output, current);
    }
    match current {
        Some(run) => {
            if run.source.last() != Some(&source[0]) || run.target.last() != Some(&target[0]) {
                run.source.push(source[0]);
                run.target.push(target[0]);
            }
            if run.source.last() != Some(&source[1]) || run.target.last() != Some(&target[1]) {
                run.source.push(source[1]);
                run.target.push(target[1]);
            }
        }
        None => {
            *current = Some(ColoredAreaRun {
                color,
                source: source.to_vec(),
                target: target.to_vec(),
            });
        }
    }
}

fn flush_colored_area_run(output: &mut Vec<Prim>, current: &mut Option<ColoredAreaRun>) {
    let Some(run) = current.take() else {
        return;
    };
    if let Some(d) = area_path_between(&run.source, &run.target) {
        output.push(Prim::Path {
            d,
            fill: Some(run.color),
            stroke: None,
            stroke_width: 0.0,
        });
    }
}

fn area_path_between(source: &[(f64, f64)], target: &[(f64, f64)]) -> Option<String> {
    if source.len() < 2 || target.len() < 2 {
        return None;
    }
    let mut d = String::new();
    for (index, &(x, y)) in source.iter().enumerate() {
        let command = if index == 0 { 'M' } else { 'L' };
        write!(d, "{command} {} {} ", fmt_num(x), fmt_num(y)).unwrap();
    }
    if target.iter().all(|(_, y)| *y == target[0].1) {
        let (last_x, last_y) = target[target.len() - 1];
        let (first_x, first_y) = target[0];
        write!(
            d,
            "L {} {} L {} {} ",
            fmt_num(last_x),
            fmt_num(last_y),
            fmt_num(first_x),
            fmt_num(first_y)
        )
        .unwrap();
    } else {
        for &(x, y) in target.iter().rev() {
            write!(d, "L {} {} ", fmt_num(x), fmt_num(y)).unwrap();
        }
    }
    write!(d, "Z").unwrap();
    Some(d)
}

#[derive(Clone, Copy)]
struct TrailVertex {
    x: f64,
    y: f64,
    half_width: f64,
}

/// Build one closed outline around a variable-width polyline. Consecutive duplicate
/// coordinates collapse to the widest point; every join is bounded by a 4× miter limit.
fn trail_outline_path(segment: &[(f64, f64, usize)], widths: &[f64]) -> Option<String> {
    let mut vertices = Vec::<TrailVertex>::with_capacity(segment.len());
    for &(x, y, index) in segment {
        let width = *widths.get(index)?;
        if !x.is_finite() || !y.is_finite() || !width.is_finite() || width <= 0.0 {
            return None;
        }
        if let Some(last) = vertices.last_mut()
            && last.x == x
            && last.y == y
        {
            last.half_width = last.half_width.max(width / 2.0);
            continue;
        }
        vertices.push(TrailVertex {
            x,
            y,
            half_width: width / 2.0,
        });
    }
    if vertices.len() < 2 {
        return None;
    }

    let mut normals = Vec::with_capacity(vertices.len() - 1);
    for edge in vertices.windows(2) {
        let dx = edge[1].x - edge[0].x;
        let dy = edge[1].y - edge[0].y;
        let length = dx.hypot(dy);
        if !length.is_finite() || length == 0.0 {
            return None;
        }
        normals.push((-dy / length, dx / length));
    }

    let side_points = |side: f64| {
        let mut points = Vec::with_capacity(vertices.len() + 2);
        let first = vertices[0];
        points.push((
            first.x + normals[0].0 * first.half_width * side,
            first.y + normals[0].1 * first.half_width * side,
        ));
        for index in 1..vertices.len() - 1 {
            let point = vertices[index];
            let previous = normals[index - 1];
            let next = normals[index];
            let sum = (previous.0 + next.0, previous.1 + next.1);
            let sum_length = sum.0.hypot(sum.1);
            let miter = if sum_length > f64::EPSILON {
                (sum.0 / sum_length, sum.1 / sum_length)
            } else {
                (f64::NAN, f64::NAN)
            };
            let denominator = miter.0 * next.0 + miter.1 * next.1;
            let miter_length = point.half_width / denominator;
            if denominator.is_finite()
                && denominator.abs() > 1e-9
                && miter_length.is_finite()
                && miter_length.abs() <= point.half_width * 4.0
            {
                points.push((
                    point.x + miter.0 * miter_length * side,
                    point.y + miter.1 * miter_length * side,
                ));
            } else {
                // A bevel uses both incident edge offsets and cannot extend without bound.
                points.push((
                    point.x + previous.0 * point.half_width * side,
                    point.y + previous.1 * point.half_width * side,
                ));
                points.push((
                    point.x + next.0 * point.half_width * side,
                    point.y + next.1 * point.half_width * side,
                ));
            }
        }
        let last = *vertices.last().expect("at least two trail vertices");
        let normal = *normals.last().expect("at least one trail edge");
        points.push((
            last.x + normal.0 * last.half_width * side,
            last.y + normal.1 * last.half_width * side,
        ));
        points
    };

    let left = side_points(1.0);
    let right = side_points(-1.0);
    let mut d = String::new();
    write!(d, "M {} {} ", fmt_num(left[0].0), fmt_num(left[0].1)).unwrap();
    for &(x, y) in left.iter().skip(1).chain(right.iter().rev()) {
        write!(d, "L {} {} ", fmt_num(x), fmt_num(y)).unwrap();
    }
    d.push('Z');
    Some(d)
}

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    build_checked_with_limits(spec, m, &crate::guard::InputLimits::default())
        .expect("line chart layout failed")
}

pub(crate) fn build_checked_with_limits(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    let base_frame = common::compute(spec, m);
    let stacked = matches!(spec.kind, ChartKind::Line { stacked: true, .. });
    let is_trail = matches!(spec.kind, ChartKind::Trail);
    // 積み上げは各カテゴリの累積値を共有するため、系列ごとの間引きは行わない。
    // 欠損値の線描画上の扱いはChartKindの設定に従い、累積計算では0として扱う。
    // 複数系列を独立に間引くと x 位置がずれてスタックが破綻するため意図的にスキップする。
    let offsets = stacked.then(|| stack_offsets(spec));

    let mut items: Vec<Prim> = Vec::new();
    common::draw_frame(&mut items, spec, &base_frame, m);
    let datasets_start = items.len();
    let span_gap_cache = new_span_gap_cache(spec);
    let layered_overlays = matches!(
        spec.kind,
        ChartKind::Line {
            layered_overlays: true,
            implicit_stacks: false,
            ..
        }
    );
    let mut layered_lines: Vec<Prim> = Vec::new();
    let mut layered_points: Vec<Prim> = Vec::new();
    let mut label_targets = Vec::new();

    // Whether some value on a value axis lies past its hard bounds, per axis, computed on
    // first use by a filled dataset.
    let mut values_escape: std::collections::HashMap<usize, bool> =
        std::collections::HashMap::new();
    for (si, ser) in spec.series.iter().enumerate() {
        // Datasets the scale does not stack keep their own values (Chart.js `isStacked`).
        let own = own_offsets(spec, si, offsets.as_deref());
        // Each series maps through its own value axis.
        let frame = base_frame.for_value_axis(ser.value_axis);
        let is_log =
            spec.value_axis(ser.value_axis).scale_kind == crate::ir::ScaleKind::Logarithmic;
        // 有効点列: (x, y, 元カテゴリインデックス)。欠損・非有限値を除外。
        // 対数y軸では非正値も欠損(gap)として扱う: chart.js は log 軸上の非正値を
        // "skip" 点としてマーカー・線分の描画から除外する(値自体は IR には保持する)。
        // ドメイン計算(log_value_domain)では負値は無視されるが、0 は無視されない:
        // 0 の存在は記録され、正値もあれば下限が 1 桁下がる(例: [0, 30] → [3, 30])。
        // この挙動は実測(tools/ で node chart.js 実行して確認)に合わせている。
        // 元インデックスはラベル lookup と gap 検出に使う。
        // The index is that of the value: a path may visit one category several times.
        let valid: Vec<(f64, f64, usize)> = (0..ser.expected_values(spec.categories.len()))
            .filter_map(|i| {
                // A trail also breaks where its size is missing.
                if is_trail && ser.trail_widths_slice().get(i).is_some_and(|w| w.is_nan()) {
                    return None;
                }
                let x = common::line_x(spec, &frame, ser.category_of(i));
                if let Some(offsets) = own {
                    if !stacked_source_value_is_valid(spec, ser, i) {
                        return None;
                    }
                    Some((
                        x,
                        plotted_pixel(ser, offsets[si][i].1, &frame.ticks, &frame.ys),
                        i,
                    ))
                } else {
                    let v = ser.values.get(i).copied()?;
                    if !v.is_finite() {
                        return None;
                    }
                    if is_log && v <= 0.0 {
                        return None;
                    }
                    Some((x, plotted_pixel(ser, v, &frame.ticks, &frame.ys), i))
                }
            })
            .collect();

        // 元インデックスが連続しない箇所でセグメントを分割する。
        // chart.js の spanGaps=false デフォルトと同じ「欠損で線が途切れる」挙動。
        // 間引きは cat を保持したまま各セグメントへ適用するため、cat を含めて分割する
        // （間引き後に cat で再分割すると全点が gap 扱いになり線が消えるため、再分割しない）。
        let segments = split_paths(
            segments_for_valid_points(&valid, ser.span_gaps, common::absent_categories(ser)),
            ser,
        );

        // デシメーション判定は系列全体の点数で（gap 分割の前後で一貫）。
        // 各セグメントを個別に間引き、line はその結果から直接描く（再分割しない）。
        // 積み上げ area は必ずスキップする: 系列ごとに独立に間引くと生存する x 位置が
        // 系列間でずれ、帯(near/far)が食い違って壊れるため(このコメント直上の comment 参照)。
        let plot_width = frame.plot_right - frame.plot_left;
        let dec = if stacked {
            None
        } else {
            crate::layout::decimate::resolve(&spec.decimation, plot_width, valid.len())
        };
        let decimated = dec.is_some();
        let segments: Vec<Vec<(f64, f64, usize)>> = if let Some((algo, samples)) = dec {
            // samples はセグメント長で按分される（decimate_segments）。これにより gap で
            // 多数セグメントに割れた LTTB 系列でも合計が samples+3×セグメント数 以下に収まる
            // （min-max は samples を無視し占有ピクセル列数で自己制限）。
            crate::layout::decimate::decimate_segments(&segments, algo, samples)
        } else {
            segments
        };
        // area/marker/label 用に間引き後の点列へ差し替え（Chart.js dataset.data 差し替えモデル）。
        // cat は維持するため、ラベルの ser.values[cat] 参照は引き続き正しい。
        let valid: Vec<(f64, f64, usize)> = segments.iter().flatten().copied().collect();

        let fill_start = items.len();
        // area(背面): 線と同じくセグメント単位で 1 つずつ閉多角形を描く。
        // gap を跨いだ塗り(線は途切れているのに塗りは繋がる)を防ぐ。
        // 非 null / 非 gap 系列では segments が 1 本のため、旧「valid 全体で 1 多角形」
        // 経路と同一のパスデータを出力する(バイト不変)。
        if ser.area {
            if ser.area_fill.is_some() {
                items.extend(chartjs_area_fill_primitives(
                    spec,
                    &frame,
                    si,
                    &segments,
                    offsets.as_deref(),
                    decimated,
                    limits.max_categorical_primitives,
                    &span_gap_cache,
                    FillGeometry::default(),
                )?);
            } else {
                let baseline_y = frame.ys.map(common::clip_base_value(0.0, &frame.ticks));
                for seg in &segments {
                    if seg.is_empty() {
                        continue;
                    }
                    if let (LineInterpolation::Vega(curve), None) =
                        (ser.interpolation, ser.step_mode)
                    {
                        // d3's area runs the curve along both edges (Vega `interpolate`).
                        let top: Vec<(f64, f64)> = seg.iter().map(|&(x, y, _)| (x, y)).collect();
                        let bottom: Vec<(f64, f64)> = seg
                            .iter()
                            .map(|&(x, _, cat)| {
                                let base = own.map_or(baseline_y, |offsets| {
                                    frame.ys.map(common::clip_base_value(
                                        offsets[si][cat].0,
                                        &frame.ticks,
                                    ))
                                });
                                (x, base)
                            })
                            .collect();
                        let piece = Prim::Path {
                            d: super::d3_curve::area_path(&top, &bottom, curve),
                            fill: Some(ser.fill_at(0)),
                            stroke: None,
                            stroke_width: 0.0,
                        };
                        items.push(common::with_gradient(piece, ser));
                        continue;
                    }
                    let mut d = String::new();
                    let (first_x, last_x) = match area_points(seg, ser.step_mode) {
                        AreaPoints::Borrowed(points) => {
                            append_area_points(&mut d, points.iter().map(|&(x, y, _)| (x, y)))
                        }
                        AreaPoints::Stepped(points) => append_area_points(&mut d, points),
                    };
                    if let Some(offsets) = own {
                        // far 辺(area_points 経由)と同じ step_mode を near 辺にも適用する。
                        // 揃えないと Before/After/Middle で上下辺の形状が食い違う
                        // (現行 parser は stacked area に step_mode を設定しないため到達不能だが、
                        // 公開 IR は Line{stacked:true} と Series::step_mode を併用できる)。
                        let near_points: Vec<(f64, f64)> = seg
                            .iter()
                            .map(|&(x, _, cat)| {
                                (
                                    x,
                                    frame.ys.map(common::clip_base_value(
                                        offsets[si][cat].0,
                                        &frame.ticks,
                                    )),
                                )
                            })
                            .collect();
                        let near_points = match ser.step_mode {
                            Some(step_mode) => step_points(near_points.into_iter(), step_mode),
                            None => near_points,
                        };
                        for &(near_x, near_y) in near_points.iter().rev() {
                            write!(d, "L {} {} ", fmt_num(near_x), fmt_num(near_y)).unwrap();
                        }
                        write!(d, "Z").unwrap();
                    } else {
                        write!(
                            d,
                            "L {} {} L {} {} Z",
                            fmt_num(last_x),
                            fmt_num(baseline_y),
                            fmt_num(first_x),
                            fmt_num(baseline_y)
                        )
                        .unwrap();
                    }
                    let piece = Prim::Path {
                        d,
                        fill: Some(ser.fill_at(0)),
                        stroke: None,
                        stroke_width: 0.0,
                    };
                    items.push(common::with_gradient(piece, ser));
                }
            }
        }

        let line_start = items.len();
        // 線: セグメントごとに描く(gap で線が途切れる)。間引き済みセグメントから直接描画する。
        let line_style = ser.line_style.as_ref();
        let show_line = line_style.is_none_or(|style| style.show_line);
        let border_dash = line_style.map_or(&[][..], |style| style.border_dash.as_slice());
        let border_dash_offset = line_style.map_or(0.0, |style| style.border_dash_offset);
        let (dx, dy) = line_style.map_or((0.0, 0.0), |style| style.offset);
        let ends = window_ends(spec, &frame, ser, &segments, own.is_none() && !decimated);
        for (seg_index, seg) in segments.iter().enumerate() {
            if is_trail {
                if let Some(d) = trail_outline_path(seg, ser.trail_widths_slice()) {
                    let piece = Prim::Path {
                        d,
                        fill: Some(ser.fill_at(0)),
                        stroke: None,
                        stroke_width: 0.0,
                    };
                    items.push(common::with_gradient(piece, ser));
                }
                continue;
            }
            let (xy, skip_start, skip_end) = ends.extend(
                seg_index,
                segments.len(),
                seg.iter().map(|&(x, y, _)| (x + dx, y + dy)).collect(),
            );
            // The points drawn; the curve's control points also see those around them.
            let drawn = &xy[skip_start..xy.len() - skip_end];
            if !show_line || drawn.len() < 2 {
                continue;
            }
            if let Some(step_mode) = ser.step_mode {
                let points = step_points(drawn.iter().copied(), step_mode);
                if !border_dash.is_empty() {
                    items.push(Prim::StyledPolyline {
                        points,
                        stroke: ser.stroke_at(0),
                        stroke_width: ser.stroke_width,
                        dash: border_dash.to_vec(),
                        dash_offset: border_dash_offset,
                    });
                    continue;
                }
                items.push(Prim::Polyline {
                    points,
                    stroke: ser.stroke_at(0),
                    stroke_width: ser.stroke_width,
                });
                continue;
            }
            if !border_dash.is_empty() {
                match ser.interpolation {
                    crate::ir::LineInterpolation::Linear => {
                        items.push(Prim::StyledPolyline {
                            points: drawn.to_vec(),
                            stroke: ser.stroke_at(0),
                            stroke_width: ser.stroke_width,
                            dash: border_dash.to_vec(),
                            dash_offset: border_dash_offset,
                        });
                    }
                    crate::ir::LineInterpolation::CatmullRom { tension } => {
                        items.push(Prim::StyledPath {
                            d: spline_path_between(&xy, tension, &frame, skip_start, skip_end),
                            stroke: ser.stroke_at(0),
                            stroke_width: ser.stroke_width,
                            dash: border_dash.to_vec(),
                            dash_offset: border_dash_offset,
                        });
                    }
                    crate::ir::LineInterpolation::Monotone => {
                        items.push(Prim::StyledPath {
                            d: monotone_path(&xy),
                            stroke: ser.stroke_at(0),
                            stroke_width: ser.stroke_width,
                            dash: border_dash.to_vec(),
                            dash_offset: border_dash_offset,
                        });
                    }
                    crate::ir::LineInterpolation::Vega(curve) => {
                        items.push(Prim::StyledPath {
                            d: super::d3_curve::line_path(&xy, curve),
                            stroke: ser.stroke_at(0),
                            stroke_width: ser.stroke_width,
                            dash: border_dash.to_vec(),
                            dash_offset: border_dash_offset,
                        });
                    }
                }
                continue;
            }
            match ser.interpolation {
                crate::ir::LineInterpolation::Linear => {
                    // Chart.js の高速パスはデータ decimation と独立している。
                    // stepped/dash/曲線は上の専用経路へ進み、他 DSL は従来どおり。
                    let xy = if chartjs_fast_path_enabled(ser, decimated) {
                        chartjs_fast_path(drawn, false)
                    } else {
                        drawn.to_vec()
                    };
                    items.push(Prim::Polyline {
                        points: xy,
                        stroke: ser.stroke_at(0),
                        stroke_width: ser.stroke_width,
                    });
                }
                crate::ir::LineInterpolation::CatmullRom { tension } => {
                    let d = spline_path_between(&xy, tension, &frame, skip_start, skip_end);
                    items.push(Prim::Path {
                        d,
                        fill: None,
                        stroke: Some(ser.stroke_at(0)),
                        stroke_width: ser.stroke_width,
                    });
                }
                crate::ir::LineInterpolation::Monotone => {
                    items.push(Prim::Path {
                        d: monotone_path(&xy),
                        fill: None,
                        stroke: Some(ser.stroke_at(0)),
                        stroke_width: ser.stroke_width,
                    });
                }
                crate::ir::LineInterpolation::Vega(curve) => {
                    items.push(Prim::StyledPath {
                        d: super::d3_curve::line_path(&xy, curve),
                        stroke: ser.stroke_at(0),
                        stroke_width: ser.stroke_width,
                        dash: Vec::new(),
                        dash_offset: 0.0,
                    });
                }
            }
        }

        if let Some(fill) = line_style.and_then(|style| style.fill) {
            fill_lines(&mut items, line_start, fill);
        }

        if series_clip(ser).is_some() {
            // `apply_dataset_clip` cuts the whole dataset, caps included.
            common::wrap_line_cap_join(&mut items, line_start, line_style.map(|style| &**style));
        } else {
            let clip = common::chartjs_default_clip_rect(
                (
                    frame.plot_left,
                    frame.plot_top,
                    frame.plot_right,
                    frame.plot_bottom,
                ),
                &spec.x_axis,
                spec.value_axis(ser.value_axis),
                false,
                common::chartjs_line_overflow(ser, ser.values.len()),
            );
            common::wrap_line_cap_join_clipped(
                &mut items,
                line_start,
                line_style.map(|style| &**style),
                clip,
            );
        }
        let point_start = items.len();
        // マーカー。threshold 超過で間引いた場合、線として描かれる(≥2点)セグメントの帯マーカーは
        // 既定で抑制する。ただし showLine=false では点が唯一の表現なので間引き後の点を描画する。
        // 単点セグメント(gap で孤立し線にならない点)もマーカーが唯一の表現なので描画し、空チャート化を防ぐ。
        // pointRadius 明示時は全ての間引き後の点を描画する。
        // 非間引き時は従来どおり全点を MARKER_R で描画(バイト不変。segments を平坦化すると valid と
        // 同順・同内容)。
        // A Vega-Lite point overlay has its own color; Chart.js points follow the stroke.
        let marker_color = ser.point_fill.unwrap_or_else(|| ser.stroke_at(0));
        let chartjs_points = line_style.is_some_and(|style| style.chartjs);
        if !is_trail {
            for seg in &segments {
                for &(cx, cy, cat) in seg {
                    if is_absent(ser, cat) {
                        continue;
                    }
                    // Chart.js `pointRadius` arrays give each point its own radius.
                    let r = match (decimated, ser.marker_radius_at(cat)) {
                        (_, Some(r)) if r > 0.0 => r,
                        (_, Some(_)) => continue,
                        (false, None) => MARKER_R,
                        (true, None) if !show_line => MARKER_R,
                        // 間引き既定: 線になる(≥2点)なら帯を抑制、単点(孤立点)は描画。
                        (true, None) if seg.len() < 2 => MARKER_R,
                        (true, None) => continue,
                    };
                    if series_clip(ser).is_some() {
                        // Chart.js `PointElement.draw`: a point whose hover-sized marker
                        // misses the chart area is skipped, whatever the dataset clip.
                        let margin = super::common::chartjs_point_size(ser, cat) / 2.0;
                        if !(cx > frame.plot_left - margin
                            && cx < frame.plot_right + margin
                            && cy > frame.plot_top - margin
                            && cy < frame.plot_bottom + margin)
                        {
                            continue;
                        }
                    } else {
                        let plot_y = own
                            .as_ref()
                            .map(|offsets| offsets[si][cat].1)
                            .or_else(|| ser.values.get(cat).copied());
                        if !plot_y
                            .is_some_and(|value| common::axis_value_in_bounds(value, &frame.ticks))
                        {
                            continue;
                        }
                    }
                    // Chart.js points take their own fill, outline and shape; other
                    // frontends draw a solid marker in the line's color.
                    let style = ser.marker_style_at(cat);
                    if chartjs_points {
                        common::chartjs_point_marker(
                            &mut items,
                            cx,
                            cy,
                            r,
                            ser.marker_fill_at(cat),
                            ser.marker_stroke_at(cat),
                            ser.marker_border_width_at(cat),
                            style,
                            ser.marker_rotation_at(cat),
                        );
                    } else {
                        common::dataset_point_marker(
                            &mut items,
                            cx,
                            cy,
                            r,
                            marker_color,
                            marker_color,
                            0.0,
                            style,
                        );
                    }
                }
            }
        }

        // A fill reaching a target past a hard value bound (another dataset, or a stacked
        // total) escapes the chart area even when this dataset stays inside it.
        let fill_may_escape = series_clip(ser).is_some()
            && line_start > fill_start
            && fill_may_escape(
                spec,
                &base_frame,
                &frame,
                ser,
                own.is_some(),
                &mut values_escape,
            );
        let (line_start, point_start) = apply_dataset_clip(
            &mut items,
            DatasetDrawRange {
                fill_start,
                line_start,
                point_start,
                separate_points: layered_overlays,
            },
            ser,
            &frame,
            &valid,
            show_line,
            fill_may_escape,
            ends.draws(),
        );

        // chartjs-plugin-datalabels labels sit on the point marker (`point` positioner) and
        // are drawn after every dataset.
        if ser.data_label.is_some() {
            label_targets.extend(valid.iter().filter_map(|&(x, _, index)| {
                let radius = ser.marker_radius_at(index).unwrap_or(MARKER_R).max(0.0);
                // Out-of-range points keep their label where the point would be.
                let value = match own {
                    Some(offsets) => offsets[si][index].1,
                    None => ser.values[index],
                };
                let y = super::datalabels::unclipped_pixel(frame.ys.map(value), spec.height)?;
                Some(super::datalabels::LabelTarget {
                    series: si,
                    index,
                    geometry: super::datalabels::LabelGeometry::Point { x, y, radius },
                })
            }));
        }
        if layered_overlays {
            layered_points.extend(items.drain(point_start..));
            layered_lines.extend(items.drain(line_start..));
        }
    }
    // Vega-Lite overlays are layers: every area, then every line, then every point.
    items.extend(layered_lines);
    items.extend(layered_points);
    let datasets_end = items.len();
    items.extend(super::datalabels::draw(
        spec,
        &label_targets,
        super::datalabels::Area {
            left: base_frame.plot_left,
            top: base_frame.plot_top,
            right: base_frame.plot_right,
            bottom: base_frame.plot_bottom,
        },
        m,
    ));
    super::chartjs_annotation::draw_vertical(spec, &base_frame, m).insert_into(
        &mut items,
        datasets_start,
        datasets_end,
    );

    Ok(Scene {
        width: base_frame.scene_width,
        height: base_frame.scene_height,
        items,
    })
}

/// The value to map to a pixel for `series`. A clipped Chart.js dataset (`DatasetClip`)
/// keeps values outside the axis range and is cut at its clip rectangle; other series clamp
/// them to the axis edge.
fn plotted_value(series: &crate::ir::Series, value: f64, ticks: &crate::scale::NiceTicks) -> f64 {
    if series_clip(series).is_some() {
        // Limited after mapping, in pixels (`plotted_pixel`), so log axes keep the
        // value's true position.
        return value;
    }
    common::clip_axis_value(value, ticks)
}

/// Chart.js `Scale.getPixelForDecimal` keeps pixels in the canvas's 16-bit range.
const CHARTJS_PIXEL_LIMIT: (f64, f64) = (-32768.0, 32767.0);

/// Fill the shapes that the lines from `start` on enclose, each below its own line.
fn fill_lines(items: &mut Vec<Prim>, start: usize, fill: Color) {
    let lines = items.split_off(start);
    for line in lines {
        let shape = match &line {
            Prim::Polyline { points, .. } | Prim::StyledPolyline { points, .. } => {
                let mut d = String::new();
                for (index, &(x, y)) in points.iter().enumerate() {
                    let command = if index == 0 { "M" } else { " L" };
                    write!(d, "{command} {} {}", fmt_num(x), fmt_num(y)).unwrap();
                }
                Some(d)
            }
            Prim::Path { d, .. } | Prim::StyledPath { d, .. } => Some(d.clone()),
            _ => None,
        };
        items.extend(shape.map(|d| Prim::Path {
            d,
            fill: Some(fill),
            stroke: None,
            stroke_width: 0.0,
        }));
        items.push(line);
    }
}

/// The pixel of `value` for `series`: [`plotted_value`] mapped through `ys`. A clipped
/// Chart.js dataset's pixel is limited to the 16-bit range like `getPixelForDecimal`, which
/// bends the segment toward a far-out value the way Chart.js draws it.
pub(super) fn plotted_pixel(
    series: &crate::ir::Series,
    value: f64,
    ticks: &crate::scale::NiceTicks,
    ys: &crate::scale::ValueScale,
) -> f64 {
    if series_clip(series).is_none() {
        return ys.map(plotted_value(series, value, ticks));
    }
    let pixel = ys.map_unfloored(value);
    // An overflowing mapping (±inf) still lands on the limit; NaN stays NaN.
    if !pixel.is_nan() {
        pixel.clamp(CHARTJS_PIXEL_LIMIT.0, CHARTJS_PIXEL_LIMIT.1)
    } else {
        pixel
    }
}

pub(super) fn series_clip(series: &crate::ir::Series) -> Option<crate::ir::DatasetClip> {
    series.line_style.as_ref().and_then(|style| style.clip)
}

/// Where one dataset's primitives start in the item list: its fill, then its line and points.
pub(super) struct DatasetDrawRange {
    pub fill_start: usize,
    pub line_start: usize,
    pub point_start: usize,
    /// Vega-style layered overlays move lines and points to separate layers afterwards, so
    /// each gets its own clip group.
    pub separate_points: bool,
}

/// Cuts a clipped Chart.js dataset at its clip rectangle (`getDatasetClipArea`): the line
/// and points at the dataset clip, the fill at the chart area within it (the filler's
/// `clipBounds`). A default clip is only emitted when some geometry reaches past it, so
/// datasets inside their area keep plain primitives. A NaN side hides the dataset, as the
/// canvas ignores a NaN clip rectangle and clips everything away.
/// The canvas default `miterLimit`: a miter join longer than this many half widths is beveled.
const CANVAS_MITER_LIMIT: f64 = 10.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_dataset_clip(
    items: &mut Vec<Prim>,
    range: DatasetDrawRange,
    series: &crate::ir::Series,
    frame: &common::Frame,
    points: &[(f64, f64, usize)],
    show_line: bool,
    fill_may_escape: bool,
    // The line runs on past the points to neighbors outside a category window.
    line_leaves: bool,
) -> (usize, usize) {
    let Some(clip) = series_clip(series) else {
        return (range.line_start, range.point_start);
    };
    let mut line_start = range.line_start;
    let mut point_start = range.point_start;
    let overflow = super::common::chartjs_line_overflow(series, series.values.len());
    let side = |side: crate::ir::ClipSide, edge: f64, outward: f64, canvas: f64| match side {
        crate::ir::ClipSide::Overflow => edge + outward * overflow,
        crate::ir::ClipSide::Pixels(pixels) => edge + outward * pixels,
        crate::ir::ClipSide::Off => canvas,
    };
    let left = side(clip.left, frame.plot_left, -1.0, 0.0);
    let top = side(clip.top, frame.plot_top, -1.0, 0.0);
    let right = side(clip.right, frame.plot_right, 1.0, frame.scene_width);
    let bottom = side(clip.bottom, frame.plot_bottom, 1.0, frame.scene_height);
    let hidden = ![left, top, right, bottom]
        .iter()
        .all(|edge| edge.is_finite());
    let rect = |left: f64, top: f64, right: f64, bottom: f64| {
        if hidden {
            ClipRect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            }
        } else {
            ClipRect {
                x: left,
                y: top,
                w: (right - left).max(0.0),
                h: (bottom - top).max(0.0),
            }
        }
    };
    let line_half = if show_line {
        chartjs_line_width(series) / 2.0
    } else {
        0.0
    };
    // How far the stroke reaches around each point: half the line width, or a miter join's
    // tip at a sharp corner (up to the canvas default `miterLimit` of 10 half widths).
    let miter = series
        .line_style
        .as_ref()
        .is_none_or(|style| style.join == crate::ir::LineJoin::Miter);
    // A square cap's corners sit half a width past the end and half a width to the side.
    let square_cap = series
        .line_style
        .as_ref()
        .is_some_and(|style| style.cap == crate::ir::LineCap::Square);
    // Gaps end segments at interior points too, so a square cap counts at every point.
    // Step corners are right-angle miter joins, which reach √2 half widths diagonally.
    let base_reach = if square_cap || series.step_mode.is_some() {
        line_half * std::f64::consts::SQRT_2
    } else {
        line_half
    };
    let line_reach = |position: usize| -> f64 {
        if !miter || line_half == 0.0 || position == 0 || position + 1 >= points.len() {
            return base_reach;
        }
        let (bx, by, _) = points[position];
        let (ax, ay, _) = points[position - 1];
        let (cx, cy, _) = points[position + 1];
        let (ux, uy) = (ax - bx, ay - by);
        let (vx, vy) = (cx - bx, cy - by);
        let lengths = ux.hypot(uy) * vx.hypot(vy);
        if lengths <= 0.0 || !lengths.is_finite() {
            return base_reach;
        }
        let cos = ((ux * vx + uy * vy) / lengths).clamp(-1.0, 1.0);
        let ratio = 1.0 / ((1.0 - cos) / 2.0).sqrt();
        if ratio.is_finite() && ratio <= CANVAS_MITER_LIMIT {
            base_reach.max(line_half * ratio)
        } else {
            base_reach
        }
    };
    let reaches_past = |left: f64, top: f64, right: f64, bottom: f64, with_extent: bool| {
        points.iter().enumerate().any(|(position, &(x, y, index))| {
            let extent = if with_extent {
                let radius = series.marker_radius_at(index).unwrap_or(MARKER_R).max(0.0);
                line_reach(position)
                    .max(radius + series.marker_border_width_at(index).max(0.0) / 2.0)
            } else {
                0.0
            };
            // Rounding may put a point on the edge a hair outside it.
            const EPS: f64 = 1e-6;
            x - extent < left - EPS
                || x + extent > right + EPS
                || y - extent < top - EPS
                || y + extent > bottom + EPS
        })
    };
    let must_clip = clip.explicit || hidden;
    // A curve bulges past its points by an amount the point test cannot see, so a curved
    // line is always cut at its clip rectangle like Chart.js does.
    let curve = series.step_mode.is_none()
        && match series.interpolation {
            LineInterpolation::Linear => false,
            LineInterpolation::CatmullRom { tension } => tension != 0.0,
            LineInterpolation::Monotone | LineInterpolation::Vega(_) => true,
        };
    if items.len() > range.line_start
        && (must_clip
            || (curve && show_line)
            || (line_leaves && show_line)
            || reaches_past(left, top, right, bottom, true))
    {
        let group = |children: Vec<Prim>| Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: Some(Box::new(rect(left, top, right, bottom))),
            children,
        };
        if range.separate_points {
            let points: Vec<Prim> = items.drain(range.point_start..).collect();
            let lines: Vec<Prim> = items.drain(range.line_start..).collect();
            if !lines.is_empty() {
                items.push(group(lines));
            }
            point_start = items.len();
            if !points.is_empty() {
                items.push(group(points));
            }
        } else {
            let children: Vec<Prim> = items.drain(range.line_start..).collect();
            items.push(group(children));
            point_start = items.len();
        }
    }
    if range.line_start > range.fill_start {
        let (fill_left, fill_top) = (left.max(frame.plot_left), top.max(frame.plot_top));
        let (fill_right, fill_bottom) =
            (right.min(frame.plot_right), bottom.min(frame.plot_bottom));
        if must_clip
            || fill_may_escape
            || curve
            || reaches_past(
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
                false,
            )
        {
            let children: Vec<Prim> = items.drain(range.fill_start..range.line_start).collect();
            // The fill collapses into one group, which shifts the line and points back.
            let removed = children.len() - 1;
            line_start -= removed;
            point_start -= removed;
            items.insert(
                range.fill_start,
                Prim::Group {
                    translate_x: 0.0,
                    translate_y: 0.0,
                    clip: Some(Box::new(rect(fill_left, fill_top, fill_right, fill_bottom))),
                    children,
                },
            );
        }
    }
    (line_start, point_start)
}

/// Whether a clipped Chart.js dataset's fill can reach past the chart area although its
/// own points stay inside: its target (another dataset, a stacked total or a value) lies
/// past a hard value bound. `values_escape` caches, per value axis, whether some value
/// lies past that axis's bounds.
pub(super) fn fill_may_escape(
    spec: &ChartSpec,
    base_frame: &common::Frame,
    frame: &common::Frame,
    ser: &crate::ir::Series,
    stacked: bool,
    values_escape: &mut std::collections::HashMap<usize, bool>,
) -> bool {
    // Whether some value mapped through `axis` lies past its hard bounds.
    let mut axis_escapes = |axis_index: usize| {
        let axis = spec.value_axis(axis_index);
        let hard =
            axis.min.is_some() || axis.max.is_some() || axis.ticks.min_set || axis.ticks.max_set;
        hard && *values_escape.entry(axis_index).or_insert_with(|| {
            let axis_frame = base_frame.for_value_axis(axis_index);
            let (low, high) = (axis_frame.ticks.min, axis_frame.ticks.max);
            spec.series
                .iter()
                .filter(|other| other.value_axis == axis_index)
                .flat_map(|other| other.values.iter())
                .any(|&v| v.is_finite() && (v < low || v > high))
        })
    };
    let source_axis = spec.value_axis(ser.value_axis);
    let source_hard = source_axis.min.is_some()
        || source_axis.max.is_some()
        || source_axis.ticks.min_set
        || source_axis.ticks.max_set;
    let target = ser.area_fill.as_ref().map(|fill| &fill.target);
    (source_hard && stacked)
        || axis_escapes(ser.value_axis)
        || match target {
            // A target dataset maps through its own value axis.
            Some(AreaFillTarget::Dataset(index)) => spec
                .series
                .get(*index)
                .is_some_and(|target| axis_escapes(target.value_axis)),
            Some(AreaFillTarget::Value(value)) => {
                source_hard && (*value < frame.ticks.min || *value > frame.ticks.max)
            }
            _ => false,
        }
}

/// Width of a Chart.js dataset's line (`borderWidth`).
fn chartjs_line_width(series: &crate::ir::Series) -> f64 {
    series
        .line_style
        .as_ref()
        .and_then(|style| style.line_width)
        .unwrap_or(series.stroke_width)
        .max(0.0)
}

/// Points a Chart.js line draws or bends with past a category `min`/`max` window, for the
/// first and last of its segments.
#[derive(Default)]
struct WindowEnds {
    /// Before the window, outermost first: the point the line starts from and, ahead of
    /// it, the neighbor that only shapes its curve.
    lead: Vec<(f64, f64)>,
    /// How many `lead` points are drawn (the rest only shape the curve).
    lead_drawn: usize,
    /// After the window: the neighbor that only bends the curve toward it.
    trail: Vec<(f64, f64)>,
}

impl WindowEnds {
    /// `xy` of segment `index` of `count` with the window's ends around it, and how many
    /// points at each end only shape the curve.
    fn extend(
        &self,
        index: usize,
        count: usize,
        xy: Vec<(f64, f64)>,
    ) -> (Vec<(f64, f64)>, usize, usize) {
        let lead: &[(f64, f64)] = if index == 0 { &self.lead } else { &[] };
        let trail: &[(f64, f64)] = if index + 1 == count { &self.trail } else { &[] };
        if lead.is_empty() && trail.is_empty() {
            return (xy, 0, 0);
        }
        let skip_start = lead.len() - if index == 0 { self.lead_drawn } else { 0 };
        let skip_end = trail.len();
        let mut out = Vec::with_capacity(lead.len() + xy.len() + trail.len());
        out.extend_from_slice(lead);
        out.extend(xy);
        out.extend_from_slice(trail);
        (out, skip_start, skip_end)
    }

    fn draws(&self) -> bool {
        self.lead_drawn > 0
    }
}

/// The [`WindowEnds`] of a clipped Chart.js line on a category window.
/// `_getStartAndCountOfVisiblePoints` starts the line at the point before `min` and ends it
/// at `max`; `_updateBezierControlPoints` shapes the curve with every point, so the
/// neighbors past both ends bend it. Monotone curves, stacked or
/// decimated lines and curved fills keep their window-only shape.
fn window_ends(
    spec: &ChartSpec,
    frame: &common::Frame,
    series: &crate::ir::Series,
    segments: &[Vec<(f64, f64, usize)>],
    plain: bool,
) -> WindowEnds {
    let none = WindowEnds::default();
    let Some(context) = series
        .line_style
        .as_ref()
        .and_then(|style| style.window_context.as_deref())
    else {
        return none;
    };
    let curved = match series.interpolation {
        LineInterpolation::Linear => false,
        LineInterpolation::CatmullRom { tension } => tension != 0.0 && series.step_mode.is_none(),
        _ => return none,
    };
    if !plain
        || series_clip(series).is_none()
        || !matches!(spec.x_positions, crate::ir::XPositions::Category)
        || (curved && series.area)
    {
        return none;
    }
    let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
        return none;
    };
    let n = spec.categories.len();
    if n == 0 {
        return none;
    }
    let x0 = common::line_x(spec, frame, 0);
    let step = if n >= 2 {
        common::line_x(spec, frame, 1) - x0
    } else if spec.x_axis.band_padding.reverse {
        frame.plot_left - frame.plot_right
    } else {
        frame.plot_right - frame.plot_left
    };
    let is_log = spec.value_axis(series.value_axis).scale_kind == crate::ir::ScaleKind::Logarithmic;
    let point = |offset: f64, value: f64| -> Option<(f64, f64)> {
        (value.is_finite() && !(is_log && value <= 0.0)).then(|| {
            (
                x0 + offset * step,
                plotted_pixel(series, value, &frame.ticks, &frame.ys),
            )
        })
    };
    let span = series.span_gaps;
    let mut ends = WindowEnds::default();
    // Before the window: the line starts at the point just before `min`. On a first
    // render the dataset options are not resolved yet, so `spanGaps` never moves that
    // start back past a null; it only lets the curve see the defined points beyond.
    // A category with no datum at all (object data that skips it) has no Chart.js point:
    // the line runs past it, so it neither starts the line nor breaks it.
    let absent_in = |flags: &[bool], index: usize| flags.get(index).copied().unwrap_or(false);
    let window_absent = series
        .line_style
        .as_ref()
        .map(|style| style.absent_categories.as_slice())
        .unwrap_or_default();
    let starts_window = first
        .first()
        .is_some_and(|&(_, _, index)| (0..index).all(|i| absent_in(window_absent, i)));
    if starts_window || span {
        let before = context.before.len();
        let present_before = || {
            context
                .before
                .iter()
                .enumerate()
                .rev()
                .filter(|&(index, _)| !absent_in(&context.before_absent, index))
        };
        let start_defined = present_before()
            .next()
            .is_some_and(|(index, &value)| point(index as f64 - before as f64, value).is_some());
        let wanted = usize::from(start_defined) + usize::from(curved);
        let defined: Vec<(f64, f64)> = present_before()
            .map(|(index, &value)| point(index as f64 - before as f64, value))
            .take_while(|p| span || p.is_some())
            .flatten()
            .take(wanted)
            .collect();
        ends.lead_drawn = usize::from(start_defined);
        ends.lead = defined.into_iter().rev().collect();
    }
    // After the window: the line ends at `max`, and a curve bends toward the next point.
    let ends_window = last
        .last()
        .is_some_and(|&(_, _, index)| (index + 1..n).all(|i| absent_in(window_absent, i)));
    if curved && (ends_window || span) {
        ends.trail = context
            .after
            .iter()
            .enumerate()
            .filter(|&(index, _)| !absent_in(&context.after_absent, index))
            .map(|(index, &value)| point((n + index) as f64, value))
            .take_while(|p| span || p.is_some())
            .flatten()
            .take(1)
            .collect();
    }
    ends
}

/// [`spline_path`] from `xy[skip_start]` to `xy[len - 1 - skip_end]`, with the control
/// points shaped by the points outside that range too.
fn spline_path_between(
    xy: &[(f64, f64)],
    tension: f64,
    frame: &Frame,
    skip_start: usize,
    skip_end: usize,
) -> String {
    if skip_start == 0 && skip_end == 0 {
        return spline_path(xy, tension, frame);
    }
    super::chartjs_spline::spline_path_between(
        xy,
        tension,
        Some(CapArea::new(
            frame.plot_left,
            frame.plot_right,
            frame.plot_top,
            frame.plot_bottom,
        )),
        skip_start..xy.len() - skip_end,
    )
}

/// A Chart.js `tension` curve, its control points capped to the plot area.
fn spline_path(xy: &[(f64, f64)], tension: f64, frame: &Frame) -> String {
    super::chartjs_spline::spline_path(
        xy,
        tension,
        Some(CapArea::new(
            frame.plot_left,
            frame.plot_right,
            frame.plot_top,
            frame.plot_bottom,
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;
    use crate::layout::common;
    use crate::text::TextMeasurer;

    #[test]
    fn stack_fill_targets_bridge_absent_categories_but_not_nulls() {
        let parse = |second: &str| {
            chartjs::parse(
                &format!(
                    r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[
                      {{"data":{second}}},
                      {{"data":[10,10,10],"fill":"stack"}}
                    ]}},"options":{{"scales":{{"y":{{"min":0}}}}}}}}"#
                ),
                false,
            )
            .unwrap()
        };
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let sparse = parse(r#"[{"x":"a","y":5},{"x":"c","y":5}]"#);
        let frame = common::compute(&sparse, &m);
        let cache = new_span_gap_cache(&sparse);
        let bridged = stack_target_y(&sparse, &frame, 1, 1, Some(&cache), None).unwrap();
        let level = series_y_at(&sparse, &frame, 0, 0, None).unwrap();
        assert!((bridged - level).abs() < 1e-9, "{bridged} vs {level}");

        let nulls = parse(r#"[5,null,5]"#);
        let frame = common::compute(&nulls, &m);
        let cache = new_span_gap_cache(&nulls);
        let target = stack_target_y(&nulls, &frame, 1, 1, Some(&cache), None).unwrap();
        assert_eq!(target, frame.plot_bottom);
    }

    #[test]
    fn datasets_on_an_unstacked_scale_keep_their_own_values() {
        // `y1` stacks, `y` does not: a `y` dataset keeps its null gaps, its spanGaps
        // bridge and its own range, like on a chart that stacks nothing.
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
              {"data":[2,null,2],"spanGaps":true},
              {"data":[5,5,5],"fill":"stack"},
              {"data":[1,2,3],"yAxisID":"y1"},
              {"data":[1,1,1],"yAxisID":"y1"}]},
              "options":{"scales":{"y":{"stacked":false,"min":0,"max":10},
                "y1":{"stacked":true,"position":"right"}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let offsets = stack_offsets(&spec);
        let cache = new_span_gap_cache(&spec);
        let target = stack_target_y(&spec, &frame, 1, 1, Some(&cache), Some(&offsets)).unwrap();
        assert!((target - frame.ys.map(2.0)).abs() < 1e-9, "{target}");
        assert_eq!(series_y_at(&spec, &frame, 0, 1, Some(&offsets)), None);
        // `y1` still stacks: the second line sits on the first.
        let top = series_y_at(&spec, &frame, 3, 2, Some(&offsets)).unwrap();
        let y1 = frame.for_value_axis(1);
        assert!((top - y1.ys.map(4.0)).abs() < 1e-9, "{top}");

        // An unstacked scale with no value keeps its suggested range (Chart.js 10..20).
        let empty = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
              {"data":[null,null]},{"data":[3,4],"yAxisID":"y1"},{"data":[1,2],"yAxisID":"y1"}]},
              "options":{"scales":{"y":{"stacked":false,"suggestedMin":10,"suggestedMax":20},
                "y1":{"stacked":true,"position":"right"}}}}"#,
            false,
        )
        .unwrap();
        let (min, max) = common::value_domain_on(&empty, empty.value_axis(0), 0);
        assert_eq!((min, max), (10.0, 20.0));

        // Scatter points on an unstacked scale keep their own range (Chart.js 100..200).
        let points = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
              {"data":[1,2,3],"yAxisID":"y1"},{"data":[1,1,1],"yAxisID":"y1"},
              {"type":"scatter","data":[{"x":"a","y":100},{"x":"b","y":200}]}]},
              "options":{"scales":{"y":{"stacked":false},
                "y1":{"stacked":true,"position":"right"}}}}"#,
            false,
        )
        .unwrap();
        let axis = points.series[2].value_axis;
        let (min, max) = common::value_domain_on(&points, points.value_axis(axis), axis);
        assert_eq!((min, max), (100.0, 200.0));
    }

    #[test]
    fn value_stacked_fill_targets_bridge_absent_categories_on_drawn_line() {
        // Chart.js: lower line drawn a(5) → c(9) passes b at 7; the stack fill above
        // bounds there instead of dropping to the plot bottom.
        let render = |lower: &str| {
            let spec = chartjs::parse(
                &format!(
                    r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[
                      {{"data":{lower}}},
                      {{"data":[2,2,2],"fill":"stack"}}
                    ]}},"options":{{"scales":{{"y":{{"stacked":true,"min":0,"max":12}}}}}}}}"#
                ),
                false,
            )
            .unwrap();
            let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
            let frame = common::compute(&spec, &m);
            let offsets = stack_offsets(&spec);
            let cache = new_span_gap_cache(&spec);
            let target = stack_target_y(&spec, &frame, 1, 1, Some(&cache), Some(&offsets));
            (target, frame)
        };
        let (target, frame) = render(r#"[{"x":"a","y":5},{"x":"c","y":9}]"#);
        assert!(
            (target.unwrap() - frame.ys.map(7.0)).abs() < 1e-9,
            "{target:?}"
        );
        let (target, frame) = render("[5,null,9]");
        assert_eq!(target, Some(frame.plot_bottom));
    }

    #[test]
    fn value_stacked_sparse_fill_targets_are_bridged_once_per_series() {
        // Lower line only at the two ends, upper line at every category: each lookup must
        // reuse the per-series bridged values instead of rescanning the gap (O(C²)).
        const N: usize = 20_000;
        let labels = (0..N)
            .map(|i| format!("\"c{i}\""))
            .collect::<Vec<_>>()
            .join(",");
        let upper = vec!["1"; N].join(",");
        let spec = chartjs::parse(
            &format!(
                r#"{{"type":"line","data":{{"labels":[{labels}],"datasets":[
                  {{"data":[{{"x":"c0","y":0}},{{"x":"c{last}","y":10}}]}},
                  {{"data":[{upper}],"fill":"stack"}}
                ]}},"options":{{"scales":{{"y":{{"stacked":true,"min":0,"max":12}}}}}}}}"#,
                last = N - 1
            ),
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let offsets = stack_offsets(&spec);
        let cache = new_span_gap_cache(&spec);
        let started = std::time::Instant::now();
        let targets: Vec<f64> = (0..N)
            .map(|category| {
                stack_target_y(&spec, &frame, 1, category, Some(&cache), Some(&offsets)).unwrap()
            })
            .collect();
        let middle = frame.ys.map(10.0 * (N / 2) as f64 / (N - 1) as f64);
        assert!((targets[N / 2] - middle).abs() < 1e-6);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn stack_fill_targets_bridge_stepped_lines_like_chartjs_interpolate() {
        // Chart.js `_steppedInterpolation`: before → next point, after → previous point,
        // middle → the nearer half. Categories a..e, points at a (5) and e (9).
        let parse = |mode: &str| {
            chartjs::parse(
                &format!(
                    r#"{{"type":"line","data":{{"labels":["a","b","c","d","e"],"datasets":[
                      {{"data":[{{"x":"a","y":5}},{{"x":"e","y":9}}],"stepped":"{mode}"}},
                      {{"data":[10,10,10,10,10],"fill":"stack","stepped":"{mode}"}}
                    ]}},"options":{{"scales":{{"y":{{"min":0,"max":12}}}}}}}}"#
                ),
                false,
            )
            .unwrap()
        };
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        for (mode, expected) in [
            ("before", [9.0, 9.0, 9.0]),
            ("after", [5.0, 5.0, 5.0]),
            ("middle", [5.0, 9.0, 9.0]),
        ] {
            let spec = parse(mode);
            let frame = common::compute(&spec, &m);
            let cache = new_span_gap_cache(&spec);
            for (category, value) in (1..4).zip(expected) {
                let target = stack_target_y(&spec, &frame, 1, category, Some(&cache), None);
                let want = frame.ys.map(value);
                assert!(
                    (target.unwrap() - want).abs() < 1e-9,
                    "{mode} category {category}: {target:?} vs {want}"
                );
            }
        }
    }

    #[test]
    fn fast_path_matches_chartjs_451_recorded_coordinates() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            cases: Vec<Case>,
        }
        #[derive(serde::Deserialize)]
        struct Case {
            name: String,
            points: Vec<(f64, f64)>,
            path: Vec<(f64, f64)>,
            #[serde(default)]
            reverse: bool,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../../tools/chartjs-compat/line-path-fixture.json"
        ))
        .unwrap();
        for case in fixture.cases {
            let actual = chartjs_fast_path(&case.points, case.reverse);
            assert_eq!(actual.len(), case.path.len(), "{}", case.name);
            // serde_json's decimal parser can round a recorded JS average by one ulp.
            // This tolerance is far below SVG's 0.01px coordinate precision.
            for (actual, expected) in actual.iter().zip(&case.path) {
                assert!(
                    (actual.0 - expected.0).abs() < 1e-12 && (actual.1 - expected.1).abs() < 1e-12,
                    "{}: {actual:?} != {expected:?}",
                    case.name
                );
            }
        }
    }

    fn pts_for(json: &str) -> Vec<crate::layout::scatter::PointBox> {
        let spec = chartjs::parse(json, false).unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        line_points(&spec, &frame)
    }

    /// Builds the scene with dataset clip groups flattened: curved lines always sit in one.
    fn scene_for(json: &str) -> Scene {
        let spec = chartjs::parse(json, false).unwrap();
        let mut scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        scene.items = flatten_clip_groups(scene.items);
        scene
    }

    fn flatten_clip_groups(items: Vec<Prim>) -> Vec<Prim> {
        items
            .into_iter()
            .flat_map(|item| match item {
                Prim::Group {
                    clip: Some(_),
                    children,
                    ..
                } => flatten_clip_groups(children),
                other => vec![other],
            })
            .collect()
    }

    fn trail_spec_for(json: &str) -> ChartSpec {
        crate::frontend::vegalite::parse(json, true).unwrap()
    }

    fn trail_scene_for(json: &str) -> Scene {
        let spec = trail_spec_for(json);
        build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
    }

    fn value_label_positions(scene: &Scene) -> Vec<(String, f64, f64)> {
        scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::StyledText(text) if text.content == "13" || text.content == "-17" => {
                    Some((text.content.clone(), text.x, text.y))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn line_data_labels_clear_custom_marker_radius() {
        let scene = scene_for(
            r#"{"type":"line","data":{"labels":["a","b"],
               "datasets":[{"data":[13,-17],"pointRadius":20}]},
               "options":{"plugins":{"datalabels":{"display":true,"textAlign":"center",
                 "anchor":"end","align":"end"}}}}"#,
        );
        let markers: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Circle { cx, cy, r, .. } => Some((*cx, *cy, *r)),
                _ => None,
            })
            .collect();
        let labels = value_label_positions(&scene);

        assert_eq!(labels.len(), 2);
        assert_eq!(markers.len(), 2);
        for (_, x, y) in labels {
            let (_, marker_y, marker_r) = markers
                .iter()
                .find(|(marker_x, _, _)| (*marker_x - x).abs() < 1e-9)
                .expect("value label must align with a marker");
            assert_eq!(*marker_r, 20.0);
            // anchor end sits on the marker's top edge; align end moves the frame
            // (12px line height 1.2 plus 4px padding) up by the 4px offset.
            let expected = marker_y - marker_r - 4.0 - (14.4 + 8.0) / 2.0;
            assert!(
                (y - expected).abs() < 1e-9,
                "label y {y}, expected {expected}"
            );
        }
    }

    #[test]
    fn line_data_label_offsets_preserve_default_and_nonpositive_marker_radius() {
        let json = |point_radius: &str| {
            format!(
                r#"{{"type":"line","data":{{"labels":["a","b"],"datasets":[{{"data":[13,-17]{point_radius}}}]}},"options":{{"plugins":{{"datalabels":{{"display":true}}}}}}}}"#
            )
        };
        let expected = value_label_positions(&scene_for(&json("")));
        for point_radius in [
            r#","pointRadius":null"#,
            r#","pointRadius":0"#,
            r#","pointRadius":-5"#,
        ] {
            assert_eq!(
                value_label_positions(&scene_for(&json(point_radius))),
                expected,
                "pointRadius {point_radius} must retain the default label offset"
            );
        }
    }

    #[test]
    fn line_points_count_is_series_times_categories() {
        let ps = pts_for(
            r#"{"type":"line","data":{"labels":["a","b","c","d","e","f","g"],
               "datasets":[{"data":[1,2,3,4,5,6,7]},{"data":[7,6,5,4,3,2,1]}]}}"#,
        );
        assert_eq!(ps.len(), 14);
        for p in &ps {
            assert_eq!(p.kind, "line");
        }
    }

    /// 実機バグ回帰テスト: `build()` は対数y軸で値0を欠損(gap)として扱いマーカー・
    /// 線分を描かないが、model 幾何用の `line_points()` はこの skip をミラーしておらず
    /// 値0の点も emit していた。model の geometry.elements が実際の描画シーンと
    /// 食い違う(自動レビュー指摘)。
    #[test]
    fn line_points_skips_non_positive_values_on_logarithmic_y_axis() {
        let ps = pts_for(
            r#"{"type":"line","data":{"labels":["a","b","c","d"],
               "datasets":[{"data":[-5,0,10,20]}]},
               "options":{"scales":{"y":{"type":"logarithmic"}}}}"#,
        );
        assert_eq!(ps.len(), 2, "非正値は欠損として skip されるべき");
        assert!(ps.iter().all(|p| p.index >= 2));
    }

    #[test]
    fn stacked_mixed_stack_fill_ignores_bars_below() {
        // Chart.js getLinesBelow only looks at earlier lines, so bar 10 + line 20 in one
        // stack fills from the scale bottom up to the line at 30.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],
               "datasets":[
                 {"data":[10,10],"stack":"s"},
                 {"type":"line","data":[20,20],"stack":"s","fill":"stack"}
               ]},
               "options":{"scales":{"y":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let offsets = stack_offsets(&spec);
        assert_eq!(offsets[1][0], (10.0, 30.0));
        assert_eq!(
            stack_target_y(&spec, &frame, 1, 0, None, Some(&offsets)),
            Some(frame.plot_bottom)
        );
    }

    #[test]
    fn series_y_at_skips_invalid_stacked_source_values() {
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10,null,-5]}]},
               "options":{"scales":{"y":{"type":"logarithmic","stacked":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let offsets = stack_offsets(&spec);

        assert!(series_y_at(&spec, &frame, 0, 0, Some(&offsets)).is_some());
        assert!(series_y_at(&spec, &frame, 0, 1, Some(&offsets)).is_none());
        assert!(series_y_at(&spec, &frame, 0, 2, Some(&offsets)).is_none());
    }

    #[test]
    fn layered_overlays_keep_stacked_missing_values_as_gaps() {
        let mut spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10,null,5]}]},
               "options":{"scales":{"y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();
        if let ChartKind::Line {
            layered_overlays, ..
        } = &mut spec.kind
        {
            *layered_overlays = true;
        }
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let offsets = stack_offsets(&spec);

        assert!(series_y_at(&spec, &frame, 0, 0, Some(&offsets)).is_some());
        assert!(series_y_at(&spec, &frame, 0, 1, Some(&offsets)).is_none());
    }

    #[test]
    fn line_points_report_the_vega_lite_overlay_radius() {
        let spec = crate::frontend::vegalite::parse(
            r#"{"data":{"values":[{"x":"2024-01-01","y":1},{"x":"2024-02-01","y":2}]},
               "mark":{"type":"line","point":true},
               "encoding":{"x":{"field":"x","type":"temporal"},
                           "y":{"field":"y","type":"quantitative"}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let points = line_points(&spec, &frame);
        assert_eq!(points.len(), 2);
        for point in points {
            assert!((point.r - 30f64.sqrt() / 2.0).abs() < 1e-12, "{}", point.r);
        }
    }

    #[test]
    fn line_points_x_is_edge_to_edge() {
        // chart.js offset:false: n=3 の点は plot_left / 中点 / plot_right に並ぶ。
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10,20,30]}]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let ps = line_points(&spec, &frame);
        let s0: Vec<_> = ps.iter().filter(|p| p.series == 0).collect();
        assert!((s0[0].cx - frame.plot_left).abs() < 1e-9);
        assert!((s0[2].cx - frame.plot_right).abs() < 1e-9);
        assert!((s0[1].cx - (frame.plot_left + frame.plot_right) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn plot_area_line_scene_uses_outer_frame_size() {
        let mut spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10,20,30]}]}}"#,
            false,
        )
        .unwrap();
        spec.x_positions = crate::ir::XPositions::Temporal {
            unix_millis: vec![0, 86_400_000, 3 * 86_400_000],
        };
        spec.size_mode = crate::ir::SizeMode::PlotArea;
        spec.width = 720.0;
        spec.height = 320.0;
        spec.theme.background = Some(crate::ir::Color {
            r: 255,
            g: 255,
            b: 255,
            a: 1.0,
        });
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = crate::layout::build_scene(&spec, &m);
        assert_eq!(
            (scene.width, scene.height),
            (frame.scene_width, frame.scene_height)
        );
        assert!(matches!(
            scene.items.first(),
            Some(Prim::Rect { w, h, .. })
                if (*w, *h) == (frame.scene_width, frame.scene_height)
        ));
    }

    #[test]
    fn line_frame_stays_valid_when_edge_labels_exceed_width() {
        // 狭い幅 + 長い端ラベルでも edge 余白で描画領域が反転しない(plot_right >= plot_left)。
        let mut spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["VeryLongCategoryLabelLeft","VeryLongCategoryLabelRight"],
               "datasets":[{"data":[1,2]}]}}"#,
            false,
        )
        .unwrap();
        spec.width = 60.0; // edge ラベル半幅合計が利用可能幅を超える狭い幅。
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        assert!(
            frame.plot_right >= frame.plot_left,
            "plot area inverted: left={} right={}",
            frame.plot_left,
            frame.plot_right
        );
        // line_x は有限かつ先頭<=末尾(NaN や順序反転を生まない)。
        let n = spec.categories.len();
        let x0 = common::line_x(&spec, &frame, 0);
        let x_last = common::line_x(&spec, &frame, n - 1);
        assert!(x0.is_finite() && x_last.is_finite());
        assert!(x_last >= x0);
    }

    #[test]
    fn line_points_cx_monotone_with_category_order() {
        let ps = pts_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10,20,30]}]}}"#,
        );
        let ser0: Vec<_> = ps.iter().filter(|p| p.series == 0).collect();
        assert!(ser0[0].cx < ser0[1].cx && ser0[1].cx < ser0[2].cx);
    }

    #[test]
    fn line_points_cy_tracks_value() {
        let ps = pts_for(
            r#"{"type":"line","data":{"labels":["a","b"],
               "datasets":[{"data":[10,100]}]}}"#,
        );
        let ser0: Vec<_> = ps.iter().filter(|p| p.series == 0).collect();
        assert!(
            ser0[1].cy < ser0[0].cy,
            "大きい値は小さい cy(上方向): ser0[0].cy={}, ser0[1].cy={}",
            ser0[0].cy,
            ser0[1].cy
        );
    }

    #[test]
    fn line_points_x_is_band_centered_when_offset() {
        // chart.js offset:true: 点は category_center(band 中心)に並ぶ。
        // n=3 なら plot_left+0.5*band_w / +1.5*band_w / +2.5*band_w。
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10,20,30]}]},
               "options":{"scales":{"x":{"offset":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let ps = line_points(&spec, &frame);
        let s0: Vec<_> = ps.iter().filter(|p| p.series == 0).collect();
        let band_w = (frame.plot_right - frame.plot_left) / 3.0;
        for (i, p) in s0.iter().enumerate() {
            let expect = frame.plot_left + (i as f64 + 0.5) * band_w;
            assert!(
                (p.cx - expect).abs() < 1e-9,
                "offset:true の点は band 中心: i={i} cx={} expect={expect}",
                p.cx
            );
        }
        // edge-to-edge と区別: 先頭は plot_left より内側、末尾は plot_right より内側。
        assert!(s0[0].cx > frame.plot_left);
        assert!(s0[2].cx < frame.plot_right);
    }

    #[test]
    fn offset_line_skips_edge_padding() {
        // offset:true は bar 同様に端ラベル半幅の余白を取らない。
        // edge-to-edge(既定)では末尾ラベル半幅ぶん plot_right を内側化するため、
        // offset 版の plot_right はそれより外側(広い)になる。
        let parse = |opts: &str| {
            chartjs::parse(
                &format!(
                    r#"{{"type":"line","data":{{"labels":["Jan","Feb","Mar"],
                       "datasets":[{{"data":[10,20,30]}}]}}{opts}}}"#
                ),
                false,
            )
            .unwrap()
        };
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let edge = common::compute(&parse(""), &m);
        let off = common::compute(&parse(r#","options":{"scales":{"x":{"offset":true}}}"#), &m);
        assert!(
            off.plot_right > edge.plot_right,
            "offset:true は端余白を取らないため plot_right がより外側: off={} edge={}",
            off.plot_right,
            edge.plot_right
        );
    }

    #[test]
    fn line_with_null_and_fill_splits_area_at_gap() {
        // fill:true の line で欠損があるとき、area は gap を跨がず 2 つの閉多角形に分割される。
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c","d","e"],
               "datasets":[{"data":[1, 2, null, 4, 5], "fill": true}]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        // The fill may sit in a group clipped to the chart area.
        let area_paths = flatten_clip_groups(scene.items)
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    Prim::Path {
                        fill: Some(_),
                        stroke: None,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            area_paths, 2,
            "area should split into 2 polygons at the gap"
        );
    }

    #[test]
    fn span_gaps_bridges_a_null_between_two_line_points() {
        let without_span_gaps = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[1, null, 3]}]}}"#,
        );
        assert!(
            !without_span_gaps
                .items
                .iter()
                .any(|item| matches!(item, Prim::Polyline { points, .. } if points.len() == 2)),
            "the default must leave the two valid points disconnected"
        );

        let with_span_gaps = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[1, null, 3], "spanGaps": true}]}}"#,
        );
        assert!(
            with_span_gaps
                .items
                .iter()
                .any(|item| matches!(item, Prim::Polyline { points, .. } if points.len() == 2)),
            "spanGaps must join the two valid points"
        );
    }

    #[test]
    fn span_gap_y_cache_interpolates_only_internal_missing_runs() {
        let mut values = vec![None, Some(10.0), None, None, Some(50.0), None];

        interpolate_span_gap_values(&mut values, None);

        assert_eq!(
            values,
            vec![
                None,
                Some(10.0),
                Some(23.333333333333332),
                Some(36.666666666666664),
                Some(50.0),
                None
            ]
        );
    }

    /// 実機バグ回帰テスト: chart.js は対数y軸上の値0を "skip" 点として扱い(marker
    /// も接続線も描かない、ドメイン計算にのみ使う)。修正前は 0 を通常の有限値として
    /// 扱い、軸の床(floor)にクランプされた位置へマーカーと接続線を描いてしまい、
    /// 実際のデータにない「V字」の谷が見えてしまっていた(tools/ で node chart.js
    /// 実行して skip:true を確認、PR #144 の自動レビューで指摘)。
    #[test]
    fn logarithmic_line_treats_zero_as_a_gap_not_a_floor_clamped_point() {
        let scene = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[1, 0, 10]}]},
               "options":{"scales":{"y":{"type":"logarithmic"}}}}"#,
        );
        assert!(
            !scene
                .items
                .iter()
                .any(|item| matches!(item, Prim::Polyline { points, .. } if points.len() >= 2)),
            "0 を挟む2区間はどちらも単独点(gap)であり、2点以上を結ぶ折れ線は出ないはず"
        );
        let marker_count = scene
            .items
            .iter()
            .filter(|item| matches!(item, Prim::Circle { .. }))
            .count();
        assert_eq!(
            marker_count, 2,
            "値0の点にはマーカーを描かない(gapとしてskip)"
        );
    }

    #[test]
    fn logarithmic_line_treats_negative_values_as_gaps() {
        let scene = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[-5,1,10]}]},
               "options":{"scales":{"y":{"type":"logarithmic"}}}}"#,
        );
        let marker_count = scene
            .items
            .iter()
            .filter(|item| matches!(item, Prim::Circle { .. }))
            .count();
        assert_eq!(marker_count, 2, "負値にはマーカーを描かない(gapとしてskip)");
    }

    #[test]
    fn linear_line_still_draws_zero_as_a_normal_point() {
        // 線形軸では 0 は通常の有限値のまま(対数軸限定の挙動であることの回帰確認)。
        let scene = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[1, 0, 10]}]}}"#,
        );
        let marker_count = scene
            .items
            .iter()
            .filter(|item| matches!(item, Prim::Circle { .. }))
            .count();
        assert_eq!(marker_count, 3, "線形軸では値0も通常の点として描く");
    }

    #[test]
    fn line_past_hard_y_bounds_is_cut_at_the_chart_area() {
        // Chart.js draws out-of-range values where they fall and clips the dataset at the
        // chart area on a bounded scale (`defaultClip` gives that side no overflow).
        let json = r#"{"type":"line","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1,50,100]}]},
            "options":{"scales":{"y":{"min":13,"max":87}}}}"#;
        let spec = chartjs::parse(json, false).unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &measurer);
        let scene = build(&spec, &measurer);

        let (clip, children) = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Group {
                    clip: Some(clip),
                    children,
                    ..
                } => Some((clip, children)),
                _ => None,
            })
            .expect("the dataset is clipped");
        assert!((clip.y - frame.plot_top).abs() < 1e-9);
        assert!((clip.y + clip.h - frame.plot_bottom).abs() < 1e-9);
        // The unbounded x scale lets the dataset overflow by half its widest point
        // ((hover radius 4 + border 1) * 2 / 2 = 5).
        assert!((clip.x - (frame.plot_left - 5.0)).abs() < 1e-9);
        let points = children
            .iter()
            .find_map(|item| match item {
                Prim::Polyline { points, .. } => Some(points),
                _ => None,
            })
            .expect("line should still connect all three data points");
        assert_eq!(points.len(), 3);
        assert!(points[0].1 > frame.plot_bottom && points[2].1 < frame.plot_top);
        assert!((points[1].1 - frame.ys.map(50.0)).abs() < 1e-9);
        let marker_ys: Vec<f64> = children
            .iter()
            .filter_map(|item| match item {
                Prim::Circle { cy, .. } => Some(*cy),
                _ => None,
            })
            .collect();
        assert_eq!(marker_ys.len(), 1, "only the in-range datum gets a marker");
        assert!(marker_ys[0] >= frame.plot_top && marker_ys[0] <= frame.plot_bottom);
    }

    #[test]
    fn stepped_before_emits_horizontal_corners_before_each_next_point() {
        let json = r#"{"type":"line","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, 2, 3], "stepped":"before"}]}}"#;
        let spec = chartjs::parse(json, false).unwrap();
        let frame = common::compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let points = scene_for(json)
            .items
            .into_iter()
            .find_map(|item| match item {
                Prim::Polyline { points, .. } => Some(points),
                _ => None,
            })
            .expect("stepped line must be a polyline");

        let x0 = common::line_x(&spec, &frame, 0);
        let x1 = common::line_x(&spec, &frame, 1);
        let x2 = common::line_x(&spec, &frame, 2);
        let y0 = frame.ys.map(1.0);
        let y1 = frame.ys.map(2.0);
        let y2 = frame.ys.map(3.0);
        assert_eq!(
            points,
            vec![(x0, y0), (x1, y0), (x1, y1), (x2, y1), (x2, y2)]
        );
    }

    #[test]
    fn stepped_after_emits_vertical_corners_at_each_previous_point() {
        let json = r#"{"type":"line","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, 2, 3], "stepped":"after"}]}}"#;
        let spec = chartjs::parse(json, false).unwrap();
        let frame = common::compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let points = scene_for(json)
            .items
            .into_iter()
            .find_map(|item| match item {
                Prim::Polyline { points, .. } => Some(points),
                _ => None,
            })
            .expect("stepped line must be a polyline");

        let x0 = common::line_x(&spec, &frame, 0);
        let x1 = common::line_x(&spec, &frame, 1);
        let x2 = common::line_x(&spec, &frame, 2);
        let y0 = frame.ys.map(1.0);
        let y1 = frame.ys.map(2.0);
        let y2 = frame.ys.map(3.0);
        assert_eq!(
            points,
            vec![(x0, y0), (x0, y1), (x1, y1), (x1, y2), (x2, y2)]
        );
    }

    #[test]
    fn stepped_middle_emits_two_corners_at_each_midpoint() {
        let json = r#"{"type":"line","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, 2, 3], "stepped":"middle"}]}}"#;
        let spec = chartjs::parse(json, false).unwrap();
        let frame = common::compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let points = scene_for(json)
            .items
            .into_iter()
            .find_map(|item| match item {
                Prim::Polyline { points, .. } => Some(points),
                _ => None,
            })
            .expect("stepped line must be a polyline");

        let x0 = common::line_x(&spec, &frame, 0);
        let x1 = common::line_x(&spec, &frame, 1);
        let x2 = common::line_x(&spec, &frame, 2);
        let y0 = frame.ys.map(1.0);
        let y1 = frame.ys.map(2.0);
        let y2 = frame.ys.map(3.0);
        assert_eq!(
            points,
            vec![
                (x0, y0),
                ((x0 + x1) / 2.0, y0),
                ((x0 + x1) / 2.0, y1),
                (x1, y1),
                ((x1 + x2) / 2.0, y1),
                ((x1 + x2) / 2.0, y2),
                (x2, y2),
            ]
        );
    }

    #[test]
    fn stepped_flat_pair_omits_adjacent_duplicate_vertices() {
        for (mode, uses_middle_corners) in [("before", false), ("after", false), ("middle", true)] {
            let json = format!(
                r#"{{"type":"line","data":{{"labels":["a","b"],
                    "datasets":[{{"data":[2, 2], "stepped":"{mode}"}}]}}}}"#
            );
            let spec = chartjs::parse(&json, false).unwrap();
            let frame = common::compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
            let points = scene_for(&json)
                .items
                .into_iter()
                .find_map(|item| match item {
                    Prim::Polyline { points, .. } => Some(points),
                    _ => None,
                })
                .expect("stepped line must be a polyline");

            let start = (common::line_x(&spec, &frame, 0), frame.ys.map(2.0));
            let end = (common::line_x(&spec, &frame, 1), frame.ys.map(2.0));
            let expected = if uses_middle_corners {
                vec![start, ((start.0 + end.0) / 2.0, start.1), end]
            } else {
                vec![start, end]
            };
            assert_eq!(
                points, expected,
                "{mode} should retain the direct endpoints"
            );
            assert!(
                points.windows(2).all(|pair| pair[0] != pair[1]),
                "{mode} emitted adjacent duplicate vertices: {points:?}"
            );
        }
    }

    #[test]
    fn stepped_area_uses_step_corners_and_span_gaps_bridges_its_fill() {
        let without_span_gaps = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
                "datasets":[{"data":[1, null, 3], "fill": true, "stepped":"before"}]}}"#,
        );
        let default_area_count = without_span_gaps
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Path {
                        fill: Some(_),
                        stroke: None,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(default_area_count, 2, "default fill must split at the gap");

        let json = r#"{"type":"line","data":{"labels":["a","b","c"],
            "datasets":[{"data":[1, null, 3], "fill": true, "spanGaps": true,
            "stepped":"before"}]}}"#;
        let spec = chartjs::parse(json, false).unwrap();
        let frame = common::compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let area_paths: Vec<_> = scene_for(json)
            .items
            .into_iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d,
                    fill: Some(_),
                    stroke: None,
                    ..
                } => Some(d),
                _ => None,
            })
            .collect();
        assert_eq!(area_paths.len(), 1, "spanGaps fill must be one polygon");

        let x0 = common::line_x(&spec, &frame, 0);
        let x2 = common::line_x(&spec, &frame, 2);
        let y0 = frame.ys.map(1.0);
        let y2 = frame.ys.map(3.0);
        let step_edge = format!(
            "M {} {} L {} {} L {} {} ",
            fmt_num(x0),
            fmt_num(y0),
            fmt_num(x2),
            fmt_num(y0),
            fmt_num(x2),
            fmt_num(y2),
        );
        assert!(
            area_paths[0].starts_with(&step_edge),
            "area must use the same step corner as the stroke"
        );
    }

    #[test]
    fn stepped_line_ignores_nonzero_tension_and_uses_a_polyline() {
        let scene = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
                "datasets":[{"data":[1, 2, 3], "tension": 0.8, "stepped": true}]}}"#,
        );
        assert!(
            scene
                .items
                .iter()
                .any(|item| matches!(item, Prim::Polyline { points, .. } if points.len() == 5)),
            "a stepped line must remain a polyline"
        );
        let is_cubic_stroke = |item: &Prim| {
            matches!(
                item,
                Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(_),
                    ..
                } if d.contains(" C ")
            )
        };
        assert!(
            !scene.items.iter().any(is_cubic_stroke),
            "tension must not turn a stepped line into a cubic path"
        );
        let non_stepped_scene = scene_for(
            r#"{"type":"line","data":{"labels":["a","b","c"],
                "datasets":[{"data":[1, 2, 3], "tension": 0.8}]}}"#,
        );
        assert!(
            non_stepped_scene.items.iter().any(is_cubic_stroke),
            "non-stepped tension must retain its cubic path"
        );
    }

    #[test]
    fn empty_step_input_emits_no_vertices() {
        assert_eq!(
            step_points(std::iter::empty(), StepMode::Before),
            Vec::new()
        );
    }

    #[test]
    fn step_capacity_matches_mode_specific_vertex_upper_bound() {
        assert_eq!(step_capacity(0, StepMode::Before), 0);
        assert_eq!(step_capacity(1, StepMode::After), 1);
        assert_eq!(step_capacity(3, StepMode::Before), 5);
        assert_eq!(step_capacity(3, StepMode::After), 5);
        assert_eq!(step_capacity(3, StepMode::Middle), 7);
    }

    #[test]
    fn step_before_and_after_match_chartjs_without_copying_segment_coordinates() {
        let segment = [(1.0, 2.0, 0), (3.0, 4.0, 1)];

        assert_eq!(
            step_points(segment.iter().map(|&(x, y, _)| (x, y)), StepMode::Before),
            vec![(1.0, 2.0), (3.0, 2.0), (3.0, 4.0)]
        );
        assert_eq!(
            step_points(segment.iter().map(|&(x, y, _)| (x, y)), StepMode::After),
            vec![(1.0, 2.0), (1.0, 4.0), (3.0, 4.0)]
        );
    }

    #[test]
    fn area_points_borrow_unstepped_segments() {
        let segment = [(1.0, 2.0, 0), (3.0, 4.0, 1)];

        match area_points(&segment, None) {
            AreaPoints::Borrowed(points) => assert_eq!(points.as_ptr(), segment.as_ptr()),
            AreaPoints::Stepped(_) => panic!("unstepped area points must not be copied"),
        }
        assert!(matches!(
            area_points(&segment, Some(StepMode::Middle)),
            AreaPoints::Stepped(_)
        ));
    }

    #[test]
    fn unordered_area_intervals_keep_the_first_covering_segment() {
        let source = [(0.0, 0.0), (2.0, 2.0), (1.0, 4.0), (3.0, 6.0)];
        let target = [(0.0, 1.0), (3.0, 1.0)];

        let source = AreaLineShape::new(source.to_vec());
        let target = AreaLineShape::new(target.to_vec());
        let intervals = area_intervals_between_shapes(&source, &target);

        assert_eq!(intervals.len(), 3);
        assert_eq!(intervals[0].source, [(0.0, 0.0), (1.0, 1.0)]);
        assert_eq!(intervals[1].source, [(1.0, 1.0), (2.0, 2.0)]);
        assert_eq!(intervals[2].source, [(2.0, 5.0), (3.0, 6.0)]);
        assert_eq!(intervals[2].target, [(2.0, 1.0), (3.0, 1.0)]);
    }

    #[test]
    fn area_x_interval_index_reports_all_overlaps_in_original_order() {
        let index = AreaXIntervalIndex::new(&[(3.0, 7.0), (1.0, 4.0), (8.0, 9.0), (10.0, 13.0)]);

        assert_eq!(index.overlapping_indices(3.0, 5.0), vec![0, 1]);
        assert_eq!(index.overlapping_indices(7.0, 8.0), Vec::<usize>::new());
        assert_eq!(index.overlapping_indices(8.5, 12.0), vec![2, 3]);
    }

    #[test]
    fn monotonic_area_shape_queries_only_overlapping_edges() {
        let points: Vec<AreaPoint> = (0..10_000).map(|x| (x as f64, x as f64)).collect();
        let shape = AreaLineShape::new(points);

        assert_eq!(
            shape.overlapping_edge_indices(8_765.5, 8_766.5),
            vec![8_765, 8_766]
        );
        assert_eq!(
            shape.overlapping_edge_indices(-2.0, -1.0),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn area_fill_target_shapes_are_skipped_without_source_edges() {
        assert!(!source_segments_have_area_edge(&[vec![(1.0, 2.0, 0)]]));
        assert!(source_segments_have_area_edge(&[vec![
            (1.0, 2.0, 0),
            (2.0, 3.0, 1)
        ]]));
    }

    fn stacked_area_spec(categories: Vec<&str>, series: Vec<(&str, Vec<f64>)>) -> ChartSpec {
        use crate::ir::{
            AxisBorder, AxisGrid, AxisSpec, ChartKind, Decimation, LegendPos, Point, ScaleKind,
            SizeMode, Theme, XPositions,
        };
        let palette = crate::palette::PALETTE.to_vec();
        let axis = AxisSpec {
            title: None,
            min: None,
            max: None,
            suggested_min: None,
            suggested_max: None,
            begin_at_zero: true,
            offset: false,
            band_padding: crate::ir::BandPadding::default(),
            grid: AxisGrid::default(),
            border: AxisBorder::default(),
            scale_kind: ScaleKind::Linear,
            time: None,
            ticks: crate::ir::AxisTickOptions::default(),
            top: false,
        };
        ChartSpec {
            kind: ChartKind::Line {
                stacked: true,
                stacked_missing_values_are_gaps: false,
                layered_overlays: false,
                implicit_stacks: false,
            },
            categories: categories.into_iter().map(str::to_string).collect(),
            x_positions: XPositions::Category,
            y_positions: XPositions::Category,
            series: series
                .into_iter()
                .enumerate()
                .map(|(i, (name, values))| {
                    let color = palette[i % palette.len()];
                    crate::ir::Series {
                        legend_stroke: None,
                        name: name.to_string(),
                        values,
                        points: Vec::<Point>::new(),
                        fill: vec![color],
                        stroke: vec![color],
                        stroke_width: 2.0,
                        area: true,
                        area_fill: None,
                        interpolation: crate::ir::LineInterpolation::Linear,
                        span_gaps: false,
                        step_mode: None,
                        line_style: None,
                        stack: None,
                        bar_geometry: None,
                        series_type: crate::ir::SeriesType::Line,
                        point_radius: None,
                        point_fill: None,
                        trail_widths: None,
                        violin_samples: vec![],
                        box_points: vec![],
                        tree: vec![],
                        links: vec![],
                        value_axis: 0,
                        index_scale: 0,
                        color_index_offset: 0,
                        past_label_values: Vec::new(),
                        flex_spans: None,
                        arc_border_widths: None,
                        data_label: None,
                        bar_starts: None,
                        financial: None,
                    }
                })
                .collect(),
            x_axis: axis.clone(),
            y_axis: axis,
            legend: LegendPos::None,
            legend_options: crate::ir::LegendOptions::default(),
            legend_title: None,
            title: None,
            chartjs_title: None,
            chartjs_subtitle: None,
            width: 720.0,
            height: 400.0,
            size_mode: SizeMode::Canvas,
            view_frame: None,
            view_box: None,
            clip_marks: false,
            data_labels: false,
            theme: Theme::default(),
            decimation: Decimation::default(),
            radial_axis: None,
            radial_scale: None,
            value_axes: None,
            layout_padding: None,
            chartjs_auto_padding: None,
            vega_bar_rows: Vec::new(),
            chartjs_declaration_indices: Vec::new(),
            chartjs_canvas_fit: None,
            index_axes: None,
            chartjs_annotations: Vec::new(),
        }
    }

    #[test]
    fn stacked_area_bands_are_contiguous() {
        // s1's cat-"b" value is deliberately 12 (not 15): with 15 there, the "far == 15"
        // assertion below would also match series 1's own *raw, unstacked* value at cat "b"
        // by coincidence, so the test would pass even without correct stacking. With 12,
        // no raw value in the fixture equals 15 -- 15 can only appear via correct stacking
        // (s0's 10 + s1's 5 at cat "a") (reviewer-flagged coverage gap, tightened here).
        let spec = stacked_area_spec(
            vec!["a", "b"],
            vec![("s0", vec![10.0, 20.0]), ("s1", vec![5.0, 12.0])],
        );
        let frame = common::compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let markers: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Circle { cx, cy, .. } => Some((*cx, *cy)),
                _ => None,
            })
            .collect();
        // s0 at cat "a": far = 10 (bottom band). s1 at cat "a": near = 10, far = 15 (top band).
        let s0_a_y = frame.ys.map(10.0);
        let s1_a_y = frame.ys.map(15.0);
        assert!(
            markers.iter().any(|&(_, y)| (y - s0_a_y).abs() < 1e-6),
            "series 0 marker must sit at its cumulative top (10)"
        );
        assert!(
            markers.iter().any(|&(_, y)| (y - s1_a_y).abs() < 1e-6),
            "series 1 marker must sit at its cumulative top (10+5=15)"
        );
    }

    #[test]
    fn stacked_line_stack_ids_accumulate_independently_by_sign() {
        let mut spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[
              {"data":[2]},
              {"data":[4],"stack":"line"},
              {"data":[7],"stack":"cool"},
              {"data":[-3]},
              {"data":[-5],"stack":"line"},
              {"data":[-1],"stack":"cool"}
            ]}}"#,
            false,
        )
        .unwrap();
        spec.kind = ChartKind::Line {
            stacked: true,
            stacked_missing_values_are_gaps: false,
            layered_overlays: false,
            implicit_stacks: false,
        };

        let offsets = stack_offsets(&spec);
        assert_eq!(offsets[0][0], (0.0, 2.0));
        assert_eq!(offsets[1][0], (2.0, 6.0));
        assert_eq!(offsets[2][0], (0.0, 7.0));
        assert_eq!(offsets[3][0], (0.0, -3.0));
        assert_eq!(offsets[4][0], (-3.0, -8.0));
        assert_eq!(offsets[5][0], (0.0, -1.0));
    }

    #[test]
    fn stacked_area_top_band_stays_within_plot_bounds() {
        let spec = stacked_area_spec(
            vec!["a", "b", "c"],
            vec![
                ("s0", vec![10.0, 20.0, 30.0]),
                ("s1", vec![5.0, 15.0, 25.0]),
            ],
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);
        let top_ys: Vec<f64> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Circle { cy, .. } => Some(*cy),
                _ => None,
            })
            .collect();
        for y in top_ys {
            assert!(
                y >= frame.plot_top - 1e-6 && y <= frame.plot_bottom + 1e-6,
                "marker y={y} escaped plot bounds [{}, {}]",
                frame.plot_top,
                frame.plot_bottom
            );
        }
    }

    #[test]
    fn stacked_area_near_edge_applies_series_step_mode() {
        // public IR only: no parser currently emits stacked:true + step_mode together.
        let mut spec = stacked_area_spec(
            vec!["a", "b", "c"],
            vec![("s0", vec![10.0, 20.0, 10.0]), ("s1", vec![5.0, 5.0, 5.0])],
        );
        for ser in &mut spec.series {
            ser.step_mode = Some(StepMode::Before);
        }
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);

        // s1 (top band) near edge sits on s0's cumulative far values (10, 20, 10);
        // its far edge is already stepped, so the near edge must match.
        let expected_near = step_points(
            vec![
                (common::line_x(&spec, &frame, 0), frame.ys.map(10.0)),
                (common::line_x(&spec, &frame, 1), frame.ys.map(20.0)),
                (common::line_x(&spec, &frame, 2), frame.ys.map(10.0)),
            ]
            .into_iter(),
            StepMode::Before,
        );

        let area_paths: Vec<&String> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d, stroke: None, ..
                } => Some(d),
                _ => None,
            })
            .collect();
        let s1_path = area_paths[1];
        for &(x, y) in &expected_near {
            let needle = format!("L {} {} ", fmt_num(x), fmt_num(y));
            assert!(
                s1_path.contains(&needle),
                "missing stepped near-edge vertex {needle:?} in {s1_path}"
            );
        }
    }

    #[test]
    fn stacked_area_skips_decimation_above_threshold() {
        // plot_width for an 800px-wide chart is well under 800, so the default decimation
        // threshold (plot_width_px * 4.0) is comfortably under 3200. Use 4000 categories,
        // two series, to force src/layout/decimate.rs::resolve to trigger for a *naive*
        // per-series-independent decimation path, then assert the stack stays aligned
        // everywhere (not just at a hand-picked few indices).
        let n = 4000;
        let categories: Vec<String> = (0..n).map(|i| format!("c{i}")).collect();
        let s0_values: Vec<f64> = (0..n).map(|i| (i % 7) as f64 + 1.0).collect();
        let s1_values: Vec<f64> = (0..n).map(|i| (i % 5) as f64 + 1.0).collect();
        let categories_ref: Vec<&str> = categories.iter().map(String::as_str).collect();
        let spec = stacked_area_spec(
            categories_ref,
            vec![("s0", s0_values.clone()), ("s1", s1_values.clone())],
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);
        let mut markers: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Circle { cx, cy, .. } => Some((*cx, *cy)),
                _ => None,
            })
            .collect();
        assert_eq!(
            markers.len(),
            n * 2,
            "stacked area must not decimate away any marker (would desync the bands)"
        );
        markers.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for i in 0..n {
            let expected_s0_far = frame.ys.map(s0_values[i]);
            let expected_s1_far = frame.ys.map(s0_values[i] + s1_values[i]);
            let got: Vec<f64> = markers[i * 2..i * 2 + 2].iter().map(|&(_, y)| y).collect();
            assert!(
                got.iter().any(|&y| (y - expected_s0_far).abs() < 1e-6),
                "category {i}: s0 far offset missing (decimation likely desynced the stack)"
            );
            assert!(
                got.iter().any(|&y| (y - expected_s1_far).abs() < 1e-6),
                "category {i}: s1 far offset missing"
            );
        }
    }

    /// 帯マーカー(far)だけを見るテストは近接辺(near)の閉じ方を検証しない。
    /// (near, far) の設計で load-bearing なのはこの近接辺 close の方(area polygon が
    /// 固定 baseline ではなく下の帯の far offset に閉じること)なので、path data 自体を
    /// 直接検査する。これを外して baseline close に戻しても上のマーカー系テストは
    /// 全て通ってしまう(レビューで指摘・追加)。
    #[test]
    fn stacked_area_polygon_closes_against_near_offset_not_baseline() {
        let spec = stacked_area_spec(
            vec!["a", "b"],
            vec![("s0", vec![10.0, 20.0]), ("s1", vec![5.0, 15.0])],
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);
        let area_paths: Vec<&String> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d,
                    fill: Some(_),
                    stroke: None,
                    ..
                } => Some(d),
                _ => None,
            })
            .collect();
        assert_eq!(area_paths.len(), 2, "one area polygon per series");

        let x0 = common::line_x(&spec, &frame, 0);
        let x1 = common::line_x(&spec, &frame, 1);

        // series 0 (bottom band): near is always 0 (nothing stacked beneath it).
        let s0_near_edge = format!(
            "L {} {} L {} {} Z",
            fmt_num(x1),
            fmt_num(frame.ys.map(0.0)),
            fmt_num(x0),
            fmt_num(frame.ys.map(0.0)),
        );
        assert!(
            area_paths[0].ends_with(&s0_near_edge),
            "series 0 near edge must sit at 0: got {}",
            area_paths[0]
        );

        // series 1 (top band): near must equal series 0's far offset per category
        // (10 at "a", 20 at "b") -- NOT the fixed y=0 baseline. Reverting the near-edge
        // close to `baseline_y` would still satisfy every marker-only assertion above,
        // so this is the one check that actually pins the polygon-close behavior.
        let s1_near_edge = format!(
            "L {} {} L {} {} Z",
            fmt_num(x1),
            fmt_num(frame.ys.map(20.0)), // series 0's far at cat "b"
            fmt_num(x0),
            fmt_num(frame.ys.map(10.0)), // series 0's far at cat "a"
        );
        assert!(
            area_paths[1].ends_with(&s1_near_edge),
            "series 1 near edge must equal series 0's far offset per category: got {}",
            area_paths[1]
        );
    }

    /// 実機バグ回帰テスト: `build()` の stacked 経路はカテゴリ全域を走査し、near/far
    /// オフセットは `stack_offsets` の 0 補完で構築される。だがデータラベル描画は
    /// `ser.values[cat]` を直接 index していたため、系列の `values` が `categories` より
    /// 短いと(stacked 系列で 1 系列だけ欠損があるケース)panic していた
    /// (レビューで `categories.len() == 3`・1系列だけ values.len() == 2・data_labels:true
    /// の組み合わせで実測・指摘、修正済み)。
    #[test]
    fn stacked_area_data_labels_do_not_panic_when_series_is_shorter_than_categories() {
        let mut spec = stacked_area_spec(
            vec!["a", "b", "c"],
            vec![("s0", vec![10.0, 20.0]), ("s1", vec![5.0, 15.0, 25.0])],
        );
        for series in &mut spec.series {
            let texts = series.values.iter().map(|v| Some(v.to_string())).collect();
            series.data_label = Some(Box::new(crate::ir::DataLabelStyle::with_texts(texts)));
        }
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        // Must not panic: s0 has only 2 values for 3 categories.
        let scene = build(&spec, &m);
        let value_label_count = scene
            .items
            .iter()
            .filter(|item| matches!(item, Prim::StyledText(_)))
            .count();
        // The plugin labels each datum: s0 has no third value, so no label there.
        assert_eq!(value_label_count, 5, "one data label per datum");
    }

    /// `stack_offsets` は正側 (`pos_running`) / 負側 (`neg_running`) を別配列で追跡する。
    /// これらが独立でなければ(例: 符号に関係なく単一の running total を共有する実装
    /// バグがあれば)、負専用系列の near/far に正系列の累計が漏れ込む。ここでは正専用
    /// 系列 1 本・負専用系列 1 本という最小構成でその漏れがないことを直接検証する
    /// (レビューで指摘されたカバレッジ欠落: Task 2 の domain テストは負値を扱うが、
    /// 軸ドメイン計算のみで、この幾何 (near/far) は未検証だった)。
    #[test]
    fn stacked_area_negative_series_stacks_independently_of_positive_series() {
        let spec = stacked_area_spec(
            vec!["a", "b"],
            vec![("pos", vec![10.0, 20.0]), ("neg", vec![-5.0, -8.0])],
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);

        // far (マーカー位置): 負系列は唯一の負系列なので、自身の累計 = 生値そのもの
        // (-5, -8) になるはず。正系列の累計 (10, 20) が漏れ込めば値がずれる。
        let markers: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Circle { cx, cy, .. } => Some((*cx, *cy)),
                _ => None,
            })
            .collect();
        let neg_far_a = frame.ys.map(-5.0);
        let neg_far_b = frame.ys.map(-8.0);
        assert!(
            markers.iter().any(|&(_, y)| (y - neg_far_a).abs() < 1e-6),
            "negative series far offset at cat a must be its own cumulative (-5), \
             not contaminated by the positive series' running total"
        );
        assert!(
            markers.iter().any(|&(_, y)| (y - neg_far_b).abs() < 1e-6),
            "negative series far offset at cat b must be its own cumulative (-8)"
        );

        // near (area polygon の閉じ辺): 負側で最初(かつ唯一)の系列なので、下に何も
        // 積まれておらず常に 0 のはず。pos_running が漏れ込めば 10 / 20 になってしまう。
        let area_paths: Vec<&String> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d,
                    fill: Some(_),
                    stroke: None,
                    ..
                } => Some(d),
                _ => None,
            })
            .collect();
        assert_eq!(area_paths.len(), 2, "one area polygon per series");

        let x0 = common::line_x(&spec, &frame, 0);
        let x1 = common::line_x(&spec, &frame, 1);
        let neg_near_edge = format!(
            "L {} {} L {} {} Z",
            fmt_num(x1),
            fmt_num(frame.ys.map(0.0)),
            fmt_num(x0),
            fmt_num(frame.ys.map(0.0)),
        );
        assert!(
            area_paths[1].ends_with(&neg_near_edge),
            "negative series near edge must be 0, not leaked from the positive \
             series' running total: got {}",
            area_paths[1]
        );
    }

    /// `line_points()` の stacked 分岐に `stacked: true` を実際に通すテストが存在しな
    /// かったため、`build()` とのガード不一致(Issue 2)が見過ごされていた(レビュー指摘)。
    /// far offset を描画していること、かつ非有限値があっても `build()` と同じ点数を
    /// 保つこと(stack_offsets の 0 補完に合わせ skip しない)の両方を確認する。
    #[test]
    fn line_points_matches_build_when_stacked_including_nan_points() {
        let spec = stacked_area_spec(
            vec!["a", "b", "c"],
            vec![
                ("s0", vec![10.0, f64::NAN, 30.0]),
                ("s1", vec![5.0, 15.0, 25.0]),
            ],
        );
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let pts = line_points(&spec, &frame);
        let scene = build(&spec, &m);
        let marker_count = scene
            .items
            .iter()
            .filter(|item| matches!(item, Prim::Circle { .. }))
            .count();

        assert_eq!(
            pts.len(),
            6,
            "2 series x 3 categories, no points dropped even with a NaN in series 0"
        );
        assert_eq!(
            pts.len(),
            marker_count,
            "line_points() must match build()'s marker count for the same stacked spec"
        );

        // series 1(欠損なし)の far: cat "b" は s0 の NaN が 0 補完されるので 0 + 15 = 15。
        let s1_b = pts
            .iter()
            .find(|p| p.series == 1 && p.index == 1)
            .expect("series 1 cat b point must exist");
        let expected_far = frame.ys.map(15.0);
        assert!(
            (s1_b.cy - expected_far).abs() < 1e-9,
            "line_points must plot the far (cumulative) offset when stacked: got {}, expected {}",
            s1_b.cy,
            expected_far
        );
    }

    /// chartjs-plugin-datalabels centers each stacked point's label on the point itself, at
    /// the series' cumulative (far) value.
    #[test]
    fn stacked_data_labels_sit_on_the_stacked_points() {
        let mut spec = stacked_area_spec(vec!["a"], vec![("s0", vec![10.0]), ("s1", vec![20.0])]);
        for series in &mut spec.series {
            let texts = series.values.iter().map(|v| Some(v.to_string())).collect();
            series.data_label = Some(Box::new(crate::ir::DataLabelStyle::with_texts(texts)));
        }
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);

        let (_, s0_y) = crate::layout::datalabels::label_at(&scene.items, "10").expect("s0 label");
        let (_, s1_y) = crate::layout::datalabels::label_at(&scene.items, "20").expect("s1 label");
        assert!(
            (s0_y - frame.ys.map(10.0)).abs() < 1e-6,
            "s0 label y {s0_y}"
        );
        assert!(
            (s1_y - frame.ys.map(30.0)).abs() < 1e-6,
            "s1 label y {s1_y}"
        );
    }

    #[test]
    fn offset_line_labels_align_to_band_centers() {
        // draw_frame の x ラベルも offset:true では band 中心(line_x ではなく category_center)。
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],
               "datasets":[{"data":[10,20,30]}]},
               "options":{"scales":{"x":{"offset":true}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);
        // title/legend なし → anchor=Middle の Text は x カテゴリラベルのみ。
        let label_xs: Vec<f64> = scene
            .items
            .iter()
            .filter_map(|p| match p {
                Prim::Text {
                    x,
                    anchor: crate::scene::Anchor::Middle,
                    ..
                } => Some(*x),
                _ => None,
            })
            .collect();
        assert_eq!(label_xs.len(), 3, "x ラベルは 3 個");
        let band_w = (frame.plot_right - frame.plot_left) / 3.0;
        for (i, &x) in label_xs.iter().enumerate() {
            let expect = frame.plot_left + (i as f64 + 0.5) * band_w;
            assert!(
                (x - expect).abs() < 1e-9,
                "offset ラベルは band 中心: i={i} x={x} expect={expect}"
            );
        }
    }
    #[test]
    fn trail_renders_one_filled_path_without_stroke_or_markers() {
        let scene = trail_scene_for(
            r##"{"mark":"trail","width":320,"height":220,
                "data":{"values":[{"x":"a","y":1},{"x":"b","y":4},{"x":"c","y":2}]},
                "encoding":{"x":{"field":"x","type":"nominal"},
                           "y":{"field":"y","type":"quantitative"}}}"##,
        );
        let trails: Vec<_> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Path {
                    d,
                    fill,
                    stroke,
                    stroke_width,
                } => Some((d, fill, stroke, stroke_width)),
                _ => None,
            })
            .collect();
        assert_eq!(
            trails.len(),
            1,
            "one continuous trail segment should emit one path"
        );
        assert!(trails[0].0.starts_with("M ") && trails[0].0.ends_with('Z'));
        assert!(trails[0].1.is_some(), "trail uses its series fill color");
        assert!(trails[0].2.is_none(), "trail outline has no stroke");
        assert_eq!(*trails[0].3, 0.0);
        let spec = trail_spec_for(
            r##"{"mark":"trail","width":320,"height":220,
                "data":{"values":[{"x":"a","y":1},{"x":"b","y":4},{"x":"c","y":2}]},
                "encoding":{"x":{"field":"x","type":"nominal"},
                           "y":{"field":"y","type":"quantitative"}}}"##,
        );
        assert_eq!(*trails[0].1, Some(spec.series[0].fill_at(0)));
        assert!(
            !scene.items.iter().any(|prim| matches!(
                prim,
                Prim::Polyline { .. } | Prim::StyledPolyline { .. } | Prim::Circle { .. }
            )),
            "trail does not emit constant-width line or point markers"
        );
    }

    #[test]
    fn trail_encoded_size_changes_the_rendered_outline_width() {
        let spec = trail_spec_for(
            r#"{"mark":"trail","data":{"values":[{"x":"a","y":1,"size":10},{"x":"b","y":1,"size":20}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"},"size":{"field":"size"}}}"#,
        );
        assert_eq!(spec.series[0].trail_widths_slice(), &[2.5, 4.0]);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &measurer);
        let x0 = common::line_x(&spec, &frame, 0);
        let x1 = common::line_x(&spec, &frame, 1);
        let y = frame.ys.map(common::clip_axis_value(
            spec.series[0].values[0],
            &frame.ticks,
        ));
        let scene = build(&spec, &measurer);
        let trail = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path { d, .. } => Some(d),
                _ => None,
            })
            .expect("encoded trail path");
        let expected_prefix = format!(
            "M {} {} L {} {} ",
            fmt_num(x0),
            fmt_num(y + 1.25),
            fmt_num(x1),
            fmt_num(y + 2.0),
        );
        assert!(
            trail.starts_with(&expected_prefix),
            "expected endpoint widths in {trail}"
        );
    }

    #[test]
    fn trail_single_point_segment_emits_no_filled_path_or_marker() {
        let scene = trail_scene_for(
            r#"{"mark":"trail","data":{"values":[{"x":"a","y":1}]},
                "encoding":{"x":{"field":"x","type":"nominal"},
                           "y":{"field":"y","type":"quantitative"}}}"#,
        );
        assert!(!scene.items.iter().any(|prim| matches!(
            prim,
            Prim::ClippedPath { fill: Some(_), .. } | Prim::Circle { .. }
        )));
    }

    #[test]
    fn trail_outline_uses_butt_caps_and_widest_duplicate_width() {
        let straight = trail_outline_path(&[(0.0, 0.0, 0), (10.0, 0.0, 1)], &[2.0, 2.0])
            .expect("two distinct points form a trail");
        assert_eq!(straight, "M 0 1 L 10 1 L 10 -1 L 0 -1 Z");

        let duplicate = trail_outline_path(
            &[(0.0, 0.0, 0), (0.0, 0.0, 1), (10.0, 0.0, 2)],
            &[1.0, 4.0, 2.0],
        )
        .expect("duplicate coordinates collapse");
        assert!(
            duplicate.starts_with("M 0 2 "),
            "widest duplicate width is retained: {duplicate}"
        );
        assert_eq!(duplicate.matches("M ").count(), 1);
        assert_eq!(duplicate.matches("Z").count(), 1);
    }

    #[test]
    fn trail_outline_bevels_acute_turns_without_non_finite_geometry() {
        let path = trail_outline_path(
            &[(0.0, 0.0, 0), (10.0, 0.0, 1), (9.1, 0.1, 2)],
            &[2.0, 2.0, 2.0],
        )
        .expect("acute turn still forms a path");
        assert!(
            path.matches("L ").count() >= 6,
            "acute corner uses bevel offsets: {path}"
        );
        assert!(
            !path.contains("NaN") && !path.contains("inf"),
            "path must stay finite: {path}"
        );
    }

    #[test]
    fn trail_gap_segments_do_not_join_or_draw_markers() {
        let json = r#"{"mark":"trail","data":{"values":[{"x":"a","y":1},{"x":"b","y":2},{"x":"c","y":3}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"}}}"#;
        let mut spec = crate::frontend::vegalite::parse(json, true).unwrap();
        spec.series[0].values[1] = f64::NAN;
        let scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        assert!(!scene.items.iter().any(|prim| matches!(
            prim,
            Prim::ClippedPath { fill: Some(_), .. } | Prim::Circle { .. }
        )));
    }

    #[test]
    fn trail_outline_widths_follow_points_after_line_decimation() {
        let values = (0..1200)
            .map(|index| format!(r#"{{"x":"{index}","y":{},"size":{index}}}"#, index % 2))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(
            r#"{{"mark":"trail","width":120,"height":120,"data":{{"values":[{values}]}},"encoding":{{"x":{{"field":"x"}},"y":{{"field":"y","type":"quantitative"}},"size":{{"field":"size"}}}}}}"#
        );
        let mut spec = trail_spec_for(&json);
        spec.decimation.threshold = Some(3.0);
        spec.decimation.samples = Some(3.0);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &measurer);
        let source: Vec<_> = spec.series[0]
            .values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                (
                    common::line_x(&spec, &frame, index),
                    frame.ys.map(common::clip_axis_value(*value, &frame.ticks)),
                    index,
                )
            })
            .collect();
        let source_segments = segments_for_valid_points(&source, false, &[]);
        let retained = crate::layout::decimate::decimate_segments(
            &source_segments,
            spec.decimation.algorithm,
            3,
        );
        assert!(
            retained[0].len() < source.len(),
            "fixture must trigger decimation: retained={}, source={}, plot_width={}",
            retained[0].len(),
            source.len(),
            frame.plot_right - frame.plot_left
        );
        let expected =
            trail_outline_path(&retained[0], spec.series[0].trail_widths_slice()).unwrap();
        let scene = build(&spec, &measurer);
        let actual = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path {
                    d, fill: Some(_), ..
                } => Some(d),
                _ => None,
            })
            .expect("decimated trail path");
        assert_eq!(
            actual, &expected,
            "retained source indices keep matching widths"
        );
    }

    #[test]
    fn lines_pass_over_absent_categories_but_break_at_gaps() {
        let points = [(0.0, 0.0, 0), (2.0, 0.0, 2), (4.0, 0.0, 4)];
        // Category 1 has no datum and category 3 holds a null value.
        let absent = [false, true, false, false, false];
        let segments = segments_for_valid_points(&points, false, &absent);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].len(), 2);
        assert_eq!(segments_for_valid_points(&points, false, &[]).len(), 3);
    }
}
