//! 混合チャート(bar+line): 共有のカテゴリ x・線形 y 軸に棒系列と折れ線系列を重ねる。
//! frame は common::compute / common::draw_frame を共有する(byte 一致のため bar/line は不変)。
//! 棒/折れ線の幾何定数とヘルパは bar.rs / line.rs から複製している(意図的な重複)。

use super::bar::{BarBounds, BarSide, StackPosition};
use super::common;
use crate::ir::{ChartSpec, SeriesType};
use crate::num::fmt_num;
use crate::scene::{Prim, Scene};
use crate::text::TextMeasurer;
use std::fmt::Write;

// --- line.rs から複製した折れ線の定数 ---
/// マーカー（点）の半径。
use super::datalabels::{Area, LabelGeometry, LabelTarget};

const MARKER_R: f64 = 3.0;

/// Builds a mixed chart, painting datasets from higher order to lower order.
pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    build_checked_with_limits(spec, m, &crate::guard::InputLimits::default())
        .expect("mixed chart layout failed")
}

pub(crate) fn build_checked_with_limits(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    if matches!(
        spec.kind,
        crate::ir::ChartKind::Mixed {
            horizontal: true,
            ..
        }
    ) {
        return build_horizontal(spec, m, limits);
    }
    // 共有フレーム(カテゴリ x・全系列 values からの y ドメイン)。
    let frame = common::compute(spec, m);

    let mut items: Vec<Prim> = Vec::new();
    common::draw_frame(&mut items, spec, &frame, m);
    let datasets_start = items.len();

    let n = spec.categories.len().max(1);

    // order 昇順の系列列を逆順に描くことで、高い order を背面へ置く。
    // bar の横位置は系列列の昇順スロットに固定してから、描画だけを逆順にする。
    let value_stacked = matches!(
        spec.kind,
        crate::ir::ChartKind::Mixed {
            value_stacked: true,
            ..
        }
    );
    // Chart.js places only the bar datasets in slots (`_getStacks`); line datasets take none.
    let bar_slots = common::BarSlots::of(spec);
    let stack_layout = value_stacked.then(|| {
        stacked_layout(spec, |series_index, category, start_v, end_v| {
            let ser = &spec.series[series_index];
            let value = end_v - start_v;
            // A floating bar keeps its end as its visual value (Chart.js `!floating`).
            if ser.series_type != SeriesType::Bar || ser.bar_start(category).is_some() {
                return value;
            }
            let frame = frame.for_value_axis(ser.value_axis);
            match bar_value_pixels(&frame, ser, start_v, end_v, ser.values[category]) {
                (_, _, Some((base, head))) => frame.ys.unmap(head) - frame.ys.unmap(base),
                _ => value,
            }
        })
    });
    let stacked_ranges = stack_layout.as_ref().map(|layout| &layout.ranges);
    let stack_positions = value_stacked.then(|| stacked_bar_positions(spec));
    let middle = super::bar::MiddleStacks::of(spec);

    let span_gap_cache = super::line::new_span_gap_cache(spec);
    let mut label_targets = Vec::new();
    let values_escape = std::cell::RefCell::new(std::collections::HashMap::new());
    let base_frame = &frame;
    for (series_index, ser) in spec.series.iter().enumerate().rev() {
        // Each dataset maps through its own value axis.
        let frame = frame.for_value_axis(ser.value_axis);
        match ser.series_type {
            SeriesType::Bar => {
                draw_bar_dataset(
                    &mut items,
                    &mut label_targets,
                    series_index,
                    spec,
                    &frame,
                    ser,
                    &bar_slots,
                    stacked_ranges.as_ref().zip(stack_positions.as_ref()).map(
                        |(ranges, positions)| BarStack {
                            ranges: &ranges[series_index],
                            positions: &positions[series_index],
                            middle: middle.as_ref(),
                        },
                    ),
                );
            }
            SeriesType::Line => draw_line_dataset(
                &mut items,
                &mut label_targets,
                spec,
                &frame,
                &LineGeometry {
                    index_position: &|i| common::x_index_band(spec, &frame, i, n).0,
                    transposed: false,
                    fill_boundaries: None,
                    stack_bottom: None,
                    clip: Some(ClipContext {
                        base_frame,
                        values_escape: &values_escape,
                    }),
                },
                series_index,
                ser,
                stacked_ranges.map(Vec::as_slice),
                limits,
                &span_gap_cache,
            )?,
            SeriesType::Scatter | SeriesType::Bubble => {
                let stacked = stack_layout
                    .as_ref()
                    .map(|layout| layout.point_values[series_index].as_slice());
                draw_point_dataset(&mut items, spec, &frame, ser, stacked, n);
            }
        }
    }
    let datasets_end = items.len();
    items.extend(super::datalabels::draw(
        spec,
        &label_targets,
        Area {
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

    Ok(Scene {
        width: spec.width,
        height: spec.height,
        items,
    })
}

/// Draws a scatter / bubble dataset of a category chart: each point sits at its category
/// position (Chart.js parses its `x` through the category scale) and is sized like on a
/// point chart; `showLine` connects the points in data order. On a stacking value scale
/// `stacked` holds each point's stacked value (see [`stacked_layout`]).
fn draw_point_dataset(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    frame: &common::Frame,
    ser: &crate::ir::Series,
    stacked: Option<&[f64]>,
    n: usize,
) {
    let value = |index: usize, point: &crate::ir::Point| {
        stacked.map_or(point.y, |values| {
            values.get(index).copied().unwrap_or(f64::NAN)
        })
    };
    let pixel = |index: usize, point: &crate::ir::Point| {
        let y = value(index, point);
        (point.x.is_finite() && point.x >= 0.0 && y.is_finite()).then(|| {
            (
                common::x_index_band(spec, frame, point.x as usize, n).0,
                frame.ys.map(y),
            )
        })
    };
    if let Some(style) = ser.line_style.as_ref().filter(|style| style.show_line) {
        let line_start = items.len();
        let width = style.line_width.unwrap_or(ser.stroke_width);
        let segments = super::scatter::clipped_line_segments(
            ser.points
                .iter()
                .enumerate()
                .map(|(index, point)| pixel(index, point)),
            (
                frame.plot_left,
                frame.plot_right,
                frame.plot_top,
                frame.plot_bottom,
            ),
        );
        for points in segments {
            if style.border_dash.is_empty() {
                items.push(Prim::Polyline {
                    points,
                    stroke: ser.stroke_at(0),
                    stroke_width: width,
                });
            } else {
                items.push(Prim::StyledPolyline {
                    points,
                    stroke: ser.stroke_at(0),
                    stroke_width: width,
                    dash: style.border_dash.clone(),
                    dash_offset: style.border_dash_offset,
                });
            }
        }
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
            common::chartjs_line_overflow(ser, ser.points.len()),
        );
        common::wrap_line_cap_join_clipped(items, line_start, Some(style), clip);
    }
    let bubble = super::scatter::is_bubble_series(&spec.kind, ser);
    for (index, point) in ser.points.iter().enumerate() {
        if !common::axis_value_in_bounds(value(index, point), &frame.ticks) {
            continue;
        }
        let Some((cx, cy)) = pixel(index, point) else {
            continue;
        };
        common::chartjs_point_marker(
            items,
            cx,
            cy,
            super::scatter::point_radius(&spec.kind, bubble, point, ser.marker_radius_at(index)),
            ser.marker_fill_at(index),
            ser.marker_stroke_at(index),
            ser.marker_border_width_at(index),
            ser.marker_style_at(index),
            ser.marker_rotation_at(index),
        );
    }
}

/// Chart.js `indexAxis: "y"` mixed chart: the horizontal bar layout draws the frame and
/// the bar datasets, and each line dataset is drawn in a transposed frame (see
/// [`LineGeometry`]) and inserted where Chart.js paints it, datasets last to first.
fn build_horizontal(
    spec: &ChartSpec,
    m: &TextMeasurer,
    limits: &crate::guard::InputLimits,
) -> Result<Scene, String> {
    let (mut scene, layout) = super::bar::build_horizontal_with_geometry(spec, m);
    let stacked_ranges = horizontal_stacked_ranges(spec, &layout);
    let bands = super::bar::horizontal_index_bands(spec, &layout);
    // The transposed frame: the index axis runs along x (the real plot's top to bottom)
    // and values along y (the real plot's left to right).
    let frame = common::Frame {
        scene_width: spec.height,
        scene_height: spec.width,
        plot_left: layout.plot_top,
        plot_right: layout.plot_bottom,
        plot_top: layout.plot_left,
        plot_bottom: layout.plot_right,
        ticks: layout.value_ticks.clone(),
        ys: layout.value_scale.clone(),
        xs: None,
        x_linear: None,
        x_temporal_band_width: None,
        minor_ticks: Vec::new(),
        temporal_ticks: Vec::new(),
        y_temporal_ticks: Vec::new(),
        value_axes: Vec::new(),
        chartjs_x_labels: None,
        x_axis_offset: 0.0,
        extra_x_axes: Vec::new(),
        x_box_top: 0.0,
    };
    let index_position = |index: usize| bands.get(index).map_or(f64::NAN, |band| band.0);
    let geometry = LineGeometry {
        index_position: &index_position,
        transposed: true,
        // Chart.js `_getTargetPixel` takes the value scale's `bottom` / `top`, which on a
        // horizontal chart are the x axis box's y edges, read as x pixels.
        // Chart.js clips the fill to the chart area; a constant boundary clipped that way
        // is the boundary clamped into the plot's x range.
        fill_boundaries: Some((
            layout
                .value_axis_bottom
                .clamp(layout.plot_left, layout.plot_right),
            layout
                .plot_bottom
                .clamp(layout.plot_left, layout.plot_right),
        )),
        stack_bottom: Some(layout.value_axis_bottom),
        clip: None,
    };
    let span_gap_cache = super::line::new_span_gap_cache(spec);
    let mut label_targets = super::bar::horizontal_label_targets(spec, &layout.bars);
    let mut inserts: Vec<(usize, usize, Vec<Prim>)> = Vec::new();
    for (series_index, ser) in spec.series.iter().enumerate() {
        if ser.series_type != SeriesType::Line {
            continue;
        }
        let mut lines = Vec::new();
        draw_line_dataset(
            &mut lines,
            &mut label_targets,
            spec,
            &frame,
            &geometry,
            series_index,
            ser,
            stacked_ranges.as_deref(),
            limits,
            &span_gap_cache,
        )?;
        let at = layout
            .series_item_starts
            .get(series_index)
            .copied()
            .unwrap_or(scene.items.len());
        inserts.push((at, series_index, lines));
    }
    // Merge bars and lines in one pass; at one position the later dataset goes first
    // (Chart.js paints the last dataset first).
    inserts.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let line_count: usize = inserts.iter().map(|(_, _, lines)| lines.len()).sum();
    let mut merged = Vec::with_capacity(scene.items.len() + line_count);
    let mut bars = std::mem::take(&mut scene.items).into_iter();
    let mut taken = 0usize;
    for (at, _, lines) in inserts {
        let at = at.min(taken + bars.len());
        merged.extend(bars.by_ref().take(at - taken));
        taken = at;
        merged.extend(lines);
    }
    merged.extend(bars);
    let datasets_end = layout.datasets_end + line_count;
    merged.extend(super::datalabels::draw(
        spec,
        &label_targets,
        Area {
            left: layout.plot_left,
            top: layout.plot_top,
            right: layout.plot_right,
            bottom: layout.plot_bottom,
        },
        m,
    ));
    super::bar::horizontal_annotations(spec, &layout, m).insert_into(
        &mut merged,
        layout.datasets_start,
        datasets_end,
    );
    scene.items = merged;
    Ok(scene)
}

/// The stacked `(start, end)` values of a horizontal mixed chart, or `None` when its value
/// scale is not stacked. Like the vertical layout, a bar that `minBarLength` enlarged adds
/// its drawn length to the datasets stacked after it (Chart.js `_visualValues`), as the bar
/// layout settled it.
fn horizontal_stacked_ranges(
    spec: &ChartSpec,
    layout: &super::bar::HorizontalBarLayout,
) -> Option<Vec<Vec<(f64, f64)>>> {
    let value_stacked = matches!(
        spec.kind,
        crate::ir::ChartKind::Mixed {
            value_stacked: true,
            ..
        }
    );
    value_stacked.then(|| {
        stacked_value_ranges(spec, |series_index, category, start_v, end_v| {
            layout
                .stacked_visual_values
                .get(&(series_index, category))
                .copied()
                .unwrap_or(end_v - start_v)
        })
    })
}

/// The model geometry of a horizontal mixed chart: its layout, and each line dataset's
/// points as `(series, category, x, y)` in canvas pixels, at the values the lines are drawn
/// at. Points outside the value axis range are left out, like `line::line_points`.
pub(crate) fn horizontal_line_points(
    spec: &ChartSpec,
    m: &TextMeasurer,
) -> (
    super::bar::HorizontalBarLayout,
    Vec<(usize, usize, f64, f64)>,
) {
    let layout = super::bar::horizontal_bar_layout(spec, m);
    let stacked_ranges = horizontal_stacked_ranges(spec, &layout);
    let bands = super::bar::horizontal_index_bands(spec, &layout);
    let is_log = matches!(layout.value_scale, crate::scale::ValueScale::Log { .. });
    let mut points = Vec::new();
    for (series_index, ser) in spec.series.iter().enumerate() {
        if ser.series_type != SeriesType::Line {
            continue;
        }
        for (category, band) in bands.iter().enumerate().take(spec.categories.len()) {
            let Some(value) = ser
                .values
                .get(category)
                .copied()
                .filter(|v| v.is_finite() && (!is_log || *v > 0.0))
            else {
                continue;
            };
            let value = match &stacked_ranges {
                Some(ranges) => match ranges.get(series_index).and_then(|r| r.get(category)) {
                    Some(&(_, end)) if end.is_finite() && (!is_log || end > 0.0) => end,
                    _ => continue,
                },
                None => value,
            };
            if !common::axis_value_in_bounds(value, &layout.value_ticks) {
                continue;
            }
            points.push((
                series_index,
                category,
                layout.value_scale.map(value),
                band.0,
            ));
        }
    }
    (layout, points)
}

/// A bar dataset's place on a stacked value scale, per category.
struct BarStack<'a> {
    /// Stacked `(start, end)` values.
    ranges: &'a [(f64, f64)],
    /// Each segment's stack position (`None` when the dataset does not stack); a uniform
    /// `borderRadius` rounds only the exposed stack ends.
    positions: &'a [Option<StackPosition>],
    /// Stack ends for `borderSkipped: "middle"`, when a dataset uses it.
    middle: Option<&'a super::bar::MiddleStacks>,
}

/// Each dataset's `(start, end)` value per category on a stacked value scale, as Chart.js
/// `applyStack` computes it: datasets with one stack id on one value axis add up in
/// dataset order (see [`apply_stack`]). Like Chart.js `_visualValues`, a bar that
/// `minBarLength` enlarges contributes its drawn length to the datasets after it;
/// `visual_value(series, category, start, end)` returns that length, or the raw value.
/// A missing or non-finite value keeps `(NaN, NaN)` (the layout of `line::stack_offsets`).
fn stacked_value_ranges(
    spec: &ChartSpec,
    visual_value: impl FnMut(usize, usize, f64, f64) -> f64,
) -> Vec<Vec<(f64, f64)>> {
    stacked_layout(spec, visual_value).ranges
}

/// The stacked geometry of a stacking mixed chart, from [`stacked_layout`].
struct StackLayout {
    /// `(start, end)` values per series and category, as [`stacked_value_ranges`] returns.
    ranges: Vec<Vec<(f64, f64)>>,
    /// The stacked value of each point of a scatter / bubble series (NaN for a point that
    /// is not drawn); empty for the other series.
    point_values: Vec<Vec<f64>>,
}

/// Whether `series` is a scatter / bubble dataset placed on the categories of a mixed chart.
pub(crate) fn is_category_point_series(spec: &ChartSpec, series: &crate::ir::Series) -> bool {
    matches!(spec.kind, crate::ir::ChartKind::Mixed { .. })
        && matches!(series.series_type, SeriesType::Scatter | SeriesType::Bubble)
}

/// The indices of `series`' points per category, in data order. A point whose `x` is not
/// a category (NaN) is left out.
pub(crate) fn points_by_category(series: &crate::ir::Series, categories: usize) -> Vec<Vec<usize>> {
    let mut by_category = vec![Vec::new(); categories];
    for (index, point) in series.points.iter().enumerate() {
        if point.x.is_finite()
            && point.x >= 0.0
            && let Some(indices) = by_category.get_mut(point.x as usize)
        {
            indices.push(index);
        }
    }
    by_category
}

/// [`stacked_value_ranges`], plus the stacked values of scatter / bubble points. Chart.js
/// `updateStacks` keys a point by the category it parses to, so it stacks like a bar or
/// line value there: `applyStack` starts it from the datasets before it, and the datasets
/// after it see its value. When a dataset has several points in one category, each point
/// stacks on the same earlier values, and the last one is the value the later datasets
/// see (`stack[datasetIndex] = value` keeps the last write). A bubble stacks for the other
/// datasets and the value range but is drawn at its own value, as in Chart.js.
#[allow(clippy::needless_range_loop)] // `category` indexes values and ranges of every series.
fn stacked_layout(
    spec: &ChartSpec,
    mut visual_value: impl FnMut(usize, usize, f64, f64) -> f64,
) -> StackLayout {
    let (groups, group_count) = common::stack_group_indices(spec);
    let mut ranges: Vec<Vec<(f64, f64)>> = spec
        .series
        .iter()
        .map(|_| vec![(f64::NAN, f64::NAN); spec.categories.len()])
        .collect();
    let point_categories: Vec<Option<Vec<Vec<usize>>>> = spec
        .series
        .iter()
        .map(|series| {
            is_category_point_series(spec, series)
                .then(|| points_by_category(series, spec.categories.len()))
        })
        .collect();
    let mut point_values: Vec<Vec<f64>> = point_categories
        .iter()
        .zip(&spec.series)
        .map(|(categories, series)| match categories {
            Some(_) => vec![f64::NAN; series.points.len()],
            None => Vec::new(),
        })
        .collect();
    // Earlier `(series, raw, visual)` values per stack group. Chart.js updates controllers
    // in declaration order, so a dataset sees the visual value only of datasets declared
    // before it, and the raw value of the rest.
    let mut earlier: Vec<Vec<(usize, f64, f64)>> = vec![Vec::new(); group_count];
    let mut seen: Vec<f64> = Vec::new();
    for category in 0..spec.categories.len() {
        earlier.iter_mut().for_each(Vec::clear);
        for (series_index, ser) in spec.series.iter().enumerate() {
            if let Some(categories) = &point_categories[series_index] {
                let indices = &categories[category];
                let Some(&last) = indices.last() else {
                    continue;
                };
                let group = groups[series_index];
                seen.clear();
                seen.extend(earlier[group].iter().map(|&(other, raw, visual)| {
                    if spec.declared_before(other, series_index) {
                        visual
                    } else {
                        raw
                    }
                }));
                // `BubbleController.updateElements` places a bubble at its own value; only
                // `ScatterController` draws the stacked one.
                let draws_stacked = ser.series_type == SeriesType::Scatter;
                for &index in indices {
                    let value = ser.points[index].y;
                    if value.is_finite() {
                        point_values[series_index][index] = if draws_stacked {
                            apply_stack(value, &seen) + value
                        } else {
                            value
                        };
                    }
                }
                let value = ser.points[last].y;
                if value.is_finite() {
                    earlier[group].push((series_index, value, value));
                }
                continue;
            }
            let Some(&value) = ser.values.get(category) else {
                continue;
            };
            if !value.is_finite() {
                continue;
            }
            let group = groups[series_index];
            seen.clear();
            seen.extend(earlier[group].iter().map(|&(other, raw, visual)| {
                if spec.declared_before(other, series_index) {
                    visual
                } else {
                    raw
                }
            }));
            let start = apply_stack(value, &seen);
            let range = (start, start + value);
            ranges[series_index][category] = range;
            let visual = visual_value(series_index, category, range.0, range.1);
            earlier[group].push((series_index, value, visual));
        }
    }
    StackLayout {
        ranges,
        point_values,
    }
}

/// Where Chart.js `applyStack` starts `value`: the running sum begins at `value` and takes
/// each earlier finite value while the sum is zero or has that value's sign. So positive
/// and negative values stack apart, and a zero follows the order of the earlier values.
pub(crate) fn apply_stack(value: f64, earlier: &[f64]) -> f64 {
    let sum = earlier.iter().fold(value, |mut sum, &other| {
        push_stack(&mut sum, other);
        sum
    });
    sum - value
}

/// One step of Chart.js `applyStack`: adds `other` to the running `sum` unless their signs
/// differ. Keeping the sum of a zero value lets callers get `apply_stack(0.0, earlier)`
/// without rescanning `earlier`.
pub(super) fn push_stack(sum: &mut f64, other: f64) {
    if other.is_finite() && (*sum == 0.0 || sum.signum() == other.signum()) {
        *sum += other;
    }
}

/// A bar's `(base, head)` pixels from its `start`..`end` values, with `minBarLength` applied
/// as Chart.js `_calculateBarValuePixels`; the flag says whether the minimum enlarged it.
fn bar_value_pixels(
    frame: &common::Frame,
    ser: &crate::ir::Series,
    start_v: f64,
    end_v: f64,
    value: f64,
) -> (f64, f64, Option<(f64, f64)>) {
    if let Some(base_value) = ser.bar_geometry.and_then(|geometry| geometry.base) {
        // Chart.js draws a bar with a `base` option from that value to its (stacked) end.
        return super::bar::span_bar_pixels_with_visual(
            super::bar::BarSpan::from_base(base_value, end_v, value),
            ser.bar_geometry
                .and_then(|geometry| geometry.min_bar_length),
            &frame.ys,
            &frame.ticks,
            false,
            (frame.plot_top, frame.plot_bottom),
        );
    }
    let start_y = frame.ys.map(common::clip_axis_value(start_v, &frame.ticks));
    let end_y = frame.ys.map(common::clip_axis_value(end_v, &frame.ticks));
    let minimum = super::bar::min_bar_length_for_visible_interval(
        ser.bar_geometry
            .and_then(|geometry| geometry.min_bar_length),
        start_v,
        end_v,
        &frame.ticks,
        &frame.ys,
    );
    super::bar::min_bar_length_pixels(
        start_y,
        end_y,
        value,
        minimum,
        super::bar::min_bar_direction(value, &frame.ys, &frame.ticks, false),
        frame.plot_top,
        frame.plot_bottom,
    )
}

/// Whether each bar may round its uniform `borderRadius` on a stacked value scale, as
/// Chart.js `enableBorderRadius`: only the last bar dataset with a positive value and the
/// last with a negative value in a stack (per category) round; other segments meet flush.
#[cfg(test)]
fn stacked_bar_radius_enabled(spec: &ChartSpec) -> Vec<Vec<bool>> {
    stacked_bar_positions(spec)
        .into_iter()
        .map(|positions| {
            positions
                .into_iter()
                .map(|position| position != Some(StackPosition::Inner))
                .collect()
        })
        .collect()
}

/// Each bar's position in its stack per category on a stacked value scale (Chart.js
/// `stack._top` / `stack._bottom`): the last bar dataset with a positive value and the last
/// with a negative value in a stack are its ends. `None` marks a dataset that does not
/// stack (`isStacked` false: implicit stacking and no stack id).
#[allow(clippy::needless_range_loop)] // `category` indexes values of every series.
fn stacked_bar_positions(spec: &ChartSpec) -> Vec<Vec<Option<StackPosition>>> {
    let (groups, group_count) = common::stack_group_indices(spec);
    let mut positions: Vec<Vec<Option<StackPosition>>> = spec
        .series
        .iter()
        .map(|_| vec![Some(StackPosition::Inner); spec.categories.len()])
        .collect();
    for category in 0..spec.categories.len() {
        let mut top: Vec<Option<usize>> = vec![None; group_count];
        let mut bottom: Vec<Option<usize>> = vec![None; group_count];
        for (series_index, ser) in spec.series.iter().enumerate() {
            if ser.series_type != SeriesType::Bar {
                continue;
            }
            let Some(&value) = ser.values.get(category) else {
                continue;
            };
            let group = groups[series_index];
            if value > 0.0 {
                top[group] = Some(series_index);
            } else if value < 0.0 {
                bottom[group] = Some(series_index);
            }
        }
        for series_index in top.into_iter().flatten() {
            positions[series_index][category] = Some(StackPosition::Top);
        }
        for series_index in bottom.into_iter().flatten() {
            positions[series_index][category] = Some(StackPosition::Bottom);
        }
        // A dataset that does not stack always rounds, zero-valued bars included.
        for (series_index, ser) in spec.series.iter().enumerate() {
            if !spec.series_value_stacked(ser) {
                positions[series_index][category] = None;
            }
        }
    }
    positions
}

/// Paints one bar dataset at its slot in ascending Chart.js order. `stack` gives each
/// bar's stacked values and radius rule when the value scale stacks.
#[allow(clippy::too_many_arguments)]
fn draw_bar_dataset(
    items: &mut Vec<Prim>,
    labels: &mut Vec<LabelTarget>,
    series_index: usize,
    spec: &ChartSpec,
    frame: &common::Frame,
    ser: &crate::ir::Series,
    slots: &common::BarSlots,
    stack: Option<BarStack<'_>>,
) {
    let stacked = stack.as_ref().map(|stack| stack.ranges);
    let n = spec.categories.len().max(1);
    let base_v = common::clip_base_value(0.0, &frame.ticks);
    let baseline_y = frame.ys.map(base_v);
    // A logarithmic scale parses a zero or negative value as missing (Chart.js
    // `LogarithmicScale.parse`): no bar, like on a plain bar chart.
    let is_log = matches!(frame.ys, crate::scale::ValueScale::Log { .. });

    for i in 0..spec.categories.len() {
        // 欠損 / 非有限値はスロットを空けて次系列へ(dodge の色・位置整合を保つ)。
        let Some(&v) = ser.values.get(i) else {
            continue;
        };
        if !v.is_finite() || (is_log && v <= 0.0) {
            continue;
        }
        let (center, _, band_w) = common::x_index_band(spec, frame, i, n);
        let (slot, slot_count) = slots.at(spec, series_index, i);
        let (bx, bar_w) = super::bar::category_bar_bounds(
            center,
            band_w,
            slot,
            slot_count,
            ser.bar_geometry_at(i, spec.categories.len()),
        );
        let (start_v, end_v) = match stacked {
            Some(ranges) => match ranges.get(i).copied() {
                Some(range) if range.1.is_finite() => range,
                _ => continue,
            },
            None => (0.0, v),
        };
        let (base, head) = if let Some(start) = ser.bar_start(i) {
            // A floating bar spans `[start, end]` above the stack offset under it.
            let offset = if stacked.is_some() { start_v } else { 0.0 };
            let (float_start, float_end) = super::bar::floating_bar_span(start, v, offset);
            super::bar::span_bar_pixels(
                super::bar::BarSpan::floating(
                    start,
                    float_start,
                    float_end,
                    super::bar::actual_base(ser),
                ),
                ser.bar_geometry
                    .and_then(|geometry| geometry.min_bar_length),
                &frame.ys,
                &frame.ticks,
                false,
                (frame.plot_top, frame.plot_bottom),
            )
        } else if stacked.is_some() || ser.bar_geometry.is_some_and(|g| g.base.is_some()) {
            let (base, head, _) = bar_value_pixels(frame, ser, start_v, end_v, v);
            (base, head)
        } else {
            let vy = frame.ys.map(common::clip_axis_value(end_v, &frame.ticks));
            super::bar::enforce_min_bar_length(
                baseline_y,
                vy,
                v,
                super::bar::min_bar_length_for_visible_interval(
                    ser.bar_geometry
                        .and_then(|geometry| geometry.min_bar_length),
                    start_v,
                    end_v,
                    &frame.ticks,
                    &frame.ys,
                ),
                super::bar::min_bar_direction(v, &frame.ys, &frame.ticks, false),
                frame.plot_top,
                frame.plot_bottom,
            )
        };
        let label_values = match (
            ser.bar_start(i),
            ser.bar_geometry.and_then(|geometry| geometry.base),
        ) {
            (Some(start), _) => super::bar::floating_bar_span(
                start,
                v,
                if stacked.is_some() { start_v } else { 0.0 },
            ),
            (None, Some(base_value)) => (base_value, end_v),
            (None, None) => (start_v, end_v),
        };
        let (label_top, label_bottom) = super::bar::unclipped_bar_ends(
            (base, head),
            label_values,
            ser.bar_geometry
                .and_then(|geometry| geometry.min_bar_length),
            &frame.ys,
            &frame.ticks,
        )
        .map_or((base.min(head), base.max(head)), |(base, head)| {
            (base.min(head), base.max(head))
        });
        let y_top = base.min(head);
        let h = (head - base).abs();
        let position = stack
            .as_ref()
            .and_then(|stack| stack.positions.get(i).copied().flatten());
        let middle = stack
            .as_ref()
            .and_then(|stack| stack.middle)
            .and_then(|middle| middle.position(spec, series_index, i));
        let primitive = super::bar::series_bar_primitive(
            BarBounds {
                x: bx,
                y: y_top,
                w: bar_w,
                h,
            },
            ser,
            i,
            if base >= head {
                BarSide::Bottom
            } else {
                BarSide::Top
            },
            // Chart.js `enableBorderRadius` always rounds a floating bar.
            ser.bar_start(i).is_some() || position != Some(StackPosition::Inner),
            middle,
            None,
        );
        // With `offset: false` the edge categories sit on the plot edges and Chart.js clips
        // their bars to the chart area.
        let primitive = if matches!(spec.x_positions, crate::ir::XPositions::Category)
            && !spec.x_axis.offset
            && (bx < frame.plot_left || bx + bar_w > frame.plot_right)
        {
            super::bar::clip_bar_primitive_to_plot(primitive, frame)
        } else {
            primitive
        };
        items.push(primitive);
        if ser.data_label.is_some() {
            labels.push(LabelTarget {
                series: series_index,
                index: i,
                geometry: LabelGeometry::Bar {
                    left: bx,
                    top: label_top,
                    right: bx + bar_w,
                    bottom: label_bottom,
                    horizontal: false,
                },
            });
        }
    }
}

/// Paints the area, line, markers, and labels for one mixed-chart line dataset.
#[allow(clippy::too_many_arguments)]
/// Where a line dataset's points go: the category position along the index axis, and
/// whether the chart is horizontal (Chart.js `indexAxis: "y"`).
///
/// A horizontal chart draws in a transposed frame (index along x, value along y, with
/// the value scale mapping to real x pixels) and swaps every coordinate afterwards, so
/// curves, fills and clipping follow the index axis as Chart.js computes them.
struct LineGeometry<'a> {
    index_position: &'a dyn Fn(usize) -> f64,
    transposed: bool,
    /// The transposed frame-y pixels of Chart.js `fill: "start"` / `"end"`.
    fill_boundaries: Option<(f64, f64)>,
    /// The value scale box's `bottom`, unclamped: the frame-x where Chart.js
    /// `_buildStackLine` puts its boundary line on a horizontal chart.
    stack_bottom: Option<f64>,
    /// What a dataset with a Chart.js `clip` needs to cut itself at its clip rectangle:
    /// the chart's frame and, per value axis, whether some value lies past its bounds.
    /// `None` (a horizontal chart) keeps values clamped to the axis edge.
    clip: Option<ClipContext<'a>>,
}

