//! scatter チャート: 数値 x/y 軸に点を描く。
//! カテゴリ系の `common::compute` は x をカテゴリ前提にするため、ここでは
//! scatter 固有のフレームを自前で組む。共有できる凡例/定数/テーマは `common` を再利用する。

use super::common::{
    TITLE_BAND, TITLE_FONT, draw_horizontal_legend, draw_vertical_legend_styled,
    legend_band_width_vertical_styled, legend_horizontal_band_height, legend_label_font_size,
    outer_pad,
};
use crate::ir::{
    AxisSpec, AxisTitleAlign, ChartKind, ChartSpec, Color, DatasetPointStyle, LegendPos, Point,
    ScaleKind,
};
use crate::scale::{LinearScale, NiceTicks, ValueScale};
use crate::scene::{Anchor, Prim, Scene};
use crate::temporal::{TemporalScale, TemporalTick};
use crate::text::TextMeasurer;

/// scatter のマーカー既定半径。chart.js scatter の pointRadius 既定値 ~3.0。
const DEFAULT_POINT_R: f64 = 3.0;

/// Vega-Lite's default square size is 30px²; `PointBox.r` stores half the side.
const DEFAULT_SQUARE_HALF_SIDE: f64 = 2.738_612_787_525_830_6;

/// The radius of a bubble without `r` or a dataset radius: Chart.js `elements.point.radius`.
const DEFAULT_BUBBLE_R: f64 = 3.0;

/// 単一データ点の画素空間情報（scatter/line/bubble/square 共用）。
/// モデル geometry とレンダラが共有する単一の真実源。
#[derive(Debug, Clone, PartialEq)]
pub struct PointBox {
    pub series: usize,
    pub index: usize,
    pub kind: &'static str, // "scatter" | "line" | "bubble"
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

/// scatter/bubble の自前フレーム（`common::compute` はカテゴリ軸前提のため使わない）。
#[derive(Debug, Clone)]
pub struct ScatterLayout {
    pub xs: ValueScale,
    pub ys: ValueScale,
    pub x_ticks: NiceTicks,
    pub y_ticks: NiceTicks,
    /// 対数軸のラベルなし minor 目盛。線形軸では空。
    pub x_minor_ticks: Vec<f64>,
    pub y_minor_ticks: Vec<f64>,
    pub x_temporal_ticks: Vec<TemporalTick>,
    pub y_temporal_ticks: Vec<TemporalTick>,
    pub plot_left: f64,
    pub plot_right: f64,
    pub plot_top: f64,
    pub plot_bottom: f64,
    /// Width of the widest y tick label and of the whole y axis band.
    pub y_label_width: f64,
    pub y_axis_width: f64,
    /// Turning and skipping of the labels of a Chart.js category x axis.
    pub chartjs_x_labels: Option<super::common::ChartjsXLabels>,
    /// The x tick labels a Chart.js linear x axis keeps after auto-skip: Chart.js formats
    /// them over every tick before it skips any. `None` on other x axes.
    pub x_tick_texts: Option<Vec<String>>,
}

/// scatter/bubble/square チャートのフレームを計算して返す。
/// `build` のインライン計算と同一の式（単一の真実源）。
pub fn compute_scatter_layout(spec: &ChartSpec, m: &TextMeasurer) -> ScatterLayout {
    let (layout, chartjs_y_time) = scatter_layout(spec, m, None);
    if !chartjs_y_time {
        return layout;
    }
    // A Chart.js time y axis picks its unit and ticks by the plot's height, which the
    // first pass only estimates; the second lays the axis out over that height.
    scatter_layout(spec, m, Some(layout.plot_bottom - layout.plot_top)).0
}

/// The layout, and whether its y axis is a Chart.js time axis (laid out over
/// `y_time_height`, or the canvas height).
fn scatter_layout(
    spec: &ChartSpec,
    m: &TextMeasurer,
    y_time_height: Option<f64>,
) -> (ScatterLayout, bool) {
    let label_font = spec.theme.font_size;
    let (xmin, xmax) = axis_domain(spec, &spec.x_axis, |p| p.x);
    let (ymin, ymax) = axis_domain(spec, &spec.y_axis, |p| p.y);
    let x_values = axis_values(spec, |point| point.x);
    let y_values = axis_values(spec, |point| point.y);
    let (x_ticks, x_minor_ticks, x_temporal_ticks) =
        axis_ticks(&spec.x_axis, xmin, xmax, spec.width);
    let (y_ticks, y_minor_ticks, y_temporal_ticks) =
        axis_ticks(&spec.y_axis, ymin, ymax, spec.height);
    let is_matrix = matches!(spec.kind, ChartKind::MatrixCells(_));
    // A Chart.js time y axis: the TimeScale ticks and labels replace the generic ones.
    let chartjs_y_time = (!is_matrix)
        .then(|| {
            let height = y_time_height.unwrap_or(spec.height);
            super::common::chartjs_value_y_time(spec, m, height, &y_values)
        })
        .flatten();
    let (y_ticks, y_temporal_ticks) = match &chartjs_y_time {
        Some(time) => {
            let (min, max) = time.axis.map.limits();
            let ticks = NiceTicks {
                min: min as f64,
                max: max as f64,
                step: 0.0,
                ticks: time
                    .axis
                    .ticks
                    .iter()
                    .map(|tick| tick.value as f64)
                    .collect(),
                overflow: Default::default(),
            };
            let temporal = time.axis.ticks.iter().map(|tick| TemporalTick {
                unix_millis: tick.value,
                label: tick.label.clone(),
            });
            (ticks, temporal.collect())
        }
        None => (y_ticks, y_temporal_ticks),
    };
    let x_ticks = super::common::span_ungraced_range(x_ticks, &spec.x_axis, |plain| {
        axis_domain(spec, plain, |p| p.x)
    });
    let y_ticks = super::common::span_ungraced_range(y_ticks, &spec.y_axis, |plain| {
        axis_domain(spec, plain, |p| p.y)
    });
    // The scales of a Chart.js matrix chart may leave room beside the ticks (`offset`).
    let x_range = offset_range(is_matrix, &spec.x_axis, &x_ticks);
    let y_range = offset_range(is_matrix, &spec.y_axis, &y_ticks);
    let y_font = super::common::tick_label_font(spec, &spec.y_axis) as f32;
    let x_font = super::common::tick_label_font(spec, &spec.x_axis) as f32;
    let mut max_y_w = 0.0_f32;
    if let Some(time) = &chartjs_y_time {
        // Chart.js fits a time axis to the labels auto-skip keeps, or a sample of them
        // (`ticks.sampleSize`).
        max_y_w = time.label_width as f32;
    } else {
        for (index, &t) in y_ticks.ticks.iter().enumerate() {
            let label = super::common::axis_temporal_tick_label(
                &spec.y_axis,
                &y_ticks,
                &y_temporal_ticks,
                index,
                t,
            );
            let w = m.width(&label, y_font);
            if w > max_y_w {
                max_y_w = w;
            }
        }
    }
    // Y 軸タイトル(回転テキスト)の帯幅。text 幅(font_size)+ ベースラインギャップ(6px)。
    // title=None(既定)なら 0.0 で、既存レイアウトは変わらない。
    let y_title_w = spec
        .y_axis
        .title
        .as_ref()
        .map(|title| super::common::y_axis_title_band(spec, title))
        .unwrap_or(0.0);
    let y_tick_margin = super::common::outside_tick_margin(&spec.y_axis);
    let x_tick_margin = super::common::outside_tick_margin(&spec.x_axis);
    let y_label_w = super::common::y_label_room(&spec.y_axis, max_y_w as f64);
    let y_axis_w = y_label_w + y_title_w + y_tick_margin;
    let legend = has_legend(spec);
    let legend_title = super::common::legend_title(spec);
    let legend_font = legend_label_font_size(&spec.legend_options, label_font);
    let title_band = if spec.title.is_some() {
        TITLE_BAND
    } else {
        0.0
    };
    let chartjs_legend = super::common::chartjs_series_legend(spec, m, label_font);
    let color_legend_height = if legend {
        chartjs_legend.as_ref().map_or_else(
            || {
                legend_horizontal_band_height(
                    &spec.legend_options,
                    label_font,
                    legend_title.is_some(),
                )
            },
            |placed| placed.thickness(),
        )
    } else {
        0.0
    };
    let legend_top = if spec.legend == LegendPos::Top {
        color_legend_height
    } else {
        0.0
    };
    let legend_bottom = if spec.legend == LegendPos::Bottom {
        color_legend_height
    } else {
        0.0
    };
    // series_names の割り当ては凡例が左右にあるときだけ必要なため遅延評価する。
    let (legend_left, legend_right_w) = if legend
        && (spec.legend == LegendPos::Left || spec.legend == LegendPos::Right)
    {
        let mut series_names: Vec<String> = spec.series.iter().map(|s| s.name.clone()).collect();
        series_names.extend(legend_title.map(str::to_owned));
        let w = chartjs_legend.as_ref().map_or_else(
            || {
                legend_band_width_vertical_styled(
                    m,
                    &series_names,
                    legend_font,
                    &spec.legend_options,
                )
            },
            |placed| placed.thickness(),
        );
        if spec.legend == LegendPos::Left {
            (w, 0.0)
        } else {
            (0.0, w)
        }
    } else {
        (0.0, 0.0)
    };
    // X 軸タイトルがあれば、x ラベル帯の下側にさらにタイトル帯を確保して plot_bottom を上へ押し上げる。
    // title=None(既定)なら 0.0 で、既存レイアウトは変わらない。
    let x_title_h = super::common::x_axis_title_band(spec);
    // The first and last x tick labels sit on the ends of the plot (centred, or by
    // `ticks.align`): keep wide ones (for example from an axis number format) inside the canvas.
    let x_label_w = |index: usize| {
        let ticks = &spec.x_axis.ticks;
        if ticks.hide_labels {
            return 0.0;
        }
        x_ticks.ticks.get(index).map_or(0.0, |&t| {
            let label = super::common::axis_temporal_tick_label(
                &spec.x_axis,
                &x_ticks,
                &x_temporal_ticks,
                index,
                t,
            );
            f64::from(m.width(&label, x_font))
        })
    };
    let tick_count = x_ticks.ticks.len();
    let last_index = tick_count.saturating_sub(1);
    // A reversed x axis puts the last tick label on the left edge.
    let (left_index, right_index) = if spec.x_axis.ticks.reverse {
        (last_index, 0)
    } else {
        (0, last_index)
    };
    // How far the edge labels reach past their ticks (Chart.js `ticks.align`).
    let share = |visual: usize| {
        super::common::anchor_left_share(super::common::x_tick_label_anchor(
            &spec.x_axis,
            visual,
            tick_count,
        ))
    };
    let first_x_label_reach = x_label_w(left_index) * share(0);
    let last_x_label_reach = x_label_w(right_index) * (1.0 - share(last_index));
    // Extra room for those labels beyond the usual margins, shrunk in proportion so the
    // plot keeps a positive width (as the horizontal bar layout does).
    let base_right = spec.width - outer_pad(spec) - legend_right_w;
    // Very wide y labels (for example from an axis number format) give way first, so the
    // plot keeps a positive width on the canvas.
    let base_left = (outer_pad(spec) + y_axis_w + legend_left)
        .min(base_right - super::bar::MIN_HORIZONTAL_PLOT_WIDTH)
        .max(0.0);
    let mut x_kept: Option<(Vec<usize>, Vec<String>)> = None;
    // A Chart.js time x axis: the TimeScale ticks, labels and projection replace the
    // generic temporal ones.
    let chartjs_time = (!is_matrix)
        .then(|| super::common::chartjs_value_x_time(spec, m, base_right - base_left, &x_values))
        .flatten();
    let mut x_ticks = x_ticks;
    let mut x_minor_ticks = x_minor_ticks;
    // Whether the Chart.js label layout already auto-skipped a logarithmic x scale.
    let mut x_log_laid_out = false;
    let chartjs_x_labels = if let Some(time) = &chartjs_time {
        let (min, max) = time.axis.map.limits();
        x_ticks = NiceTicks {
            min: min as f64,
            max: max as f64,
            step: 0.0,
            ticks: time
                .axis
                .ticks
                .iter()
                .map(|tick| tick.value as f64)
                .collect(),
            overflow: Default::default(),
        };
        let texts = time
            .kept
            .iter()
            .map(|&index| time.axis.ticks[index].label.clone());
        x_kept = Some((time.kept.clone(), texts.collect()));
        Some(time.labels)
    } else if is_matrix && !spec.x_axis.ticks.point_labels.is_empty() {
        super::common::chartjs_x_labels(spec, m, base_right - base_left)
    } else if uses_chartjs_log_x_labels(spec, &x_temporal_ticks) {
        // Chart.js `calculateLabelRotation` and `autoSkip` run over every log tick, the
        // blank-label ones included, with the powers of ten as majors.
        let texts = x_tick_labels(spec, &x_ticks, &x_temporal_ticks);
        let mut merged: Vec<(f64, Option<String>)> = x_ticks
            .ticks
            .iter()
            .zip(texts)
            .map(|(&tick, text)| (tick, Some(text)))
            .chain(x_minor_ticks.iter().map(|&tick| (tick, None)))
            .collect();
        merged.sort_by(|a, b| a.0.total_cmp(&b.0));
        // A reversed scale reverses its ticks before the layout, which goes by index.
        if spec.x_axis.ticks.reverse {
            merged.reverse();
        }
        let visual_texts: Vec<String> = merged
            .iter()
            .map(|(_, text)| text.clone().unwrap_or_default())
            .collect();
        let majors: Vec<bool> = merged
            .iter()
            .map(|(tick, _)| {
                !spec.x_axis.ticks.major_disabled && crate::scale::chartjs_log_is_major(*tick)
            })
            .collect();
        let unit = axis_scale(&spec.x_axis, x_range, &x_values, 0.0, 1.0);
        let fraction = |visual: usize| unit.map(merged[visual].0);
        let layout = spec.x_axis.ticks.label_layout.unwrap_or_default();
        let input = super::common::XLabelTicks {
            labels: &visual_texts,
            majors: Some(&majors),
            fraction: &fraction,
            offset: spec.x_axis.offset,
            auto_skip: layout.auto_skip,
        };
        let (labels, kept) =
            super::common::chartjs_x_label_layout(spec, m, base_right - base_left, &input);
        let mut kept: Vec<usize> = kept;
        if spec.x_axis.ticks.reverse {
            kept.reverse();
        }
        let labeled: Vec<(f64, String)> = kept
            .iter()
            .filter_map(|&index| Some((merged[index].0, merged[index].1.clone()?)))
            .collect();
        x_minor_ticks = kept
            .iter()
            .filter(|&&index| merged[index].1.is_none())
            .map(|&index| merged[index].0)
            .collect();
        let (values, kept_texts): (Vec<f64>, Vec<String>) = labeled.into_iter().unzip();
        x_ticks.ticks = values;
        let every: Vec<usize> = (0..x_ticks.ticks.len()).collect();
        x_kept = Some((every, kept_texts));
        x_log_laid_out = true;
        Some(labels)
    } else if uses_chartjs_linear_x_labels(spec, &x_temporal_ticks) {
        // Chart.js `calculateLabelRotation` and `autoSkip` run over a linear x scale's
        // ticks as over a category scale's labels.
        let texts = x_tick_labels(spec, &x_ticks, &x_temporal_ticks);
        // Chart.js `buildTicks` reverses a reversed scale's ticks, so they always run left
        // to right: the layout sees them in that order.
        let count = texts.len();
        let reverse = spec.x_axis.ticks.reverse;
        let tick_index = |visual: usize| if reverse { count - 1 - visual } else { visual };
        let visual_texts: Vec<String> = (0..count)
            .map(|visual| texts[tick_index(visual)].clone())
            .collect();
        let unit = axis_scale(&spec.x_axis, x_range, &x_values, 0.0, 1.0);
        let fraction = |visual: usize| unit.map(x_ticks.ticks[tick_index(visual)]);
        let layout = spec.x_axis.ticks.label_layout.unwrap_or_default();
        let input = super::common::XLabelTicks {
            labels: &visual_texts,
            majors: None,
            fraction: &fraction,
            offset: spec.x_axis.offset,
            auto_skip: layout.auto_skip,
        };
        let (labels, kept) =
            super::common::chartjs_x_label_layout(spec, m, base_right - base_left, &input);
        let mut kept: Vec<usize> = kept.into_iter().map(tick_index).collect();
        kept.sort_unstable();
        let kept_texts = kept.iter().map(|&index| texts[index].clone()).collect();
        x_kept = Some((kept, kept_texts));
        Some(labels)
    } else {
        None
    };
    // How far the outer ticks sit inside the plot edges.
    let (left_inset, right_inset) = if is_matrix {
        let width = (base_right - base_left).max(0.0);
        let scale = axis_scale(&spec.x_axis, x_range, &x_values, 0.0, width);
        let at = |index: usize| {
            x_ticks
                .ticks
                .get(index)
                .map_or(0.0, |&tick| scale.map(tick))
        };
        (at(left_index), width - at(right_index))
    } else {
        (0.0, 0.0)
    };
    let (first_x_label_reach, last_x_label_reach) = match chartjs_x_labels {
        Some(labels) => (labels.pad_left, labels.pad_right),
        None => {
            // Chart.js `_calculatePadding` adds the tick padding to the edge labels' reach.
            let padding = spec
                .x_axis
                .ticks
                .label_padding
                .filter(|_| !spec.x_axis.ticks.hide_labels && !x_ticks.ticks.is_empty())
                .unwrap_or(0.0);
            (
                first_x_label_reach - left_inset + padding,
                last_x_label_reach - right_inset + padding,
            )
        }
    };
    // Room a Chart.js title or `layout.padding` keeps outside the chart takes the edge
    // labels too.
    let outside = super::common::chartjs_outside(spec);
    let left_pad = (legend_left + first_x_label_reach - outside.left - base_left).max(0.0);
    let right_pad = (last_x_label_reach - outer_pad(spec) - outside.right).max(0.0);
    let max_edge_padding =
        ((base_right - base_left).max(0.0) - super::bar::MIN_HORIZONTAL_PLOT_WIDTH).max(0.0);
    let edge_padding = left_pad + right_pad;
    let scale = if edge_padding > max_edge_padding && edge_padding > 0.0 {
        max_edge_padding / edge_padding
    } else {
        1.0
    };
    let plot_left = base_left + left_pad * scale;
    let plot_right = (base_right - right_pad * scale).max(plot_left);
    let (plot_top, plot_bottom) = super::common::plot_vertical_edges(
        spec,
        outer_pad(spec) + title_band + legend_top,
        outer_pad(spec)
            + chartjs_x_labels
                .map_or_else(|| super::common::x_label_band(spec), |labels| labels.band)
            + legend_bottom
            + x_tick_margin,
        legend_bottom,
        x_title_h,
    );
    let (plot_left, plot_top, plot_right, plot_bottom) = super::common::chartjs_auto_padded_edges(
        spec,
        (plot_left, plot_top, plot_right, plot_bottom),
    );
    // Skipped labels take their ticks and grid lines with them.
    let keep = |mut ticks: NiceTicks, step: usize| {
        if step > 1 {
            ticks.ticks = ticks.ticks.into_iter().step_by(step).collect();
        }
        ticks
    };
    let (x_kept, x_tick_texts) = x_kept.unzip();
    let x_ticks = match x_kept {
        Some(kept) => NiceTicks {
            ticks: kept.iter().map(|&index| x_ticks.ticks[index]).collect(),
            ..x_ticks
        },
        None => keep(x_ticks, chartjs_x_labels.map_or(1, |labels| labels.step)),
    };
    let y_ticks = if let Some(time) = &chartjs_y_time {
        NiceTicks {
            ticks: time
                .kept
                .iter()
                .map(|&index| y_ticks.ticks[index])
                .collect(),
            ..y_ticks
        }
    } else if is_matrix && !spec.y_axis.ticks.point_labels.is_empty() {
        let kept = y_label_kept(spec, plot_bottom - plot_top, y_ticks.ticks.len());
        NiceTicks {
            ticks: kept.iter().map(|&index| y_ticks.ticks[index]).collect(),
            ..y_ticks
        }
    } else {
        y_ticks
    };
    let (x_ticks, x_minor_ticks) = if x_log_laid_out {
        (x_ticks, x_minor_ticks)
    } else {
        super::common::chartjs_log_horizontal_skip(
            spec,
            &spec.x_axis,
            x_ticks,
            x_minor_ticks,
            plot_right - plot_left,
            m,
        )
    };
    let (y_ticks, y_minor_ticks) = super::common::chartjs_log_vertical_skip(
        spec,
        &spec.y_axis,
        y_ticks,
        y_minor_ticks,
        plot_bottom - plot_top,
    );
    let fixed = |axis: &AxisSpec, start: f64, end: f64| {
        let pixel = axis.ticks.vega_fixed?.between(start, end);
        Some(ValueScale::Linear(LinearScale::new(0.0, 1.0, pixel, pixel)))
    };
    let xs = match &chartjs_time {
        Some(time) => {
            let (start, end) = super::common::oriented(&spec.x_axis, plot_left, plot_right);
            ValueScale::Temporal(TemporalScale::chartjs(
                spec.x_axis.scale_kind,
                time.axis.map.clone(),
                start,
                end,
            ))
        }
        None => fixed(&spec.x_axis, plot_left, plot_right)
            .unwrap_or_else(|| axis_scale(&spec.x_axis, x_range, &x_values, plot_left, plot_right)),
    };
    let x_temporal_ticks = chartjs_time
        .as_ref()
        .map_or(x_temporal_ticks, |time| time.kept_ticks());
    let ys = match &chartjs_y_time {
        Some(time) => {
            // A vertical scale runs up from the bottom.
            let (start, end) = super::common::oriented(&spec.y_axis, plot_bottom, plot_top);
            ValueScale::Temporal(TemporalScale::chartjs(
                spec.y_axis.scale_kind,
                time.axis.map.clone(),
                start,
                end,
            ))
        }
        None => fixed(&spec.y_axis, plot_top, plot_bottom)
            .unwrap_or_else(|| axis_scale(&spec.y_axis, y_range, &y_values, plot_bottom, plot_top)),
    };
    let y_temporal_ticks = chartjs_y_time
        .as_ref()
        .map_or(y_temporal_ticks, |time| time.kept_ticks());
    let layout = ScatterLayout {
        xs,
        ys,
        x_ticks,
        y_ticks,
        x_minor_ticks,
        y_minor_ticks,
        x_temporal_ticks,
        y_temporal_ticks,
        plot_left,
        plot_right,
        plot_top,
        plot_bottom,
        y_label_width: max_y_w as f64,
        y_axis_width: y_axis_w,
        chartjs_x_labels,
        x_tick_texts,
    };
    (layout, chartjs_y_time.is_some())
}

/// The range a scale maps onto the plot: its ticks' range, plus the room a Chart.js scale
/// with `offset` leaves at both ends. A point scale's range already has it.
fn offset_range(is_matrix: bool, axis: &AxisSpec, ticks: &NiceTicks) -> (f64, f64) {
    let (min, max) = (ticks.min, ticks.max);
    let values = &ticks.ticks;
    let (Some(&first), Some(&last)) = (values.first(), values.last()) else {
        return (min, max);
    };
    if !is_matrix
        || !axis.offset
        || !axis.ticks.point_labels.is_empty()
        || axis.scale_kind == ScaleKind::Logarithmic
    {
        return (min, max);
    }
    let range = max - min;
    if !super::common::is_temporal_scale(axis) {
        // `LinearScaleBase.configure`.
        let room = range / (values.len() - 1).max(1) as f64 / 2.0;
        return (min - room, max + room);
    }
    // `TimeScale.initOffsets`.
    if range.is_nan() || range <= 0.0 {
        return (min, max);
    }
    let place = |value: f64| (value - min) / range;
    let (start, end) = if values.len() == 1 {
        (1.0 - place(first), place(last))
    } else {
        (
            (place(values[1]) - place(first)) / 2.0,
            (place(last) - place(values[values.len() - 2])) / 2.0,
        )
    };
    let limit = if values.len() < 3 { 0.5 } else { 0.25 };
    (
        min - start.clamp(0.0, limit) * range,
        max + end.clamp(0.0, limit) * range,
    )
}

/// The labels of a vertical Chart.js category axis of `length` px that `autoSkip`
/// keeps, out of `count` ticks: as many as fit, at most `ticks.maxTicksLimit`.
fn y_label_kept(spec: &ChartSpec, length: f64, count: usize) -> Vec<usize> {
    let ticks = &spec.y_axis.ticks;
    let layout = ticks.label_layout.unwrap_or_default();
    if !layout.auto_skip || ticks.hide_labels {
        return (0..count).collect();
    }
    let size = super::common::tick_label_font(spec, &spec.y_axis)
        * super::common::CHARTJS_LINE_HEIGHT
        + layout.auto_skip_padding;
    // `determineMaxTicks`: the labels that fit, capped by `maxTicksLimit`.
    let fitting = (length / size + if spec.y_axis.offset { 0.0 } else { 1.0 })
        .min(spec.height / size)
        .floor();
    let max_ticks = ticks
        .auto_skip_limit
        .map_or(fitting, |limit| fitting.min(limit as f64));
    super::common::chartjs_auto_skip(count, None, max_ticks)
}

/// Whether a scatter / bubble x axis is a Chart.js linear scale, whose tick labels turn
/// and thin out the Chart.js way.
fn uses_chartjs_log_x_labels(spec: &ChartSpec, temporal_ticks: &[TemporalTick]) -> bool {
    let axis = &spec.x_axis;
    axis.scale_kind == ScaleKind::Logarithmic
        && temporal_ticks.is_empty()
        && axis.ticks.vega.is_none()
        && axis.ticks.point_labels.is_empty()
        && axis.ticks.label_layout.is_some()
        && axis.ticks.label_padding.is_some()
}

fn uses_chartjs_linear_x_labels(spec: &ChartSpec, temporal_ticks: &[TemporalTick]) -> bool {
    let axis = &spec.x_axis;
    axis.scale_kind == ScaleKind::Linear
        && temporal_ticks.is_empty()
        && axis.ticks.vega.is_none()
        && axis.ticks.point_labels.is_empty()
        && axis.ticks.label_layout.is_some()
        && axis.ticks.label_padding.is_some()
}

fn x_tick_labels(
    spec: &ChartSpec,
    ticks: &NiceTicks,
    temporal_ticks: &[TemporalTick],
) -> Vec<String> {
    ticks
        .ticks
        .iter()
        .enumerate()
        .map(|(index, &tick)| {
            super::common::axis_temporal_tick_label(
                &spec.x_axis,
                ticks,
                temporal_ticks,
                index,
                tick,
            )
        })
        .collect()
}

fn axis_ticks(
    axis: &AxisSpec,
    data_min: f64,
    data_max: f64,
    pixel_extent: f64,
) -> (NiceTicks, Vec<f64>, Vec<TemporalTick>) {
    let point_count = axis.ticks.point_labels.len();
    if point_count > 0 {
        // One unit per step, with the space before the first and after the last category. On
        // a band scale the points sit at the band centers. `axis_scale` aligns and rounds.
        let padding = axis.band_padding;
        let min = -(padding.outer + (1.0 - padding.inner) / 2.0);
        return (
            NiceTicks {
                min,
                max: min + padding.span(point_count),
                step: 1.0,
                ticks: (0..point_count).map(|index| index as f64).collect(),
                overflow: Default::default(),
            },
            Vec::new(),
            Vec::new(),
        );
    }
    if axis.scale_kind == ScaleKind::Logarithmic {
        let (ticks, minor_ticks) = crate::scale::log_axis_ticks_oriented(
            data_min,
            data_max,
            axis.min,
            axis.max,
            axis.ticks.reverse,
        );
        (ticks, minor_ticks, Vec::new())
    } else if super::common::is_temporal_scale(axis) {
        let temporal_ticks = super::common::temporal_axis_ticks(
            axis,
            data_min as i64,
            data_max as i64,
            pixel_extent,
        );
        (
            NiceTicks {
                min: data_min,
                max: data_max,
                step: 0.0,
                ticks: temporal_ticks
                    .iter()
                    .map(|tick| tick.unix_millis as f64)
                    .collect(),
                overflow: if axis.ticks.vega.is_some() {
                    crate::scale::Overflow::Shown { base: 0.0 }
                } else {
                    Default::default()
                },
            },
            Vec::new(),
            temporal_ticks,
        )
    } else {
        (
            super::common::configured_axis_ticks(data_min, data_max, axis),
            Vec::new(),
            Vec::new(),
        )
    }
}

fn axis_values(spec: &ChartSpec, select: impl Fn(&Point) -> f64) -> Vec<i64> {
    let mut values: Vec<i64> = spec
        .series
        .iter()
        .flat_map(|series| &series.points)
        .map(&select)
        .filter(|value| value.is_finite() && value.abs() <= 8.64e15)
        .map(|value| value.trunc() as i64)
        .collect();
    if let ChartKind::VegaText(data) = &spec.kind {
        values.extend(
            data.marks
                .iter()
                .map(|mark| select(&mark.point))
                .filter(|value| value.is_finite() && value.abs() <= 8.64e15)
                .map(|value| value.trunc() as i64),
        );
    }
    values
}

/// The scale from label index to band center on an axis whose discrete scale has options of
/// its own. The labels of a y axis run upwards, from the last category to the first.
fn band_scale(axis: &AxisSpec, pixel_min: f64, pixel_max: f64) -> LinearScale {
    let count = axis.ticks.point_labels.len();
    let last = count.saturating_sub(1);
    let vertical = pixel_min > pixel_max;
    let (start, end) = (pixel_min.min(pixel_max), pixel_min.max(pixel_max));
    let center = |label: usize| {
        let category = if vertical { last - label } else { label };
        axis.band_padding.position(category, count, start, end).0
    };
    let first = center(0);
    if last == 0 {
        return LinearScale::new(0.0, 1.0, first, first + 1.0);
    }
    LinearScale::new(0.0, last as f64, first, center(last))
}

fn axis_scale(
    axis: &AxisSpec,
    (min, max): (f64, f64),
    values: &[i64],
    pixel_min: f64,
    pixel_max: f64,
) -> ValueScale {
    let (pixel_min, pixel_max) = super::common::oriented(axis, pixel_min, pixel_max);
    if axis.ticks.vega_band.is_some() && !axis.ticks.point_labels.is_empty() {
        return ValueScale::Linear(band_scale(axis, pixel_min, pixel_max));
    }
    if axis.scale_kind == ScaleKind::Logarithmic {
        ValueScale::Log {
            inner: LinearScale::new(min.log10(), max.log10(), pixel_min, pixel_max),
            floor: min,
        }
    } else if super::common::is_temporal_scale(axis) {
        ValueScale::Temporal(TemporalScale::with_domain(
            axis.scale_kind,
            values,
            min as i64,
            max as i64,
            pixel_min,
            pixel_max,
        ))
    } else {
        ValueScale::Linear(LinearScale::of_axis(
            &axis.ticks,
            (min, max),
            pixel_min,
            pixel_max,
        ))
    }
}

pub(crate) fn map_scatter_line_axis(scale: &ValueScale, value: f64) -> Option<f64> {
    if !value.is_finite() {
        // A logarithm would place it like the smallest number.
        return None;
    }
    let pixel = match scale {
        ValueScale::Linear(inner) => inner.map(value),
        ValueScale::Temporal(inner) => inner.map_value(value),
        ValueScale::Log { inner, .. } if value > 0.0 => inner.map(value.log10()),
        ValueScale::Log { .. } => return None,
    };
    pixel.is_finite().then_some(pixel)
}

/// Clip a pixel-space line segment to the scatter plot rectangle using Liang–Barsky.
fn clip_segment_to_plot(
    start: (f64, f64),
    end: (f64, f64),
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
) -> Option<((f64, f64), (f64, f64))> {
    if ![start.0, start.1, end.0, end.1, left, right, top, bottom]
        .iter()
        .all(|value| value.is_finite())
        || left > right
        || top > bottom
    {
        return None;
    }

    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    if !dx.is_finite() || !dy.is_finite() {
        return None;
    }

    let mut entering = 0.0_f64;
    let mut leaving = 1.0_f64;
    for (p, q) in [
        (-dx, start.0 - left),
        (dx, right - start.0),
        (-dy, start.1 - top),
        (dy, bottom - start.1),
    ] {
        if p == 0.0 {
            // A segment along an edge may sit a rounding error outside it; it still
            // draws (a stepped or flat line at the axis maximum).
            if q < -1e-6 {
                return None;
            }
            continue;
        }
        let ratio = q / p;
        if !ratio.is_finite() {
            return None;
        }
        if p < 0.0 {
            if ratio > leaving {
                return None;
            }
            entering = entering.max(ratio);
        } else {
            if ratio < entering {
                return None;
            }
            leaving = leaving.min(ratio);
        }
    }

    if entering > leaving {
        return None;
    }
    Some((
        (start.0 + entering * dx, start.1 + entering * dy),
        (start.0 + leaving * dx, start.1 + leaving * dy),
    ))
}

fn finish_scatter_line_segment(segments: &mut Vec<Vec<(f64, f64)>>, current: &mut Vec<(f64, f64)>) {
    if current.len() >= 2 {
        segments.push(std::mem::take(current));
    } else {
        current.clear();
    }
}

/// The pixels of a showLine dataset in input order, split at the points that have none,
/// and not clipped to the plot.
fn scatter_pixel_runs(points: &[Point], layout: &ScatterLayout) -> Vec<Vec<(f64, f64)>> {
    let mut runs = vec![Vec::new()];
    for point in points {
        let pixel = if point.x.is_finite() && point.y.is_finite() {
            map_scatter_line_axis(&layout.xs, point.x)
                .zip(map_scatter_line_axis(&layout.ys, point.y))
        } else {
            None
        };
        match pixel {
            Some(pixel) => runs.last_mut().expect("a run").push(pixel),
            None if runs.last().is_some_and(|run| !run.is_empty()) => runs.push(Vec::new()),
            None => {}
        }
    }
    runs
}

fn scatter_line_segments(points: &[Point], layout: &ScatterLayout) -> Vec<Vec<(f64, f64)>> {
    clipped_line_segments(
        points.iter().map(|point| {
            if point.x.is_finite() && point.y.is_finite() {
                map_scatter_line_axis(&layout.xs, point.x)
                    .zip(map_scatter_line_axis(&layout.ys, point.y))
            } else {
                None
            }
        }),
        (
            layout.plot_left,
            layout.plot_right,
            layout.plot_top,
            layout.plot_bottom,
        ),
    )
}

/// [`scatter_line_segments`] with Chart.js `stepped` corners (`_steppedLineTo`) added
/// between neighbouring points before the line is clipped to the plot.
fn stepped_scatter_line_segments(
    points: &[Point],
    layout: &ScatterLayout,
    mode: crate::ir::StepMode,
) -> Vec<Vec<(f64, f64)>> {
    let pixel = |point: &Point| {
        if point.x.is_finite() && point.y.is_finite() {
            map_scatter_line_axis(&layout.xs, point.x)
                .zip(map_scatter_line_axis(&layout.ys, point.y))
        } else {
            None
        }
    };
    let mut pixels: Vec<Option<(f64, f64)>> = Vec::with_capacity(points.len());
    let mut run = Vec::new();
    let flush = |run: &mut Vec<(f64, f64)>, pixels: &mut Vec<Option<(f64, f64)>>| {
        pixels.extend(
            super::line::step_points(run.iter().copied(), mode)
                .into_iter()
                .map(Some),
        );
        run.clear();
    };
    for point in points {
        match pixel(point) {
            Some(position) => run.push(position),
            None => {
                flush(&mut run, &mut pixels);
                pixels.push(None);
            }
        }
    }
    flush(&mut run, &mut pixels);
    clipped_line_segments(
        pixels.into_iter(),
        (
            layout.plot_left,
            layout.plot_right,
            layout.plot_top,
            layout.plot_bottom,
        ),
    )
}

/// Connects pixel positions in order, breaking at `None` and clipping each piece to the
/// plot rectangle `(left, right, top, bottom)`.
pub(crate) fn clipped_line_segments(
    pixels: impl Iterator<Item = Option<(f64, f64)>>,
    (left, right, top, bottom): (f64, f64, f64, f64),
) -> Vec<Vec<(f64, f64)>> {
    let mut segments = Vec::new();
    let mut current = Vec::new();
    let mut previous = None;

    for pixel in pixels {
        let Some(pixel) = pixel else {
            finish_scatter_line_segment(&mut segments, &mut current);
            previous = None;
            continue;
        };

        if let Some(previous_pixel) = previous {
            if let Some((clipped_start, clipped_end)) =
                clip_segment_to_plot(previous_pixel, pixel, left, right, top, bottom)
            {
                // Rounding may land a vertex a hair outside the plot; the clipped ends
                // then differ from it by far less than a pixel and still join.
                let near = |a: &(f64, f64), b: &(f64, f64)| {
                    (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
                };
                if current
                    .last()
                    .is_some_and(|last| near(last, &clipped_start))
                {
                    if !current.last().is_some_and(|last| near(last, &clipped_end)) {
                        current.push(clipped_end);
                    }
                } else {
                    finish_scatter_line_segment(&mut segments, &mut current);
                    current.push(clipped_start);
                    if clipped_start != clipped_end {
                        current.push(clipped_end);
                    }
                }
            } else {
                finish_scatter_line_segment(&mut segments, &mut current);
            }
        }
        previous = Some(pixel);
    }
    finish_scatter_line_segment(&mut segments, &mut current);
    segments
}

/// scatter/bubble の全点を返す（renderer とモデルの単一の真実源）。
/// 非有限座標と hard axis domain の範囲外の点はスキップする。bubble は `PointBox.r` に
/// 実ピクセル半径、square は正方形の半辺長を格納する。
pub fn scatter_points(spec: &ChartSpec, layout: &ScatterLayout) -> Vec<PointBox> {
    scatter_points_iter(spec, layout).collect()
}

/// [`scatter_points`] と同じ点を同じ順序で遅延生成する。描画経路はこちらを使い、
/// 全点ぶんの一時 `Vec<PointBox>` を確保しない。
pub(crate) fn scatter_points_iter<'a>(
    spec: &'a ChartSpec,
    layout: &'a ScatterLayout,
) -> impl Iterator<Item = PointBox> + 'a {
    spec.series.iter().enumerate().flat_map(move |(sidx, ser)| {
        let bubble = is_bubble_series(&spec.kind, ser);
        let kind = match &spec.kind {
            _ if bubble => "bubble",
            ChartKind::Square => "square",
            ChartKind::VegaImage(_) => "image",
            _ => "scatter",
        };
        ser.points.iter().enumerate().filter_map(move |(i, p)| {
            if !p.x.is_finite() || !p.y.is_finite() {
                return None;
            }
            if !super::common::axis_value_in_bounds(p.x, &layout.x_ticks)
                || !super::common::axis_value_in_bounds(p.y, &layout.y_ticks)
            {
                return None;
            }
            Some(PointBox {
                series: sidx,
                index: i,
                kind,
                cx: layout.xs.map(p.x),
                cy: layout.ys.map(p.y),
                r: point_radius(&spec.kind, bubble, p, ser.marker_radius_at(i)),
            })
        })
    })
}