/// See [`LineGeometry::clip`].
struct ClipContext<'a> {
    base_frame: &'a common::Frame,
    values_escape: &'a std::cell::RefCell<std::collections::HashMap<usize, bool>>,
}

#[allow(clippy::too_many_arguments)]
fn draw_line_dataset(
    items: &mut Vec<Prim>,
    labels: &mut Vec<LabelTarget>,
    spec: &ChartSpec,
    frame: &common::Frame,
    geometry: &LineGeometry<'_>,
    series_index: usize,
    ser: &crate::ir::Series,
    offsets: Option<&[Vec<(f64, f64)>]>,
    limits: &crate::guard::InputLimits,
    span_gap_cache: &super::line::SpanGapCache,
) -> Result<(), String> {
    // The value each point is drawn at: the stacked end on a stacked value scale.
    // A logarithmic scale parses a zero or negative value as missing (Chart.js
    // `LogarithmicScale.parse`), so the line breaks there.
    let is_log = matches!(frame.ys, crate::scale::ValueScale::Log { .. });
    let drawn_value = |i: usize| -> Option<f64> {
        let v = ser.values.get(i).copied()?;
        if !v.is_finite() || (is_log && v <= 0.0) {
            return None;
        }
        match offsets {
            Some(offsets) => offsets
                .get(series_index)?
                .get(i)
                .map(|&(_, end)| end)
                .filter(|end| end.is_finite() && (!is_log || *end > 0.0)),
            None => Some(v),
        }
    };
    let first_item = items.len();
    // A dataset with a Chart.js clip keeps values past the axis range and is cut at its
    // clip rectangle (`apply_dataset_clip`), like on a line chart.
    let clip_context = geometry
        .clip
        .as_ref()
        .filter(|_| super::line::series_clip(ser).is_some());
    // 有効点列: (x, y, 元カテゴリインデックス)。欠損・非有限値を除外。
    // 元インデックスは gap 検出とラベル lookup に使う。
    let valid: Vec<(f64, f64, usize)> = (0..spec.categories.len())
        .filter_map(|i| {
            let v = drawn_value(i)?;
            let x = (geometry.index_position)(i);
            let y = if clip_context.is_some() {
                super::line::plotted_pixel(ser, v, &frame.ticks, &frame.ys)
            } else {
                frame.ys.map(common::clip_axis_value(v, &frame.ticks))
            };
            Some((x, y, i))
        })
        .collect();

    // 元インデックスで欠損区間を先に分割し(spanGaps なら繋ぐ)、各区間を個別に間引く。
    let segments = super::line::segments_for_valid_points(
        &valid,
        ser.span_gaps,
        common::absent_categories(ser),
    );
    let decimation = crate::layout::decimate::resolve(
        &spec.decimation,
        frame.plot_right - frame.plot_left,
        valid.len(),
    );
    let decimated = decimation.is_some();
    let segments = if let Some((algorithm, samples)) = decimation {
        crate::layout::decimate::decimate_segments(&segments, algorithm, samples)
    } else {
        segments
    };

    // area(背面): 線と同じくセグメント単位で 1 つずつ閉多角形を描く(line.rs と同挙動)。
    // gap を跨いだ塗りを防ぐ。非 null / 非 gap 系列では 1 セグメントで従来と同一のパス
    // データを出力する(バイト不変)。
    if ser.area {
        if ser.area_fill.is_some() {
            items.extend(super::line::chartjs_area_fill_primitives(
                spec,
                frame,
                series_index,
                &segments,
                offsets,
                decimated,
                limits.max_categorical_primitives,
                span_gap_cache,
                super::line::FillGeometry {
                    index_position: Some(geometry.index_position),
                    transposed_boundaries: geometry.fill_boundaries,
                    stack_bottom: geometry.stack_bottom,
                },
            )?);
        } else {
            let baseline_y = frame.ys.map(common::clip_base_value(0.0, &frame.ticks));
            for seg in &segments {
                if seg.is_empty() {
                    continue;
                }
                let mut d = String::new();
                for (k, &(x, y, _)) in seg.iter().enumerate() {
                    let cmd = if k == 0 { 'M' } else { 'L' };
                    write!(d, "{} {} {} ", cmd, fmt_num(x), fmt_num(y)).unwrap();
                }
                let (last_x, _, _) = seg[seg.len() - 1];
                let (first_x, _, _) = seg[0];
                write!(
                    d,
                    "L {} {} L {} {} Z",
                    fmt_num(last_x),
                    fmt_num(baseline_y),
                    fmt_num(first_x),
                    fmt_num(baseline_y)
                )
                .unwrap();
                items.push(Prim::Path {
                    d,
                    fill: Some(ser.fill_at(0)),
                    stroke: None,
                    stroke_width: 0.0,
                });
            }
        }
    }

    // 線: セグメントごとに描く(gap で線が途切れる)。
    let line_start = items.len();
    let line_style = ser.line_style.as_ref();
    let show_line = line_style.is_none_or(|style| style.show_line);
    let border_dash = line_style.map_or(&[][..], |style| style.border_dash.as_slice());
    let border_dash_offset = line_style.map_or(0.0, |style| style.border_dash_offset);
    for seg in &segments {
        if !show_line || seg.len() < 2 {
            continue;
        }
        let xy: Vec<(f64, f64)> = seg.iter().map(|&(x, y, _)| (x, y)).collect();
        if let Some(step_mode) = ser.step_mode {
            // Chart.js `_steppedLineTo` steps along the canvas x, which a transposed frame
            // holds in y.
            let points = if geometry.transposed {
                super::line::transposed_step_points(xy.into_iter(), step_mode)
            } else {
                super::line::step_points(xy.into_iter(), step_mode)
            };
            items.push(if border_dash.is_empty() {
                Prim::Polyline {
                    points,
                    stroke: ser.stroke_at(0),
                    stroke_width: ser.stroke_width,
                }
            } else {
                Prim::StyledPolyline {
                    points,
                    stroke: ser.stroke_at(0),
                    stroke_width: ser.stroke_width,
                    dash: border_dash.to_vec(),
                    dash_offset: border_dash_offset,
                }
            });
            continue;
        }
        let cap = super::chartjs_spline::CapArea::new(
            frame.plot_left,
            frame.plot_right,
            frame.plot_top,
            frame.plot_bottom,
        );
        if !border_dash.is_empty() {
            match ser.interpolation {
                crate::ir::LineInterpolation::Linear => {
                    items.push(Prim::StyledPolyline {
                        points: xy,
                        stroke: ser.stroke_at(0),
                        stroke_width: ser.stroke_width,
                        dash: border_dash.to_vec(),
                        dash_offset: border_dash_offset,
                    });
                }
                crate::ir::LineInterpolation::ChartjsMonotone => {
                    items.push(Prim::StyledPath {
                        d: super::chartjs_spline::monotone_path(&xy, Some(cap)),
                        stroke: ser.stroke_at(0),
                        stroke_width: ser.stroke_width,
                        dash: border_dash.to_vec(),
                        dash_offset: border_dash_offset,
                    });
                }
                crate::ir::LineInterpolation::Monotone => {
                    items.push(Prim::StyledPath {
                        d: super::monotone::monotone_path(&xy),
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
                crate::ir::LineInterpolation::CatmullRom { tension } => {
                    items.push(Prim::StyledPath {
                        d: super::chartjs_spline::spline_path(
                            &xy,
                            tension,
                            Some(super::chartjs_spline::CapArea::new(
                                frame.plot_left,
                                frame.plot_right,
                                frame.plot_top,
                                frame.plot_bottom,
                            )),
                        ),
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
                let xy = if super::line::chartjs_fast_path_enabled(ser, decimated) {
                    super::line::chartjs_fast_path(&xy, false)
                } else {
                    xy
                };
                items.push(Prim::Polyline {
                    points: xy,
                    stroke: ser.stroke_at(0),
                    stroke_width: ser.stroke_width,
                });
            }
            crate::ir::LineInterpolation::ChartjsMonotone => {
                items.push(Prim::Path {
                    d: super::chartjs_spline::monotone_path(&xy, Some(cap)),
                    fill: None,
                    stroke: Some(ser.stroke_at(0)),
                    stroke_width: ser.stroke_width,
                });
            }
            crate::ir::LineInterpolation::Monotone => {
                items.push(Prim::Path {
                    d: super::monotone::monotone_path(&xy),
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
            crate::ir::LineInterpolation::CatmullRom { tension } => {
                let d = super::chartjs_spline::spline_path(
                    &xy,
                    tension,
                    Some(super::chartjs_spline::CapArea::new(
                        frame.plot_left,
                        frame.plot_right,
                        frame.plot_top,
                        frame.plot_bottom,
                    )),
                );
                items.push(Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(ser.stroke_at(0)),
                    stroke_width: ser.stroke_width,
                });
            }
        }
    }
    // A horizontal chart's frame runs the index axis (`y`) along x and the value axis (`x`)
    // along y with its minimum at the top.
    let (index_axis, value_axis) = if geometry.transposed {
        (&spec.y_axis, &spec.x_axis)
    } else {
        (&spec.x_axis, spec.value_axis(ser.value_axis))
    };
    if clip_context.is_some() {
        // `apply_dataset_clip` cuts the whole dataset, caps included.
        common::wrap_line_cap_join(items, line_start, line_style.map(|style| &**style));
    } else {
        let clip = common::chartjs_default_clip_rect(
            (
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
            ),
            index_axis,
            value_axis,
            geometry.transposed,
            common::chartjs_line_overflow(ser, ser.values.len()),
        );
        common::wrap_line_cap_join_clipped(
            items,
            line_start,
            line_style.map(|style| &**style),
            clip,
        );
    }
    let point_start = items.len();

    if geometry.transposed {
        for prim in &mut items[first_item..] {
            transpose_prim(prim);
        }
    }
    // Markers and labels keep their own shape: only their position is transposed.
    let place = |x: f64, y: f64| if geometry.transposed { (y, x) } else { (x, y) };

    // 間引いた長い線は既定マーカーを抑制し、点が唯一の表現となる線なし / 単点区間は残す。
    for seg in &segments {
        for &(cx, cy, cat) in seg {
            // Chart.js `pointRadius` arrays give each point its own radius.
            let radius = match (decimated, ser.marker_radius_at(cat)) {
                (_, Some(radius)) if radius > 0.0 => radius,
                (_, Some(_)) => continue,
                (false, None) => MARKER_R,
                (true, None) if !show_line || seg.len() < 2 => MARKER_R,
                (true, None) => continue,
            };
            if clip_context.is_some() {
                // Chart.js `PointElement.draw`: a point whose hover-sized marker misses the
                // chart area is skipped, whatever the dataset clip.
                let margin = common::chartjs_point_size(ser, cat) / 2.0;
                if !(cx > frame.plot_left - margin
                    && cx < frame.plot_right + margin
                    && cy > frame.plot_top - margin
                    && cy < frame.plot_bottom + margin)
                {
                    continue;
                }
            } else if !drawn_value(cat)
                .is_some_and(|value| common::axis_value_in_bounds(value, &frame.ticks))
            {
                continue;
            }
            let (cx, cy) = place(cx, cy);
            common::chartjs_point_marker(
                items,
                cx,
                cy,
                radius,
                ser.marker_fill_at(cat),
                ser.marker_stroke_at(cat),
                ser.marker_border_width_at(cat),
                ser.marker_style_at(cat),
                ser.marker_rotation_at(cat),
            );
        }
    }

    if let Some(context) = clip_context {
        let fill_may_escape = line_start > first_item
            && super::line::fill_may_escape(
                spec,
                context.base_frame,
                frame,
                ser,
                offsets.is_some() && spec.series_value_stacked(ser),
                &mut context.values_escape.borrow_mut(),
            );
        super::line::apply_dataset_clip(
            items,
            super::line::DatasetDrawRange {
                fill_start: first_item,
                line_start,
                point_start,
                separate_points: false,
            },
            ser,
            frame,
            // The points drawn, after decimation.
            &segments.iter().flatten().copied().collect::<Vec<_>>(),
            show_line,
            fill_may_escape,
            false,
        );
    }

    // chartjs-plugin-datalabels labels sit on the point marker (`point` positioner).
    if ser.data_label.is_some() {
        for &(x, _, index) in segments.iter().flatten() {
            let radius = ser.marker_radius_at(index).unwrap_or(MARKER_R).max(0.0);
            // Out-of-range points keep their label where the point would be.
            let Some(y) = drawn_value(index).and_then(|value| {
                super::datalabels::unclipped_pixel(frame.ys.map(value), spec.height.max(spec.width))
            }) else {
                continue;
            };
            let (x, y) = place(x, y);
            labels.push(LabelTarget {
                series: series_index,
                index,
                geometry: LabelGeometry::Point { x, y, radius },
            });
        }
    }

    Ok(())
}

/// Swaps x and y in a primitive drawn in a transposed frame (see [`LineGeometry`]).
fn transpose_prim(prim: &mut Prim) {
    let swap_points = |points: &mut Vec<(f64, f64)>| {
        for point in points.iter_mut() {
            *point = (point.1, point.0);
        }
    };
    let swap_clip = |clip: &mut crate::scene::ClipRect| {
        *clip = crate::scene::ClipRect {
            x: clip.y,
            y: clip.x,
            w: clip.h,
            h: clip.w,
        };
    };
    match prim {
        Prim::Polyline { points, .. } | Prim::StyledPolyline { points, .. } => swap_points(points),
        Prim::Path { d, .. }
        | Prim::EvenOddPath { d, .. }
        | Prim::StyledPath { d, .. }
        | Prim::GradientPath { d, .. } => *d = transpose_path_data(d),
        Prim::ClippedPath { d, clip, .. } => {
            *d = transpose_path_data(d);
            swap_clip(clip);
        }
        Prim::Rect { x, y, w, h, .. } => {
            std::mem::swap(x, y);
            std::mem::swap(w, h);
        }
        // Only drawn for Vega-Lite.
        Prim::GradientRect(_) | Prim::GradientShape(_) => {}
        Prim::Line { x1, y1, x2, y2, .. } => {
            std::mem::swap(x1, y1);
            std::mem::swap(x2, y2);
        }
        Prim::Circle { cx, cy, .. } => std::mem::swap(cx, cy),
        Prim::ClippedCircle { cx, cy, clip, .. } => {
            std::mem::swap(cx, cy);
            swap_clip(clip);
        }
        Prim::Text { x, y, .. } => std::mem::swap(x, y),
        Prim::StyledText(text) => std::mem::swap(&mut text.x, &mut text.y),
        Prim::Group {
            translate_x,
            translate_y,
            clip,
            children,
        } => {
            std::mem::swap(translate_x, translate_y);
            if let Some(clip) = clip {
                swap_clip(clip);
            }
            for child in children {
                transpose_prim(child);
            }
        }
        Prim::StrokeStyle { children, .. } => {
            for child in children {
                transpose_prim(child);
            }
        }
        Prim::Shadow(shadow) => {
            let (left, top, right, bottom) = shadow.bounds;
            shadow.bounds = (top, left, bottom, right);
            shadow.offset = (shadow.offset.1, shadow.offset.0);
            for child in &mut shadow.children {
                transpose_prim(child);
            }
        }
        Prim::Image {
            x,
            y,
            width,
            height,
            ..
        } => {
            std::mem::swap(x, y);
            std::mem::swap(width, height);
        }
    }
}

/// Swaps x and y in absolute SVG path data made of space-separated tokens (`M`, `L`, `C`,
/// `S`, `Q`, `T`, `H`, `V`, `Z`), as the layout writes it.
fn transpose_path_data(d: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut pending: Vec<&str> = Vec::new();
    let mut command = ' ';
    let flush = |pending: &mut Vec<&str>, out: &mut Vec<String>, command: char| {
        match command {
            'H' | 'V' => out.extend(pending.iter().map(|token| (*token).to_owned())),
            _ => {
                for pair in pending.chunks(2) {
                    if let [x, y] = pair {
                        out.push((*y).to_owned());
                        out.push((*x).to_owned());
                    } else {
                        out.extend(pair.iter().map(|token| (*token).to_owned()));
                    }
                }
            }
        }
        pending.clear();
    };
    for token in d.split_whitespace() {
        let mut chars = token.chars();
        if let (Some(first), None) = (chars.next(), chars.next())
            && first.is_ascii_alphabetic()
        {
            flush(&mut pending, &mut out, command);
            command = first;
            out.push(
                match first {
                    'H' => 'V',
                    'V' => 'H',
                    other => other,
                }
                .to_string(),
            );
            continue;
        }
        pending.push(token);
    }
    flush(&mut pending, &mut out, command);
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;
    use crate::text::TextMeasurer;

    #[test]
    fn transposed_path_data_swaps_every_coordinate_pair() {
        assert_eq!(
            transpose_path_data("M 1 2 L 3 4 C 5 6 7 8 9 10 H 11 V 12 Z"),
            "M 2 1 L 4 3 C 6 5 8 7 10 9 V 11 H 12 Z"
        );
    }

    #[test]
    fn horizontal_line_chart_honors_span_gaps_and_steps_along_the_value_axis() {
        // Chart.js `_steppedLineTo` steps along canvas x, the value axis of a horizontal
        // chart; `spanGaps` joins the line across the missing category.
        let spec = chartjs::parse(
            r##"{"type":"line","data":{"labels":["A","B","C"],"datasets":[
              {"data":[4,null,2],"borderColor":"#ff0000","stepped":"before","spanGaps":true}]},
              "options":{"indexAxis":"y","scales":{"x":{"min":0,"max":6}}}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let stroke = spec.series[0].stroke_at(0);
        let points = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Polyline {
                    points, stroke: s, ..
                } if *s == stroke => Some(points.clone()),
                _ => None,
            })
            .expect("one joined line");
        let (x4, x2) = (layout.value_scale.map(4.0), layout.value_scale.map(2.0));
        let expected = [
            (x4, layout.plot_top),
            (x2, layout.plot_top),
            (x2, layout.plot_bottom),
        ];
        assert_eq!(points.len(), expected.len(), "{points:?}");
        for ((x, y), (ex, ey)) in points.iter().zip(expected) {
            assert!((x - ex).abs() < 1e-6 && (y - ey).abs() < 1e-6, "{points:?}");
        }
    }

    #[test]
    fn horizontal_stepped_fill_follows_the_stepped_line() {
        // `stepped: "before"` from A(1) to B(3) turns at (x(3), A); the fill to the origin
        // takes the same corner instead of the diagonal.
        let spec = chartjs::parse(
            r##"{"type":"line","data":{"labels":["A","B"],"datasets":[
              {"data":[1,3],"stepped":"before","fill":"origin","backgroundColor":"#00ff00"}]},
              "options":{"indexAxis":"y","scales":{"x":{"min":0,"max":4}}}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let fill = spec.series[0]
            .area_fill
            .as_ref()
            .unwrap()
            .above
            .unwrap_or(spec.series[0].fill_at(0));
        let d = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path {
                    d, fill: Some(f), ..
                } if *f == fill => Some(d.clone()),
                _ => None,
            })
            .expect("fill path");
        let numbers: Vec<f64> = d
            .split(|c: char| c.is_ascii_alphabetic() || c.is_whitespace() || c == ',')
            .filter_map(|token| token.parse().ok())
            .collect();
        let corner = (layout.value_scale.map(3.0), layout.plot_top);
        assert!(
            numbers
                .chunks(2)
                .any(|pair| (pair[0] - corner.0).abs() < 0.01 && (pair[1] - corner.1).abs() < 0.01),
            "fill path {d} misses the step corner {corner:?}"
        );
    }

    /// The `fill` path drawn in `color`, as numbers.
    fn fill_path_numbers(scene: &Scene, color: crate::ir::Color) -> Option<(String, Vec<f64>)> {
        scene.items.iter().find_map(|prim| match prim {
            Prim::Path {
                d, fill: Some(f), ..
            } if *f == color => Some((
                d.clone(),
                d.split(|c: char| c.is_ascii_alphabetic() || c.is_whitespace() || c == ',')
                    .filter_map(|token| token.parse().ok())
                    .collect(),
            )),
            _ => None,
        })
    }

    #[test]
    fn horizontal_fill_to_a_span_gaps_line_follows_its_bridged_stroke() {
        // The target bridges its missing category on spanGaps, so the fill between the two
        // lines is drawn along the bridge instead of being dropped.
        let spec = chartjs::parse(
            r##"{"type":"line","data":{"labels":["A","B","C"],"datasets":[
              {"data":[1,null,2],"spanGaps":true},
              {"data":[3,4,5],"fill":0,"backgroundColor":"#00ff00"}]},
              "options":{"indexAxis":"y","scales":{"x":{"min":0,"max":6}}}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let fill = spec.series[1]
            .area_fill
            .as_ref()
            .unwrap()
            .above
            .unwrap_or(spec.series[1].fill_at(0));
        let (d, numbers) = fill_path_numbers(&scene, fill).expect("fill path");
        // The bridge's midpoint at category B: value 1.5.
        let bands = super::super::bar::horizontal_category_bands(
            &spec,
            layout.plot_top,
            layout.plot_bottom,
        );
        let corner = (layout.value_scale.map(1.5), bands[1].0);
        assert!(
            numbers
                .chunks(2)
                .any(|pair| (pair[0] - corner.0).abs() < 0.01 && (pair[1] - corner.1).abs() < 0.01),
            "fill path {d} misses the bridged target point {corner:?}"
        );
    }

    #[test]
    fn horizontal_monotone_fill_curves_like_its_stroke() {
        let spec = chartjs::parse(
            r##"{"type":"line","data":{"labels":["A","B","C","D"],"datasets":[
              {"data":[1,5,2,6],"fill":true,"cubicInterpolationMode":"monotone",
               "backgroundColor":"#00ff00"}]},
              "options":{"indexAxis":"y"}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let fill = spec.series[0]
            .area_fill
            .as_ref()
            .unwrap()
            .above
            .unwrap_or(spec.series[0].fill_at(0));
        // A linear fill has the 4 data points and 2 base corners; the curve is sampled finer.
        let (d, numbers) = fill_path_numbers(&scene, fill).expect("fill path");
        assert!(numbers.len() / 2 > 10, "monotone fill {d} is not curved");
    }

    #[test]
    fn horizontal_mixed_without_index_offset_centers_and_clips_edge_bars() {
        // `y.offset: false` puts categories A and C on the plot edges; their bars center on
        // the category like Chart.js and are clipped to the plot area.
        let spec = chartjs::parse(
            r##"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[
              {"type":"bar","data":[3,5,2],"backgroundColor":"#ff0000"},
              {"type":"line","data":[2,4,3]}]},
              "options":{"indexAxis":"y","scales":{"y":{"offset":false}}}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let red = spec.series[0].fill_at(0);
        let clipped: Vec<_> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::ClippedPath {
                    fill: Some(f),
                    clip,
                    ..
                } if *f == red => Some(clip),
                _ => None,
            })
            .collect();
        assert_eq!(clipped.len(), 2, "both edge bars are clipped");
        for clip in clipped {
            assert_eq!(clip.y, layout.plot_top);
            assert_eq!(clip.y + clip.h, layout.plot_bottom);
        }
        let middle = layout
            .bars
            .iter()
            .find(|bar| bar.series == 0 && bar.index == 1)
            .unwrap();
        let center = (layout.plot_top + layout.plot_bottom) / 2.0;
        assert!((middle.y + middle.h / 2.0 - center).abs() < 1e-9);
    }

    #[test]
    fn horizontal_mixed_time_index_without_offset_clips_edge_bars() {
        let spec = chartjs::parse(
            r##"{"type":"bar","data":{"labels":["2024-01-01","2024-01-02","2024-01-03"],
              "datasets":[{"type":"bar","data":[3,5,2],"backgroundColor":"#ff0000"},
              {"type":"line","data":[2,4,3]}]},
              "options":{"indexAxis":"y","scales":{"y":{"type":"time","offset":false}}}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let red = spec.series[0].fill_at(0);
        let clipped = scene
            .items
            .iter()
            .filter(|prim| matches!(prim, Prim::ClippedPath { fill: Some(f), .. } if *f == red))
            .count();
        assert_eq!(clipped, 2, "both edge bars are clipped");
    }

    #[test]
    fn horizontal_line_chart_puts_categories_edge_to_edge() {
        // Chart.js `type: "line"` with `indexAxis: "y"`: no offset, so the first category
        // sits on the plot top and the last on the plot bottom.
        let spec = chartjs::parse(
            r##"{"type":"line","data":{"labels":["A","B","C"],"datasets":[
              {"data":[4,2,6],"borderColor":"#ff0000"}]},
              "options":{"indexAxis":"y"}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let stroke = spec.series[0].stroke_at(0);
        let points = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Polyline {
                    points, stroke: s, ..
                } if *s == stroke => Some(points.clone()),
                _ => None,
            })
            .expect("line polyline");
        let middle = (layout.plot_top + layout.plot_bottom) / 2.0;
        for ((x, y), (value, expected_y)) in points.iter().zip([4.0, 2.0, 6.0].iter().zip([
            layout.plot_top,
            middle,
            layout.plot_bottom,
        ])) {
            assert!((y - expected_y).abs() < 1e-6, "y {y} vs {expected_y}");
            assert!((x - layout.value_scale.map(*value)).abs() < 1e-6);
        }
        assert!(layout.bars.is_empty());
        assert!(
            (layout.value_scale.map(2.0) - layout.plot_left).abs() < 1e-6,
            "no beginAtZero: the value scale starts at the data"
        );
    }

    #[test]
    fn horizontal_mixed_draws_lines_along_the_category_axis() {
        // Chart.js `indexAxis: "y"`: the line visits each category band's centre top to
        // bottom at its value's x, and the bar dataset (first) is painted over the line.
        let spec = chartjs::parse(
            r##"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[
              {"data":[3,5,2],"backgroundColor":"#0000ff"},
              {"type":"line","data":[4,2,6],"borderColor":"#ff0000"}]},
              "options":{"indexAxis":"y","scales":{"x":{"min":0,"max":6}}}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let line_fill = spec.series[1].stroke_at(0);
        let (position, points) = scene
            .items
            .iter()
            .enumerate()
            .find_map(|(position, prim)| match prim {
                Prim::Polyline { points, stroke, .. } if *stroke == line_fill => {
                    Some((position, points.clone()))
                }
                _ => None,
            })
            .expect("line polyline");
        let bands = super::super::bar::horizontal_category_bands(
            &spec,
            layout.plot_top,
            layout.plot_bottom,
        );
        for ((x, y), (value, band)) in points.iter().zip([4.0, 2.0, 6.0].iter().zip(&bands)) {
            assert!((y - band.0).abs() < 1e-6);
            assert!((x - layout.value_scale.map(*value)).abs() < 1e-6);
        }
        let bar_fill = spec.series[0].fill_at(0);
        let last_bar = scene
            .items
            .iter()
            .rposition(|prim| {
                matches!(prim, Prim::Rect { fill, .. } | Prim::Path { fill: Some(fill), .. } if *fill == bar_fill)
            })
            .expect("bars");
        assert!(position < last_bar, "the first dataset paints last");
        assert_eq!(layout.bars.len(), 3, "the line dataset draws no bars");
    }

    #[test]
    fn horizontal_mixed_bars_stack_on_earlier_line_values() {
        // Chart.js `getStackKey` puts a line and a bar with the same stack id in one stack,
        // so the bar starts where the earlier line value ends.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
              {"type":"line","data":[10,10],"stack":"s"},
              {"data":[5,5],"stack":"s"}]},
              "options":{"indexAxis":"y","scales":{"x":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        assert_eq!(layout.bars.len(), 2);
        for bar in &layout.bars {
            assert!(
                (bar.x - layout.value_scale.map(10.0)).abs() < 1e-6,
                "{bar:?}"
            );
            assert!(
                (bar.x + bar.w - layout.value_scale.map(15.0)).abs() < 1e-6,
                "{bar:?}"
            );
        }
    }

    #[test]
    fn horizontal_mixed_accepts_a_time_index_axis() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["2024-01-01","2024-01-03","2024-01-10"],
              "datasets":[{"data":[5,8,3]},{"type":"line","data":[2,6,4]}]},
              "options":{"indexAxis":"y","scales":{"y":{"type":"time"}}}}"#,
            true,
        )
        .unwrap();
        crate::guard::validate_spec(&spec, &crate::guard::InputLimits::default())
            .expect("horizontal mixed time axis renders");
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        assert!(
            scene
                .items
                .iter()
                .any(|prim| matches!(prim, Prim::Polyline { points, .. } if points.len() == 3))
        );
    }

    #[test]
    fn horizontal_mixed_fill_follows_the_target_line_on_a_time_axis() {
        // The fill's target boundary uses the same irregular temporal bands as the lines.
        let spec = chartjs::parse(
            r##"{"type":"bar","data":{"labels":["2024-01-01","2024-01-03","2024-01-10"],
              "datasets":[{"data":[1,1,1]},
                {"type":"line","data":[2,6,4],"borderColor":"#ff0000"},
                {"type":"line","data":[5,7,8],"fill":"-1","backgroundColor":"#00ff00"}]},
              "options":{"indexAxis":"y","scales":{"y":{"type":"time"}}}}"##,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let target = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Polyline { points, stroke, .. } if *stroke == spec.series[1].stroke_at(0) => {
                    Some(points.clone())
                }
                _ => None,
            })
            .expect("target line");
        let fill_fill = spec.series[2].fill_at(0);
        let fill_ys: Vec<f64> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Path {
                    d,
                    fill: Some(fill),
                    ..
                } if *fill == fill_fill => Some(d.clone()),
                _ => None,
            })
            .flat_map(|d| {
                d.split(|c: char| c.is_ascii_alphabetic() || c == ' ' || c == ',')
                    .filter_map(|n| n.parse::<f64>().ok())
                    .collect::<Vec<_>>()
                    .chunks(2)
                    .filter_map(|pair| pair.get(1).copied())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert!(!fill_ys.is_empty(), "fill path");
        let lo = fill_ys.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = fill_ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // The time axis runs up from the earliest date: the last point is the highest.
        assert!((lo - target[2].1).abs() < 0.01, "{lo} vs {:?}", target);
        assert!((hi - target[0].1).abs() < 0.01, "{hi} vs {:?}", target);
    }

    #[test]
    fn horizontal_mixed_fill_puts_above_to_the_right() {
        // Chart.js `clipHorizontal`: on a vertical index axis `above` fills right of the
        // target and `below` left of it.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
              {"type":"line","data":[2,2],"fill":{"target":"origin",
                "above":"rgb(255,0,0)","below":"rgb(0,0,255)"}},
              {"data":[1,1]}]},
              "options":{"indexAxis":"y","scales":{"x":{"min":-5,"max":5}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let fills: Vec<_> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Path {
                    fill: Some(fill), ..
                } => Some(*fill),
                _ => None,
            })
            .collect();
        let above = spec.series[0].area_fill.as_ref().unwrap().above.unwrap();
        let below = spec.series[0].area_fill.as_ref().unwrap().below.unwrap();
        assert!(fills.contains(&above), "{fills:?}");
        assert!(!fills.contains(&below), "{fills:?}");
    }

    #[test]
    fn horizontal_mixed_lines_stack_on_enlarged_bars() {
        // Chart.js `_visualValues`: a line stacked after a bar that minBarLength enlarged
        // starts at the bar's drawn end.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
              {"data":[1],"stack":"s","minBarLength":40},
              {"type":"line","data":[1],"stack":"s"}]},
              "options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":0,"max":100}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let bar = &layout.bars[0];
        let expected = layout
            .value_scale
            .map(layout.value_scale.unmap(bar.x + bar.w) + 1.0);
        let marker = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Circle { cx, .. } => Some(*cx),
                _ => None,
            })
            .expect("line marker");
        assert!((marker - expected).abs() < 1e-6, "{marker} vs {expected}");
    }

    /// Dataset 0 (`order: 2`, value 1) is declared before dataset 1 (`order: 1`, value 1,
    /// `minBarLength: 40`), so it stacks after the enlarged bar but on its raw value.
    fn declared_before_enlarged_bar(first_type: &str, horizontal: bool) -> ChartSpec {
        let (index_axis, value_scale) = if horizontal { ("y", "x") } else { ("x", "y") };
        chartjs::parse(
            &format!(
                r#"{{"type":"bar","data":{{"labels":["a"],"datasets":[
              {{"type":"{first_type}","data":[1],"order":2,"stack":"s"}},
              {{"data":[1],"order":1,"minBarLength":40,"stack":"s"}}]}},
              "options":{{"indexAxis":"{index_axis}","scales":{{"{value_scale}":{{"stacked":true,"min":0,"max":100}}}}}}}}"#
            ),
            true,
        )
        .unwrap()
    }

    #[test]
    fn stacked_datasets_see_visual_values_only_of_bars_declared_before_them() {
        // Chart.js 4.6.2 updates controllers in declaration order: the dataset declared
        // first stacks on the bar's raw value 1 (ending at 2), not on its 40px visual length.
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let circle = |scene: &Scene, vertical: bool| {
            scene
                .items
                .iter()
                .find_map(|prim| match prim {
                    Prim::Circle { cx, cy, .. } => Some(if vertical { *cy } else { *cx }),
                    _ => None,
                })
                .expect("line marker")
        };
        // Vertical mixed: the line sits at 2.
        let spec = declared_before_enlarged_bar("line", false);
        assert_eq!(spec.chartjs_declaration_indices, [1, 0]);
        let frame = common::compute(&spec, &m);
        let cy = circle(&build(&spec, &m), true);
        assert!(near(cy, frame.ys.map(2.0)), "{cy} vs {}", frame.ys.map(2.0));
        // Horizontal mixed: the line sits at 2.
        let spec = declared_before_enlarged_bar("line", true);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let cx = circle(&build(&spec, &m), false);
        assert!(near(cx, layout.value_scale.map(2.0)), "{cx}");
        // Horizontal bars: the first bar spans 1..2.
        let spec = declared_before_enlarged_bar("bar", true);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let bar = layout.bars.iter().find(|bar| bar.series == 1).unwrap();
        assert!(near(bar.x, layout.value_scale.map(1.0)), "{}", bar.x);
        assert!(near(bar.x + bar.w, layout.value_scale.map(2.0)));
        // Vertical bars: the first bar spans 1..2.
        let spec = declared_before_enlarged_bar("bar", false);
        let frame = common::compute(&spec, &m);
        let boxes = super::super::bar::vertical_bar_boxes(&spec, &frame);
        let bar = boxes.iter().find(|bar| bar.series == 1).unwrap();
        assert!(near(bar.y + bar.h, frame.ys.map(1.0)), "{}", bar.y + bar.h);
        assert!(near(bar.y, frame.ys.map(2.0)));
    }

    #[test]
    fn horizontal_mixed_lines_use_the_bar_layouts_visual_values() {
        // A bar clipped at x.min (0..100 drawn as 90..100) is long enough before the clip,
        // so minBarLength leaves it alone (Chart.js 4.6.2) and the line stacks on its raw
        // value: 200, the right edge.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
              {"data":[100],"stack":"s","minBarLength":100},
              {"type":"line","data":[100],"stack":"s"}]},
              "options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":90,"max":200}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let visual = layout.stacked_visual_values[&(0, 0)];
        assert_eq!(visual, 100.0, "minBarLength does not apply");
        let expected = layout
            .value_scale
            .map(common::clip_axis_value(visual + 100.0, &layout.value_ticks));
        let marker = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Circle { cx, .. } => Some(*cx),
                _ => None,
            })
            .expect("line marker");
        assert!((marker - expected).abs() < 1e-6, "{marker} vs {expected}");
    }

    #[test]
    fn horizontal_mixed_lines_stack_on_the_end_of_a_floating_bar() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
              {"data":[[10,30]],"stack":"s"},
              {"type":"line","data":[5],"stack":"s"}]},
              "options":{"indexAxis":"y","scales":{"x":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let (layout, points) = super::horizontal_line_points(&spec, &m);
        assert_eq!(layout.stacked_visual_values[&(0, 0)], 30.0);
        assert_eq!(points.len(), 1);
        let (series, category, x, _) = points[0];
        assert_eq!((series, category), (1, 0));
        let expected = layout.value_scale.map(35.0);
        assert!((x - expected).abs() < 1e-6, "{x} vs {expected}");
    }

    #[test]
    fn horizontal_zero_bar_starts_where_apply_stack_puts_it() {
        // Chart.js `applyStack` for 0 after 10 then -5 takes 10 and skips the opposite sign.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
              {"type":"line","data":[10],"stack":"s"},
              {"type":"line","data":[-5],"stack":"s"},
              {"data":[0],"stack":"s","minBarLength":20}]},
              "options":{"indexAxis":"y","scales":{"x":{"stacked":true,"min":-10,"max":20}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        let bar = &layout.bars[0];
        let centre = layout.value_scale.unmap(bar.x + bar.w / 2.0);
        assert!((centre - 10.0).abs() < 1e-6, "{centre}");
    }

    #[test]
    fn horizontal_mixed_start_and_end_fills_use_the_value_scale_box_edges() {
        // Chart.js `_getTargetPixel`: "start" -> scale.bottom, "end" -> scale.top, which on
        // a horizontal chart are the x axis box's y edges taken as x pixels.
        for (target, pick_bottom) in [("start", true), ("end", false)] {
            let spec = chartjs::parse(
                &format!(
                    r#"{{"type":"bar","data":{{"labels":["a","b"],"datasets":[
                      {{"type":"line","data":[2,2],"fill":"{target}"}},{{"data":[1,1]}}]}},
                      "options":{{"indexAxis":"y","scales":{{"x":{{"min":0,"max":5}}}}}}}}"#
                ),
                true,
            )
            .unwrap();
            let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
            let scene = build(&spec, &m);
            let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
            let expected = if pick_bottom {
                layout.value_axis_bottom
            } else {
                layout.plot_bottom
            };
            let fill = spec.series[0].fill_at(0);
            let d = scene
                .items
                .iter()
                .find_map(|prim| match prim {
                    Prim::Path {
                        d, fill: Some(f), ..
                    } if *f == fill => Some(d.clone()),
                    _ => None,
                })
                .expect("fill path");
            let xs: Vec<f64> = d
                .split(' ')
                .filter_map(|n| n.parse::<f64>().ok())
                .step_by(2)
                .collect();
            let far = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (far - expected).abs() < 0.01,
                "{target}: {far} vs {expected}"
            );
        }
    }

    #[test]
    fn horizontal_mixed_start_fill_stays_inside_the_plot_on_a_tall_canvas() {
        // On a tall, narrow canvas the x axis box's y edges lie past the plot's right edge;
        // Chart.js clips the fill to the chart area.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
              {"type":"line","data":[2,2],"fill":"start"},{"data":[1,1]}]},
              "options":{"indexAxis":"y","maintainAspectRatio":false,"scales":{"x":{"min":0,"max":5}}},
              "width":200,"height":900}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (_, layout) = super::super::bar::build_horizontal_with_geometry(&spec, &m);
        assert!(layout.value_axis_bottom > layout.plot_right);
        let fill = spec.series[0].fill_at(0);
        let d = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Path {
                    d, fill: Some(f), ..
                } if *f == fill => Some(d.clone()),
                _ => None,
            })
            .expect("fill path");
        let far = d
            .split(' ')
            .filter_map(|n| n.parse::<f64>().ok())
            .step_by(2)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            far <= layout.plot_right + 0.01,
            "{far} > {}",
            layout.plot_right
        );
    }

    #[test]
    fn horizontal_mixed_stack_fill_draws_nothing() {
        // Chart.js `_buildStackLine` matches points by `x`, the value on a horizontal chart:
        // no earlier line reaches 1 and the boundary line's points sit below the plot.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
              {"type":"line","data":[2,2],"fill":"stack"},
              {"type":"line","data":[1,1],"fill":"stack"},{"data":[0,0]}]},
              "options":{"indexAxis":"y","scales":{"x":{"min":0,"max":5}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let fills = [spec.series[0].fill_at(0), spec.series[1].fill_at(0)];
        assert!(!scene.items.iter().any(|prim| matches!(
            prim,
            Prim::Path { fill: Some(f), .. } if fills.contains(f)
        )));
    }

    /// The polyline stroked in `color`, in real (untransposed) pixels.
    fn line_points(scene: &Scene, color: crate::ir::Color) -> Vec<(f64, f64)> {
        scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Polyline { points, stroke, .. } if *stroke == color => Some(points.clone()),
                _ => None,
            })
            .expect("line")
    }

    /// The clipped fills drawn in `color`: path numbers and clip rect, real pixels.
    fn clipped_fills(
        scene: &Scene,
        color: crate::ir::Color,
    ) -> Vec<(String, Vec<f64>, crate::scene::ClipRect)> {
        scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::ClippedPath {
                    d,
                    fill: Some(f),
                    clip,
                    ..
                } if *f == color => Some((
                    d.clone(),
                    d.split(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
                        .filter_map(|token| token.parse().ok())
                        .collect(),
                    **clip,
                )),
                _ => None,
            })
            .collect()
    }

    fn stack_fill_scene(json: &str) -> (ChartSpec, Scene) {
        let spec = chartjs::parse(json, true).unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        (spec, scene)
    }

    #[test]
    fn horizontal_stack_fill_targets_the_lower_line_at_the_same_value() {
        // Chart.js `_buildStackLine` matches B's value 3 with A's point b, then finds B's
        // values 4 and 5 only on the boundary line below the plot: the fill spans b..c.
        let (spec, scene) = stack_fill_scene(
            r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
              {"data":[1,3,2],"fill":"origin"},{"data":[3,4,5],"fill":"stack"}]},
              "options":{"indexAxis":"y"}}"#,
        );
        let a = line_points(&scene, spec.series[0].stroke_at(0));
        let b = line_points(&scene, spec.series[1].stroke_at(0));
        let fills = clipped_fills(&scene, spec.series[1].fill_at(0));
        let [(d, numbers, clip)] = fills.as_slice() else {
            panic!("one stack fill expected, got {fills:?}");
        };
        assert!(
            (clip.y - b[1].1).abs() < 0.01,
            "fill {d} clip {clip:?} starts above b"
        );
        assert!(
            numbers
                .chunks(2)
                .any(|p| (p[0] - a[1].0).abs() < 0.01 && (p[1] - a[1].1).abs() < 0.01),
            "fill {d} misses A's point b {:?}",
            a[1]
        );
        assert!(
            numbers
                .chunks(2)
                .any(|p| (p[0] - b[2].0).abs() < 0.01 && (p[1] - b[2].1).abs() < 0.01),
            "fill {d} misses B's point c"
        );
    }

    #[test]
    fn horizontal_stack_fill_is_cut_to_the_part_the_target_covers() {
        // C's first point (3.5) meets B between b and c, its second (2.5) between a and b;
        // Chart.js `_segments` clips the fill from the target's first point on.
        let (spec, scene) = stack_fill_scene(
            r#"{"type":"line","data":{"labels":["a","b","c","d"],"datasets":[
              {"data":[1,2,3,4],"fill":"origin"},{"data":[2,3,4,4.5],"fill":"stack"},
              {"data":[3.5,2.5,5,6],"fill":"stack"}]},"options":{"indexAxis":"y"}}"#,
        );
        let c = line_points(&scene, spec.series[2].stroke_at(0));
        let fills = clipped_fills(&scene, spec.series[2].fill_at(0));
        let middle = (c[1].1 + c[2].1) / 2.0;
        assert!(!fills.is_empty());
        for (d, _, clip) in &fills {
            assert!(
                (clip.y - middle).abs() < 0.01,
                "fill {d} clip {clip:?} top != {middle}"
            );
        }
    }

    #[test]
    fn horizontal_stack_fill_matching_several_lower_points_draws_nothing() {
        // B's values cross A more than once; Chart.js `interpolate` returns an array that
        // becomes a target point without coordinates, and every part touching it has an
        // empty clip.
        let (spec, scene) = stack_fill_scene(
            r#"{"type":"line","data":{"labels":["a","b","c","d","e"],"datasets":[
              {"data":[2,5,1,4,3],"fill":"origin"},{"data":[3,2,4,1,5],"fill":"stack"},
              {"data":[4,4,2,3,1],"fill":"stack"}]},"options":{"indexAxis":"y"}}"#,
        );
        for index in [1, 2] {
            assert!(clipped_fills(&scene, spec.series[index].fill_at(0)).is_empty());
        }
    }

    #[test]
    fn horizontal_stack_fill_work_counts_against_the_primitive_limit() {
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
              {"data":[1,3,2],"fill":"origin"},{"data":[3,4,5],"fill":"stack"}]},
              "options":{"indexAxis":"y"}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        // B's 3 points scan A's 3 points and the 2-point boundary line: 15.
        let limits = crate::guard::InputLimits {
            max_categorical_primitives: 14,
            ..Default::default()
        };
        let Err(error) = build_horizontal(&spec, &m, &limits) else {
            panic!("work limit");
        };
        assert!(error.contains("stack fill work 15"), "{error}");
        let limits = crate::guard::InputLimits {
            max_categorical_primitives: 1000,
            ..Default::default()
        };
        assert!(build_horizontal(&spec, &m, &limits).is_ok());
    }

    #[test]
    fn horizontal_stack_fill_over_a_backward_piece_still_draws() {
        // B rises over a falling A: its stack line runs from index 2.5 back to 0.2, and
        // Chart.js clips to that band either way round (a rect of negative height), filling
        // the two source parts `_boundSegment` finds.
        let (spec, scene) = stack_fill_scene(
            r#"{"type":"line","data":{"labels":["a","b","c","d"],"datasets":[
              {"data":[4,3,2,1],"fill":"origin"},{"data":[1.5,2.5,3.5,3.8],"fill":"stack"}]},
              "options":{"indexAxis":"y"}}"#,
        );
        let b = line_points(&scene, spec.series[1].stroke_at(0));
        let fills = clipped_fills(&scene, spec.series[1].fill_at(0));
        assert_eq!(fills.len(), 2, "{fills:?}");
        let step = b[1].1 - b[0].1;
        for (d, _, clip) in &fills {
            // From index 0.2 to 2.5.
            assert!(
                (clip.y - (b[0].1 + 0.2 * step)).abs() < 0.01,
                "{d} {clip:?}"
            );
            assert!(
                (clip.y + clip.h - (b[0].1 + 2.5 * step)).abs() < 0.01,
                "{d} {clip:?}"
            );
        }
    }

    #[test]
    fn mixed_line_with_null_and_fill_splits_area_at_gap() {
        // 混合(bar+line)の line 系列で fill:true + 欠損があるとき、area は gap を跨がず
        // 2 つの閉多角形に分割される(line.rs と同挙動)。
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c","d","e"],
               "datasets":[
                 {"type":"line","data":[1, 2, null, 4, 5], "fill": true}
               ]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let area_paths = scene
            .items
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
            "mixed line area should split into 2 polygons at the gap"
        );
    }

    #[test]
    fn stacked_mixed_bars_and_lines_accumulate_per_stack() {
        // Chart.js "Stacked Bar/Line": one stack id joins the bars and the line.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],
               "datasets":[
                 {"data":[10,-20],"stack":"s"},
                 {"data":[5,5],"stack":"s"},
                 {"type":"line","data":[30,50],"stack":"s"},
                 {"data":[7,7]}
               ]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        assert!(matches!(
            spec.kind,
            crate::ir::ChartKind::Mixed {
                placement_stacked: true,
                value_stacked: true,
                ..
            }
        ));
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let y = |value: f64| frame.ys.map(value);
        let scene = build(&spec, &m);
        let rects: Vec<(f64, f64, f64, f64)> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        let has_rect = |top: f64, bottom: f64| {
            rects
                .iter()
                .any(|r| (r.1 - top).abs() < 1e-6 && (r.1 + r.3 - bottom).abs() < 1e-6)
        };
        // Category a: 10 from 0, then 5 on top of it; the default "bar" stack starts at 0.
        assert!(has_rect(y(10.0), y(0.0)), "{rects:?}");
        assert!(has_rect(y(15.0), y(10.0)), "{rects:?}");
        assert!(has_rect(y(7.0), y(0.0)), "{rects:?}");
        // Category b: -20 goes down, 5 starts from the positive sum (0).
        assert!(has_rect(y(0.0), y(-20.0)), "{rects:?}");
        assert!(has_rect(y(5.0), y(0.0)), "{rects:?}");
        // The line sits on the stack: 10 + 5 + 30 and 5 + 50.
        let line = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Polyline { points, .. } => Some(points.clone()),
                _ => None,
            })
            .expect("line");
        assert!((line[0].1 - y(45.0)).abs() < 1e-6, "{line:?}");
        assert!((line[1].1 - y(55.0)).abs() < 1e-6, "{line:?}");
        // Two stack ids among the bars give two slots.
        let xs: std::collections::BTreeSet<i64> =
            rects.iter().map(|r| (r.0 * 1000.0) as i64).collect();
        assert_eq!(xs.len(), 4, "{rects:?}");
    }

    #[test]
    fn stacked_zero_follows_chartjs_running_sum() {
        // Chart.js applyStack: 0 takes 10, then the sum is positive and skips -20.
        assert_eq!(apply_stack(0.0, &[10.0, -20.0]), 10.0);
        assert_eq!(apply_stack(0.0, &[-20.0, 10.0]), -20.0);
        assert_eq!(apply_stack(0.0, &[0.0, -3.0, 4.0, -1.0]), -4.0);
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],
               "datasets":[
                 {"data":[10],"stack":"s"},
                 {"data":[-20],"stack":"s"},
                 {"type":"line","data":[0],"stack":"s"}
               ]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        assert_eq!(
            stacked_value_ranges(&spec, |_, _, start, end| end - start)[2][0],
            (10.0, 10.0)
        );
    }

    #[test]
    fn min_bar_length_carries_into_later_stacked_datasets() {
        // Chart.js `_visualValues`: the enlarged first bar pushes the next bar and the line up.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],
               "datasets":[
                 {"data":[1],"stack":"s","minBarLength":40},
                 {"data":[1],"stack":"s"},
                 {"type":"line","data":[1],"stack":"s"}
               ]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"min":0,"max":100}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);
        let mut rects: Vec<(f64, f64)> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Rect { y, h, .. } if *h > 0.0 && *h < 100.0 => Some((*y, *y + *h)),
                _ => None,
            })
            .collect();
        rects.sort_by(|a, b| b.1.total_cmp(&a.1));
        assert_eq!(rects.len(), 2, "{rects:?}");
        let (first_top, first_bottom) = rects[0];
        assert!((first_bottom - first_top - 40.0).abs() < 1e-6, "{rects:?}");
        // The second bar starts where the enlarged first bar ends.
        assert!((rects[1].1 - first_top).abs() < 1e-6, "{rects:?}");
        let line = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Polyline { points, .. } => Some(points.clone()),
                Prim::Circle { cx, cy, .. } => Some(vec![(*cx, *cy)]),
                _ => None,
            })
            .expect("line point");
        let expected = frame.ys.map(frame.ys.unmap(first_top) + 2.0);
        assert!(
            (line[0].1 - expected).abs() < 1e-6,
            "{line:?} vs {expected}"
        );
    }

    #[test]
    fn omitted_and_explicit_bar_stack_ids_take_separate_slots() {
        // Chart.js `_getStacks` compares raw `meta.stack`: undefined and "bar" are two slots,
        // while `getStackKey` (`stack || type`) still sums them together.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],
               "datasets":[
                 {"data":[10]},
                 {"data":[5],"stack":"bar"},
                 {"type":"line","data":[1]}
               ]},
               "options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let xs: std::collections::BTreeSet<i64> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Rect { x, h, .. } if *h > 0.0 && *h < 300.0 => Some((*x * 1000.0) as i64),
                _ => None,
            })
            .collect();
        assert_eq!(xs.len(), 2, "{xs:?}");
        let ranges = stacked_value_ranges(&spec, |_, _, start, end| end - start);
        assert_eq!(ranges[1][0], (10.0, 15.0));
    }

    #[test]
    fn explicit_stack_ids_share_a_slot_when_index_stacking_is_unset() {
        // Chart.js `_getStacks` with `x.stacked` unset: bars naming the same stack share a slot
        // (they stack), a bar without a stack id gets its own slot, and lines take none.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],
               "datasets":[
                 {"data":[4],"stack":"s"},
                 {"data":[6],"stack":"s"},
                 {"data":[3]},
                 {"type":"line","data":[1],"stack":"s"}
               ]},
               "options":{"scales":{"y":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rects: Vec<(f64, f64, f64)> = scene
            .items
            .iter()
            .filter_map(|prim| match prim {
                Prim::Rect { x, y, h, .. } if *h > 0.0 && *h < 300.0 => Some((*x, *y, *h)),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), 3, "{rects:?}");
        let xs: std::collections::BTreeSet<i64> =
            rects.iter().map(|r| (r.0 * 1000.0) as i64).collect();
        assert_eq!(xs.len(), 2, "two slots: the s stack and the unnamed bar");
    }

    #[test]
    fn unnamed_zero_bar_stays_rounded_under_implicit_stacking() {
        // Chart.js `enableBorderRadius` is true for a dataset that does not stack, so the
        // unnamed zero bar (enlarged by minBarLength) keeps its rounded corners.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],
               "datasets":[
                 {"data":[0],"minBarLength":12,"borderRadius":4},
                 {"data":[3],"stack":"s"},
                 {"type":"line","data":[1]}
               ]}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let fill = spec.series[0].fill_at(0);
        assert!(scene.items.iter().any(|prim| matches!(
            prim,
            Prim::Path { fill: Some(f), .. } if *f == fill
        )));
    }

    #[test]
    fn zero_bar_min_length_grows_down_when_the_scale_reaches_below_zero() {
        // Chart.js barSign: a zero bar on a scale with a negative minimum grows downwards, so
        // its visual value is negative and pushes the following negative line further down.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b"],
               "datasets":[
                 {"data":[-10,-10],"stack":"s"},
                 {"data":[0,0],"stack":"s","minBarLength":40},
                 {"type":"line","data":[-1,-1],"stack":"s"}
               ]},
               "options":{"scales":{"y":{"stacked":true,"min":-100,"max":100}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &m);
        let scene = build(&spec, &m);
        let line = scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Polyline { points, .. } => Some(points.clone()),
                _ => None,
            })
            .expect("line");
        // The zero bar's visual value is its whole drawn length (40px, downwards), so the
        // line sits 40px under -11.
        let expected = frame.ys.map(-11.0) + 40.0;
        assert!(
            (line[0].1 - expected).abs() < 1e-6,
            "{line:?} vs {expected}"
        );
    }

    #[test]
    fn empty_stack_ids_fall_back_to_the_dataset_type() {
        // Chart.js getStackKey: `meta.stack || meta.type`, so "" bars and lines stay apart.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],
               "datasets":[
                 {"data":[10],"stack":""},
                 {"type":"line","data":[20],"stack":""}
               ]},
               "options":{"scales":{"y":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        assert_eq!(
            stacked_value_ranges(&spec, |_, _, start, end| end - start)[1][0],
            (0.0, 20.0)
        );
    }

    #[test]
    fn stacked_bar_radius_only_on_outer_segments() {
        // Chart.js enableBorderRadius: the last positive and last negative bar of a stack.
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],
               "datasets":[
                 {"data":[10],"stack":"s","borderRadius":4},
                 {"data":[5],"stack":"s","borderRadius":4},
                 {"data":[-3],"stack":"s","borderRadius":4},
                 {"type":"line","data":[1],"stack":"s"},
                 {"data":[2],"borderRadius":4}
               ]},
               "options":{"scales":{"y":{"stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let enabled = stacked_bar_radius_enabled(&spec);
        assert_eq!(
            enabled.iter().map(|e| e[0]).collect::<Vec<_>>(),
            vec![false, true, true, false, true]
        );
    }

    #[test]
    fn mixed_bars_start_at_the_base_option() {
        for stacked in [false, true] {
            let spec = chartjs::parse(
                &format!(
                    r##"{{"type":"bar","data":{{"labels":["a"],
                   "datasets":[
                     {{"data":[2],"backgroundColor":"#112233"}},
                     {{"data":[5],"base":1,"backgroundColor":"#445566"}},
                     {{"type":"line","data":[1]}}
                   ]}},"options":{{"scales":{{"y":{{"stacked":{stacked}}}}}}}}}"##
                ),
                false,
            )
            .unwrap();
            let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
            let scene = build(&spec, &m);
            let frame = common::compute(&spec, &m);
            let fill = spec.series[1].point_fill_at(0);
            let (y, h) = scene
                .items
                .iter()
                .find_map(|prim| match prim {
                    Prim::Rect { y, h, fill: f, .. } if *f == fill => Some((*y, *h)),
                    _ => None,
                })
                .expect("the based bar");
            // Chart.js draws from `base` to the bar's end: 5 alone, 2 + 5 stacked.
            let end = if stacked { 7.0 } else { 5.0 };
            assert!(
                (y - frame.ys.map(end)).abs() < 1e-9,
                "stacked {stacked}: {y}"
            );
            assert!(
                (y + h - frame.ys.map(1.0)).abs() < 1e-9,
                "stacked {stacked}: {y} {h}"
            );
        }
    }

    #[test]
    fn mixed_bar_and_line_skip_nan() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],
               "datasets":[
                 {"type":"bar","data":[10, null, 30]},
                 {"type":"line","data":[1, null, 3]}
               ]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        for prim in &scene.items {
            match prim {
                Prim::Rect { x, y, w, h, .. } => {
                    assert!(
                        x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite(),
                        "Rect must not contain NaN: {x} {y} {w} {h}"
                    );
                }
                Prim::Circle { cx, cy, .. } => {
                    assert!(
                        cx.is_finite() && cy.is_finite(),
                        "Circle must not contain NaN: {cx} {cy}"
                    );
                }
                Prim::Polyline { points, .. } => {
                    for (px, py) in points {
                        assert!(
                            px.is_finite() && py.is_finite(),
                            "Polyline point must not contain NaN: {px} {py}"
                        );
                    }
                }
                _ => {}
            }
        }
    }

    #[test]
    fn mixed_temporal_bar_and_line_share_irregular_time_positions() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["1970-01-01","1970-01-02","1970-01-05"],
              "datasets":[{"type":"bar","data":[2,3,4]},{"type":"line","data":[1,2,3]}]},
              "options":{"scales":{"x":{"type":"time"}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let bars = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { x, w, .. } => Some(x + w / 2.0),
                _ => None,
            })
            .collect::<Vec<_>>();
        let line_points = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Circle { cx, .. } => Some(*cx),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(bars.len(), 3);
        assert_eq!(line_points.len(), 3);
        let first_gap = bars[1] - bars[0];
        let second_gap = bars[2] - bars[1];
        assert!((second_gap / first_gap - 3.0).abs() < 1e-9);
        for (bar, line) in bars.iter().zip(line_points) {
            assert!((bar - line).abs() < 1e-9);
        }
    }

    #[test]
    fn line_root_bar_override_uses_its_dataset_thickness() {
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
                {"type":"bar","data":[1,2],"barThickness":12},
                {"data":[2,1]}
            ]}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let bars: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { w, fill, .. } if *fill == spec.series[0].fill_at(0) => Some(*w),
                _ => None,
            })
            .collect();
        assert_eq!(bars.len(), 2);
        // A pixel `barThickness` makes the ruler ratio 1, so `inflateAmount: "auto"` grows
        // each bar by 0.33 px on both sides.
        assert!(
            bars.iter().all(|width| (*width - 12.66).abs() < 1e-9),
            "{bars:?}"
        );
    }

    #[test]
    fn mixed_dodge_slots_remain_even_when_only_one_bar_has_geometry_options() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[
                {"type":"bar","data":[1]},
                {"type":"bar","data":[2],"barPercentage":0.9},
                {"type":"line","data":[3]}
            ]}}"#,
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
        let (second_x, second_w) = rect_for(1);
        let center_distance = (second_x + second_w / 2.0) - (first_x + first_w / 2.0);
        let expected_center_distance = first_w / 0.9;

        assert!((first_w - second_w).abs() < 1e-9);
        assert!(
            (center_distance - expected_center_distance).abs() < 1e-9,
            "mixed bar slots should be evenly spaced"
        );
    }

    #[test]
    fn mixed_negative_bar_label_follows_bar_at_axis_edge() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
                {"type":"bar","data":[-1],"minBarLength":15},
                {"type":"line","data":[2]}
            ]},"options":{"scales":{"y":{"min":-100,"max":-1}},
              "plugins":{"datalabels":{"display":true,"textAlign":"center"}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let (bar_x, bar_y, bar_w, bar_h) = scene
            .items
            .iter()
            .find_map(|item| match item {
                Prim::Rect { x, y, w, h, fill } if *fill == spec.series[0].fill_at(0) => {
                    Some((*x, *y, *w, *h))
                }
                _ => None,
            })
            .expect("missing bar rectangle");
        let (label_x, label_y) = crate::layout::datalabels::label_at(&scene.items, "-1")
            .expect("missing data label for -1");

        assert!((label_x - (bar_x + bar_w / 2.0)).abs() < 1e-9);
        assert!((label_y - (bar_y + bar_h / 2.0)).abs() < 1e-9);
    }

    #[test]
    fn mixed_bar_and_line_stay_inside_hard_y_bounds() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[
                {"type":"bar","data":[1,50,100]}, {"type":"line","data":[1,50,100]}]},
                "options":{"scales":{"y":{"min":13,"max":87}}}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = common::compute(&spec, &measurer);

        let scene = build(&spec, &measurer);

        // Bars stay clamped; the line runs past the bounds and is cut at the chart area
        // like Chart.js's dataset clip, which leaves no marker for the far-out points.
        let mut markers = 0;
        let mut clipped_lines = 0;
        for item in &scene.items {
            match item {
                Prim::Rect { y, h, .. } => {
                    assert!(*y >= frame.plot_top - 1e-9, "bar top escaped plot: y={y}");
                    assert!(
                        *y + *h <= frame.plot_bottom + 1e-9,
                        "bar bottom escaped plot: y={y}, h={h}"
                    );
                }
                Prim::Polyline { points, .. } => panic!("unclipped line: {points:?}"),
                Prim::Group {
                    clip: Some(clip),
                    children,
                    ..
                } => {
                    assert!((clip.y - frame.plot_top).abs() < 1e-9);
                    assert!((clip.y + clip.h - frame.plot_bottom).abs() < 1e-9);
                    for child in children {
                        match child {
                            Prim::Polyline { points, .. } => {
                                clipped_lines += 1;
                                assert!(points.iter().any(|(_, y)| *y < frame.plot_top));
                                assert!(points.iter().any(|(_, y)| *y > frame.plot_bottom));
                            }
                            Prim::Circle { .. } => markers += 1,
                            _ => {}
                        }
                    }
                }
                Prim::Circle { .. } => markers += 1,
                _ => {}
            }
        }
        assert_eq!(clipped_lines, 1);
        assert_eq!(
            markers, 1,
            "only the in-range line value should have a marker"
        );
    }

    #[test]
    fn mixed_min_bar_length_skips_values_outside_hard_bounds() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["below","inside"],"datasets":[
                {"type":"bar","data":[5,11],"minBarLength":20},
                {"type":"line","data":[5,11]}]},
                "options":{"scales":{"y":{"min":10,"max":100}}}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let fills = [spec.series[0].fill_at(0), spec.series[0].fill_at(1)];
        let scene = build(&spec, &m);
        let heights: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Rect { h, fill, .. } if fills.contains(fill) => Some(*h),
                _ => None,
            })
            .collect();

        // The bar 0..11 is long enough before the plot clips it at 10: no minimum.
        assert_eq!(heights.len(), 2);
        assert_eq!(heights[0], 0.0);
        assert!(heights[1] > 0.0 && heights[1] < 20.0, "{heights:?}");
    }

    #[test]
    fn mixed_catmull_rom_line_emits_a_path() {
        let spec = chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a","b","c"],
               "datasets":[{"type":"line","data":[1,3,2],"tension":0.4}]}}"#,
            false,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        assert!(scene.items.iter().any(|item| matches!(
            item,
            Prim::Path {
                fill: None,
                stroke: Some(_),
                ..
            }
        )));
    }

    #[test]
    fn mixed_category_decimation_is_noop_and_preserves_bar_geometry() {
        let n = 4000;
        let labels = (0..n)
            .map(|i| format!("\"c{i}\""))
            .collect::<Vec<_>>()
            .join(",");
        let values = (0..n)
            .map(|i| {
                if i == n / 2 {
                    "null".to_owned()
                } else {
                    (i % 17 + 1).to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        let input = format!(
            r#"{{"type":"bar","data":{{"labels":[{labels}],"datasets":[
                {{"type":"bar","data":[3]}},
                {{"type":"line","data":[{values}],"fill":true}}
            ]}},"options":{{"plugins":{{"decimation":{{"algorithm":"lttb","samples":100,"threshold":10}},
                "datalabels":{{"display":true}}}}}}}}"#
        );
        let spec = chartjs::parse(&input, false).unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);

        let line_stroke = spec.series[1].stroke_at(0);
        let line_segments: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Polyline { points, stroke, .. } if *stroke == line_stroke => Some(points),
                _ => None,
            })
            .collect();
        let line_points: usize = line_segments.iter().map(|segment| segment.len()).sum();
        let area_paths = scene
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
        let bar_rects = scene
            .items
            .iter()
            .filter(|item| {
                matches!(item, Prim::Rect { fill, .. } if *fill == spec.series[0].fill_at(0))
            })
            .count();
        let line_markers = scene
            .items
            .iter()
            .filter(|item| matches!(item, Prim::Circle { stroke, .. } if *stroke == line_stroke))
            .count();

        assert_eq!(
            line_segments.len(),
            2,
            "plugin options must preserve the gap"
        );
        assert!(
            line_points < n - 1,
            "only the drawing path should be simplified"
        );
        assert_eq!(area_paths, 2, "area fill must preserve the gap");
        assert_eq!(bar_rects, 1, "bar geometry should stay unchanged");
        assert_eq!(line_markers, n - 1, "all valid points retain their markers");

        // Public IR users can still request actual data decimation. Keep its
        // gap boundaries and LTTB budget separate from Chart.js drawing paths.
        let mut internal_spec = spec.clone();
        internal_spec.decimation.enabled = true;
        let internal_scene = build(&internal_spec, &m);
        let internal_segments: Vec<_> = internal_scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Polyline { points, stroke, .. } if *stroke == line_stroke => Some(points),
                _ => None,
            })
            .collect();
        assert_eq!(internal_segments.len(), 2);
        assert!(
            internal_segments
                .iter()
                .map(|points| points.len())
                .sum::<usize>()
                <= 106
        );
        assert_eq!(
            internal_scene
                .items
                .iter()
                .filter(
                    |item| matches!(item, Prim::Circle { stroke, .. } if *stroke == line_stroke)
                )
                .count(),
            0,
            "internal data decimation retains its historical marker policy"
        );

        let text_count = |scene: &Scene| {
            scene
                .items
                .iter()
                .filter(|item| matches!(item, Prim::Text { .. }))
                .count()
        };
        let mut undecimated_spec = spec.clone();
        undecimated_spec.decimation.enabled = false;
        let undecimated_scene = build(&undecimated_spec, &m);
        assert_eq!(
            text_count(&scene),
            text_count(&undecimated_scene),
            "plugin options must not reduce category data labels"
        );

        let mut explicit_radius_spec = spec.clone();
        let explicit_radius = 20.0;
        explicit_radius_spec.series[1].point_radius = Some(explicit_radius);
        let explicit_radius_scene = build(&explicit_radius_spec, &m);
        let explicit_markers: Vec<_> = explicit_radius_scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Circle {
                    cx, cy, r, stroke, ..
                } if *stroke == line_stroke => Some((*cx, *cy, *r)),
                _ => None,
            })
            .collect();
        assert_eq!(explicit_markers.len(), n - 1);
        assert!(
            explicit_markers
                .iter()
                .all(|(_, _, radius)| (*radius - explicit_radius).abs() < 1e-9)
        );
        // The plugin's default `center` alignment keeps each label on its point.
        for &(_, cy, _) in explicit_markers.iter().skip(1) {
            assert!(
                explicit_radius_scene.items.iter().any(|item| matches!(
                    item,
                    Prim::StyledText(text) if (text.y - cy).abs() < 1e-9
                )),
                "line labels should sit on their points"
            );
        }

        let mut zero_radius_spec = spec.clone();
        zero_radius_spec.series[1].point_radius = Some(0.0);
        let zero_radius_scene = build(&zero_radius_spec, &m);
        assert!(
            zero_radius_scene.items.iter().all(|item| {
                !matches!(item, Prim::Circle { stroke, .. } if *stroke == line_stroke)
            }),
            "an explicit zero radius should hide line markers"
        );

        let mut points_only_spec = spec.clone();
        points_only_spec.series[1]
            .line_style
            .as_mut()
            .expect("Chart.js line datasets have line styles")
            .show_line = false;
        let points_only_scene = build(&points_only_spec, &m);
        assert!(points_only_scene.items.iter().all(|item| {
            !matches!(item, Prim::Polyline { stroke, .. } if *stroke == line_stroke)
        }));
        assert_eq!(
            points_only_scene
                .items
                .iter()
                .filter(
                    |item| matches!(item, Prim::Circle { stroke, .. } if *stroke == line_stroke)
                )
                .count(),
            n - 1,
            "point-only series should keep all valid markers"
        );

        let mut isolated_spec = spec.clone();
        isolated_spec.series[1].values = (0..n)
            .map(|i| if i % 2 == 0 { 1.0 } else { f64::NAN })
            .collect();
        let isolated_scene = build(&isolated_spec, &m);
        assert_eq!(
            isolated_scene
                .items
                .iter()
                .filter(
                    |item| matches!(item, Prim::Circle { stroke, .. } if *stroke == line_stroke)
                )
                .count(),
            n / 2,
            "isolated points should keep markers because no line represents them"
        );
    }
}