/// Whether a series draws bubbles: a Chart.js `bubble` dataset, or any series of a bubble
/// chart that is not a scatter or line dataset mixed into it.
pub(crate) fn is_bubble_series(kind: &ChartKind, series: &crate::ir::Series) -> bool {
    use crate::ir::SeriesType;
    match series.series_type {
        SeriesType::Bubble => true,
        SeriesType::Scatter | SeriesType::Line => false,
        SeriesType::Bar => matches!(kind, ChartKind::Bubble),
    }
}

/// マーカーの半径/半辺長を返す。bubble はデータの第3次元 `point.r` を優先し、無ければ
/// dataset の `pointRadius`、それも無ければ既定値。square は `point.r` に面積から変換した
/// 半辺長を持つ。scatter は dataset の `pointRadius` を使い、無指定なら既定値。
/// 非有限/負の値は不正な SVG を避けるため、bubble は 0(描かない)、それ以外はそれぞれの
/// 既定値にフォールバックする。
pub(crate) fn point_radius(
    kind: &ChartKind,
    bubble: bool,
    point: &Point,
    dataset_radius: Option<f64>,
) -> f64 {
    let valid = |r: f64, fallback: f64| {
        if r.is_finite() && r >= 0.0 {
            r
        } else {
            fallback
        }
    };
    match kind {
        _ if bubble => {
            // A negative or non-finite radius draws nothing, as Chart.js skips a point
            // whose radius is under 0.1.
            let r = point.r.or(dataset_radius).unwrap_or(DEFAULT_BUBBLE_R);
            valid(r, 0.0)
        }
        ChartKind::Square => {
            let half_side = point.r.unwrap_or(DEFAULT_SQUARE_HALF_SIDE);
            valid(half_side, DEFAULT_SQUARE_HALF_SIDE)
        }
        _ => valid(dataset_radius.unwrap_or(DEFAULT_POINT_R), DEFAULT_POINT_R),
    }
}

/// 凡例の有無(Top/Bottom/Left/Right かつ名前付き系列が 1 つ以上)。
/// Legend swatch color of a series: its fill, or its outline when the symbols are hollow
/// (Vega-Lite `filled: false`), so the swatch stays visible.
/// Swatch color of a dataset: Chart.js resolves scatter and bubble legend colors from the
/// point options, so `pointBackgroundColor` / `pointBorderColor` win over the dataset's.
fn legend_color(series: &crate::ir::Series) -> Color {
    let fill = series.legend_marker_fill();
    if fill.a == 0.0 {
        series.legend_marker_stroke()
    } else {
        fill
    }
}

fn has_legend(spec: &ChartSpec) -> bool {
    matches!(
        spec.legend,
        LegendPos::Top | LegendPos::Bottom | LegendPos::Left | LegendPos::Right
    ) && (super::common::has_named_legend_series(spec)
        || super::common::legend_title(spec).is_some())
}

/// The value of a matrix axis whose automatic range from `lo` to `hi` is a single value.
fn single_value(spec: &ChartSpec, axis: &AxisSpec, lo: f64, hi: f64) -> Option<f64> {
    let single = matches!(spec.kind, ChartKind::MatrixCells(_))
        && lo == hi
        && !axis.begin_at_zero
        && axis.min.is_none()
        && axis.max.is_none()
        && axis.suggested_min.is_none_or(|bound| bound >= lo)
        && axis.suggested_max.is_none_or(|bound| bound <= hi);
    single.then_some(lo)
}

/// 全系列の全点から 1 軸ぶんのドメインを求める。`select` で x/y を選ぶ。
/// 線形軸では非有限値を無視し、有限値が無ければ 0.0..1.0 にフォールバックする。
/// 対数軸では正値だけをデータ範囲に使い、ゼロの扱い・bounds・suggestions は
/// common の log domain 解決を共有する。
pub(crate) fn axis_domain(
    spec: &ChartSpec,
    axis_spec: &AxisSpec,
    select: impl Fn(&Point) -> f64,
) -> (f64, f64) {
    if axis_spec.scale_kind == ScaleKind::Logarithmic {
        let mut min_positive = f64::INFINITY;
        let mut max_positive = f64::NEG_INFINITY;
        let mut has_zero = false;
        for s in &spec.series {
            for p in &s.points {
                let value = select(p);
                if !value.is_finite() {
                    continue;
                }
                if value == 0.0 {
                    has_zero = true;
                } else if value > 0.0 {
                    min_positive = min_positive.min(value);
                    max_positive = max_positive.max(value);
                }
            }
        }
        if let ChartKind::VegaText(data) = &spec.kind {
            for mark in &data.marks {
                let value = select(&mark.point);
                if !value.is_finite() {
                    continue;
                }
                if value == 0.0 {
                    has_zero = true;
                } else if value > 0.0 {
                    min_positive = min_positive.min(value);
                    max_positive = max_positive.max(value);
                }
            }
        }
        if !has_zero && let Some(value) = single_value(spec, axis_spec, min_positive, max_positive)
        {
            // Chart.js shows the decades before and after its own.
            let decade = value.log10().floor();
            let (low, high) = (10_f64.powf(decade - 1.0), 10_f64.powf(decade + 1.0));
            if low > 0.0 && high.is_finite() {
                (min_positive, max_positive) = (low, high);
            }
        }
        return super::common::log_axis_domain_from_extrema(
            axis_spec,
            min_positive,
            max_positive,
            has_zero,
        );
    }

    let (mut lo, mut hi) = axis_spec
        .ticks
        .vega_range
        .unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
    for s in &spec.series {
        for p in &s.points {
            let v = select(p);
            if v.is_finite()
                && (!super::common::is_temporal_scale(axis_spec)
                    || super::common::temporal_value_is_valid(v))
            {
                if v < lo {
                    lo = v;
                }
                if v > hi {
                    hi = v;
                }
            }
        }
    }
    if let ChartKind::VegaText(data) = &spec.kind {
        for mark in &data.marks {
            let v = select(&mark.point);
            if v.is_finite()
                && (!super::common::is_temporal_scale(axis_spec)
                    || super::common::temporal_value_is_valid(v))
            {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    if super::common::is_temporal_scale(axis_spec) {
        return super::common::resolve_temporal_domain(axis_spec, lo, hi);
    }
    if let Some(value) = single_value(spec, axis_spec, lo, hi) {
        // Chart.js opens the range around it on both sides.
        let room = if value == 0.0 {
            1.0
        } else {
            (value * 0.05).abs()
        };
        (lo, hi) = (value - room, value + room);
    }
    super::common::resolve_axis_domain(axis_spec, lo, hi)
}

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    let layout = compute_scatter_layout(spec, m);
    let xs = layout.xs.clone();
    let ys = layout.ys.clone();
    let plot_left = layout.plot_left;
    let plot_right = layout.plot_right;
    let plot_top = layout.plot_top;
    let plot_bottom = layout.plot_bottom;

    // グリッド描画用 ticks は compute_scatter_layout で計算済み。
    let x_ticks = &layout.x_ticks;
    let y_ticks = &layout.y_ticks;
    let x_minor_ticks = &layout.x_minor_ticks;
    let y_minor_ticks = &layout.y_minor_ticks;

    // 凡例描画用フラグ(フレーム計算ではなく表示用)。
    let legend = has_legend(spec);
    let title_band = if spec.title.is_some() {
        TITLE_BAND
    } else {
        0.0
    };
    let legend_title = super::common::legend_title(spec);
    let chartjs_legend = super::common::chartjs_series_legend(spec, m, label_font);
    let color_legend_height = if legend {
        chartjs_legend.as_ref().map_or_else(
            || {
                legend_horizontal_band_height(
                    &spec.legend_options,
                    label_font,
                    legend_title.is_some(),
                )
            },
            |placed| placed.thickness(),
        )
    } else {
        0.0
    };
    let legend_right = if legend && spec.legend == LegendPos::Right {
        let mut series_names: Vec<String> = spec.series.iter().map(|s| s.name.clone()).collect();
        series_names.extend(legend_title.map(str::to_owned));
        chartjs_legend.as_ref().map_or_else(
            || {
                legend_band_width_vertical_styled(
                    m,
                    &series_names,
                    legend_label_font_size(&spec.legend_options, label_font),
                    &spec.legend_options,
                )
            },
            |placed| placed.thickness(),
        )
    } else {
        0.0
    };

    let mut items: Vec<Prim> = Vec::new();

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

    // 2. 横グリッド + y 目盛りラベル(右寄せ)。y_axis.grid.display=false のときは
    // Prim::Line を落とすが、目盛りラベルは常に残す。
    let y_grid_cfg = &spec.y_axis.grid;
    let y_grid_color = y_grid_cfg.color.unwrap_or(spec.theme.grid_color);
    if y_grid_cfg.display {
        let minor_color = Color {
            a: y_grid_color.a,
            ..y_grid_color
        };
        for &t in y_minor_ticks {
            let y = ys.map(t);
            items.push(Prim::Line {
                x1: plot_left,
                y1: y,
                x2: plot_right,
                y2: y,
                stroke: minor_color,
                stroke_width: y_grid_cfg.line_width,
                dash: Vec::new(),
            });
        }
    }
    for (index, &t) in y_ticks.ticks.iter().enumerate() {
        let y = ys.map(t);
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
        if spec.y_axis.ticks.hide_labels {
            continue;
        }
        let y_font = super::common::tick_label_font(spec, &spec.y_axis);
        let (y_label_x, y_label_anchor) = super::common::y_tick_label_anchor(
            &spec.y_axis,
            plot_left,
            false,
            layout.y_label_width,
            layout.y_axis_width,
        );
        items.push(super::common::tick_label_text(
            &spec.y_axis,
            Prim::Text {
                x: y_label_x,
                y: super::common::y_tick_label_baseline(&spec.y_axis, y, y_font),
                size: y_font,
                anchor: y_label_anchor,
                fill: super::common::tick_label_ink(spec, &spec.y_axis),
                content: super::common::axis_temporal_tick_label(
                    &spec.y_axis,
                    y_ticks,
                    &layout.y_temporal_ticks,
                    index,
                    t,
                ),
                rotate_deg: None,
            },
        ));
    }

    // 3. 縦グリッド + x 目盛りラベル(軸下に中央寄せ)。x_axis.grid.display=false のときは
    // Prim::Line を落とすが、目盛りラベルは常に残す。
    let x_grid_cfg = &spec.x_axis.grid;
    let x_grid_color = x_grid_cfg.color.unwrap_or(spec.theme.grid_color);
    if x_grid_cfg.display {
        let minor_color = Color {
            a: x_grid_color.a,
            ..x_grid_color
        };
        for &t in x_minor_ticks {
            let x = xs.map(t);
            items.push(Prim::Line {
                x1: x,
                y1: plot_top,
                x2: x,
                y2: plot_bottom,
                stroke: minor_color,
                stroke_width: x_grid_cfg.line_width,
                dash: Vec::new(),
            });
        }
    }
    // Labels count from the left edge: a reversed axis puts the last tick there.
    let visual_index = |index: usize| {
        if spec.x_axis.ticks.reverse {
            x_ticks.ticks.len() - 1 - index
        } else {
            index
        }
    };
    let x_labels = layout
        .x_tick_texts
        .clone()
        .unwrap_or_else(|| x_tick_labels(spec, x_ticks, &layout.x_temporal_ticks));
    for (index, &t) in x_ticks.ticks.iter().enumerate() {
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
        if spec.x_axis.ticks.hide_labels {
            continue;
        }
        let anchor = super::common::x_tick_label_anchor(
            &spec.x_axis,
            visual_index(index),
            x_ticks.ticks.len(),
        );
        if let Some(labels) = layout
            .chartjs_x_labels
            .filter(|labels| labels.rotation != 0.0)
        {
            items.push(super::common::chartjs_rotated_x_label(
                spec,
                plot_bottom,
                labels.rotation,
                x,
                super::common::tick_label_font(spec, &spec.x_axis),
                super::common::tick_label_ink(spec, &spec.x_axis),
                &x_labels[index],
            ));
            continue;
        }
        items.push(super::common::x_tick_label(
            spec,
            plot_bottom,
            x,
            anchor,
            &x_labels[index],
        ));
    }

    // 4. 軸ベースライン(x 下辺 + y 左辺)。border.display/color/width/dash を反映。
    let x_border = &spec.x_axis.border;
    if x_border.display {
        let border_color = x_border.color.unwrap_or(ink);
        items.push(Prim::Line {
            x1: plot_left,
            y1: plot_bottom,
            x2: plot_right,
            y2: plot_bottom,
            stroke: border_color,
            stroke_width: x_border.width,
            dash: x_border.dash.clone(),
        });
    }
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

    // 4b. tick 短線。y_axis/x_axis の grid.draw_ticks が true のとき、プロット外側へ短線を描く。
    // tick 専用値があれば優先し、未指定なら grid 値を継承する。
    if y_grid_cfg.draws_tick_marks() {
        let tick_color = y_grid_cfg.resolved_tick_color(spec.theme.grid_color);
        let tick_width = y_grid_cfg.resolved_tick_width();
        for &t in y_ticks.ticks.iter().chain(y_minor_ticks.iter()) {
            let y = ys.map(t);
            items.push(Prim::Line {
                x1: plot_left - y_grid_cfg.tick_length,
                y1: y,
                x2: plot_left,
                y2: y,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }
    if x_grid_cfg.draws_tick_marks() {
        let tick_color = x_grid_cfg.resolved_tick_color(spec.theme.grid_color);
        let tick_width = x_grid_cfg.resolved_tick_width();
        for &t in x_ticks.ticks.iter().chain(x_minor_ticks.iter()) {
            let x = xs.map(t);
            items.push(Prim::Line {
                x1: x,
                y1: plot_bottom,
                x2: x,
                y2: plot_bottom + x_grid_cfg.tick_length,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }

    // chartjs-plugin-annotation layers go around the datasets.
    let datasets_start = items.len();
    // 5. showLine=true の scatter dataset は入力順に点をつなぐ。
    for ser in &spec.series {
        let Some(line_style) = ser.line_style.as_ref() else {
            continue;
        };
        if !line_style.show_line {
            continue;
        }

        if let Some(order) = line_style.vega_path {
            items.extend(super::vega_path::paths(ser, line_style, order, &layout));
            continue;
        }

        let line_start = items.len();
        let line_width = line_style.line_width.unwrap_or(ser.stroke_width);
        // Chart.js `tension` curves: the segments keep their points past the plot (the
        // dataset clip cuts them) and their control points are capped to the chart area.
        let mut curved = false;
        if let (None, crate::ir::LineInterpolation::CatmullRom { tension }) =
            (ser.step_mode, ser.interpolation)
            && line_style.chartjs
        {
            let area =
                super::chartjs_spline::CapArea::new(plot_left, plot_right, plot_top, plot_bottom);
            curved = true;
            for run in scatter_pixel_runs(&ser.points, &layout)
                .into_iter()
                .filter(|run| run.len() >= 2)
            {
                let d = super::chartjs_spline::spline_path(&run, tension, Some(area));
                if line_style.border_dash.is_empty() {
                    items.push(Prim::Path {
                        d,
                        fill: None,
                        stroke: Some(ser.stroke_at(0)),
                        stroke_width: line_width,
                    });
                } else {
                    items.push(Prim::StyledPath {
                        d,
                        stroke: ser.stroke_at(0),
                        stroke_width: line_width,
                        dash: line_style.border_dash.clone(),
                        dash_offset: line_style.border_dash_offset,
                    });
                }
            }
        } else {
            let segments = match ser.step_mode {
                Some(mode) => stepped_scatter_line_segments(&ser.points, &layout, mode),
                None => scatter_line_segments(&ser.points, &layout),
            };
            for points in segments.into_iter().filter(|segment| segment.len() >= 2) {
                if line_style.border_dash.is_empty() {
                    items.push(Prim::Polyline {
                        points,
                        stroke: ser.stroke_at(0),
                        stroke_width: line_width,
                    });
                } else {
                    items.push(Prim::StyledPolyline {
                        points,
                        stroke: ser.stroke_at(0),
                        stroke_width: line_width,
                        dash: line_style.border_dash.clone(),
                        dash_offset: line_style.border_dash_offset,
                    });
                }
            }
        }
        let clip = super::common::chartjs_default_clip_rect(
            (plot_left, plot_top, plot_right, plot_bottom),
            &spec.x_axis,
            &spec.y_axis,
            false,
            super::common::chartjs_line_overflow(ser, ser.points.len()),
        );
        if curved {
            // The curve is not cut at the plot edges, so it always needs the clip.
            super::common::wrap_line_cap_join(&mut items, line_start, Some(line_style));
            if items.len() > line_start {
                let children = items.split_off(line_start);
                items.push(Prim::Group {
                    translate_x: 0.0,
                    translate_y: 0.0,
                    clip: Some(Box::new(clip)),
                    children,
                });
            }
        } else {
            super::common::wrap_line_cap_join_clipped(
                &mut items,
                line_start,
                Some(line_style),
                clip,
            );
        }
    }

    let mut datasets_end = items.len();
    // 6. 点。共有 scatter_points(単一真実源)から描画。
    if let ChartKind::MatrixCells(cells) = &spec.kind {
        super::matrix_cells::draw(&mut items, spec, cells, &layout);
    } else if let ChartKind::VegaImage(data) = &spec.kind {
        for point in scatter_points_iter(spec, &layout) {
            let Some(href) = data.urls.get(point.index) else {
                continue;
            };
            items.push(Prim::Image {
                x: point.cx - data.width / 2.0,
                y: point.cy - data.height / 2.0,
                width: data.width,
                height: data.height,
                href: href.clone(),
            });
        }
    } else {
        for b in scatter_points_iter(spec, &layout) {
            let ser = &spec.series[b.series];
            let point_style = if matches!(spec.kind, ChartKind::Square) {
                Some(DatasetPointStyle::Rect)
            } else {
                ser.marker_style_at(b.index)
            };
            let chartjs = ser.line_style.as_ref().is_some_and(|style| style.chartjs);
            let (cx, cy, r) = (b.cx, b.cy, b.r);
            if ser
                .line_style
                .as_ref()
                .is_some_and(|style| style.vega_path.is_some())
            {
                // The points over a line have looks of their own.
                let color = ser.point_fill.unwrap_or_else(|| ser.stroke_at(0));
                if r > 0.0 {
                    items.push(Prim::Circle {
                        cx,
                        cy,
                        r,
                        fill: color,
                        stroke: color,
                        stroke_width: 0.0,
                    });
                }
                continue;
            }
            let fill = ser.marker_fill_at(b.index);
            let stroke = ser.marker_stroke_at(b.index);
            let width = ser.marker_border_width_at(b.index);
            if chartjs {
                super::common::chartjs_point_marker(
                    &mut items,
                    cx,
                    cy,
                    r,
                    fill,
                    stroke,
                    width,
                    point_style,
                    ser.marker_rotation_at(b.index),
                );
            } else {
                let first = items.len();
                super::common::dataset_point_marker(
                    &mut items,
                    cx,
                    cy,
                    r,
                    fill,
                    stroke,
                    width,
                    point_style,
                );
                let rotation = ser.marker_rotation_at(b.index);
                if rotation != 0.0 {
                    super::common::rotate_marker(&mut items[first..], cx, cy, rotation);
                }
            }
        }
        datasets_end = items.len();
        // chartjs-plugin-datalabels draws after the datasets (`afterDatasetsDraw`). Its
        // `point` positioner spans the marker's radius; with no scale centre the direction
        // is up (`orient` with a null x origin). Chart.js keeps the element of a point past
        // the axis range (only `PointElement.draw` hides it), so its label stays where the
        // point would be.
        if spec.series.iter().any(|series| series.data_label.is_some()) {
            let pixel = |scale: &crate::scale::ValueScale, value: f64, canvas: f64| {
                if matches!(scale, crate::scale::ValueScale::Log { .. }) && value <= 0.0 {
                    return None;
                }
                super::datalabels::unclipped_pixel(scale.map_unfloored(value), canvas)
            };
            let mut targets = Vec::new();
            for (series_index, ser) in spec.series.iter().enumerate() {
                if ser.data_label.is_none() {
                    continue;
                }
                let bubble = is_bubble_series(&spec.kind, ser);
                for (index, point) in ser.points.iter().enumerate() {
                    if !point.x.is_finite() || !point.y.is_finite() {
                        continue;
                    }
                    let (Some(x), Some(y)) = (
                        pixel(&layout.xs, point.x, spec.width),
                        pixel(&layout.ys, point.y, spec.height),
                    ) else {
                        continue;
                    };
                    targets.push(super::datalabels::LabelTarget {
                        series: series_index,
                        index,
                        geometry: super::datalabels::LabelGeometry::Point {
                            x,
                            y,
                            radius: point_radius(
                                &spec.kind,
                                bubble,
                                point,
                                ser.marker_radius_at(index),
                            ),
                        },
                    });
                }
            }
            items.extend(super::datalabels::draw(
                spec,
                &targets,
                super::datalabels::Area {
                    left: plot_left,
                    top: plot_top,
                    right: plot_right,
                    bottom: plot_bottom,
                },
                m,
            ));
        }
    }

    // 7. Chart.js 凡例。
    if legend && let Some(placed) = &chartjs_legend {
        super::common::draw_chartjs_legend(
            &mut items,
            spec,
            placed,
            title_band,
            (plot_left, plot_top, plot_right, plot_bottom),
            ink,
            m,
        );
    }

    // 7. 凡例(Top/Bottom: 横並び。draw_frame と同じ配置)。
    if legend
        && chartjs_legend.is_none()
        && matches!(spec.legend, LegendPos::Top | LegendPos::Bottom)
    {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|series| (series.name.clone(), legend_color(series)))
            .collect();
        let legend_cy = if spec.legend == LegendPos::Top {
            outer_pad(spec) + title_band + color_legend_height / 2.0
        } else {
            spec.height - outer_pad(spec) - color_legend_height / 2.0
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

    // 6b. 凡例(Left/Right: 縦並び)。
    if legend
        && chartjs_legend.is_none()
        && matches!(spec.legend, LegendPos::Left | LegendPos::Right)
    {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|s| (s.name.clone(), legend_color(s)))
            .collect();
        let band_x = if spec.legend == LegendPos::Left {
            outer_pad(spec)
        } else {
            spec.width - outer_pad(spec) - legend_right
        };
        draw_vertical_legend_styled(
            &mut items,
            &entries,
            legend_title,
            band_x,
            plot_top,
            plot_bottom,
            ink,
            label_font,
            &spec.legend_options,
            Some(m),
        );
    }

    // 7. Y 軸タイトル(-90deg 回転)。common::draw_frame と同じアンカー幾何:
    //   Anchor::Start + -90deg → cy=plot_bottom(bottom-to-top 読みの起点)
    //   Anchor::End   + -90deg → cy=plot_top
    //   Anchor::Middle + -90deg → cy=中央
    if let Some(title) = &spec.y_axis.title {
        let cy_center = (plot_top + plot_bottom) / 2.0;
        let (cy, anchor) = match title.align {
            AxisTitleAlign::Start => (plot_bottom, Anchor::Start),
            AxisTitleAlign::End => (plot_top, Anchor::End),
            AxisTitleAlign::Center => (cy_center, Anchor::Middle),
        };
        let x = outer_pad(spec) + super::common::y_axis_title_offset(spec, title);
        items.push(super::common::axis_title_prim(
            spec,
            title,
            x,
            cy,
            anchor,
            Some(-90.0),
            ink,
        ));
    }

    // 8. X 軸タイトル(水平)。x ラベル帯のさらに下側に描く。
    // Chart.js の x 軸は Start=left / End=right(Y 軸のような入れ替えは不要)。
    if let Some(title) = &spec.x_axis.title {
        let (cx, anchor) = match title.align {
            AxisTitleAlign::Start => (plot_left, Anchor::Start),
            AxisTitleAlign::End => (plot_right, Anchor::End),
            AxisTitleAlign::Center => ((plot_left + plot_right) / 2.0, Anchor::Middle),
        };
        // Scatter and horizontal bars always lay out on the canvas.
        let y = super::common::x_axis_title_y(
            spec,
            title,
            plot_bottom,
            // Turned Chart.js labels take a taller band than a flat line.
            layout
                .chartjs_x_labels
                .map_or_else(|| super::common::x_label_band(spec), |labels| labels.band),
            spec.height,
            if spec.legend == LegendPos::Bottom {
                color_legend_height
            } else {
                0.0
            },
        );
        items.push(super::common::axis_title_prim(
            spec, title, cx, y, anchor, None, ink,
        ));
    }
    super::chartjs_annotation::draw_points(spec, &layout, m).insert_into(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::ir::{
        AxisBorder, AxisGrid, AxisSpec, AxisTitle, AxisTitleAlign, ChartKind, ChartSpec, Color,
        LegendPos, LineInterpolation, Point, ScaleKind, Series, SeriesType, SizeMode, TimeOptions,
        XPositions,
    };
    use crate::text::TextMeasurer;

    fn make_scatter_spec(points: &[(f64, f64)]) -> ChartSpec {
        let palette = crate::palette::PALETTE.to_vec();
        ChartSpec {
            kind: ChartKind::Scatter,
            categories: vec![],
            x_positions: XPositions::Category,
            y_positions: XPositions::Category,
            series: vec![Series {
                legend_stroke: None,
                name: String::new(),
                values: vec![],
                points: points
                    .iter()
                    .map(|&(x, y)| Point { x, y, r: None })
                    .collect(),
                fill: vec![palette[0]],
                stroke: vec![],
                stroke_width: 1.0,
                area: false,
                area_fill: None,
                interpolation: LineInterpolation::Linear,
                span_gaps: false,
                step_mode: None,
                line_style: None,
                stack: None,
                bar_geometry: None,
                series_type: SeriesType::Bar,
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
            }],
            x_axis: AxisSpec {
                title: None,
                min: None,
                max: None,
                suggested_min: None,
                suggested_max: None,
                begin_at_zero: false,
                offset: false,
                band_padding: crate::ir::BandPadding::default(),
                grid: AxisGrid::default(),
                border: AxisBorder::default(),
                scale_kind: ScaleKind::Linear,
                time: None,
                ticks: crate::ir::AxisTickOptions::default(),
                top: false,
            },
            y_axis: AxisSpec {
                title: None,
                min: None,
                max: None,
                suggested_min: None,
                suggested_max: None,
                begin_at_zero: false,
                offset: false,
                band_padding: crate::ir::BandPadding::default(),
                grid: AxisGrid::default(),
                border: AxisBorder::default(),
                scale_kind: ScaleKind::Linear,
                time: None,
                ticks: crate::ir::AxisTickOptions::default(),
                top: false,
            },
            legend: LegendPos::None,
            legend_options: crate::ir::LegendOptions::default(),
            legend_title: None,
            title: None,
            chartjs_title: None,
            chartjs_subtitle: None,
            width: 600.0,
            height: 400.0,
            size_mode: SizeMode::Canvas,
            view_frame: None,
            view_box: None,
            clip_marks: false,
            data_labels: false,
            theme: crate::ir::Theme::default(),
            decimation: crate::ir::Decimation::default(),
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
    fn axis_domain_hard_min_max_override_data_and_suggestions() {
        let mut spec = make_scatter_spec(&[(1.0, 10.0), (100.0, 1000.0)]);
        spec.x_axis.min = Some(10.0);
        spec.x_axis.max = Some(90.0);
        spec.x_axis.suggested_min = Some(-100.0);
        spec.x_axis.suggested_max = Some(1000.0);

        assert_eq!(axis_domain(&spec, &spec.x_axis, |p| p.x), (10.0, 90.0));
    }

    #[test]
    fn scatter_layout_preserves_hard_bounds_after_nice_tick_rounding() {
        let mut spec = make_scatter_spec(&[(1.0, 2.0), (100.0, 200.0)]);
        spec.x_axis.min = Some(13.0);
        spec.x_axis.max = Some(87.0);
        spec.y_axis.min = Some(25.0);
        spec.y_axis.max = Some(175.0);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();

        let layout = compute_scatter_layout(&spec, &measurer);

        assert_eq!((layout.x_ticks.min, layout.x_ticks.max), (13.0, 87.0));
        assert_eq!((layout.y_ticks.min, layout.y_ticks.max), (25.0, 175.0));
    }

    #[test]
    fn scatter_tick_lengths_are_reserved_in_fixed_canvas_margins() {
        let mut spec = make_scatter_spec(&[(1.0, 2.0), (100.0, 200.0)]);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let before = compute_scatter_layout(&spec, &measurer);
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_length = 12.0;
        spec.x_axis.grid.draw_ticks = true;
        spec.x_axis.grid.tick_length = 15.0;
        let after = compute_scatter_layout(&spec, &measurer);

        assert!((after.plot_left - before.plot_left - 12.0).abs() < 1e-9);
        assert!((before.plot_bottom - after.plot_bottom - 15.0).abs() < 1e-9);
        assert_eq!(
            after.plot_right - after.plot_left,
            before.plot_right - before.plot_left - 12.0
        );
        assert_eq!(
            after.plot_bottom - after.plot_top,
            before.plot_bottom - before.plot_top - 15.0
        );
    }

    #[test]
    fn scatter_temporal_axes_use_time_and_timeseries_spacing() {
        let day = 86_400_000_i64;
        let mut spec = make_scatter_spec(&[
            (0.0, 0.0),
            (day as f64, day as f64),
            ((4 * day) as f64, (4 * day) as f64),
        ]);
        spec.x_axis.scale_kind = ScaleKind::Time;
        spec.x_axis.time = Some(TimeOptions::default());
        spec.y_axis.scale_kind = ScaleKind::Timeseries;
        spec.y_axis.time = Some(TimeOptions::default());
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();

        let layout = compute_scatter_layout(&spec, &measurer);
        let x0 = layout.xs.map(0.0);
        let x1 = layout.xs.map(day as f64);
        let x4 = layout.xs.map((4 * day) as f64);
        let y0 = layout.ys.map(0.0);
        let y1 = layout.ys.map(day as f64);
        let y4 = layout.ys.map((4 * day) as f64);

        assert!(((x1 - x0) / (x4 - x0) - 0.25).abs() < 1e-9);
        assert!(((y0 - y1) / (y0 - y4) - 0.5).abs() < 1e-9);
        assert!(!layout.x_temporal_ticks.is_empty());
        assert!(!layout.y_temporal_ticks.is_empty());
    }

    #[test]
    fn temporal_scatter_domain_ignores_values_outside_javascript_date_range() {
        let mut spec = make_scatter_spec(&[
            (1_000.0, 1_000.0),
            (10_000.0, 10_000.0),
            (8.64e15 + 1.0, 8.64e15 + 1.0),
        ]);
        spec.x_axis.scale_kind = ScaleKind::Time;
        spec.x_axis.time = Some(TimeOptions::default());

        assert_eq!(
            axis_domain(&spec, &spec.x_axis, |point| point.x),
            (1_000.0, 10_000.0)
        );
    }

    #[test]
    fn scatter_tick_styles_are_independent_on_both_axes() {
        let mut spec = make_scatter_spec(&[(0.0, 0.0), (10.0, 20.0)]);
        spec.x_axis.grid.draw_ticks = true;
        spec.x_axis.grid.tick_color = Some(Color {
            r: 0,
            g: 128,
            b: 0,
            a: 1.0,
        });
        spec.x_axis.grid.tick_width = Some(3.0);
        spec.x_axis.grid.tick_length = 6.0;
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_color = Some(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 1.0,
        });
        spec.y_axis.grid.tick_width = Some(2.0);
        spec.y_axis.grid.tick_length = 7.0;

        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = compute_scatter_layout(&spec, &m);
        let scene = build(&spec, &m);
        let x_tick = scene.items.iter().any(|item| {
            matches!(item,
                Prim::Line { x1, x2, y1, y2, stroke, stroke_width, .. }
                    if (x1 - x2).abs() < 0.01
                        && (*y1 - layout.plot_bottom).abs() < 0.01
                        && ((*y2 - *y1) - 6.0).abs() < 1e-9
                        && stroke.g == 128
                        && (*stroke_width - 3.0).abs() < 1e-9
            )
        });
        let y_tick = scene.items.iter().any(|item| {
            matches!(item,
                Prim::Line { x1, x2, y1, y2, stroke, stroke_width, .. }
                    if (y1 - y2).abs() < 0.01
                        && (*x2 - layout.plot_left).abs() < 0.01
                        && ((*x2 - *x1) - 7.0).abs() < 1e-9
                        && stroke.r == 255
                        && (*stroke_width - 2.0).abs() < 1e-9
            )
        });
        assert!(x_tick && y_tick);
    }

    #[test]
    fn axis_domain_suggested_min_expands_below_data() {
        // x データが [1.0, 10.0]、suggested_min=-5.0 → ドメインが -5.0 まで広がる。
        let mut spec = make_scatter_spec(&[(1.0, 0.0), (10.0, 0.0)]);
        spec.x_axis.suggested_min = Some(-5.0);
        let (lo, _hi) = axis_domain(&spec, &spec.x_axis, |p| p.x);
        assert_eq!(
            lo, -5.0,
            "suggested_min=-5 はドメインを正確に -5.0 に設定すべき: 実際 lo={lo}"
        );
    }

    #[test]
    fn axis_domain_suggested_min_noop_when_data_lower() {
        // x データが [1.0, 10.0]、suggested_min=5.0 → データ(1.0)が優先されるので no-op。
        let mut spec = make_scatter_spec(&[(1.0, 0.0), (10.0, 0.0)]);
        spec.x_axis.suggested_min = Some(5.0);
        let (lo, _hi) = axis_domain(&spec, &spec.x_axis, |p| p.x);
        assert_eq!(
            lo, 1.0,
            "suggested_min=5 はデータの下端(1.0)を維持すべき: 実際 lo={lo}"
        );
    }

    #[test]
    fn axis_domain_suggested_max_expands_above_data() {
        // x データが [1.0, 10.0]、suggested_max=15.0 → ドメインが 15.0 まで広がる。
        let mut spec = make_scatter_spec(&[(1.0, 0.0), (10.0, 0.0)]);
        spec.x_axis.suggested_max = Some(15.0);
        let (_lo, hi) = axis_domain(&spec, &spec.x_axis, |p| p.x);
        assert_eq!(
            hi, 15.0,
            "suggested_max=15 はドメインを正確に 15.0 に設定すべき: 実際 hi={hi}"
        );
    }

    #[test]
    fn axis_domain_suggested_max_noop_when_data_higher() {
        // x データが [1.0, 10.0]、suggested_max=5.0 → データ(10.0)が優先されるので no-op。
        let mut spec = make_scatter_spec(&[(1.0, 0.0), (10.0, 0.0)]);
        spec.x_axis.suggested_max = Some(5.0);
        let (_lo, hi) = axis_domain(&spec, &spec.x_axis, |p| p.x);
        assert_eq!(
            hi, 10.0,
            "suggested_max=5 はデータの上端(10.0)を縮小してはいけない: 実際 hi={hi}"
        );
    }

    #[test]
    fn scatter_points_covers_all_series_and_indices() {
        let spec = make_scatter_spec(&[(1.0, 2.0), (3.0, 4.0), (5.0, 6.0)]);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = compute_scatter_layout(&spec, &m);
        let pts = scatter_points(&spec, &layout);
        assert_eq!(pts.len(), 3);
        for (i, p) in pts.iter().enumerate() {
            assert_eq!(p.series, 0);
            assert_eq!(p.index, i);
            assert_eq!(p.kind, "scatter");
        }
    }

    #[test]
    fn scatter_points_excludes_values_outside_hard_bounds() {
        let mut spec = make_scatter_spec(&[
            (1.0, 50.0),
            (50.0, 10.0),
            (50.0, 50.0),
            (50.0, 90.0),
            (100.0, 50.0),
        ]);
        spec.x_axis.min = Some(13.0);
        spec.x_axis.max = Some(87.0);
        spec.y_axis.min = Some(13.0);
        spec.y_axis.max = Some(87.0);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = compute_scatter_layout(&spec, &measurer);

        let points = scatter_points(&spec, &layout);

        assert_eq!(points.len(), 1);
        assert_eq!(points[0].index, 2);
        assert_eq!(
            (points[0].cx, points[0].cy),
            (
                (layout.plot_left + layout.plot_right) / 2.0,
                (layout.plot_top + layout.plot_bottom) / 2.0,
            )
        );
    }

    #[test]
    fn scatter_points_cx_monotone_with_x_values() {
        let spec = make_scatter_spec(&[(1.0, 0.0), (5.0, 0.0), (10.0, 0.0)]);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = compute_scatter_layout(&spec, &m);
        let pts = scatter_points(&spec, &layout);
        assert!(pts[0].cx < pts[1].cx && pts[1].cx < pts[2].cx);
    }

    #[test]
    fn scatter_points_skips_non_finite() {
        let spec = make_scatter_spec(&[(1.0, 2.0), (f64::NAN, 3.0), (5.0, 6.0)]);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = compute_scatter_layout(&spec, &m);
        let pts = scatter_points(&spec, &layout);
        assert_eq!(pts.len(), 2);
    }

    #[test]
    fn log_axis_domain_uses_positive_values_and_zero_extends_one_decade() {
        let mut spec = make_scatter_spec(&[(0.0, 1.0), (-100.0, 2.0), (0.01, 3.0), (100.0, 4.0)]);
        spec.x_axis.scale_kind = ScaleKind::Logarithmic;

        let (min, max) = axis_domain(&spec, &spec.x_axis, |p| p.x);

        assert_eq!((min, max), (0.001, 100.0));
    }

    #[test]
    fn log_scatter_domain_for_single_f64_max_value_has_positive_width() {
        let mut spec = make_scatter_spec(&[(f64::MAX, f64::MAX)]);
        spec.x_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;

        let x_domain = axis_domain(&spec, &spec.x_axis, |p| p.x);
        let y_domain = axis_domain(&spec, &spec.y_axis, |p| p.y);

        assert_eq!(x_domain, (f64::MAX / 10.0, f64::MAX));
        assert_eq!(y_domain, (f64::MAX / 10.0, f64::MAX));

        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = compute_scatter_layout(&spec, &m);
        let points = scatter_points(&spec, &layout);
        assert_eq!(points.len(), 1);
        assert!(points[0].cx.is_finite() && points[0].cy.is_finite());
        assert!((layout.plot_left..=layout.plot_right).contains(&points[0].cx));
        assert!((layout.plot_top..=layout.plot_bottom).contains(&points[0].cy));
    }

    #[test]
    fn log_x_scale_places_each_decade_at_equal_pixel_intervals() {
        let mut spec = make_scatter_spec(&[(1.0, 1.0), (10.0, 2.0), (100.0, 3.0)]);
        spec.x_axis.scale_kind = ScaleKind::Logarithmic;
        spec.x_axis.min = Some(1.0);
        spec.x_axis.max = Some(100.0);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();

        let layout = compute_scatter_layout(&spec, &m);
        let points = scatter_points(&spec, &layout);

        // `step` holds the label delta (2 - 1), and every decade keeps a labeled tick.
        assert_eq!(layout.x_ticks.step, 1.0);
        for decade in [1.0, 10.0, 100.0] {
            assert!(
                layout.x_ticks.ticks.contains(&decade),
                "{:?}",
                layout.x_ticks.ticks
            );
        }
        assert!((points[0].cx - layout.plot_left).abs() < 1e-9);
        assert!((points[1].cx - (layout.plot_left + layout.plot_right) / 2.0).abs() < 1e-9);
        assert!((points[2].cx - layout.plot_right).abs() < 1e-9);
    }

    #[test]
    fn scatter_points_skips_non_positive_values_on_log_axes() {
        let mut spec = make_scatter_spec(&[(-1.0, 5.0), (0.0, 6.0), (1.0, 7.0), (10.0, 8.0)]);
        spec.x_axis.scale_kind = ScaleKind::Logarithmic;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let layout = compute_scatter_layout(&spec, &m);

        let points = scatter_points(&spec, &layout);

        assert_eq!(
            points.iter().map(|point| point.index).collect::<Vec<_>>(),
            vec![2, 3]
        );
    }

    #[test]
    fn log_axis_tick_labels_keep_small_values_full_precision() {
        // Chart.js 4.6.2 labels this x axis "0.0001", "0.0003", "0.0010", … and the y axis
        // "0.001", "0.010", …: decimals from the label delta, never rounded away.
        let mut spec = make_scatter_spec(&[(0.0001, 0.001), (1.0, 1000.0)]);
        spec.x_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();

        let layout = compute_scatter_layout(&spec, &m);
        let scene = build(&spec, &m);

        assert!(
            scene.items.iter().any(|item| matches!(
                item,
                Prim::Text { content, anchor: Anchor::Middle, .. } if content == "0.0010"
            )),
            "logarithmic x-axis labels should preserve small values: {:?}",
            scene
                .items
                .iter()
                .filter_map(|item| match item {
                    Prim::Text {
                        content,
                        anchor: Anchor::Middle,
                        ..
                    } => Some(content.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        );
        assert!(
            scene.items.iter().any(|item| matches!(
                item,
                Prim::Text { content, anchor: Anchor::End, .. } if content == "0.001"
            )),
            "logarithmic y-axis labels should preserve small values"
        );
        let x_minor_lines = scene
            .items
            .iter()
            .filter(|item| {
                matches!(item,
                    Prim::Line { x1, x2, y1, y2, stroke, .. }
                        if (x1 - x2).abs() < 1e-9
                            && (*y1 - layout.plot_top).abs() < 1e-9
                            && (*y2 - layout.plot_bottom).abs() < 1e-9
                            && (stroke.a - spec.theme.grid_color.a).abs() < 1e-6
                )
            })
            .count();
        // Blank-label ticks draw their grid line in the same color as labeled ones; the
        // y-axis border (grid-colored by default) runs the full height too.
        assert_eq!(
            x_minor_lines,
            layout.x_ticks.ticks.len()
                + layout.x_minor_ticks.len()
                + usize::from(spec.y_axis.border.display)
        );

        let y_minor_lines = scene
            .items
            .iter()
            .filter(|item| {
                matches!(item,
                    Prim::Line { x1, x2, y1, y2, stroke, .. }
                        if (y1 - y2).abs() < 1e-9
                            && (*x1 - layout.plot_left).abs() < 1e-9
                            && (*x2 - layout.plot_right).abs() < 1e-9
                            && (stroke.a - spec.theme.grid_color.a).abs() < 1e-6
                )
            })
            .count();
        assert_eq!(
            y_minor_lines,
            layout.y_ticks.ticks.len()
                + layout.y_minor_ticks.len()
                + usize::from(spec.x_axis.border.display)
        );
    }

    #[test]
    fn y_grid_display_false_drops_horizontal_gridlines_but_keeps_labels() {
        let mut spec = make_scatter_spec(&[(0.0, 0.0), (10.0, 20.0)]);
        spec.y_axis.grid.display = false;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let layout = compute_scatter_layout(&spec, &m);
        // 水平グリッド線: y1==y2 かつ x1==plot_left, x2==plot_right, 色=grid_color(ink ではない)
        // ベースライン(y=plot_bottom, ink 色)は border.display=true(既定)で残る点に注意。
        let grid = layout
            .y_ticks
            .ticks
            .iter()
            .filter(|_| {
                scene.items.iter().any(|p| {
                    matches!(p,
                        Prim::Line { y1, y2, x1, x2, stroke, .. }
                            if (y1 - y2).abs() < 0.01
                                && (*x1 - layout.plot_left).abs() < 0.01
                                && (*x2 - layout.plot_right).abs() < 0.01
                                && stroke.r == spec.theme.grid_color.r
                                && stroke.g == spec.theme.grid_color.g
                                && stroke.b == spec.theme.grid_color.b
                    )
                })
            })
            .count();
        assert_eq!(grid, 0, "y_axis.grid.display=false → 水平グリッド 0 本");
        // y 軸ラベル(text-anchor=End)は残る。
        let y_labels = scene
            .items
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    Prim::Text {
                        anchor: Anchor::End,
                        ..
                    }
                )
            })
            .count();
        assert!(y_labels > 0, "grid を消しても y 目盛りラベルは残る");
    }

    #[test]
    fn x_border_display_false_drops_bottom_baseline() {
        let mut spec = make_scatter_spec(&[(0.0, 0.0), (10.0, 20.0)]);
        spec.x_axis.border.display = false;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let layout = compute_scatter_layout(&spec, &m);
        let ink = spec.theme.text_color;
        // ベースラインの識別: y=plot_bottom の水平線 かつ ink 色 かつ x2==plot_right。
        // 一番下の水平グリッド線も y=plot_bottom だが色は grid_color。
        let baseline = scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { y1, y2, x1, x2, stroke, .. }
                        if (y1 - y2).abs() < 0.01
                            && (*y1 - layout.plot_bottom).abs() < 0.01
                            && (*x1 - layout.plot_left).abs() < 0.01
                            && (*x2 - layout.plot_right).abs() < 0.01
                            && stroke.r == ink.r && stroke.g == ink.g && stroke.b == ink.b
                )
            })
            .count();
        assert_eq!(
            baseline, 0,
            "x_axis.border.display=false → 下側ベースライン無し"
        );
    }

    #[test]
    fn y_border_display_false_drops_left_baseline() {
        let mut spec = make_scatter_spec(&[(0.0, 0.0), (10.0, 20.0)]);
        spec.y_axis.border.display = false;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let layout = compute_scatter_layout(&spec, &m);
        let ink = spec.theme.text_color;
        // 左辺ベースライン: x1==x2==plot_left, y=plot_top..plot_bottom, ink 色。
        let baseline = scene
            .items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, stroke, .. }
                        if (x1 - x2).abs() < 0.01
                            && (*x1 - layout.plot_left).abs() < 0.01
                            && (*y1 - layout.plot_top).abs() < 0.01
                            && (*y2 - layout.plot_bottom).abs() < 0.01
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
    fn y_axis_title_renders_rotated() {
        let mut spec = make_scatter_spec(&[(0.0, 0.0), (10.0, 20.0)]);
        spec.y_axis.title = Some(AxisTitle {
            text: "測定値".into(),
            color: Some(Color {
                r: 128,
                g: 0,
                b: 128,
                a: 1.0,
            }),
            font_size: Some(18.0),
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rotated = scene.items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, rotate_deg: Some(deg), size, fill, .. }
                    if content == "測定値"
                        && (deg.abs() - 90.0).abs() < 0.1
                        && (size - 18.0).abs() < 1e-9
                        && fill.r == 128 && fill.b == 128
            )
        });
        assert!(rotated, "Y 軸タイトルは -90deg で描画される");
    }

    #[test]
    fn x_axis_title_renders_horizontal() {
        let mut spec = make_scatter_spec(&[(0.0, 0.0), (10.0, 20.0)]);
        spec.x_axis.title = Some(AxisTitle {
            text: "時刻".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::End,
            ..Default::default()
        });
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let layout = compute_scatter_layout(&spec, &m);
        let has_x = scene.items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, rotate_deg: None, x, .. }
                    if content == "時刻" && (x - layout.plot_right).abs() < 0.1
            )
        });
        assert!(
            has_x,
            "X 軸タイトル: align=End → x=plot_right(水平テキスト)"
        );
    }
}
