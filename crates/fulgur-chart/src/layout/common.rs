//! bar/line が共有するプロット領域・軸・グリッド・凡例の構築。

use crate::ir::{
    AxisSpec, AxisTitle, AxisTitleAlign, ChartKind, ChartSpec, Color, DatasetPointStyle,
    LegendAlign, LegendOptions, LegendPointStyle, LegendPos, RadialAxis, ScaleKind, SizeMode,
    TickAlign, TickCrossAlign, XPositions,
};
use crate::num::fmt_num;
use crate::scale::{LinearScale, NiceTicks, ValueScale};
use crate::scene::{Anchor, Prim, StyledText};
use crate::temporal::{TemporalScale, TemporalTick, temporal_ticks, temporal_ticks_with_options};
use crate::text::TextMeasurer;

const MAX_TEMPORAL_TIMESTAMP_MILLIS: f64 = 8.64e15;

/// 動径軸 (`options.scales.r`) のドメイン `[lo, hi]` を解決する。radar / polarArea 共通。
///
/// 意味論は chart.js の `LinearScaleBase.handleTickRangeOptions` に合わせている。要点は
/// **調整はすべて「自動計算側」にのみ作用し、`min` / `max` で明示された hard bound は
/// 決して動かさない** こと (chart.js の `setMin` / `setMax` が `minDefined` /
/// `maxDefined` のとき no-op になるのと同じ)。
///
/// - `min` / `max`: hard bound。指定された側はそのまま使う。
/// - `suggestedMin` / `suggestedMax`: 自動側を広げる方向にのみ効く。
/// - `beginAtZero`: 自動側の端を 0 へ寄せる。下端だけでなく **上端にも** 効くので、
///   全データが負でもドメインは 0 を含む (chart.js は min/max が同符号のとき
///   反対側を 0 に寄せる)。
/// - 縮退 (`hi <= lo`) / 非有限: やはり自動側を開いて解消する。
///
/// `data_min` / `data_max` は呼び出し側が全 finite 値から求めた実データ範囲。
/// データが無い場合は `INFINITY` / `NEG_INFINITY` を渡してよい。
pub(crate) fn resolve_radial_domain(ra: &RadialAxis, data_min: f64, data_max: f64) -> (f64, f64) {
    let lo_is_hard = ra.min.is_some();
    let hi_is_hard = ra.max.is_some();
    // 有限データが無い場合 (dataset が空など) は、片側だけの `suggested*` を
    // 暫定レンジとして使う。0 で埋めてしまうと `suggestedMin: 100` のような
    // 「0 の反対側にある片側指定」が expand-only 判定で捨てられ、100 付近ではなく
    // 0 付近のドメインになってしまう。
    let mut lo = ra.min.unwrap_or(if data_min.is_finite() {
        data_min
    } else {
        ra.suggested_min.or(ra.suggested_max).unwrap_or(0.0)
    });
    let mut hi = ra.max.unwrap_or(if data_max.is_finite() {
        data_max
    } else {
        ra.suggested_max
            .or(ra.suggested_min)
            .unwrap_or(f64::NEG_INFINITY)
    });

    if !lo_is_hard {
        if let Some(s) = ra.suggested_min
            && s < lo
        {
            lo = s;
        }
        if ra.begin_at_zero {
            lo = lo.min(0.0);
        }
    }
    if !hi_is_hard {
        if let Some(s) = ra.suggested_max
            && s > hi
        {
            hi = s;
        }
        if ra.begin_at_zero {
            hi = hi.max(0.0);
        }
    }

    if !hi.is_finite() || hi <= lo {
        // hard bound と自動側が逆転している場合、まず自動側を hard 側へ寄せる。
        // chart.js も `getMinMax` で自動側を hard bound へ引き上げてから
        // `handleTickRangeOptions` で 5% 広げる、という順序になっている。
        //
        // 先に寄せておかないと、既に無効になった自動側の値を base にしてしまい、
        // 5% 広げてもまだ hard bound の反対側に留まる。例えば `min: 100` (hard) で
        // データ最大が 50 のとき base=50 → 52.5 となり、最終救済で 1ULP 幅の
        // ドメインになってしまう (本来は [100, 105])。
        if lo_is_hard && !hi_is_hard && (!hi.is_finite() || hi < lo) {
            hi = lo;
        }
        if hi_is_hard && !lo_is_hard && (!lo.is_finite() || lo > hi) {
            lo = hi;
        }

        // chart.js は `min === max` のとき `offset = max == 0 ? 1 : |max * 0.05|` だけ
        // 開く。ここでも同じ比率を使い、定数データが radius 0 に潰れて不可視になるのを防ぐ。
        let base = if hi.is_finite() { hi } else { lo };
        let base = if base.is_finite() { base } else { 0.0 };
        let offset = if base == 0.0 {
            1.0
        } else {
            (base * 0.05).abs()
        };
        if !hi_is_hard {
            // f64::MAX 近傍では `base + offset` がオーバーフローする。上へ広げられない
            // ので base に留め、下側を広げて幅を作る (下の分岐が担当する)。
            let up = base + offset;
            hi = if up.is_finite() { up } else { base };
        }
        // 下端を下げるのは自動側のときだけ。`beginAtZero` が 0 起点を要求している間は
        // 下げないが、上端が hard で固定されている場合、あるいは上へ広げられずまだ
        // 幅が無い場合は、下げる以外に開く余地が無い。
        if !lo_is_hard && (!ra.begin_at_zero || hi_is_hard || hi <= lo) {
            let down = base - offset;
            if down.is_finite() {
                lo = down;
            }
        }
        // 両側 hard で `min > max` のように矛盾している場合は動かせる自動側が無い。
        // 描画が壊れないよう、決定的に hard な `min` を優先して上端を開く。
        //
        // `lo + 1.0` は絶対値が大きいと丸めで lo に戻ってしまう (f64::MAX 近傍の ulp は
        // 1 よりはるかに大きい)。ulp 相当の相対量で確実に differ させ、それも
        // オーバーフローする場合は下端を下げる。
        // (この時点で lo / hi は共に有限: base と offset が有限で、
        //  非有限になる代入は上でガードしてある)
        if hi <= lo {
            let step = lo.abs().max(1.0) * f64::EPSILON * 4.0;
            let up = lo + step;
            if up.is_finite() && up > lo {
                hi = up;
            } else {
                let down = hi - hi.abs().max(1.0) * f64::EPSILON * 4.0;
                if down.is_finite() && down < hi {
                    lo = down;
                }
            }
        }
    }

    (lo, hi)
}

pub const OUTER_PAD: f64 = 8.0;

/// The view of a map. It has no axes.
pub(crate) fn map_viewport(spec: &ChartSpec) -> crate::scene::ClipRect {
    let title_band = if spec.title.is_some() {
        TITLE_BAND
    } else {
        0.0
    };
    crate::scene::ClipRect {
        x: OUTER_PAD,
        y: OUTER_PAD + title_band,
        w: (spec.width - 2.0 * OUTER_PAD).max(0.0),
        h: (spec.height - 2.0 * OUTER_PAD - title_band).max(0.0),
    }
}

/// Whether `spec` came from the Chart.js front end (only it sets the tick label layout).
pub(crate) fn is_chartjs(spec: &ChartSpec) -> bool {
    spec.x_axis.ticks.label_layout.is_some() || spec.y_axis.ticks.label_layout.is_some()
}

/// The canvas 2D default `miterLimit`, which Chart.js never changes.
pub(crate) const CHARTJS_MITER_LIMIT: f64 = 10.0;

/// The SVG default `stroke-miterlimit`, which every other front end keeps.
pub(crate) const SVG_MITER_LIMIT: f64 = 4.0;

/// The miter limit of every stroke of `spec`: Chart.js draws on a canvas, whose miter
/// joins only fall back to bevels past a ratio of 10; the other front ends keep the SVG 4.
pub(crate) fn stroke_miter_limit(spec: &ChartSpec) -> f64 {
    if is_chartjs(spec) {
        CHARTJS_MITER_LIMIT
    } else {
        SVG_MITER_LIMIT
    }
}

/// The margin kept between the canvas edges and the chart. Chart.js lays its boxes out
/// from the canvas edges (`layout.padding` defaults to 0); the other front ends keep
/// [`OUTER_PAD`].
pub(crate) fn outer_pad(spec: &ChartSpec) -> f64 {
    if is_chartjs(spec) { 0.0 } else { OUTER_PAD }
}
pub const TITLE_FONT: f64 = 16.0;
pub const LABEL_FONT: f64 = 12.0;
pub const TITLE_BAND: f64 = 28.0;
pub const LEGEND_BAND: f64 = 26.0;
/// 縦置き凡例(Left/Right)の 1 行の高さ(px)。
pub const LEGEND_ROW_H: f64 = 18.0;
pub const X_LABEL_BAND: f64 = 22.0;
/// X 軸タイトル帯の高さ(px)。ラベル帯の下側にさらに確保し、`plot_bottom` を上へ押し上げる。
pub const AXIS_TITLE_BAND: f64 = 20.0;

/// Height reserved below the x labels for the x-axis title: [`AXIS_TITLE_BAND`], grown
/// so a larger title font (drawn with its baseline `0.9 * font` below the label band)
/// keeps its descenders inside the canvas. `0.0` without a title.
/// A Chart.js title takes its line height and padding (`getTitleHeight`).
pub(crate) fn x_axis_title_band(spec: &ChartSpec) -> f64 {
    spec.x_axis.title.as_ref().map_or(0.0, |title| {
        if let Some(metrics) = title.chartjs {
            return metrics.band();
        }
        let font = axis_title_font(spec, title);
        AXIS_TITLE_BAND.max(font * 1.2 + 4.0)
    })
}

/// Font size of an axis title: its own size, else the chart font for a Chart.js title and
/// 1.1 em of it for a Vega-Lite one.
pub(crate) fn axis_title_font(spec: &ChartSpec, title: &AxisTitle) -> f64 {
    title.font_size.unwrap_or(if title.chartjs.is_some() {
        spec.theme.font_size
    } else {
        spec.theme.font_size * 1.1
    })
}

/// Width a rotated (vertical axis) title takes beside the axis labels: the Chart.js title
/// box, or the font size and a 6px gap.
pub(crate) fn y_axis_title_band(spec: &ChartSpec, title: &AxisTitle) -> f64 {
    match title.chartjs {
        Some(metrics) => metrics.band(),
        None => axis_title_font(spec, title) + 6.0,
    }
}

/// Distance from the outer edge of a vertical axis to its rotated title's anchor line.
/// Chart.js centres the title line `padding.top` inside the edge (`drawTitle`); otherwise
/// the baseline sits half the font in.
pub(crate) fn y_axis_title_offset(spec: &ChartSpec, title: &AxisTitle) -> f64 {
    match title.chartjs {
        Some(metrics) => metrics.padding_top + metrics.line_height / 2.0,
        None => axis_title_font(spec, title) / 2.0,
    }
}

/// Anchor y of the x-axis title below an x label band of `label_band`. Chart.js centres
/// the title line `padding.top` below the labels (`padding.bottom` above the scale's bottom
/// edge); otherwise see [`x_axis_title_baseline`]. When the title band had to shrink to keep
/// the plot, the Chart.js title is pulled up so its line ends `padding.bottom` above the
/// bottom of the axis box, where Chart.js puts it (`drawTitle` measures from the scale's
/// bottom): the canvas bottom, or the top of a bottom legend band `legend_bottom` tall.
pub(crate) fn x_axis_title_y(
    spec: &ChartSpec,
    title: &AxisTitle,
    plot_bottom: f64,
    label_band: f64,
    scene_height: f64,
    legend_bottom: f64,
) -> f64 {
    match title.chartjs {
        Some(metrics) => {
            let axis_bottom = if legend_bottom > 0.0 {
                scene_height - outer_pad(spec) - legend_bottom
            } else {
                scene_height
            };
            // The first line's centre: a bottom title's later lines go below it.
            (plot_bottom + label_band + metrics.padding_top + metrics.line_height / 2.0).min(
                axis_bottom
                    - metrics.padding_bottom
                    - metrics.line_height / 2.0
                    - metrics.extra_lines(),
            )
        }
        None => x_axis_title_baseline(
            plot_bottom,
            label_band,
            axis_title_font(spec, title),
            scene_height,
        ),
    }
}

/// An axis title's text at (`x`, `y`). A Chart.js title is centred on `y` (`textBaseline:
/// 'middle'`) and carries its font family, weight and style; other titles sit on the
/// alphabetic baseline.
pub(crate) fn axis_title_prim(
    spec: &ChartSpec,
    title: &AxisTitle,
    x: f64,
    y: f64,
    anchor: Anchor,
    rotate_deg: Option<f64>,
    ink: Color,
) -> Prim {
    let size = axis_title_font(spec, title);
    let fill = title.color.unwrap_or(ink);
    if title.chartjs.is_none()
        && title.font_family.is_none()
        && title.font_weight.is_none()
        && title.font_style.is_none()
    {
        return Prim::Text {
            x,
            y,
            size,
            anchor,
            fill,
            content: title.text.clone(),
            rotate_deg,
        };
    }
    let line = |content: &str, x: f64, y: f64| {
        Prim::StyledText(Box::new(StyledText {
            x,
            y,
            size,
            anchor,
            fill,
            content: content.to_string(),
            rotate_deg,
            baseline: if title.chartjs.is_some() {
                crate::ir::TextBaseline::Middle
            } else {
                crate::ir::TextBaseline::Alphabetic
            },
            font_family: title.font_family.clone(),
            font_weight: title.font_weight.clone(),
            font_style: title.font_style.clone(),
            stroke: None,
            shadow: None,
        }))
    };
    match title.chartjs.filter(|metrics| metrics.lines > 1) {
        // Chart.js `renderText`: each line one line height further down the text's own
        // (turned) y axis, which on a turned title runs towards the plot.
        Some(metrics) => {
            let (sin, cos) = rotate_deg.unwrap_or(0.0).to_radians().sin_cos();
            Prim::Group {
                translate_x: 0.0,
                translate_y: 0.0,
                clip: None,
                children: title
                    .text
                    .split('\n')
                    .enumerate()
                    .map(|(index, content)| {
                        let down = metrics.line_height * index as f64;
                        line(content, x - sin * down, y + cos * down)
                    })
                    .collect(),
            }
        }
        None => line(&title.text, x, y),
    }
}

/// Width of an axis title's widest line in `font`.
pub(crate) fn axis_title_width(m: &TextMeasurer, title: &AxisTitle, font: f64) -> f64 {
    let lines = title.chartjs.map_or(1, |metrics| metrics.lines);
    if lines > 1 {
        title
            .text
            .split('\n')
            .map(|line| m.width(line, font as f32) as f64)
            .fold(0.0, f64::max)
    } else {
        m.width(&title.text, font as f32) as f64
    }
}

/// Baseline of the x-axis title: below the x label band, but pulled up when the title
/// band had to shrink so the title (descenders included) stays inside the scene.
pub(crate) fn x_axis_title_baseline(
    plot_bottom: f64,
    label_band: f64,
    font: f64,
    scene_height: f64,
) -> f64 {
    (plot_bottom + label_band + font * 0.9).min(scene_height - font * 0.3)
}

pub(crate) const MAX_LABEL_FONT_SIZE: f64 = 512.0;

/// Font size of an axis's tick labels (Chart.js `ticks.font.size`).
pub(crate) fn tick_label_font(spec: &ChartSpec, axis: &AxisSpec) -> f64 {
    axis.ticks
        .label_font_size
        .filter(|size| size.is_finite() && *size > 0.0)
        .map_or(spec.theme.font_size, |size| size.min(MAX_LABEL_FONT_SIZE))
}

/// Color of an axis's tick labels (Chart.js `ticks.color`).
pub(crate) fn tick_label_ink(spec: &ChartSpec, axis: &AxisSpec) -> Color {
    axis.ticks.label_color.unwrap_or(spec.theme.text_color)
}

/// An axis's tick label with its font family, weight and style (Chart.js
/// `ticks.font.family`, `weight`, `style`). A label with none of them stays plain text.
pub(crate) fn tick_label_text(axis: &AxisSpec, label: Prim) -> Prim {
    let ticks = &axis.ticks;
    let family = ticks.label_font_family.as_ref();
    let weight = ticks.label_font_weight.as_ref();
    styled_text(label, family, weight, ticks.label_font_style.as_ref())
}

pub(crate) fn styled_text(
    label: Prim,
    family: Option<&String>,
    weight: Option<&String>,
    style: Option<&String>,
) -> Prim {
    if family.is_none() && weight.is_none() && style.is_none() {
        return label;
    }
    match label {
        Prim::Text {
            x,
            y,
            size,
            anchor,
            fill,
            content,
            rotate_deg,
        } => Prim::StyledText(Box::new(StyledText {
            x,
            y,
            size,
            anchor,
            fill,
            content,
            rotate_deg,
            baseline: crate::ir::TextBaseline::Alphabetic,
            font_family: family.cloned(),
            font_weight: weight.cloned(),
            font_style: style.cloned(),
            stroke: None,
            shadow: None,
        })),
        other => other,
    }
}

/// Room the vertical axes' end tick labels need above and below the plot. A label is
/// centred on its tick: its glyphs reach about 0.4 em above the tick and 0.6 em below it.
/// A label hanging below its tick (`ticks.align: start`) reaches about 1.1 em below it
/// and one standing on it (`end`) about 0.9 em above.
fn vertical_tick_label_overhang(spec: &ChartSpec) -> (f64, f64) {
    std::iter::once(&spec.y_axis)
        .chain(
            spec.value_axes
                .iter()
                .flat_map(|axes| axes.extra.iter().map(|extra| &extra.axis)),
        )
        .filter(|axis| !axis.ticks.hide_labels)
        .map(|axis| {
            let font = tick_label_font(spec, axis);
            match axis.ticks.align {
                TickAlign::Start => (0.0, font * 1.1),
                TickAlign::End => (font * 0.9, 0.0),
                TickAlign::Center | TickAlign::Inner => (font * 0.4, font * 0.6),
            }
        })
        .fold((0.0, 0.0), |(top, bottom), (t, b)| {
            (top.max(t), bottom.max(b))
        })
}

/// Room a Chart.js title or `layout.padding` already keeps between this chart and the
/// canvas edges (zero for other charts). The edge tick labels may reach into it.
pub(crate) fn chartjs_outside(spec: &ChartSpec) -> crate::ir::LayoutPadding {
    spec.chartjs_auto_padding
        .map(|auto| auto.outside)
        .unwrap_or_default()
}

/// Chart.js `_calculatePadding` of the vertical axes: how far their end tick labels reach
/// above and below the plot (half a line each, or a whole line on one side under
/// `ticks.align`), plus the tick padding.
fn chartjs_vertical_label_padding(spec: &ChartSpec) -> (f64, f64) {
    std::iter::once(&spec.y_axis)
        .chain(
            spec.value_axes
                .iter()
                .flat_map(|axes| axes.extra.iter().map(|extra| &extra.axis)),
        )
        .filter(|axis| !axis.ticks.hide_labels)
        .filter_map(|axis| {
            let padding = axis.ticks.label_padding?;
            let line = tick_label_font(spec, axis) * CHARTJS_LINE_HEIGHT;
            Some(match axis.ticks.align {
                TickAlign::Start => (padding, line + padding),
                TickAlign::End => (line + padding, padding),
                TickAlign::Center | TickAlign::Inner => {
                    (line / 2.0 + padding, line / 2.0 + padding)
                }
            })
        })
        .fold((0.0, 0.0), |(top, bottom), (t, b)| {
            (top.max(t), bottom.max(b))
        })
}

/// How far the end tick labels of Chart.js value axes reach past the plot: half a label
/// line and the tick padding (Chart.js `_calculatePadding` of a vertical scale). Zero for
/// other axes.
fn chartjs_value_label_overhang(spec: &ChartSpec) -> f64 {
    std::iter::once(&spec.y_axis)
        .chain(
            spec.value_axes
                .iter()
                .flat_map(|axes| axes.extra.iter().map(|extra| &extra.axis)),
        )
        .filter(|axis| !axis.ticks.hide_labels)
        .filter_map(|axis| {
            let padding = axis.ticks.label_padding?;
            let half = tick_label_font(spec, axis) * CHARTJS_LINE_HEIGHT / 2.0;
            Some(match axis.ticks.align {
                TickAlign::Start => 2.0 * half + padding,
                TickAlign::End => padding,
                TickAlign::Center | TickAlign::Inner => half + padding,
            })
        })
        .fold(0.0, f64::max)
}

/// The plot's top and bottom edges on a canvas. `plot_top` is the top below the title
/// and legend bands; `below_plot` is the room under the plot for the x labels, tick marks,
/// bottom legend and outer padding (not the x title).
///
/// The vertical axes' end tick labels must stay clear of the canvas edges and of the
/// title and legend bands. Next to a canvas edge a label may use the outer padding; next
/// to a title or legend band it may use as much room as a label in the theme font does.
/// Only the part beyond that pushes the plot inwards, so labels in the theme font move
/// nothing. The x title band then comes out of the room that is left.
pub(crate) fn plot_vertical_edges(
    spec: &ChartSpec,
    plot_top: f64,
    below_plot: f64,
    legend_bottom: f64,
    x_title_h: f64,
) -> (f64, f64) {
    if is_chartjs(spec) {
        // Chart.js `layouts.update`: the chart area keeps clear of the boxes around it and
        // of the vertical axes' end labels (`maxPadding`), whichever reaches further.
        // Room a title or `layout.padding` already keeps outside this chart counts too.
        let outside = chartjs_outside(spec);
        let (label_top, label_bottom) = chartjs_vertical_label_padding(spec);
        let top = plot_top.max(label_top - outside.top);
        // The x title belongs to the bottom axis box, which the label room compares with
        // as a whole: the plot ends above the box or above the label room, whichever
        // reaches higher.
        let bottom = plot_bottom_above_x_title(top, spec.height - below_plot - top, x_title_h)
            .min(spec.height - (label_bottom - outside.bottom))
            .max(top);
        return (top, bottom);
    }
    let (label_top, label_bottom) = vertical_tick_label_overhang(spec);
    let theme_font = spec.theme.font_size;
    let top_allowance = if plot_top > outer_pad(spec) {
        (theme_font * 0.4).min(outer_pad(spec))
    } else {
        outer_pad(spec)
    };
    let bottom_allowance = if legend_bottom > 0.0 {
        (theme_font * 0.6).min(outer_pad(spec))
    } else {
        outer_pad(spec)
    };
    let top = plot_top + (label_top - top_allowance).max(0.0);
    let lowest_bottom = (spec.height - below_plot).min(
        spec.height - outer_pad(spec) - legend_bottom - (label_bottom - bottom_allowance).max(0.0),
    );
    // A large x title must not squeeze the plot area away.
    let bottom = plot_bottom_above_x_title(top, lowest_bottom - top, x_title_h);
    (top, bottom)
}

/// Height of the bottom axis's tick label band. It grows and shrinks with the tick
/// font, and is empty when the labels are hidden (Chart.js `ticks.display: false`).
pub(crate) fn x_label_band(spec: &ChartSpec) -> f64 {
    if let Some(gap) = chartjs_tick_gap(&spec.x_axis) {
        // Chart.js: tick marks, padding, the label line and padding again.
        return if spec.x_axis.ticks.hide_labels {
            drawn_tick_length(&spec.x_axis)
        } else {
            // Mirrored labels sit inside the plot.
            gap + spec.x_axis.ticks.label_padding.unwrap_or(0.0)
                + if spec.x_axis.ticks.mirror {
                    0.0
                } else {
                    tick_label_font(spec, &spec.x_axis) * CHARTJS_LINE_HEIGHT
                }
        };
    }
    if spec.x_axis.ticks.hide_labels {
        0.0
    } else if spec.x_axis.ticks.label_font_size.is_some() {
        // The default band holds a 12px label and 10px of padding.
        tick_label_font(spec, &spec.x_axis) + X_LABEL_BAND - 12.0
    } else {
        X_LABEL_BAND
    }
}

/// The label of an x tick at `x`, below the axis.
pub(crate) fn x_tick_label(
    spec: &ChartSpec,
    plot_bottom: f64,
    x: f64,
    anchor: Anchor,
    label: &str,
) -> Prim {
    let font = tick_label_font(spec, &spec.x_axis);
    let fill = tick_label_ink(spec, &spec.x_axis);
    tick_label_text(
        &spec.x_axis,
        Prim::Text {
            x,
            y: x_tick_label_baseline(spec, plot_bottom),
            size: font,
            anchor,
            fill,
            content: label.to_owned(),
            rotate_deg: None,
        },
    )
}

/// Chart.js default line height (`font.lineHeight`) as a multiple of the font size.
pub(crate) const CHARTJS_LINE_HEIGHT: f64 = 1.2;

/// Length of the tick marks an axis draws outside the plot (0 when it draws none).
pub(crate) fn drawn_tick_length(axis: &AxisSpec) -> f64 {
    if axis.grid.draw_ticks {
        axis.grid.tick_length.max(0.0)
    } else {
        0.0
    }
}

/// Chart.js distance from the plot edge to an axis's tick labels: the tick marks plus
/// `ticks.padding`. `None` on axes of the other front ends, which keep their own spacing.
pub(crate) fn chartjs_tick_gap(axis: &AxisSpec) -> Option<f64> {
    axis.ticks
        .label_padding
        .map(|padding| drawn_tick_length(axis) + padding)
}

/// Tick-mark room an axis band adds outside its labels. Chart.js gaps already hold it.
pub(crate) fn outside_tick_margin(axis: &AxisSpec) -> f64 {
    if axis.ticks.label_padding.is_some() {
        0.0
    } else {
        drawn_tick_length(axis)
    }
}

/// Horizontal distance from a vertical axis line to the edge of its tick labels.
pub(crate) fn y_tick_label_offset(axis: &AxisSpec) -> f64 {
    chartjs_tick_gap(axis).unwrap_or(6.0)
}

/// Room a vertical axis's tick labels take in its band, given the widest label. Chart.js
/// (`fit`) keeps the tick marks, padding on both sides of the label and the label itself;
/// mirrored labels (`ticks.mirror`) sit inside the plot and leave only the marks and the
/// padding. Hidden labels leave the tick marks.
pub(crate) fn y_label_room(axis: &AxisSpec, widest: f64) -> f64 {
    match (axis.ticks.hide_labels, chartjs_tick_gap(axis)) {
        (true, Some(_)) => drawn_tick_length(axis),
        (true, None) => 0.0,
        (false, Some(gap)) => {
            let padding = axis.ticks.label_padding.unwrap_or(0.0);
            if axis.ticks.mirror {
                gap + padding
            } else {
                widest + gap + padding
            }
        }
        (false, None) => widest + 10.0,
    }
}

/// Where a vertical axis draws its tick labels: the x and text anchor (Chart.js
/// `_getYAxisLabelAlignment`). `axis_x` is the axis line, `right` whether the axis sits
/// right of the plot, `widest` the widest label and `band` the width of the axis band
/// (its far edge is where `crossAlign: far` puts the labels).
pub(crate) fn y_tick_label_anchor(
    axis: &AxisSpec,
    axis_x: f64,
    right: bool,
    widest: f64,
    band: f64,
) -> (f64, Anchor) {
    let out = if right { 1.0 } else { -1.0 };
    let (near, far) = if right {
        (Anchor::Start, Anchor::End)
    } else {
        (Anchor::End, Anchor::Start)
    };
    let Some(gap) = chartjs_tick_gap(axis) else {
        return (axis_x + out * y_tick_label_offset(axis), near);
    };
    if axis.ticks.mirror {
        // Inside the plot: `near` hugs the axis line, the others line up on the room of
        // the widest label. Chart.js adds the padding rightwards on both sides, so a right
        // axis's labels end `padding` past its line.
        let x = axis_x + axis.ticks.label_padding.unwrap_or(0.0);
        match axis.ticks.cross_align {
            TickCrossAlign::Near => (x, far),
            TickCrossAlign::Center => (x - out * widest / 2.0, Anchor::Middle),
            TickCrossAlign::Far => (x - out * widest, near),
        }
    } else {
        match axis.ticks.cross_align {
            TickCrossAlign::Near => (axis_x + out * gap, near),
            TickCrossAlign::Center => (axis_x + out * (gap + widest / 2.0), Anchor::Middle),
            TickCrossAlign::Far => (axis_x + out * band, far),
        }
    }
}

/// Text anchor of the `index`-th of `count` labels shown on a horizontal axis (Chart.js
/// `ticks.align`, `_getXAxisLabelAlignment`). `inner` keeps the first label right of its
/// tick and the last one left of it.
pub(crate) fn x_tick_label_anchor(axis: &AxisSpec, index: usize, count: usize) -> Anchor {
    match axis.ticks.align {
        TickAlign::Center => Anchor::Middle,
        TickAlign::Start => Anchor::Start,
        TickAlign::End => Anchor::End,
        TickAlign::Inner if count > 0 && index + 1 == count => Anchor::End,
        TickAlign::Inner if index == 0 => Anchor::Start,
        TickAlign::Inner => Anchor::Middle,
    }
}

/// The left-to-right position of the `index`-th of `count` ticks of a category index
/// scale: Chart.js `_computeLabelItems` aligns a reversed scale's first tick, which sits on
/// the right, as the rightmost (`firstTickOnRight`).
pub(crate) fn visual_tick_index(axis: &AxisSpec, index: usize, count: usize) -> usize {
    if axis.band_padding.reverse {
        count.saturating_sub(1).saturating_sub(index)
    } else {
        index
    }
}

/// Share of a label's width that lies left of its anchor point.
pub(crate) fn anchor_left_share(anchor: Anchor) -> f64 {
    match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => 0.5,
        Anchor::End => 1.0,
    }
}

/// Baseline of a vertical axis's tick label whose tick sits at `y` (Chart.js
/// `ticks.align`): centred on the tick by default, hanging below it for `start` (canvas
/// `textBaseline: 'top'`) and standing on it for `end` (`'bottom'`).
pub(crate) fn y_tick_label_baseline(axis: &AxisSpec, y: f64, font: f64) -> f64 {
    let middle = y + font * TEXT_BASELINE_RATIO;
    match axis.ticks.align {
        TickAlign::Start => middle + font / 2.0,
        TickAlign::End => middle - font / 2.0,
        TickAlign::Center | TickAlign::Inner => middle,
    }
}

/// Baseline of the x tick labels below `plot_bottom`, or above the axis line at
/// `plot_bottom` when the axis sits on top ([`AxisSpec::top`]).
pub(crate) fn x_tick_label_baseline(spec: &ChartSpec, plot_bottom: f64) -> f64 {
    match chartjs_tick_gap(&spec.x_axis) {
        // Chart.js centres the label line `gap + lineHeight / 2` below the axis (above it
        // on top).
        Some(_) => {
            let font = tick_label_font(spec, &spec.x_axis);
            let (anchor_y, offset) = chartjs_x_label_line(spec, plot_bottom, false);
            anchor_y + offset + font * TEXT_BASELINE_RATIO
        }
        None => plot_bottom + x_label_band(spec) * X_LABEL_CENTER_RATIO,
    }
}

/// Where Chart.js `_computeLabelItems` puts the x tick labels of the axis line at
/// `axis_y`: the anchor's y and the label line's middle relative to it (`textOffset`) for
/// single-line labels. The anchor sits tick marks and padding past the line, or with
/// `ticks.mirror` the padding inside the plot, the label then hanging back over the line.
/// `ticks.crossAlign` `center` / `far` lift flat labels below the axis by half a line
/// (`highest.height` equals one line); turned labels always align `near`.
pub(crate) fn chartjs_x_label_line(spec: &ChartSpec, axis_y: f64, turned: bool) -> (f64, f64) {
    let axis = &spec.x_axis;
    let padding = axis.ticks.label_padding.unwrap_or(0.0);
    let line_height = tick_label_font(spec, axis) * CHARTJS_LINE_HEIGHT;
    let reach = if axis.ticks.mirror {
        -padding
    } else {
        drawn_tick_length(axis) + padding
    };
    let cross = if turned {
        TickCrossAlign::Near
    } else {
        axis.ticks.cross_align
    };
    let (anchor_y, offset) = if axis.top {
        let offset = match cross {
            TickCrossAlign::Near | TickCrossAlign::Far => -line_height / 2.0,
            TickCrossAlign::Center => 0.0,
        };
        (axis_y - reach, offset)
    } else {
        let offset = match cross {
            TickCrossAlign::Near => line_height / 2.0,
            TickCrossAlign::Center | TickCrossAlign::Far => 0.0,
        };
        (axis_y + reach, offset)
    };
    (anchor_y, if axis.ticks.mirror { -offset } else { offset })
}

/// Chart.js layout of the category x-axis tick labels: their rotation, the auto-skip
/// step, the label band height and the room the edge labels need beside the plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartjsXLabels {
    /// Rotation in degrees (Chart.js `labelRotation`); the labels turn counter-clockwise.
    pub rotation: f64,
    /// Every `step`-th category keeps its label, tick and grid line (Chart.js `autoSkip`).
    pub step: usize,
    /// Height of the label band below the plot: tick marks, padding, labels, padding.
    pub band: f64,
    /// Room the first and last labels need left and right of the plot
    /// (Chart.js `paddingLeft` / `paddingRight`).
    pub pad_left: f64,
    pub pad_right: f64,
    /// How far the first and last labels reach past a plot of exactly `max_width`
    /// (used when the plot width is fixed, as in `SizeMode::PlotArea`).
    pub overhang_left: f64,
    pub overhang_right: f64,
}

/// Whether the category x labels are laid out the Chart.js way.
fn uses_chartjs_x_labels(spec: &ChartSpec) -> bool {
    matches!(spec.x_positions, XPositions::Category)
        && spec.x_axis.ticks.label_layout.is_some()
        && spec.x_axis.ticks.label_padding.is_some()
        && !spec.categories.is_empty()
}

/// Whether category ticks sit at band centres (Chart.js scale `offset: true`).
fn x_category_offset(spec: &ChartSpec) -> bool {
    spec.x_axis.offset || !supports_x_category_offset(spec)
}

/// Chart.js `calculateLabelRotation`, `autoSkip` and `fit` / `_calculatePadding` for the
/// category x axis. `max_width` is the width the axis may take (Chart.js `maxWidth`: the
/// chart less the vertical axes and legends). `None` when the axis is not a Chart.js one.
pub(crate) fn chartjs_x_labels(
    spec: &ChartSpec,
    m: &TextMeasurer,
    max_width: f64,
) -> Option<ChartjsXLabels> {
    if !uses_chartjs_x_labels(spec) {
        return None;
    }
    let n = spec.categories.len();
    let offset = x_category_offset(spec);
    let reverse = spec.x_axis.band_padding.reverse;
    let fraction = |index: usize| {
        let fraction = if offset {
            (index as f64 + 0.5) / n as f64
        } else if n > 1 {
            index as f64 / (n - 1) as f64
        } else {
            // A lone category without offset sits at the start of the scale.
            0.0
        };
        // Chart.js `reverse` mirrors `getPixelForDecimal`: the first tick sits on the
        // right, so `_calculatePadding` measures it against the right edge.
        if reverse { 1.0 - fraction } else { fraction }
    };
    let input = XLabelTicks {
        labels: &spec.categories,
        majors: None,
        fraction: &fraction,
        offset,
        auto_skip: spec.x_axis.ticks.label_layout.unwrap_or_default().auto_skip,
    };
    Some(chartjs_x_label_layout(spec, m, max_width, &input).0)
}

/// A Chart.js time x axis: its ticks and projection, the label layout over its ticks
/// and the ticks auto-skip keeps.
pub(crate) struct ChartjsXTime {
    pub(crate) axis: super::chartjs_time::TimeAxis,
    pub(crate) labels: ChartjsXLabels,
    pub(crate) kept: Vec<usize>,
}

impl ChartjsXTime {
    /// The ticks left after auto-skip, as the frame draws them.
    pub(crate) fn kept_ticks(&self) -> Vec<TemporalTick> {
        self.kept
            .iter()
            .map(|&index| TemporalTick {
                unix_millis: self.axis.ticks[index].value,
                label: self.axis.ticks[index].label.clone(),
            })
            .collect()
    }
}

/// The ticks of an [`XPositions::Linear`] x axis over the values and the axis bounds.
fn linear_x_ticks(spec: &ChartSpec, values: &[f64]) -> NiceTicks {
    let (min, max) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), &value| {
            (min.min(value), max.max(value))
        });
    let (min, max) = resolve_axis_domain(&spec.x_axis, min, max);
    configured_axis_ticks(min, max, &spec.x_axis)
}

/// The value range a linear x axis maps onto the plot: the ticks' range, widened by half a
/// tick interval on each side under Chart.js `offset` (`LinearScaleBase.configure`, which
/// counts the ticks before auto-skip).
fn linear_x_mapped_domain(axis: &AxisSpec, ticks: &NiceTicks) -> (f64, f64) {
    let (min, max) = (ticks.min, ticks.max);
    if axis.offset && axis.ticks.vega.is_none() && !ticks.ticks.is_empty() {
        let half = (max - min) / (ticks.ticks.len().saturating_sub(1).max(1) as f64) / 2.0;
        (min - half, max + half)
    } else {
        (min, max)
    }
}

/// A Chart.js linear x axis of a line chart (object data on `type: 'linear'`): its ticks,
/// the label layout over them and the ticks auto-skip keeps.
pub(crate) struct ChartjsXLinear {
    pub(crate) ticks: NiceTicks,
    pub(crate) labels: ChartjsXLabels,
    pub(crate) kept: Vec<usize>,
}

impl ChartjsXLinear {
    /// The ticks left after auto-skip, as the frame draws them.
    pub(crate) fn kept_ticks(&self) -> NiceTicks {
        NiceTicks {
            ticks: self
                .kept
                .iter()
                .map(|&index| self.ticks.ticks[index])
                .collect(),
            ..self.ticks.clone()
        }
    }
}

/// Chart.js `calculateLabelRotation`, `autoSkip` and `_calculatePadding` over the ticks of
/// a linear x axis, as over a category axis' labels; `None` when the x axis is not a
/// Chart.js linear one.
pub(crate) fn chartjs_x_linear(
    spec: &ChartSpec,
    m: &TextMeasurer,
    max_width: f64,
) -> Option<ChartjsXLinear> {
    let XPositions::Linear { values } = &spec.x_positions else {
        return None;
    };
    let axis = &spec.x_axis;
    if axis.ticks.vega.is_some()
        || axis.ticks.label_layout.is_none()
        || axis.ticks.label_padding.is_none()
    {
        return None;
    }
    let ticks = linear_x_ticks(spec, values);
    let texts: Vec<String> = ticks
        .ticks
        .iter()
        .map(|&tick| format_axis_tick(axis, &ticks, tick))
        .collect();
    // Chart.js `buildTicks` reverses a reversed scale's ticks, so they always run left to
    // right: the layout sees them in that order.
    let count = texts.len();
    let reverse = axis.ticks.reverse;
    let tick_index = |visual: usize| if reverse { count - 1 - visual } else { visual };
    let visual_texts: Vec<String> = (0..count)
        .map(|visual| texts[tick_index(visual)].clone())
        .collect();
    let (start, end) = linear_x_mapped_domain(axis, &ticks);
    let span = end - start;
    let fraction = |visual: usize| {
        let fraction = if span > 0.0 {
            (ticks.ticks[tick_index(visual)] - start) / span
        } else {
            0.5
        };
        if reverse { 1.0 - fraction } else { fraction }
    };
    let input = XLabelTicks {
        labels: &visual_texts,
        majors: None,
        fraction: &fraction,
        offset: axis.offset,
        auto_skip: axis.ticks.label_layout.unwrap_or_default().auto_skip,
    };
    let (labels, kept) = chartjs_x_label_layout(spec, m, max_width, &input);
    let mut kept: Vec<usize> = kept.into_iter().map(tick_index).collect();
    kept.sort_unstable();
    Some(ChartjsXLinear {
        ticks,
        labels,
        kept,
    })
}

/// The Chart.js time x axis of a bar, line or mixed chart, laid out over `max_width`;
/// `None` when the x axis is not a Chart.js time axis.
pub(crate) fn chartjs_x_time(
    spec: &ChartSpec,
    m: &TextMeasurer,
    max_width: f64,
) -> Option<ChartjsXTime> {
    let XPositions::Temporal { unix_millis } = &spec.x_positions else {
        return None;
    };
    let data_count = data_timestamp_count(spec, unix_millis);
    chartjs_time_x_axis(spec, m, max_width, unix_millis, &unix_millis[..data_count])
}

/// The Chart.js time x axis of a chart whose x values are data, not labels (a scatter
/// chart), laid out over `max_width`; `None` when the x axis is not a Chart.js time axis.
pub(crate) fn chartjs_value_x_time(
    spec: &ChartSpec,
    m: &TextMeasurer,
    max_width: f64,
    data: &[i64],
) -> Option<ChartjsXTime> {
    chartjs_time_x_axis(spec, m, max_width, &spec.x_axis.ticks.time_labels, data)
}

/// [`chartjs_x_time`] over the label timestamps (`labels`) and the data timestamps.
fn chartjs_time_x_axis(
    spec: &ChartSpec,
    m: &TextMeasurer,
    max_width: f64,
    labels: &[i64],
    data: &[i64],
) -> Option<ChartjsXTime> {
    let axis = &spec.x_axis;
    if !is_temporal_scale(axis)
        || axis.ticks.vega.is_some()
        || axis.ticks.label_layout.is_none()
        || axis.ticks.label_padding.is_none()
    {
        return None;
    }
    let font = tick_label_font(spec, axis);
    let time_axis =
        super::chartjs_time::build(axis, labels, data, max_width.max(0.0), m, font as f32);
    // `TimeScale.buildTicks` reverses a reversed scale's ticks, so the label layout and
    // auto-skip run over them left to right.
    let count = time_axis.ticks.len();
    let reverse = axis.ticks.reverse;
    let tick_index = |visual: usize| if reverse { count - 1 - visual } else { visual };
    let labels: Vec<String> = (0..count)
        .map(|visual| time_axis.ticks[tick_index(visual)].label.clone())
        .collect();
    let majors: Vec<bool> = (0..count)
        .map(|visual| time_axis.ticks[tick_index(visual)].major)
        .collect();
    let fraction = |visual: usize| {
        let fraction = time_axis
            .map
            .fraction(time_axis.ticks[tick_index(visual)].value as f64);
        if reverse { 1.0 - fraction } else { fraction }
    };
    let layout = axis.ticks.label_layout.unwrap_or_default();
    let input = XLabelTicks {
        labels: &labels,
        majors: Some(&majors),
        fraction: &fraction,
        offset: axis.offset,
        // A time axis whose ticks come from the unit steps is always thinned out.
        auto_skip: layout.auto_skip || axis.ticks.time_source == crate::ir::TimeTickSource::Auto,
    };
    let (labels, kept) = chartjs_x_label_layout(spec, m, max_width, &input);
    let mut kept: Vec<usize> = kept.into_iter().map(tick_index).collect();
    kept.sort_unstable();
    Some(ChartjsXTime {
        axis: time_axis,
        labels,
        kept,
    })
}

/// Chart.js `getDataTimestamps`: a label past every dataset's data carries none, so only
/// the first this many labels count as data.
fn data_timestamp_count(spec: &ChartSpec, unix_millis: &[i64]) -> usize {
    spec.series
        .iter()
        // Series that keep their data elsewhere (violin samples) cover every label.
        .map(|series| {
            if series.values.is_empty() {
                unix_millis.len()
            } else {
                series.values.len()
            }
        })
        .max()
        .unwrap_or(0)
        .min(unix_millis.len())
}

/// The Chart.js time y (index) axis of a horizontal bar chart: its ticks and projection,
/// and the ticks auto-skip keeps.
pub(crate) struct ChartjsYTime {
    pub(crate) axis: super::chartjs_time::TimeAxis,
    pub(crate) kept: Vec<usize>,
    /// The widest label Chart.js `fit` measures: of the kept ticks, or a sample of them
    /// (`ticks.sampleSize`).
    pub(crate) label_width: f64,
}

impl ChartjsYTime {
    /// The ticks left after auto-skip, as the frame draws them.
    pub(crate) fn kept_ticks(&self) -> Vec<TemporalTick> {
        self.kept
            .iter()
            .map(|&index| TemporalTick {
                unix_millis: self.axis.ticks[index].value,
                label: self.axis.ticks[index].label.clone(),
            })
            .collect()
    }

    /// The axis' pixel projection over a scale from `plot_top` to `plot_bottom`: a
    /// vertical Chart.js scale runs up from the bottom (`_reversePixels`).
    pub(crate) fn scale(&self, kind: ScaleKind, plot_top: f64, plot_bottom: f64) -> TemporalScale {
        TemporalScale::chartjs(kind, self.axis.map.clone(), plot_bottom, plot_top)
    }
}

/// Chart.js `autoSkip` on the category index scale of a horizontal chart: the categories
/// whose label, tick and grid line are kept on a scale `height` tall, or `None` when every
/// one is kept. `determineMaxTicks` runs over `_tickSize`, which a vertical scale takes
/// from its label height (plus `autoSkipPadding`) at `minRotation`.
pub(crate) fn chartjs_y_category_kept(
    spec: &ChartSpec,
    m: &TextMeasurer,
    height: f64,
    offset: bool,
) -> Option<Vec<usize>> {
    let axis = &spec.y_axis;
    let layout = axis.ticks.label_layout?;
    let count = spec.categories.len();
    if !layout.auto_skip || axis.ticks.hide_labels || count == 0 || !is_chartjs(spec) {
        return None;
    }
    let font = tick_label_font(spec, axis);
    let every: Vec<usize> = (0..count).collect();
    let widest = chartjs_label_sizes(m, &spec.categories, &every, font, layout, axis).widest
        + layout.auto_skip_padding;
    let tall = font * CHARTJS_LINE_HEIGHT + layout.auto_skip_padding;
    let (sin, cos) = layout.min_rotation.to_radians().sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    let tick_size = if tall * sin < widest * cos {
        tall / cos
    } else {
        widest / sin
    };
    if !(tick_size > 0.0 && tick_size.is_finite()) {
        return None;
    }
    let by_scale = height.max(0.0) / tick_size + if offset { 0.0 } else { 1.0 };
    let max_ticks = by_scale.min(spec.height / tick_size).floor();
    let max_ticks = axis
        .ticks
        .auto_skip_limit
        .map_or(max_ticks, |limit| max_ticks.min(limit as f64));
    if count as f64 <= max_ticks {
        return None;
    }
    Some(chartjs_auto_skip(count, None, max_ticks))
}

/// The Chart.js time y axis of a horizontal bar chart laid out over `height`; `None`
/// when the y axis is not a Chart.js time axis.
pub(crate) fn chartjs_y_time(
    spec: &ChartSpec,
    m: &TextMeasurer,
    height: f64,
) -> Option<ChartjsYTime> {
    let XPositions::Temporal { unix_millis } = &spec.y_positions else {
        return None;
    };
    // A horizontal bar chart's index scale is offset whatever the IR's `offset` says.
    let offset_axis;
    let axis = if super::bar::horizontal_index_offset(spec) == spec.y_axis.offset {
        &spec.y_axis
    } else {
        offset_axis = AxisSpec {
            offset: super::bar::horizontal_index_offset(spec),
            ..spec.y_axis.clone()
        };
        &offset_axis
    };
    let data_count = data_timestamp_count(spec, unix_millis);
    chartjs_time_y_axis(
        spec,
        axis,
        m,
        height,
        unix_millis,
        &unix_millis[..data_count],
    )
}

/// The Chart.js time y axis of a chart whose y values are data (a scatter chart), laid
/// out over `height`; `None` when the y axis is not a Chart.js time axis.
pub(crate) fn chartjs_value_y_time(
    spec: &ChartSpec,
    m: &TextMeasurer,
    height: f64,
    data: &[i64],
) -> Option<ChartjsYTime> {
    chartjs_time_y_axis(
        spec,
        &spec.y_axis,
        m,
        height,
        &spec.y_axis.ticks.time_labels,
        data,
    )
}

/// [`chartjs_y_time`] on `axis` over the label timestamps (`labels`) and the data
/// timestamps.
fn chartjs_time_y_axis(
    spec: &ChartSpec,
    axis: &AxisSpec,
    m: &TextMeasurer,
    height: f64,
    labels: &[i64],
    data: &[i64],
) -> Option<ChartjsYTime> {
    if !is_temporal_scale(axis)
        || axis.ticks.vega.is_some()
        || axis.ticks.label_layout.is_none()
        || axis.ticks.label_padding.is_none()
    {
        return None;
    }
    let font = tick_label_font(spec, axis);
    let time_axis = super::chartjs_time::build_oriented(
        axis,
        labels,
        data,
        height.max(0.0),
        m,
        font as f32,
        false,
    );
    let count = time_axis.ticks.len();
    let reverse = axis.ticks.reverse;
    let tick_index = |visual: usize| if reverse { count - 1 - visual } else { visual };
    let layout = axis.ticks.label_layout.unwrap_or_default();
    let labels: Vec<&str> = time_axis
        .ticks
        .iter()
        .map(|tick| tick.label.as_str())
        .collect();
    let every_tick: Vec<usize> = (0..count).collect();
    // A time axis whose ticks come from the unit steps is always thinned out.
    let auto_skip = layout.auto_skip || axis.ticks.time_source == crate::ir::TimeTickSource::Auto;
    let kept = if auto_skip && count > 0 && !axis.ticks.hide_labels {
        // `determineMaxTicks` over `_tickSize`: a vertical scale keeps its labels at
        // `minRotation` (`calculateLabelRotation`).
        let drawn: Vec<usize> = every_tick
            .iter()
            .map(|&visual| tick_index(visual))
            .collect();
        let widest = chartjs_label_sizes(m, &labels, &drawn, font, layout, axis).widest
            + layout.auto_skip_padding;
        let tall = font * CHARTJS_LINE_HEIGHT + layout.auto_skip_padding;
        let (sin, cos) = layout.min_rotation.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        let tick_size = if tall * sin < widest * cos {
            tall / cos
        } else {
            widest / sin
        };
        let max_ticks = if tick_size > 0.0 && tick_size.is_finite() {
            let by_scale = height / tick_size + if axis.offset { 0.0 } else { 1.0 };
            by_scale.min(spec.height / tick_size).floor()
        } else {
            count as f64
        };
        let max_ticks = axis
            .ticks
            .auto_skip_limit
            .map_or(max_ticks, |limit| max_ticks.min(limit as f64));
        // `TimeScale.buildTicks` reverses a reversed scale's ticks before auto-skip.
        let majors: Vec<bool> = (0..count)
            .map(|visual| time_axis.ticks[tick_index(visual)].major)
            .collect();
        let mut kept: Vec<usize> = chartjs_auto_skip(count, Some(&majors), max_ticks)
            .into_iter()
            .map(tick_index)
            .collect();
        kept.sort_unstable();
        kept
    } else {
        every_tick.clone()
    };
    // `fit` measures the labels auto-skip keeps, a sample of them with `sampleSize`.
    // Both sample the ticks in drawn order.
    let drawn_kept: Vec<usize> = if reverse {
        kept.iter().rev().copied().collect()
    } else {
        kept.clone()
    };
    let label_width = chartjs_label_sizes(m, &labels, &drawn_kept, font, layout, axis).widest;
    Some(ChartjsYTime {
        axis: time_axis,
        kept,
        label_width,
    })
}

/// The ticks a Chart.js x label layout runs over: every tick before auto-skip.
pub(crate) struct XLabelTicks<'a> {
    pub(crate) labels: &'a [String],
    /// Which ticks are major (`ticks.major.enabled` on a time axis); auto-skip keeps them
    /// first.
    pub(crate) majors: Option<&'a [bool]>,
    /// A tick's position along the axis, from 0 at its start to 1 at its end.
    pub(crate) fraction: &'a dyn Fn(usize) -> f64,
    /// Chart.js scale `offset`.
    pub(crate) offset: bool,
    /// Whether ticks that do not fit are dropped (Chart.js `autoSkip`).
    pub(crate) auto_skip: bool,
}

/// The Chart.js x label layout over `input`'s ticks, with the indices of the ticks that
/// auto-skip keeps.
pub(crate) fn chartjs_x_label_layout(
    spec: &ChartSpec,
    m: &TextMeasurer,
    max_width: f64,
    input: &XLabelTicks,
) -> (ChartjsXLabels, Vec<usize>) {
    let labels = input.labels;
    let n = labels.len();
    let every = || (0..n).collect::<Vec<_>>();
    let layout = spec.x_axis.ticks.label_layout.unwrap_or_default();
    let axis = &spec.x_axis;
    let gap = chartjs_tick_gap(axis).unwrap_or(0.0);
    let padding = axis.ticks.label_padding.unwrap_or(0.0);
    if axis.ticks.hide_labels {
        return (
            ChartjsXLabels {
                rotation: 0.0,
                step: 1,
                band: drawn_tick_length(axis),
                pad_left: 0.0,
                pad_right: 0.0,
                overhang_left: 0.0,
                overhang_right: 0.0,
            },
            every(),
        );
    }
    if n == 0 {
        // No tick (a time axis whose unit steps all fall outside the range): Chart.js
        // `fit` adds the labels and their padding only when there are ticks.
        return (
            ChartjsXLabels {
                rotation: 0.0,
                step: 1,
                band: drawn_tick_length(axis),
                pad_left: 0.0,
                pad_right: 0.0,
                overhang_left: 0.0,
                overhang_right: 0.0,
            },
            Vec::new(),
        );
    }
    let font = tick_label_font(spec, axis);
    let line_height = font * CHARTJS_LINE_HEIGHT;
    let width_of = |index: usize| finite_label_width(m, &labels[index], font);
    let offset = input.offset;
    let max_width = max_width.max(0.0);
    let every_tick: Vec<usize> = (0..n).collect();
    // Chart.js `_getLabelSizes` over every tick sizes the rotation and the auto-skip step.
    let widest = chartjs_label_sizes(m, labels, &every_tick, font, layout, axis).widest;

    // calculateLabelRotation
    let mut rotation = layout.min_rotation;
    // `getTicksLimit`: an explicit `maxTicksLimit` caps the tick count used here.
    let num_ticks = axis.ticks.auto_skip_limit.map_or(n, |limit| limit.min(n));
    if layout.min_rotation < layout.max_rotation && num_ticks > 1 {
        let limited = (spec.width - widest).clamp(0.0, max_width);
        let count = num_ticks as f64;
        let tick_width = if offset {
            max_width / count
        } else {
            limited / (count - 1.0)
        };
        if widest + 6.0 > tick_width {
            let tick_width = limited / (count - if offset { 0.5 } else { 1.0 });
            let max_height =
                spec.height / 2.0 - drawn_tick_length(axis) - padding - x_axis_title_band(spec);
            let diagonal = widest.hypot(line_height);
            let asin = |v: f64| v.clamp(-1.0, 1.0).asin();
            let fitted = asin((line_height + 6.0) / tick_width)
                .min(asin(max_height / diagonal) - asin(line_height / diagonal))
                .to_degrees();
            rotation = layout.min_rotation.max(layout.max_rotation.min(fitted));
        }
    }
    if !rotation.is_finite() {
        rotation = 0.0;
    }

    // autoSkip
    let kept = if input.auto_skip && n > 0 {
        let (sin, cos) = rotation.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        let w = widest + layout.auto_skip_padding;
        let h = line_height + layout.auto_skip_padding;
        let tick_size = if h * cos > w * sin { w / cos } else { h / sin };
        let max_ticks = if tick_size > 0.0 && tick_size.is_finite() {
            let by_scale = max_width / tick_size + if offset { 0.0 } else { 1.0 };
            let by_chart = spec.width / tick_size;
            by_scale.min(by_chart).floor()
        } else {
            n as f64
        };
        // `ticksLimit = min(maxTicksLimit || determined, determined)`.
        let max_ticks = axis
            .ticks
            .auto_skip_limit
            .map_or(max_ticks, |limit| max_ticks.min(limit as f64));
        chartjs_auto_skip(n, input.majors, max_ticks)
    } else {
        every()
    };
    let first_kept = kept.first().copied().unwrap_or(0);
    let last_kept = kept.last().copied().unwrap_or(0);
    let step = match kept.as_slice() {
        [first, second, ..] => second - first,
        _ => n.max(1),
    };
    // `fit` sizes the labels again over the ticks auto-skip kept.
    let kept_sizes = chartjs_label_sizes(m, labels, &kept, font, layout, axis);
    let kept_widest = kept_sizes.widest;
    let (sin, cos) = rotation.to_radians().sin_cos();
    // Negative rotations turn the labels up into the plot; they never shrink the band
    // below a flat label's (Chart.js would push the axis past the canvas).
    // Mirrored labels sit inside the plot and take no room in the band (`fit`).
    let label_room = |widest: f64| {
        if axis.ticks.mirror {
            0.0
        } else {
            sin.max(0.0) * widest + cos * line_height
        }
    };
    let band = gap + padding + label_room(kept_widest);
    // A canvas caps the band at half its height (Chart.js `maxHeight`); a plot-area scene
    // grows to hold the whole band instead.
    let mut band = if matches!(spec.size_mode, SizeMode::Canvas) {
        band.min((spec.height / 2.0 - x_axis_title_band(spec)).max(0.0))
    } else {
        band
    };
    let kept_count = kept.len().max(1);
    // Share of the `k`-th kept label's width left of its tick (Chart.js `ticks.align`;
    // turned labels ignore it).
    let left_share = |k: usize| anchor_left_share(x_tick_label_anchor(axis, k, kept_count));
    let (left_need, right_need) = if rotation != 0.0 {
        // Turned labels hang left of their ticks below the axis and right of them above
        // it (Chart.js `labelsBelowTicks`).
        if spec.x_axis.top {
            (sin * line_height, cos * kept_sizes.last)
        } else {
            (
                cos * kept_sizes.first,
                if kept_sizes.last_measured {
                    sin * line_height
                } else {
                    0.0
                },
            )
        }
    } else {
        (
            kept_sizes.first * left_share(0),
            kept_sizes.last * (1.0 - left_share(kept_count - 1)),
        )
    };
    let tick_x = |index: usize| (input.fraction)(index) * max_width;
    let (offset_left, offset_right) = (tick_x(first_kept), max_width - tick_x(last_kept));
    let edge = |need: f64, offset: f64| {
        let room = max_width - offset;
        if room > 0.0 {
            ((need - offset + padding) * max_width / room).max(0.0)
        } else {
            0.0
        }
    };
    let mut overhang_left = (left_need - offset_left + padding).max(0.0);
    let mut overhang_right = (right_need - offset_right + padding).max(0.0);
    if !matches!(spec.size_mode, SizeMode::Canvas) {
        // A fixed-width plot cannot shrink, so any kept label (not only the first and
        // last, as Chart.js measures) may reach past an edge. Every kept label is measured:
        // the sampled widest width could miss one. Chart.js input never selects this mode
        // on its own, so the cost stays off the canvas path.
        let reach = |k: usize| {
            if rotation != 0.0 {
                (cos.abs(), 0.0)
            } else {
                // Placed labels run left to right, so a reversed scale counts from its end.
                let share = left_share(visual_tick_index(axis, k, kept_count));
                (share, 1.0 - share)
            }
        };
        let mut exact_widest = 0.0_f64;
        // A turned line's glyphs rise above its baseline, which sits
        // `TEXT_BASELINE_RATIO` em past the tick; turned counter-clockwise they rise to the
        // left (glyph tops reach about 0.9 em in the bundled fonts).
        let rise = if rotation != 0.0 {
            sin.max(0.0) * font * (GLYPH_TOP_RATIO - TEXT_BASELINE_RATIO)
        } else {
            0.0
        };
        for (k, &index) in kept.iter().enumerate() {
            let (left_reach, right_reach) = reach(k);
            let width = width_of(index);
            exact_widest = exact_widest.max(width);
            let x = tick_x(index);
            overhang_left = overhang_left.max(width * left_reach + rise - x + padding);
            if right_reach > 0.0 {
                overhang_right =
                    overhang_right.max(width * right_reach - (max_width - x) + padding);
            }
        }
        band = band.max(gap + padding + label_room(exact_widest));
    }
    (
        ChartjsXLabels {
            rotation,
            step,
            band,
            pad_left: edge(left_need, offset_left),
            pad_right: edge(right_need, offset_right),
            overhang_left,
            overhang_right,
        },
        kept,
    )
}

/// Chart.js `autoSkip`: the indices of the `count` ticks kept when at most `max_ticks`
/// fit, keeping major ticks first (`skipMajors`, `calculateSpacing`, `skip`).
pub(crate) fn chartjs_auto_skip(
    count: usize,
    majors: Option<&[bool]>,
    max_ticks: f64,
) -> Vec<usize> {
    let limit = max_ticks.max(0.0);
    let major_indices: Vec<usize> = majors
        .map(|flags| (0..count).filter(|&index| flags[index]).collect())
        .unwrap_or_default();
    let mut kept = Vec::new();
    if major_indices.len() as f64 > limit {
        // skipMajors
        let spacing = (major_indices.len() as f64 / limit).ceil();
        let mut taken = 0_f64;
        let mut next = major_indices.first().copied();
        for index in 0..count {
            if Some(index) == next {
                kept.push(index);
                taken += 1.0;
                let at = taken * spacing;
                next = (at.is_finite() && at < major_indices.len() as f64)
                    .then(|| major_indices[at as usize]);
            }
        }
        return kept;
    }
    let spacing = auto_skip_spacing(&major_indices, count, limit);
    let mut skip = |spacing: f64, start: f64, end: Option<f64>| {
        let end_index = end.map_or(count as f64, |end| end.min(count as f64));
        let mut spacing = spacing.ceil();
        if let Some(end) = end
            && end != 0.0
        {
            let length = end - start;
            spacing = length / (length / spacing).floor();
        }
        let mut taken = 0_f64;
        let mut next = start;
        while next < 0.0 {
            taken += 1.0;
            next = (start + taken * spacing).round();
        }
        let mut index = start.max(0.0);
        while index < end_index {
            if index == next {
                kept.push(index as usize);
                taken += 1.0;
                next = (start + taken * spacing).round();
            }
            index += 1.0;
        }
    };
    if let (Some(&first), Some(&last)) = (major_indices.first(), major_indices.last()) {
        let average = (major_indices.len() > 1)
            .then(|| ((last - first) as f64 / (major_indices.len() - 1) as f64).round());
        let first = first as f64;
        let last = last as f64;
        skip(
            spacing,
            average.map_or(0.0, |average| first - average),
            Some(first),
        );
        for pair in major_indices.windows(2) {
            skip(spacing, pair[0] as f64, Some(pair[1] as f64));
        }
        skip(
            spacing,
            last,
            Some(average.map_or(count as f64, |average| last + average)),
        );
        return kept;
    }
    skip(spacing, 0.0, None);
    kept
}

/// Chart.js `calculateSpacing`: the even spacing of the major ticks' smallest factor
/// above the needed spacing, or the needed spacing itself.
fn auto_skip_spacing(major_indices: &[usize], count: usize, limit: f64) -> f64 {
    let spacing = count as f64 / limit;
    // `getEvenSpacing`: the first major's index, when every gap between majors equals it.
    let even = (major_indices.len() >= 2)
        .then(|| major_indices[0])
        .filter(|&diff| {
            diff > 0
                && major_indices
                    .windows(2)
                    .all(|pair| pair[1] - pair[0] == diff)
        });
    let Some(even) = even else {
        return spacing.max(1.0);
    };
    // `_factorize`: the factors of `even` in ascending order, `even` last.
    let mut factors = Vec::new();
    let root = (even as f64).sqrt();
    let mut factor = 1;
    while (factor as f64) < root {
        if even % factor == 0 {
            factors.push(factor);
            factors.push(even / factor);
        }
        factor += 1;
    }
    if root.fract() == 0.0 {
        factors.push(root as usize);
    }
    factors.sort_unstable();
    factors.pop();
    // Chart.js looks at every factor but the last.
    for &factor in factors.iter().take(factors.len().saturating_sub(1)) {
        if factor as f64 > spacing {
            return factor as f64;
        }
    }
    spacing.max(1.0)
}

/// A Chart.js x tick label turned `rotation` degrees counter-clockwise about its tick:
/// right-aligned, its line centred `lineHeight / 2` below the turned anchor
/// (`_computeLabelItems`).
pub(crate) fn chartjs_rotated_x_label(
    spec: &ChartSpec,
    // The axis line: the plot's bottom, or its top for an axis on top.
    plot_bottom: f64,
    rotation: f64,
    tick_x: f64,
    font: f64,
    fill: Color,
    content: &str,
) -> Prim {
    let line_height = font * CHARTJS_LINE_HEIGHT;
    let (sin, cos) = rotation.to_radians().sin_cos();
    let anchor_x = tick_x - line_height / 2.0 * sin;
    // Chart.js turns a label about its end below the axis; on top it starts there and
    // its middle line sits half a line above the anchor (`textOffset`).
    let (anchor_y, middle) = chartjs_x_label_line(spec, plot_bottom, true);
    let anchor = if spec.x_axis.top {
        Anchor::Start
    } else {
        Anchor::End
    };
    // The label's baseline, in the turned frame, below its middle line.
    let drop = middle + font * TEXT_BASELINE_RATIO;
    tick_label_text(
        &spec.x_axis,
        Prim::Text {
            x: anchor_x + drop * sin,
            y: anchor_y + drop * cos,
            size: font,
            anchor,
            fill,
            content: content.to_owned(),
            rotate_deg: Some(-rotation),
        },
    )
}

/// Chart.js `_getLabelSizes` of a scale's ticks: the widest label and the first and last
/// ones, which set the edge padding.
pub(crate) struct LabelSizes {
    pub(crate) widest: f64,
    pub(crate) first: f64,
    pub(crate) last: f64,
    /// Whether the last label was measured; an unmeasured one has no width or height.
    pub(crate) last_measured: bool,
}

/// Chart.js `_getLabelSizes` over the ticks `ticks` (indices into `labels`). With
/// `ticks.sampleSize`, only that many evenly spaced ticks are measured (`sample`), and of
/// those only every `length / maxTicksLimit`-th one (`_computeLabelSizes`). The last size
/// then reads past the measured ones, so it is 0 unless every sampled tick was measured.
pub(crate) fn chartjs_label_sizes<S: AsRef<str>>(
    m: &TextMeasurer,
    labels: &[S],
    ticks: &[usize],
    font: f64,
    layout: crate::ir::TickLabelLayout,
    axis: &AxisSpec,
) -> LabelSizes {
    let sampled: Vec<usize> = match layout.sample_size {
        Some(size) if size < ticks.len() => {
            // Chart.js `sample`: `numItems` picks `length / numItems` apart.
            let step = ticks.len() as f64 / size as f64;
            if step.is_finite() {
                let mut picked = Vec::with_capacity(size);
                let mut at = 0.0_f64;
                while at < ticks.len() as f64 {
                    picked.push(ticks[at as usize]);
                    at += step;
                }
                picked
            } else {
                ticks.iter().copied().take(1).collect()
            }
        }
        _ => ticks.to_vec(),
    };
    let length = sampled.len();
    if length == 0 {
        return LabelSizes {
            widest: 0.0,
            first: 0.0,
            last: 0.0,
            last_measured: false,
        };
    }
    let limit = axis
        .ticks
        .auto_skip_limit
        .map_or(length, |limit| limit.min(length))
        .max(1);
    let increment = (length / limit).max(1);
    let width_of = |index: usize| finite_label_width(m, labels[index].as_ref(), font);
    LabelSizes {
        widest: widest_label_width(
            m,
            sampled
                .iter()
                .step_by(increment)
                .map(|&index| labels[index].as_ref()),
            font,
        ),
        first: width_of(sampled[0]),
        last: if increment == 1 {
            width_of(sampled[length - 1])
        } else {
            0.0
        },
        last_measured: increment == 1,
    }
}

/// Labels measured one by one before [`widest_label_width`] narrows to candidates.
const MEASURED_LABELS_LIMIT: usize = 256;

/// Width of the widest label. Long label lists (thousands of categories) measure only
/// the first and last labels and the ones with the most characters, so the layout does
/// not shape every label.
fn widest_label_width<'a>(
    m: &TextMeasurer,
    labels: impl Iterator<Item = &'a str> + Clone,
    font: f64,
) -> f64 {
    let count = labels.clone().count();
    if count <= MEASURED_LABELS_LIMIT {
        return labels
            .map(|label| finite_label_width(m, label, font))
            .fold(0.0, f64::max);
    }
    let mut by_length: Vec<(usize, usize)> = labels
        .clone()
        .enumerate()
        .map(|(index, label)| (label.chars().count(), index))
        .collect();
    // Most characters first; ties keep list order, so the pick is deterministic.
    by_length.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut picked: Vec<usize> = by_length
        .iter()
        .take(MEASURED_LABELS_LIMIT / 8)
        .map(|&(_, index)| index)
        .collect();
    picked.extend([0, count - 1]);
    picked.sort_unstable();
    picked.dedup();
    let mut picked = picked.into_iter().peekable();
    labels
        .enumerate()
        .filter(|(index, _)| {
            let hit = picked.peek() == Some(index);
            if hit {
                picked.next();
            }
            hit
        })
        .map(|(_, label)| finite_label_width(m, label, font))
        .fold(0.0, f64::max)
}

fn finite_label_width(m: &TextMeasurer, label: &str, font: f64) -> f64 {
    let width = m.width(label, font as f32) as f64;
    if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    }
}

/// Smallest plot height (px) that a grown x-axis title band leaves on the canvas.
pub(crate) const MIN_PLOT_HEIGHT: f64 = 20.0;

/// Bottom edge of the plot area above the x labels and the x-axis title band.
///
/// `room` is the height between `plot_top` and the bottom of the x label band. The title
/// band shrinks (down to nothing) so that the plot keeps at least [`MIN_PLOT_HEIGHT`], or
/// all of `room` when that is smaller; the title then overlaps the label band rather
/// than collapsing the plot. The result never goes above `plot_top`.
pub(crate) fn plot_bottom_above_x_title(plot_top: f64, room: f64, x_title_h: f64) -> f64 {
    let band = x_title_h.min((room - MIN_PLOT_HEIGHT).max(0.0));
    (plot_top + room - band).max(plot_top)
}
pub const TEXT_BASELINE_RATIO: f64 = 0.35;
/// Height of the tallest glyphs above the baseline, in em (bundled fonts).
const GLYPH_TOP_RATIO: f64 = 0.9;
pub const X_LABEL_CENTER_RATIO: f64 = 0.7;
/// データラベルの軸方向ギャップ(棒の端からラベルまでの余白, px)。
pub const LABEL_GAP: f64 = 4.0;
pub const GRID: Color = Color {
    r: 224,
    g: 224,
    b: 224,
    a: 1.0,
};
pub const INK: Color = Color {
    r: 102,
    g: 102,
    b: 102,
    a: 1.0,
};

/// One value axis beside the plot when a chart has several (Chart.js multi-axis).
#[derive(Clone, Debug)]
pub struct FrameValueAxis {
    pub ticks: NiceTicks,
    pub ys: ValueScale,
    pub minor_ticks: Vec<f64>,
    pub side: crate::ir::AxisSide,
    /// Distance from the plot edge to this axis's line (axes nearer the plot come first).
    pub offset: f64,
    /// Width of the axis band: tick labels, tick marks and title.
    pub width: f64,
}

/// プロット領域と y スケール・目盛り。
#[derive(Clone, Debug)]
pub struct Frame {
    pub scene_width: f64,
    pub scene_height: f64,
    pub plot_left: f64,
    pub plot_right: f64,
    pub plot_top: f64,
    pub plot_bottom: f64,
    pub ticks: NiceTicks,
    pub ys: ValueScale,
    pub xs: Option<TemporalScale>,
    /// The ticks and the scale of [`XPositions::Linear`].
    pub x_linear: Option<(NiceTicks, LinearScale)>,
    pub x_temporal_band_width: Option<f64>,
    /// 対数軸のラベルなし minor 目盛(mantissa 2..9)。線形軸では常に空。
    pub minor_ticks: Vec<f64>,
    pub temporal_ticks: Vec<TemporalTick>,
    pub y_temporal_ticks: Vec<TemporalTick>,
    /// Every value axis, the primary (`ticks` / `ys`) first, when the chart has
    /// `value_axes`. Empty otherwise.
    pub value_axes: Vec<FrameValueAxis>,
    /// Chart.js layout of the category x labels (rotation, auto-skip, band height).
    /// `None` for other axes and front ends.
    pub chartjs_x_labels: Option<ChartjsXLabels>,
    /// Distance from the plot edge on the x axis's side to the x axis line: the boxes of
    /// the index scales declared before it on that side lie in between.
    pub x_axis_offset: f64,
    /// The boxes of `ChartSpec::index_axes`' extra scales, in their order.
    pub extra_x_axes: Vec<FrameIndexAxis>,
    /// Top edge of the axis boxes above the plot (below the title and legend bands).
    pub x_box_top: f64,
}

/// An extra index scale's axis box (see [`crate::ir::IndexAxes`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameIndexAxis {
    /// Distance from the plot edge on the scale's side to its axis line.
    pub offset: f64,
    /// Its Chart.js label layout.
    pub labels: Option<ChartjsXLabels>,
}

impl Frame {
    /// Value axis `index`'s ticks and scale, borrowed: the frame's own when it has no
    /// separate value axes.
    pub fn value_axis_scale(&self, index: usize) -> (&NiceTicks, &ValueScale) {
        self.value_axes
            .get(index)
            .map_or((&self.ticks, &self.ys), |axis| (&axis.ticks, &axis.ys))
    }

    /// This frame with value axis `index`'s ticks and scale in its `ticks` / `ys`.
    ///
    /// `value_axes` stays whole, so a frame made for one axis can still map another series
    /// (a fill target, say) through that series' own axis, the primary included.
    pub fn for_value_axis(&self, index: usize) -> std::borrow::Cow<'_, Frame> {
        match self.value_axes.get(index) {
            Some(axis) => {
                let mut frame = self.clone();
                frame.ticks = axis.ticks.clone();
                frame.ys = axis.ys.clone();
                frame.minor_ticks = axis.minor_ticks.clone();
                std::borrow::Cow::Owned(frame)
            }
            None => std::borrow::Cow::Borrowed(self),
        }
    }
}

/// Width of the widest tick label of a vertical value axis (0 when its labels are hidden).
fn value_axis_widest_label(
    spec: &ChartSpec,
    axis: &AxisSpec,
    ticks: &NiceTicks,
    temporal: &[TemporalTick],
    m: &TextMeasurer,
) -> f64 {
    if axis.ticks.hide_labels {
        return 0.0;
    }
    let font = tick_label_font(spec, axis) as f32;
    ticks
        .ticks
        .iter()
        .enumerate()
        .map(|(index, &t)| {
            m.width(
                &axis_temporal_tick_label(axis, ticks, temporal, index, t),
                font,
            )
        })
        .fold(0.0_f32, f32::max) as f64
}

/// Width of a vertical value axis band: widest tick label, padding, title and tick marks.
fn value_axis_band_width(
    spec: &ChartSpec,
    axis: &AxisSpec,
    ticks: &NiceTicks,
    temporal: &[TemporalTick],
    m: &TextMeasurer,
) -> f64 {
    // Label room: the widest label and its 10px of padding (Chart.js: tick marks,
    // padding on both sides of the label).
    let label_w = y_label_room(
        axis,
        value_axis_widest_label(spec, axis, ticks, temporal, m),
    );
    // 軸タイトル(回転テキスト)の帯幅。text 幅(font_size)+ ベースラインギャップ(6px)。
    let title_w = axis
        .title
        .as_ref()
        .map(|title| y_axis_title_band(spec, title))
        .unwrap_or(0.0);
    label_w + title_w + outside_tick_margin(axis)
}

/// Ticks of an extra (linear or logarithmic) value axis.
fn extra_value_axis_ticks(
    spec: &ChartSpec,
    axis: &AxisSpec,
    index: usize,
) -> (NiceTicks, Vec<f64>) {
    let (lo, hi) = value_domain_on(spec, axis, index);
    if axis.scale_kind == ScaleKind::Logarithmic {
        crate::scale::log_axis_ticks_oriented(lo, hi, axis.min, axis.max, axis.ticks.reverse)
    } else {
        let ticks = crate::scale::configured_ticks(lo, hi, &axis.ticks, axis.min, axis.max);
        let ticks = span_ungraced_range(apply_hard_axis_bounds(ticks, axis), axis, |plain| {
            value_domain_on(spec, plain, index)
        });
        (ticks, Vec::new())
    }
}

/// The pixel ends a continuous scale maps its minimum and maximum to: `(start, end)`, or
/// swapped when the scale runs backwards (Chart.js `reverse`).
pub(crate) fn oriented(axis: &AxisSpec, start: f64, end: f64) -> (f64, f64) {
    let (start, end) = match axis.ticks.vega.and_then(|vega| vega.range) {
        Some(range) => {
            let origin = start.min(end);
            let (first, last) = range.ends((end - start).abs());
            (origin + first, origin + last)
        }
        None => (start, end),
    };
    if axis.ticks.reverse {
        (end, start)
    } else {
        (start, end)
    }
}

fn value_scale_for(axis: &AxisSpec, ticks: &NiceTicks, bottom: f64, top: f64) -> ValueScale {
    let (bottom, top) = oriented(axis, bottom, top);
    if axis.scale_kind == ScaleKind::Logarithmic {
        ValueScale::Log {
            inner: LinearScale::new(ticks.min.log10(), ticks.max.log10(), bottom, top),
            floor: ticks.min,
        }
    } else {
        ValueScale::Linear(LinearScale::of_axis(
            &axis.ticks,
            (ticks.min, ticks.max),
            bottom,
            top,
        ))
    }
}

/// 凡例の有無を判定する。
///
/// Top/Bottom/Left/Right で、supported temporal title-only legend または
/// 1 つ以上の名前付き系列がある場合に有効化する。
fn has_legend(spec: &ChartSpec) -> bool {
    matches!(
        spec.legend,
        LegendPos::Top | LegendPos::Bottom | LegendPos::Left | LegendPos::Right
    ) && (legend_title(spec).is_some() || has_named_legend_series(spec))
}

/// Whether a series legend has a named entry: a series, or a hidden Chart.js dataset that
/// keeps its struck-through entry.
pub(crate) fn has_named_legend_series(spec: &ChartSpec) -> bool {
    spec.series.iter().any(|series| !series.name.is_empty())
        || spec
            .legend_options
            .hidden_entries
            .iter()
            .any(|entry| !entry.name.is_empty())
}

/// 凡例タイトル。Chart.js の明示タイトルと Vega temporal line の既存タイトルを扱う。
pub(crate) fn legend_title(spec: &ChartSpec) -> Option<&str> {
    if spec.legend_options.title_display {
        spec.legend_title.as_deref()
    } else {
        temporal_plot_right_legend_title(spec)
    }
}

/// `legend_title` を描画・予約する supported semantics。
///
/// Vega-Lite temporal line が生成する PlotArea + Right legend だけを対象にし、
/// Canvas/category の既存 scene は `legend_title` の有無にかかわらず維持する。
pub(crate) fn temporal_plot_right_legend_title(spec: &ChartSpec) -> Option<&str> {
    if !matches!(spec.x_positions, XPositions::Category)
        && matches!(spec.size_mode, SizeMode::PlotArea)
        && spec.legend == LegendPos::Right
    {
        spec.legend_title.as_deref()
    } else {
        None
    }
}

/// 値ドメイン(線形軸: begin_at_zero尊重・空データ→0..1・縮退補正)を算出する。
/// 縦棒(compute)と横棒(build_horizontal)が同一の値域計算を共有する。
///
/// 対数軸(`scale_kind == Logarithmic`)は `log_value_domain` へ早期分岐する。
/// この分岐では上記2性質はどちらも成立しない: begin_at_zero は非適用、
/// 空データ/正データなしの場合は `0..1` ではなく `1..10` を返す。詳細は
/// `log_value_domain` のドキュメントを参照。
pub fn value_domain(spec: &ChartSpec, axis: &AxisSpec) -> (f64, f64) {
    value_domain_on(spec, axis, 0)
}

/// [`value_domain`] over the series drawn against value axis `value_axis` only
/// (0 = `spec.y_axis`, k > 0 = `spec.value_axes.extra[k - 1]`).
pub(crate) fn value_domain_on(spec: &ChartSpec, axis: &AxisSpec, value_axis: usize) -> (f64, f64) {
    let on_axis = |series: &&crate::ir::Series| series.value_axis == value_axis;
    if is_temporal_scale(axis) {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for value in spec
            .series
            .iter()
            .filter(on_axis)
            .flat_map(|series| &series.values)
        {
            if temporal_value_is_valid(*value) {
                min = min.min(*value);
                max = max.max(*value);
            }
        }
        // A floating bar's start bounds the range too.
        for series in spec.series.iter().filter(on_axis) {
            for (index, &end) in series.values.iter().enumerate() {
                if let Some(start) = series.bar_start(index)
                    && temporal_value_is_valid(start)
                    && temporal_value_is_valid(end)
                {
                    min = min.min(start);
                    max = max.max(start);
                }
            }
        }
        return resolve_temporal_domain(axis, min, max);
    }
    if axis.scale_kind == ScaleKind::Logarithmic {
        return log_value_domain(spec, axis, value_axis);
    }
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    // Whether the stacked range below already counted the scatter / bubble points.
    let mut points_stacked = false;
    // Line の stacked area は Bar の value_stacked と同じ「カテゴリごと正負サム独立集計」
    // ロジックを共有する。対数軸との組み合わせは関数冒頭の early return
    // (axis.scale_kind == Logarithmic は log_value_domain へ委譲)がこの分岐の手前で
    // 弾くため、Bar/Line を問わずここには到達しない。
    // Chart.js stacks per scale: a scale that stacks none of its datasets keeps the plain
    // range, even when another scale stacks.
    let axis_stacks = spec
        .series
        .iter()
        .filter(on_axis)
        .any(|series| spec.series_value_stacked(series));
    if axis_stacks
        && matches!(
            spec.kind,
            crate::ir::ChartKind::Bar {
                value_stacked: true,
                ..
            } | crate::ir::ChartKind::Line { stacked: true, .. }
                | crate::ir::ChartKind::Mixed {
                    value_stacked: true,
                    ..
                }
        )
        && axis.ticks.vega.is_none()
    {
        // Chart.js `getMinMax` on a stacking scale: every point counts with its stacked
        // value (`applyStack`: its own value plus the same-signed values of the datasets
        // before it in its stack), so the range spans the stacked points, not raw values.
        // A scatter / bubble point stacks in the category it parses to; the datasets after
        // it see the last point of each category (see `mixed::stacked_layout`).
        points_stacked = true;
        let (series_groups, group_count) = stack_group_indices(spec);
        let point_categories: Vec<Option<Vec<Vec<usize>>>> = spec
            .series
            .iter()
            .map(|series| {
                (series.value_axis == value_axis
                    && crate::layout::mixed::is_category_point_series(spec, series))
                .then(|| crate::layout::mixed::points_by_category(series, spec.categories.len()))
            })
            .collect();
        let mut earlier: Vec<Vec<f64>> = vec![Vec::new(); group_count];
        for i in 0..spec.categories.len() {
            earlier.iter_mut().for_each(Vec::clear);
            for (series_index, ser) in spec.series.iter().enumerate() {
                if ser.value_axis != value_axis {
                    continue;
                }
                let group = series_groups[series_index];
                if let Some(categories) = &point_categories[series_index] {
                    let indices = &categories[i];
                    for &index in indices {
                        let v = ser.points[index].y;
                        if v.is_finite() {
                            let stacked = crate::layout::mixed::apply_stack(v, &earlier[group]) + v;
                            data_min = data_min.min(stacked);
                            data_max = data_max.max(stacked);
                        }
                    }
                    if let Some(&last) = indices.last()
                        && ser.points[last].y.is_finite()
                    {
                        earlier[group].push(ser.points[last].y);
                    }
                    continue;
                }
                for &v in ser.values_in(i).iter().filter(|v| v.is_finite()) {
                    let stacked = crate::layout::mixed::apply_stack(v, &earlier[group]) + v;
                    data_min = data_min.min(stacked);
                    data_max = data_max.max(stacked);
                    earlier[group].push(v);
                }
            }
        }
        // Values past the labels parse with `x: null`, so Chart.js stacks them all under the
        // one key "null": each stacks on the earlier datasets' last such value.
        earlier.iter_mut().for_each(Vec::clear);
        for (series_index, ser) in spec.series.iter().enumerate() {
            if ser.value_axis != value_axis {
                continue;
            }
            let group = series_groups[series_index];
            let past = ser.values_past_labels(spec.categories.len());
            for &v in past.iter().filter(|v| v.is_finite()) {
                let stacked = crate::layout::mixed::apply_stack(v, &earlier[group]) + v;
                data_min = data_min.min(stacked);
                data_max = data_max.max(stacked);
            }
            if let Some(&last) = past.last().filter(|v| v.is_finite()) {
                earlier[group].push(last);
            }
        }
    } else if axis_stacks
        && matches!(
            spec.kind,
            crate::ir::ChartKind::Bar {
                value_stacked: true,
                ..
            } | crate::ir::ChartKind::Line { stacked: true, .. }
                | crate::ir::ChartKind::Mixed {
                    value_stacked: true,
                    ..
                }
        )
    {
        // 積み上げ: カテゴリ・stack ID ごとに正値の和(上限)・負値の和(下限)をとる。
        // chart.js 互換: beginAtZero=false のとき 0 ではなく実データの個別値を境界にする。
        // 全正値ケース(neg_sum が常に 0)では min_individual を下限として使う。
        // 全負値ケース(pos_sum が常に 0)では max_individual を上限として使う。
        let mut has_positive = false;
        let mut has_negative = false;
        let mut min_individual = f64::INFINITY;
        let mut max_individual = f64::NEG_INFINITY;
        let (series_groups, group_count) = stack_group_indices(spec);
        let mut pos_sums = vec![0.0_f64; group_count];
        let mut neg_sums = vec![0.0_f64; group_count];
        for i in 0..spec.categories.len() {
            pos_sums.fill(0.0);
            neg_sums.fill(0.0);
            for (series_index, ser) in spec.series.iter().enumerate() {
                if ser.value_axis != value_axis {
                    continue;
                }
                for &v in ser.values_in(i).iter().filter(|v| v.is_finite()) {
                    if v < min_individual {
                        min_individual = v;
                    }
                    if v > max_individual {
                        max_individual = v;
                    }
                    let group = series_groups[series_index];
                    if v >= 0.0 {
                        pos_sums[group] += v;
                        has_positive = true;
                    } else {
                        neg_sums[group] += v;
                        has_negative = true;
                    }
                }
            }
            for &pos_sum in &pos_sums {
                let pos_sum = axis
                    .ticks
                    .vega_stack
                    .map_or(pos_sum, |stack| stack.end(pos_sum));
                if pos_sum > data_max {
                    data_max = pos_sum;
                }
            }
            for &neg_sum in &neg_sums {
                if neg_sum < data_min {
                    data_min = neg_sum;
                }
            }
        }
        if !min_individual.is_finite() {
            // No value at all: the sums are empty, not zero (Chart.js keeps its defaults).
            data_min = f64::INFINITY;
            data_max = f64::NEG_INFINITY;
        }
        if !has_negative && min_individual.is_finite() {
            data_min = min_individual;
        }
        if !has_positive && max_individual.is_finite() {
            data_max = max_individual;
        }
    } else {
        for s in spec.series.iter().filter(on_axis) {
            for (index, &v) in s.values.iter().enumerate() {
                if v.is_finite() && s.in_value_domain(index) {
                    if v < data_min {
                        data_min = v;
                    }
                    if v > data_max {
                        data_max = v;
                    }
                }
            }
            // Chart.js values past the labels a dataset saw are hidden but still count.
            for &v in s.past_label_values.iter().filter(|v| v.is_finite()) {
                data_min = data_min.min(v);
                data_max = data_max.max(v);
            }
        }
    }
    // Vega's domain holds both ends of every stacked mark.
    if data_min.is_finite() && axis.ticks.vega.is_some_and(|vega| vega.from_zero) {
        data_min = data_min.min(0.0);
        data_max = data_max.max(0.0);
    }
    // Chart.js `BarController.updateRangeFromParsed`: a floating bar widens the range to
    // both of its ends (`_custom.min` / `max`), stacked or not.
    for series in spec.series.iter().filter(on_axis) {
        for (index, &end) in series.values.iter().enumerate() {
            if let Some(start) = series.bar_start(index)
                && end.is_finite()
                && series.in_value_domain(index)
            {
                data_min = data_min.min(start.min(end));
                data_max = data_max.max(start.max(end));
            }
        }
    }
    // chartjs-chart-financial: a dataset with fewer than two data adds `0..1`.
    if spec
        .series
        .iter()
        .filter(on_axis)
        .any(crate::ir::Series::financial_placeholder_range)
    {
        data_min = data_min.min(0.0);
        data_max = data_max.max(1.0);
    }
    // Scatter / bubble datasets mixed into a category chart keep their y values in points.
    for series in spec.series.iter().filter(on_axis).filter(|series| {
        !points_stacked
            && matches!(
                series.series_type,
                crate::ir::SeriesType::Scatter | crate::ir::SeriesType::Bubble
            )
            && matches!(spec.kind, crate::ir::ChartKind::Mixed { .. })
    }) {
        for point in &series.points {
            if point.x.is_finite() && point.y.is_finite() {
                data_min = data_min.min(point.y);
                data_max = data_max.max(point.y);
            }
        }
    }
    resolve_axis_domain(axis, data_min, data_max)
}

pub(crate) fn is_temporal_scale(axis: &AxisSpec) -> bool {
    matches!(axis.scale_kind, ScaleKind::Time | ScaleKind::Timeseries)
}

pub(crate) fn resolve_temporal_domain(
    axis: &AxisSpec,
    mut data_min: f64,
    mut data_max: f64,
) -> (f64, f64) {
    if !temporal_value_is_valid(data_min) || !temporal_value_is_valid(data_max) {
        data_min = axis
            .min
            .filter(|value| temporal_value_is_valid(*value))
            .unwrap_or(0.0);
        data_max = axis
            .max
            .filter(|value| temporal_value_is_valid(*value))
            .unwrap_or(data_min + 1.0);
    }
    if let Some(suggested_min) = axis
        .suggested_min
        .filter(|value| temporal_value_is_valid(*value))
    {
        data_min = data_min.min(suggested_min);
    }
    if let Some(suggested_max) = axis
        .suggested_max
        .filter(|value| temporal_value_is_valid(*value))
    {
        data_max = data_max.max(suggested_max);
    }
    let (min, max) = (
        axis.min
            .filter(|value| temporal_value_is_valid(*value))
            .unwrap_or(data_min),
        axis.max
            .filter(|value| temporal_value_is_valid(*value))
            .unwrap_or(data_max),
    );
    if axis.ticks.vega_scale.is_none() {
        return (min, max);
    }
    let (min, max) = vega_time_domain(axis, min as i64, max as i64);
    (min as f64, max as f64)
}

/// The domain of a Vega-Lite time scale with its `padding` and `nice`, in this order.
fn vega_time_domain(axis: &AxisSpec, min: i64, max: i64) -> (i64, i64) {
    let Some(scale) = axis.ticks.vega_scale.as_deref() else {
        return (min, max);
    };
    let extent = axis.ticks.vega.and_then(|vega| vega.span());
    let (min, max) = match scale.padding() {
        Some(padding) => {
            let (min, max) =
                crate::scale::vega_padded_domain(min as f64, max as f64, padding, extent);
            let bound = MAX_TEMPORAL_TIMESTAMP_MILLIS;
            (
                min.clamp(-bound, bound).trunc() as i64,
                max.clamp(-bound, bound).trunc() as i64,
            )
        }
        None => (min, max),
    };
    match scale.time_nice {
        Some(nice) => crate::temporal::vega_nice_time(min, max, nice, scale.utc == Some(true)),
        None => (min, max),
    }
}

/// The pixel range of a time scale along the index axis. Other front ends reverse theirs
/// elsewhere.
pub(crate) fn vega_time_range(axis: &AxisSpec, start: f64, end: f64) -> (f64, f64) {
    if axis.ticks.vega_scale.is_some() {
        oriented(axis, start, end)
    } else {
        (start, end)
    }
}

pub(crate) fn temporal_value_is_valid(value: f64) -> bool {
    value.is_finite() && value.abs() <= MAX_TEMPORAL_TIMESTAMP_MILLIS
}

fn temporal_position_domain(positions: &[i64], axis: &AxisSpec) -> (i64, i64) {
    let data_min = positions.iter().copied().min().unwrap_or(0);
    let data_max = positions.iter().copied().max().unwrap_or(data_min);
    let min = axis
        .min
        .filter(|value| temporal_value_is_valid(*value))
        .map(|value| value.trunc() as i64)
        .or_else(|| {
            axis.suggested_min
                .filter(|value| temporal_value_is_valid(*value))
                .map(|value| (value.trunc() as i64).min(data_min))
        })
        .unwrap_or(data_min);
    let max = axis
        .max
        .filter(|value| temporal_value_is_valid(*value))
        .map(|value| value.trunc() as i64)
        .or_else(|| {
            axis.suggested_max
                .filter(|value| temporal_value_is_valid(*value))
                .map(|value| (value.trunc() as i64).max(data_max))
        })
        .unwrap_or(data_max);
    (min, max)
}

fn has_temporal_index_bars(spec: &ChartSpec) -> bool {
    match spec.kind {
        ChartKind::Bar {
            horizontal: false, ..
        } => true,
        ChartKind::Mixed { .. } => spec
            .series
            .iter()
            .any(|series| series.series_type == crate::ir::SeriesType::Bar),
        _ => false,
    }
}

fn temporal_sample_spacing(positions: &[i64]) -> Option<i128> {
    let mut unique = positions.to_vec();
    unique.sort_unstable();
    unique.dedup();
    unique
        .windows(2)
        .map(|pair| i128::from(pair[1]) - i128::from(pair[0]))
        .filter(|gap| *gap > 0)
        .min()
}

pub(crate) fn temporal_index_domain(
    positions: &[i64],
    axis: &AxisSpec,
    offset_bars: bool,
) -> (i64, i64) {
    let (mut min, mut max) = temporal_position_domain(positions, axis);
    if offset_bars && let Some(half_spacing) = temporal_sample_spacing(positions).map(|gap| gap / 2)
    {
        if axis.min.is_none() {
            min = (i128::from(min) - half_spacing).max(i128::from(i64::MIN)) as i64;
        }
        if axis.max.is_none() {
            max = (i128::from(max) + half_spacing).min(i128::from(i64::MAX)) as i64;
        }
    }
    vega_time_domain(axis, min, max)
}

pub(crate) fn x_temporal_domain(spec: &ChartSpec, positions: &[i64]) -> (i64, i64) {
    temporal_index_domain(positions, &spec.x_axis, has_temporal_index_bars(spec))
}

pub(crate) fn temporal_axis_ticks(
    axis: &AxisSpec,
    min: i64,
    max: i64,
    pixel_extent: f64,
) -> Vec<TemporalTick> {
    // A Vega axis counts its ticks by the side of the view, whatever the layout has
    // measured so far.
    let count = axis.ticks.vega.and_then(|vega| {
        let default = || Some(crate::scale::vega_tick_count(vega.extent?));
        let count = vega.count.or_else(default)?;
        Some(crate::scale::vega_time_tick_count(count, (min, max), vega))
    });
    let pixel_extent = count.map_or(pixel_extent, |count| {
        count * crate::scale::VEGA_TICK_SPACING
    });
    if let Some(vega) = axis.ticks.vega {
        if let Some(ticks) = vega
            .every
            .and_then(|(unit, step)| crate::temporal::vega_interval_ticks(min, max, unit, step))
        {
            return ticks;
        }
        let scale = axis.ticks.vega_scale.as_deref();
        let utc = scale.is_some_and(|scale| scale.utc == Some(true));
        crate::temporal::vega_time_ticks(min, max, pixel_extent, utc)
    } else if is_temporal_scale(axis) {
        let default_options = crate::ir::TimeOptions::default();
        temporal_ticks_with_options(
            min,
            max,
            pixel_extent,
            axis.time.as_ref().unwrap_or(&default_options),
            &axis.ticks,
        )
    } else {
        temporal_ticks(min, max, pixel_extent)
    }
}

/// Maps each series to a compact stack-group index in first-seen order.
/// Unset IDs share one legacy group; Chart.js fills omitted IDs with the type default before
/// constructing the IR, so explicit bar/line IDs join the corresponding default.
/// The stack id a dataset accumulates under: Chart.js `getStackKey` uses
/// `meta.stack || meta.type`, so an omitted or empty id falls back to the dataset type.
fn value_stack_id(series: &crate::ir::Series) -> &str {
    match series.stack.as_deref() {
        Some(id) if !id.is_empty() => id,
        _ => match series.series_type {
            crate::ir::SeriesType::Bar => "bar",
            crate::ir::SeriesType::Line => "line",
            crate::ir::SeriesType::Scatter => "scatter",
            crate::ir::SeriesType::Bubble => "bubble",
        },
    }
}

/// Where each of the stacks of the category at `category` starts on its value `axis`.
pub(crate) fn stack_starts(
    spec: &ChartSpec,
    axis: &AxisSpec,
    stack_groups: &[usize],
    group_count: usize,
    category: usize,
    vertical: bool,
) -> Vec<f64> {
    let Some(stack) = axis.ticks.vega_stack else {
        return vec![0.0; group_count];
    };
    let mut sums = vec![0.0; group_count];
    for (series, group) in spec.series.iter().zip(stack_groups) {
        let values = series.values_in(category).iter();
        for value in values.filter(|value| value.is_finite()) {
            sums[*group] += value;
        }
    }
    sums.into_iter()
        .map(|sum| stack.start(sum, vertical))
        .collect()
}

pub(crate) fn stack_group_indices(spec: &ChartSpec) -> (Vec<usize>, usize) {
    // Chart.js `isStacked`: a dataset that does not stack (its value scale sets `stacked:
    // false`, or leaves it unset and the dataset names no stack id) gets a group of its own.
    let stacks = matches!(
        spec.kind,
        crate::ir::ChartKind::Bar {
            value_stacked: true,
            ..
        } | crate::ir::ChartKind::Mixed {
            value_stacked: true,
            ..
        } | crate::ir::ChartKind::Line { stacked: true, .. }
    );
    // Chart.js keys stacks by value scale too, so equal ids on different axes never share sums.
    let mut groups_by_id = std::collections::HashMap::<(&str, usize), usize>::new();
    let mut group_count = 0;
    let indices = spec
        .series
        .iter()
        .map(|series| {
            if stacks && !spec.series_value_stacked(series) {
                group_count += 1;
                return group_count - 1;
            }
            *groups_by_id
                .entry((value_stack_id(series), series.value_axis))
                .or_insert_with(|| {
                    let index = group_count;
                    group_count += 1;
                    index
                })
        })
        .collect();
    (indices, group_count)
}

/// How bars choose their slot within a category band (Chart.js `_getStacks`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarSlotMode {
    /// Every bar counts a slot of its own (index scale `stacked: false`, Vega-Lite grouped
    /// bars), but a bar naming a stack id sits in the slot of the first bar naming it
    /// (Chart.js `_getStackIndex` takes `indexOf` of the id), so such bars overlap.
    Separate,
    /// Bars naming the same stack id share a slot; bars without one keep their own
    /// (Chart.js index scale `stacked` left unset).
    ExplicitIds,
    /// One slot per raw stack id, an omitted id counting as one id (index scale `stacked: true`).
    AllIds,
}

impl BarSlotMode {
    /// Reads the slot mode from a bar or mixed chart kind.
    pub(crate) fn of(kind: &crate::ir::ChartKind) -> Self {
        match *kind {
            crate::ir::ChartKind::Bar {
                placement_stacked,
                group_explicit_stacks,
                ..
            }
            | crate::ir::ChartKind::Mixed {
                placement_stacked,
                group_explicit_stacks,
                ..
            } => {
                if placement_stacked {
                    Self::AllIds
                } else if group_explicit_stacks {
                    Self::ExplicitIds
                } else {
                    Self::Separate
                }
            }
            _ => Self::Separate,
        }
    }
}

/// Whether bars share slots by Chart.js rules (`group_explicit_stacks`). Chart.js paints
/// datasets last to first, so overlapping bars in a shared slot keep the first on top.
pub(crate) fn chartjs_shared_slots(kind: &crate::ir::ChartKind) -> bool {
    matches!(
        kind,
        crate::ir::ChartKind::Bar {
            group_explicit_stacks: true,
            ..
        } | crate::ir::ChartKind::Mixed {
            group_explicit_stacks: true,
            ..
        }
    )
}

/// Whether bars of a chart can overlap each other within a category: they share Chart.js
/// stack slots, a `grouped: false` dataset fills the whole category, or a `skipNull` dataset
/// takes a wider slot than its neighbours. Chart.js paints
/// datasets last to first, so there the first dataset ends on top.
pub(crate) fn bars_may_overlap(spec: &ChartSpec) -> bool {
    chartjs_shared_slots(&spec.kind)
        // With `stacked: false` on the index scale, bars naming one stack id still share
        // the first such bar's slot.
        || separate_slots_share_ids(spec)
        // Bars on index scales of their own may share slots whatever `x_axis` says.
        || spec.index_axes.is_some()
        || spec.series.iter().any(|series| {
            series.series_type == crate::ir::SeriesType::Bar
                && series
                    .bar_geometry
                    .is_some_and(|geometry| geometry.ungrouped || geometry.skip_null)
        })
}

/// Whether two slot-taking bars of a Chart.js chart whose index scale sets `stacked: false`
/// name the same stack id ([`BarSlotMode::Separate`]).
fn separate_slots_share_ids(spec: &ChartSpec) -> bool {
    if !matches!(
        spec.kind,
        crate::ir::ChartKind::Bar { .. } | crate::ir::ChartKind::Mixed { .. }
    ) || BarSlotMode::of(&spec.kind) != BarSlotMode::Separate
    {
        return false;
    }
    let mut seen = std::collections::HashSet::new();
    spec.series
        .iter()
        .filter(|series| takes_bar_slot(series))
        .filter_map(|series| series.stack.as_deref())
        .any(|stack| !seen.insert(stack))
}

/// Maps each bar's raw stack id to a slot, in order, and returns the slot count. Chart.js
/// places bars by stack id on the shared index scale whatever their value axis, and sums
/// them per value scale.
pub(crate) fn bar_slot_indices<'a>(
    stacks: impl IntoIterator<Item = Option<&'a str>>,
    mode: BarSlotMode,
) -> (Vec<usize>, usize) {
    let mut known: std::collections::HashMap<Option<&str>, usize> =
        std::collections::HashMap::new();
    let mut slot_count = 0;
    let indices = stacks
        .into_iter()
        .map(|stack| {
            if mode == BarSlotMode::Separate {
                let slot = slot_count;
                slot_count += 1;
                return match stack {
                    Some(_) => *known.entry(stack).or_insert(slot),
                    None => slot,
                };
            }
            let shares = mode == BarSlotMode::AllIds || stack.is_some();
            if shares {
                if let Some(&slot) = known.get(&stack) {
                    return slot;
                }
                known.insert(stack, slot_count);
            }
            slot_count += 1;
            slot_count - 1
        })
        .collect();
    (indices, slot_count)
}

/// Whether a series takes a slot among the bars of its category (Chart.js `_getStacks`
/// reads only bar datasets with `grouped` left on).
fn takes_bar_slot(series: &crate::ir::Series) -> bool {
    series.series_type == crate::ir::SeriesType::Bar
        && !series
            .bar_geometry
            .is_some_and(|geometry| geometry.ungrouped)
}

/// Bar slots for the series of a bar chart.
pub(crate) fn stack_placement_indices(
    series: &[crate::ir::Series],
    mode: BarSlotMode,
) -> (Vec<usize>, usize) {
    // Chart.js places only the grouped bar datasets in slots (`_getStacks`); a line dataset
    // of a mixed chart takes none (its entry stays 0 and is never used for placement).
    let bars: Vec<usize> = (0..series.len())
        .filter(|&index| takes_bar_slot(&series[index]))
        .collect();
    let (slots, count) = bar_slot_indices(
        bars.iter().map(|&index| series[index].stack.as_deref()),
        mode,
    );
    let mut placement = vec![0; series.len()];
    for (&index, slot) in bars.iter().zip(slots) {
        placement[index] = slot;
    }
    (placement, count)
}

/// Bar slots of `bars` (series indices) by stack id, as [`stack_placement_indices`] does,
/// with each index scale's bars apart: Chart.js counts the stacks of a bar's own index
/// scale, splits the category into that many times the number of index scales the datasets
/// name (`_getAxisCount`), and moves the bar on by its scale's place among them. Returns
/// each series' `(slot, slot count)`; entries of other series are `(0, 1)`.
fn scale_grouped_slots(spec: &ChartSpec, bars: &[usize], mode: BarSlotMode) -> Vec<(usize, usize)> {
    let scale_count = spec
        .index_axes
        .as_ref()
        .map_or(1, |axes| axes.dataset_scale_count.max(1));
    let slot_stacked = spec
        .index_axes
        .as_ref()
        .map(|axes| axes.slot_stacked.as_slice());
    let mut slots = vec![(0, 1); spec.series.len()];
    let mut scales: Vec<usize> = bars
        .iter()
        .map(|&index| spec.series[index].index_scale)
        .collect();
    scales.sort_unstable();
    scales.dedup();
    for scale in scales {
        let group: Vec<usize> = bars
            .iter()
            .copied()
            .filter(|&index| spec.series[index].index_scale == scale)
            .collect();
        let (group_slots, count) = bar_slot_indices(
            group
                .iter()
                .map(|&index| spec.series[index].stack.as_deref()),
            // Chart.js `_getStacks` reads the `stacked` option of the bar's own index
            // scale.
            match slot_stacked.map(|stacked| stacked.get(scale).copied().flatten()) {
                None => mode,
                Some(Some(true)) => BarSlotMode::AllIds,
                Some(Some(false)) => BarSlotMode::Separate,
                Some(None) => BarSlotMode::ExplicitIds,
            },
        );
        let count = count.max(1) * scale_count;
        for (&index, slot) in group.iter().zip(group_slots) {
            slots[index] = (slot + spec.series[index].index_scale, count);
        }
    }
    slots
}

/// Whether bars take their slots per index scale (Chart.js `_getAxisCount` and the
/// `stacked` option of each bar's own scale).
fn slots_per_index_scale(spec: &ChartSpec) -> bool {
    spec.index_axes.is_some()
}

/// Each bar's slot within its category band (Chart.js `_calculateBarIndexPixels`).
pub(crate) struct BarSlots {
    placement: Vec<usize>,
    count: usize,
    /// With bars on several index scales: each series' `(slot, slot count)`.
    by_scale: Option<Vec<(usize, usize)>>,
    /// With any `skipNull` dataset: per category, each series' `(slot, slot count)` among
    /// the bars that have a value there, computed once.
    skip_null: Option<Vec<Vec<(usize, usize)>>>,
}

impl BarSlots {
    pub(crate) fn of(spec: &ChartSpec) -> Self {
        let mode = BarSlotMode::of(&spec.kind);
        let (placement, count) = stack_placement_indices(&spec.series, mode);
        let any_skip_null = spec.series.iter().any(|series| {
            takes_bar_slot(series)
                && series
                    .bar_geometry
                    .is_some_and(|geometry| geometry.skip_null)
        });
        let skip_null = any_skip_null.then(|| {
            let categories = spec
                .series
                .iter()
                .map(|series| series.values.len())
                .max()
                .unwrap_or(0)
                // The layouts draw only the labelled categories.
                .min(spec.categories.len());
            (0..categories)
                .map(|category| Self::filtered(spec, mode, category))
                .collect()
        });
        let by_scale = slots_per_index_scale(spec).then(|| {
            let bars: Vec<usize> = (0..spec.series.len())
                .filter(|&index| takes_bar_slot(&spec.series[index]))
                .collect();
            scale_grouped_slots(spec, &bars, mode)
        });
        Self {
            placement,
            count,
            by_scale,
            skip_null,
        }
    }

    /// Chart.js `skipNull` slots at `category`: the datasets whose value there is null or
    /// NaN take none. A series without a value keeps the last slot.
    fn filtered(spec: &ChartSpec, mode: BarSlotMode, category: usize) -> Vec<(usize, usize)> {
        let bars: Vec<usize> = (0..spec.series.len())
            .filter(|&index| {
                let other = &spec.series[index];
                takes_bar_slot(other)
                    && other
                        .values
                        .get(category)
                        .is_some_and(|value| !value.is_nan())
            })
            .collect();
        if slots_per_index_scale(spec) {
            let mut placement = scale_grouped_slots(spec, &bars, mode);
            // A series without a value takes the last slot of its scale's stacks.
            let scale_count = spec
                .index_axes
                .as_ref()
                .map_or(1, |axes| axes.dataset_scale_count.max(1));
            let shown = placement.clone();
            for (index, entry) in placement.iter_mut().enumerate() {
                if bars.contains(&index) {
                    continue;
                }
                let scale = spec.series[index].index_scale;
                let count = bars
                    .iter()
                    .find(|&&other| spec.series[other].index_scale == scale)
                    .map_or(scale_count, |&other| shown[other].1);
                *entry = (count / scale_count - 1 + scale, count);
            }
            return placement;
        }
        let (slots, count) = bar_slot_indices(
            bars.iter()
                .map(|&index| spec.series[index].stack.as_deref()),
            mode,
        );
        let mut placement = vec![(count.saturating_sub(1), count.max(1)); spec.series.len()];
        for (&index, slot) in bars.iter().zip(slots) {
            placement[index] = (slot, count.max(1));
        }
        placement
    }

    /// `(slot, slot count)` of bar `series` at `category`. An ungrouped bar fills the whole
    /// category (one slot); with `skipNull` only the bars with a value there take slots.
    pub(crate) fn at(&self, spec: &ChartSpec, series: usize, category: usize) -> (usize, usize) {
        let geometry = spec.series[series].bar_geometry.unwrap_or_default();
        if geometry.ungrouped {
            return (0, 1);
        }
        if geometry.skip_null
            && let Some(slots) = self
                .skip_null
                .as_ref()
                .and_then(|categories| categories.get(category))
        {
            return slots[series];
        }
        if let Some(slots) = &self.by_scale {
            return slots[series];
        }
        (self.placement[series], self.count.max(1))
    }
}

/// Cartesian 線形軸の自動 domain に hard min/max、suggested、beginAtZero を適用する。
/// 明示 min/max はその側の自動調整より優先し、反対側はデータから引き続き決める。
pub(crate) fn resolve_axis_domain(axis: &AxisSpec, data_min: f64, data_max: f64) -> (f64, f64) {
    let hard_min = axis.min.filter(|v| v.is_finite());
    let hard_max = axis.max.filter(|v| v.is_finite());
    let min_is_hard = hard_min.is_some();
    let max_is_hard = hard_max.is_some();

    // データなしでは suggested を初期値にする。hard 側が指定されていればそちらを使う。
    let mut lo = hard_min.unwrap_or_else(|| {
        if data_min.is_finite() {
            data_min
        } else {
            axis.suggested_min.filter(|v| v.is_finite()).unwrap_or(0.0)
        }
    });
    let mut hi = hard_max.unwrap_or_else(|| {
        if data_max.is_finite() {
            data_max
        } else {
            axis.suggested_max
                .filter(|v| v.is_finite())
                .unwrap_or(if lo == 0.0 { 1.0 } else { lo + 1.0 })
        }
    });

    // suggested と beginAtZero は hard 指定の無い側だけを動かす。
    if !min_is_hard {
        if let Some(s) = axis.suggested_min
            && s.is_finite()
            && s < lo
        {
            lo = s;
        }
        if axis.begin_at_zero {
            lo = lo.min(0.0);
        }
    }
    if !max_is_hard {
        if let Some(s) = axis.suggested_max
            && s.is_finite()
            && s > hi
        {
            hi = s;
        }
        if axis.begin_at_zero {
            hi = hi.max(0.0);
        }
    }

    if hi == lo
        && axis
            .ticks
            .vega
            .is_some_and(|vega| matches!(vega.curve, crate::ir::VegaScaleCurve::Log { .. }))
    {
        // `vega_log_ticks` opens it.
        return (lo, hi);
    }
    if hi <= lo {
        if min_is_hard || max_is_hard {
            // hard と自動側が交差したら hard 端を維持して自動端を 5% 開く。
            // 両側 hard が矛盾する場合も決定的に min を優先し、描画 domain を有効にする。
            let anchor = hard_min.or(hard_max).unwrap_or(lo);
            let step = if anchor == 0.0 {
                1.0
            } else {
                (anchor.abs() * 0.05).max(anchor.abs().max(1.0) * f64::EPSILON * 4.0)
            };
            if min_is_hard {
                let upper = anchor + step;
                if upper.is_finite() && upper > anchor {
                    hi = upper;
                }
            } else {
                let lower = anchor - step;
                if lower.is_finite() && lower < anchor {
                    lo = lower;
                }
            }
        } else {
            // hard 制約のない縮退 domain は既存の挙動を保つ。
            hi = lo + 1.0;
        }
    }
    add_axis_grace(axis, lo, hi)
}

/// Chart.js builds a graced scale's ticks over the graced range, but the scale still spans
/// the data limits (`_setMinAndMaxByKey` only widens). `ungraced` gives the domain of `axis`
/// without grace; the scale widens to it, without new ticks, where a negative grace left it
/// short.
pub(crate) fn span_ungraced_range(
    mut ticks: NiceTicks,
    axis: &AxisSpec,
    ungraced: impl FnOnce(&AxisSpec) -> (f64, f64),
) -> NiceTicks {
    if axis.ticks.grace.is_none() || axis.scale_kind != ScaleKind::Linear {
        return ticks;
    }
    let mut plain = axis.clone();
    plain.ticks.grace = None;
    let (lo, hi) = ungraced(&plain);
    if lo.is_finite() && lo < ticks.min {
        ticks.min = lo;
    }
    if hi.is_finite() && hi > ticks.max {
        ticks.max = hi;
    }
    ticks
}

/// Chart.js `_addGrace`: widens a linear scale's range by `grace` on each side an explicit
/// `min` / `max` does not fix. The lower end always moves down by the grace's size, the
/// upper end moves by its signed value, and a zero end stays put under `beginAtZero`.
fn add_axis_grace(axis: &AxisSpec, lo: f64, hi: f64) -> (f64, f64) {
    if axis.scale_kind != ScaleKind::Linear {
        return (lo, hi);
    }
    add_grace(
        axis.ticks.grace,
        axis.begin_at_zero,
        (axis.min, axis.max),
        lo,
        hi,
    )
}

/// Chart.js `_addGrace` on the range `lo..=hi` of a linear or radial linear scale whose
/// user bounds are `bounds` (see [`add_axis_grace`]).
pub(crate) fn add_grace(
    grace: Option<crate::ir::AxisGrace>,
    begin_at_zero: bool,
    bounds: (Option<f64>, Option<f64>),
    lo: f64,
    hi: f64,
) -> (f64, f64) {
    let Some(grace) = grace else {
        return (lo, hi);
    };
    let change = match grace {
        crate::ir::AxisGrace::Value(value) => value,
        crate::ir::AxisGrace::Percent(percent) => percent / 100.0 * ((hi - lo) / 2.0),
    };
    if !change.is_finite() {
        return (lo, hi);
    }
    let keep_zero = |value: f64, add: f64| {
        if begin_at_zero && value == 0.0 {
            0.0
        } else {
            value + add
        }
    };
    let new_lo = if bounds.0.is_some_and(f64::is_finite) {
        lo
    } else {
        keep_zero(lo, -change.abs())
    };
    // A negative grace can bring the top below the data: ticks are built over that range,
    // and `span_ungraced_range` widens the scale back over the data afterwards.
    let new_hi = if bounds.1.is_some_and(f64::is_finite) {
        hi
    } else {
        keep_zero(hi, change)
    };
    if new_lo.is_finite() && new_hi.is_finite() && new_hi > new_lo {
        (new_lo, new_hi)
    } else {
        (lo, hi)
    }
}

/// nice tick の外側丸めを、Chart.js の明示 `min` / `max` で固定する。
/// hard endpoint は目盛列にも含め、固定 domain と軸ラベルの範囲を一致させる。
pub(crate) fn apply_hard_axis_bounds(ticks: NiceTicks, axis: &AxisSpec) -> NiceTicks {
    apply_hard_bounds(ticks, axis.min, axis.max, &axis.ticks)
}

/// [`apply_hard_axis_bounds`] for a scale given by its bounds and tick options.
pub(crate) fn apply_hard_bounds(
    mut ticks: NiceTicks,
    min: Option<f64>,
    max: Option<f64>,
    options: &crate::ir::AxisTickOptions,
) -> NiceTicks {
    // The domain of a Vega scale starts from its bounds and may still grow from there.
    if options.vega.is_some() {
        return ticks;
    }
    let hard_min = min.filter(|v| v.is_finite());
    let hard_max = max.filter(|v| v.is_finite() && hard_min.is_none_or(|min| *v > min));
    if let Some(min) = hard_min {
        ticks.min = min;
    }
    if let Some(max) = hard_max {
        ticks.max = max;
    }
    ticks
        .ticks
        .retain(|&tick| tick >= ticks.min && tick <= ticks.max);
    let single_count_tick =
        (options.count == Some(1) && ticks.ticks.len() == 1) || options.omit_bound_ticks;
    if let Some(min) = hard_min
        && !ticks.ticks.contains(&min)
        && !single_count_tick
    {
        ticks.ticks.push(min);
    }
    if let Some(max) = hard_max
        && !ticks.ticks.contains(&max)
        && !single_count_tick
    {
        ticks.ticks.push(max);
    }
    ticks.ticks.sort_by(f64::total_cmp);
    ticks.ticks.dedup_by(|left, right| *left == *right);
    if options.count.is_none()
        && let Some(configured_limit) = options.max_ticks_limit
    {
        let limit = configured_limit.clamp(2, crate::scale::MAX_TICK_INTERVALS + 1);
        if ticks.ticks.len() > limit {
            let source = std::mem::take(&mut ticks.ticks);
            let last = source.len() - 1;
            ticks.ticks = (0..limit)
                .map(|index| (index * last + (limit - 1) / 2) / (limit - 1))
                .map(|index| source[index])
                .collect();
            if ticks.ticks.len() >= 2 {
                ticks.step = ticks.ticks[1] - ticks.ticks[0];
            }
        }
    }
    ticks
}

/// options.scales.{x,y}.ticks を適用した線形軸目盛り。
pub(crate) fn configured_axis_ticks(
    domain_min: f64,
    domain_max: f64,
    axis: &AxisSpec,
) -> NiceTicks {
    let ticks =
        crate::scale::configured_ticks(domain_min, domain_max, &axis.ticks, axis.min, axis.max);
    apply_hard_axis_bounds(ticks, axis)
}

/// Chart.js `autoSkip` on a vertical logarithmic axis of `length` px: labels are one line
/// high plus `autoSkipPadding` apart.
pub(crate) fn chartjs_log_vertical_skip(
    spec: &ChartSpec,
    axis: &AxisSpec,
    mut ticks: NiceTicks,
    mut minor: Vec<f64>,
    length: f64,
) -> (NiceTicks, Vec<f64>) {
    let layout = axis.ticks.label_layout.unwrap_or_default();
    if axis.scale_kind == ScaleKind::Logarithmic
        && !axis.ticks.vega_guides
        && layout.auto_skip
        && !axis.ticks.hide_labels
    {
        let size = tick_label_font(spec, axis) * CHARTJS_LINE_HEIGHT + layout.auto_skip_padding;
        crate::scale::chartjs_log_auto_skip_with_majors(
            &mut ticks,
            &mut minor,
            length,
            spec.height,
            size,
            axis.ticks.auto_skip_limit,
            axis.ticks.reverse,
            !axis.ticks.major_disabled,
        );
    }
    (ticks, minor)
}

/// Chart.js `autoSkip` on a horizontal logarithmic axis of `length` px: unrotated labels
/// are their widest width plus `autoSkipPadding` apart.
pub(crate) fn chartjs_log_horizontal_skip(
    spec: &ChartSpec,
    axis: &AxisSpec,
    mut ticks: NiceTicks,
    mut minor: Vec<f64>,
    length: f64,
    m: &TextMeasurer,
) -> (NiceTicks, Vec<f64>) {
    let layout = axis.ticks.label_layout.unwrap_or_default();
    if axis.scale_kind == ScaleKind::Logarithmic
        && !axis.ticks.vega_guides
        && layout.auto_skip
        && !axis.ticks.hide_labels
    {
        let font = tick_label_font(spec, axis);
        let labels: Vec<String> = ticks
            .ticks
            .iter()
            .map(|&tick| format_axis_tick(axis, &ticks, tick))
            .collect();
        let widest = widest_label_width(m, labels.iter().map(String::as_str), font);
        crate::scale::chartjs_log_auto_skip_with_majors(
            &mut ticks,
            &mut minor,
            length,
            spec.width,
            widest + layout.auto_skip_padding,
            axis.ticks.auto_skip_limit,
            axis.ticks.reverse,
            !axis.ticks.major_disabled,
        );
    }
    (ticks, minor)
}

/// 数値軸の目盛ラベル。対数軸は Chart.js の numeric formatter、線形軸は ticks.format を使う。
/// A Vega axis writes its `ticks` with the decimals their step needs.
pub(crate) fn format_axis_tick(axis: &AxisSpec, ticks: &NiceTicks, tick: f64) -> String {
    if let Some(label) = crate::scale::vega_log_label(ticks, &axis.ticks, tick, false) {
        return label;
    }
    if axis.scale_kind == ScaleKind::Logarithmic {
        let format = axis.ticks.format.as_ref();
        if ticks.step <= 0.0 {
            // A domain the Chart.js generator can't walk falls back to decade ticks
            // without a label delta.
            return match format {
                Some(format) => crate::num::fmt_axis_tick(tick, Some(format)),
                None => crate::num::fmt_num_log(tick),
            };
        }
        crate::num::fmt_chartjs_numeric_with_format(
            tick,
            ticks.step,
            ticks.min.abs().max(ticks.max.abs()),
            format,
        )
    } else if let Some(step) = crate::scale::vega_label_step(ticks, &axis.ticks) {
        let max = ticks.min.abs().max(ticks.max.abs());
        let format = axis.ticks.format.as_ref();
        match format.and_then(|format| format.d3.as_ref()) {
            Some(format) => format.for_span(step, max),
            None => crate::d3format::NumberFormat::axis_default().for_span(step, max),
        }
        .format(tick)
    } else if let (None, [first, .., last]) = (axis.ticks.vega, ticks.ticks.as_slice()) {
        // Chart.js `Ticks.formatters.numeric`: as many decimals as the spacing of the tick
        // values needs (`calculateDelta` takes ticks[2] - ticks[1] past 3 ticks, with its
        // float error), so a 0.5 step labels 1 as "1.0". A reversed scale lists its ticks
        // backwards, and the float error of the pair it takes can change the digits.
        let values = &ticks.ticks;
        let n = values.len();
        let delta = if n > 3 && axis.ticks.reverse {
            values[n - 3] - values[n - 2]
        } else if n > 3 {
            values[2] - values[1]
        } else if axis.ticks.reverse {
            values[n - 2] - values[n - 1]
        } else {
            values[1] - values[0]
        };
        crate::num::fmt_chartjs_numeric_with_format(
            tick,
            delta,
            first.abs().max(last.abs()),
            axis.ticks.format.as_ref(),
        )
    } else if axis.ticks.vega.is_none() && ticks.ticks.len() == 1 {
        // One tick: `delta` is the value itself, and no notation is picked.
        crate::num::fmt_chartjs_numeric_with_format(tick, tick, 1.0, axis.ticks.format.as_ref())
    } else {
        crate::num::fmt_axis_tick(tick, axis.ticks.format.as_ref())
    }
}

pub(crate) fn axis_temporal_tick_label(
    axis: &AxisSpec,
    ticks: &NiceTicks,
    temporal_ticks: &[TemporalTick],
    index: usize,
    tick: f64,
) -> String {
    if !axis.ticks.point_labels.is_empty() {
        let index = tick.round();
        return if index >= 0.0 {
            axis.ticks
                .point_labels
                .get(index as usize)
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };
    }
    if is_temporal_scale(axis) {
        temporal_ticks
            .get(index)
            .map(|tick| tick.label.clone())
            .unwrap_or_else(|| format_axis_tick(axis, ticks, tick))
    } else {
        format_axis_tick(axis, ticks, tick)
    }
}

/// 値が線形/対数軸の可視 domain 内にあるかを返す。
pub(crate) fn axis_value_in_bounds(value: f64, ticks: &NiceTicks) -> bool {
    let open = ticks.overflow != crate::scale::Overflow::Cut;
    value.is_finite() && (open || value >= ticks.min && value <= ticks.max)
}

/// Returns whether the value interval intersects the visible axis domain before clipping.
pub(crate) fn axis_interval_intersects_range(start: f64, end: f64, ticks: &NiceTicks) -> bool {
    !start.is_nan() && !end.is_nan() && start.min(end) <= ticks.max && start.max(end) >= ticks.min
}

/// 範囲外の値を軸端へ制限し、描画座標がプロット領域から出ないようにする。
/// Vega marks leave the view instead.
pub(crate) fn clip_axis_value(value: f64, ticks: &NiceTicks) -> f64 {
    match ticks.overflow {
        crate::scale::Overflow::Cut => value.clamp(ticks.min, ticks.max),
        _ => value,
    }
}

/// [`clip_axis_value`] of the value where a bar or area starts.
pub(crate) fn clip_base_value(value: f64, ticks: &NiceTicks) -> f64 {
    match ticks.overflow {
        crate::scale::Overflow::Shown { base } if value == 0.0 => base,
        _ => clip_axis_value(value, ticks),
    }
}

/// 対数軸専用のドメイン計算。線形版(上の `value_domain` 本体)と異なる点:
/// `begin_at_zero` は「0 をドメインに含める」という線形の意味では効かない(0 は
/// 対数軸に存在しえない)が、chart.js 実機で確認した通り、代わりに domain_min を
/// 最小正値の "decade floor"(10^floor(log10(min_positive)))へ切り下げる効果を
/// 持つ(`crate::scale::is_exact_decade_boundary` 参照。床がちょうど min_positive
/// 自身と一致する — 例えば min_positive がすでに 10^n の — 場合は、その値の
/// バー/点が軸の床と重なって高さ0になるのを避けるため、さらにもう1桁下げる)。
/// 0 は最小正値の1桁下に置換してドメインへ含め、負値は通常の有限値フィルタで
/// 自然に除外される。
/// `suggested_min`/`suggested_max` は正の値のみ尊重する。
/// 正の `min`/`max` は hard bound として指定側を固定し、suggested やデータによる
/// 拡張より優先する。非正の hard bound は対数軸で使えないため無視する。
///
/// `ChartKind::Bar { value_stacked: true, .. }`、`ChartKind::Line { stacked: true }`、
/// `ChartKind::Mixed { value_stacked: true, .. }` は
/// カテゴリ・stack ID ごとに正の値を合算して domain 上限へ含める。対数軸では非正値を
/// 写像できないため積み上げの合計にも含めない。
fn log_value_domain(spec: &ChartSpec, axis: &AxisSpec, value_axis: usize) -> (f64, f64) {
    let mut min_positive = f64::INFINITY;
    let mut max_positive = f64::NEG_INFINITY;
    let mut has_zero = false;
    let is_stacked = matches!(
        spec.kind,
        crate::ir::ChartKind::Bar {
            value_stacked: true,
            ..
        } | crate::ir::ChartKind::Line { stacked: true, .. }
            | crate::ir::ChartKind::Mixed {
                value_stacked: true,
                ..
            }
    );
    let (series_groups, group_count) = stack_group_indices(spec);
    let mut positive_stack_sums = if is_stacked {
        vec![vec![0.0_f64; spec.categories.len()]; group_count]
    } else {
        Vec::new()
    };
    for (series_index, s) in spec.series.iter().enumerate() {
        if s.value_axis != value_axis {
            continue;
        }
        for (index, &v) in s.values.iter().enumerate() {
            if !v.is_finite() || !s.in_value_domain(index) {
                continue;
            }
            if v == 0.0 {
                has_zero = true;
                continue;
            }
            if v > 0.0 {
                if v < min_positive {
                    min_positive = v;
                }
                if v > max_positive {
                    max_positive = v;
                }
                // A mixed chart stacks only the datasets its scale stacks (`isStacked`).
                let stacks = !matches!(spec.kind, crate::ir::ChartKind::Mixed { .. })
                    || spec.series_value_stacked(s);
                if let Some(sum) = positive_stack_sums
                    .get_mut(series_groups[series_index])
                    .filter(|_| stacks)
                    .and_then(|sums| sums.get_mut(s.category_of(index)))
                {
                    // 正のスタック合計を有限に保つ。極端な IR 入力で加算が overflow
                    // した場合は、有限 f64 の最大値で飽和させる。
                    *sum = if *sum > f64::MAX - v {
                        f64::MAX
                    } else {
                        *sum + v
                    };
                }
            }
            // v < 0.0 は対数軸に写像できないため、ドメインから除外する。
        }
        // A floating bar's start also bounds the range (`_custom.min` / `max`).
        for (index, &end) in s.values.iter().enumerate() {
            if !s.in_value_domain(index) {
                continue;
            }
            match s.bar_start(index) {
                Some(start) if end.is_finite() && start > 0.0 => {
                    min_positive = min_positive.min(start);
                    max_positive = max_positive.max(start);
                }
                Some(start) if end.is_finite() && start == 0.0 => has_zero = true,
                _ => {}
            }
        }
    }
    // chartjs-chart-financial: a dataset with fewer than two data adds `0..1`.
    if spec
        .series
        .iter()
        .any(|s| s.value_axis == value_axis && s.financial_placeholder_range())
    {
        // Its `min: 0` skips `LogarithmicScale.parse`, so `_zero` stays unset and
        // `handleTickRangeOptions` puts the minimum a decade below the maximum's.
        max_positive = max_positive.max(1.0);
        min_positive = 10f64.powf(max_positive.log10().floor() - 1.0);
    }
    if is_stacked {
        for sums in positive_stack_sums {
            for sum in sums {
                if sum > max_positive {
                    max_positive = sum;
                }
            }
        }
    }

    log_axis_domain_from_extrema(axis, min_positive, max_positive, has_zero)
}

/// 対数軸のデータ極値と `AxisSpec` から domain を解決する。
/// `min_positive` / `max_positive` が有限でない場合は正のデータが無いものとして扱う。
pub(crate) fn log_axis_domain_from_extrema(
    axis: &AxisSpec,
    min_positive: f64,
    max_positive: f64,
    has_zero: bool,
) -> (f64, f64) {
    let hard_min = axis.min.filter(|s| s.is_finite() && *s > 0.0);
    let hard_max = axis.max.filter(|s| s.is_finite() && *s > 0.0);
    let (mut domain_min, mut domain_max) = if !min_positive.is_finite() || !max_positive.is_finite()
    {
        // 正データが1つもない(空 / 0 のみ / 負のみ)。正の hard min/max があれば
        // suggested より優先し、なければ正の suggested を初期シードにする。
        // begin_at_zero は対数軸では無関係(0 はドメインに含められない)。下の suggested
        // 適用ブロックを素通りしないよう、ここで早期 return せず通常経路に合流させる。
        //
        // 実機バグ回帰テスト: 以前は片方だけ指定された場合の既定値が固定 1.0/10.0
        // だったため、suggested_max だけがサブユニット(例: 0.01)で指定されても
        // 固定の lo=1.0 と比較され「hi <= lo」に落ちて lo*10.0=10.0 に潰れ、
        // 明示的に設定した軸オプションが完全に無視されていた(PR #144 の自動
        // レビューで指摘)。min/suggested_min のみ指定時は hi=lo*10、max/suggested_max
        // のみ指定時は lo=hi/10 と、常に「指定された側」を基準に対辺を導出する。
        let lo = hard_min.or_else(|| axis.suggested_min.filter(|s| s.is_finite() && *s > 0.0));
        let hi = hard_max.or_else(|| axis.suggested_max.filter(|s| s.is_finite() && *s > 0.0));
        match (lo, hi) {
            (Some(lo), Some(hi)) if hi > lo => (lo, hi),
            (Some(lo), Some(_)) if hard_min.is_some() => {
                // hard min は維持し、矛盾する hard max / suggestion より上へ開く。
                (lo, (lo * 10.0).min(f64::MAX))
            }
            (Some(_), Some(hi)) if hard_max.is_some() => {
                // hard max は維持し、矛盾する suggestion より下へ開く。
                let below = hi / 10.0;
                if below.is_finite() && below > 0.0 {
                    (below, hi)
                } else {
                    (hi, (hi * 10.0).min(f64::MAX))
                }
            }
            // 両方指定されているが hi <= lo(不正な指定)の場合は lo を基準にする。
            (Some(lo), _) => (lo, (lo * 10.0).min(f64::MAX)),
            (None, Some(hi)) => {
                let below = hi / 10.0;
                if below.is_finite() && below > 0.0 {
                    (below, hi)
                } else {
                    (hi, hi * 10.0)
                }
            }
            (None, None) => (1.0, 10.0),
        }
    } else {
        // min_positive を1桁下げる(min_positive/10)、ただし非正規化数(subnormal)
        // 近傍で 0.0 へアンダーフローする場合は下げず min_positive のまま使う
        // (「対数ドメインの下端は正」という不変条件の防御。実用上あり得ない極小
        // データだが、パニックにも 0 除算的な誤ったドメインにもしないため)。
        let decade_below = || {
            let d = min_positive / 10.0;
            if d.is_finite() && d > 0.0 {
                d
            } else {
                min_positive
            }
        };
        let automatic_min = if has_zero {
            // データに 0 が含まれる場合は begin_at_zero の値によらず常に1桁下げる
            // (chart.js 実測で確認済み: beginAtZero:false でも 0 混在データの min は
            // 変わらない)。
            decade_below()
        } else if axis.begin_at_zero {
            // chart.js 実測(tools/ で node chart.js 実行し、40/80/11/5/2/10/100/999/12/99
            // 等の多数の値で確認): beginAtZero:true の対数軸は、min_positive の
            // "decade floor"(10^floor(log10(min_positive)))に常にドメイン下端を
            // 切り下げる。ちょうど decade 境界(min_positive 自身が 10^n)のときは
            // その切り下げが no-op になってしまう(床が自分自身と一致する)ため、
            // さらにもう1 decade 下げる。
            //
            // ピクセル写像は `log_ticks_within(domain_min, domain_max)` が返す
            // tight ドメインをそのまま使う(P1 修正済み、common.rs::compute() の
            // ValueScale::Log 構築部参照)ため、ここで求めた domain_min の値が
            // そのまま軸の描画上の床になる。この関数がまだ log_ticks の decade
            // 外側丸めに依存していた頃は、非境界値(例: 40)を切り下げなくても
            // log_ticks 自身が同じ丸めを暗黙に行っていたため見た目に差が出ず、
            // 一時的にこの一般規則を「境界のときだけ」に縮小していたが、tight
            // ドメイン化により log_ticks 側の暗黙の丸めが無くなったため、
            // この一般規則を明示的に適用しないと非境界の最小値バーの高さが
            // 0 になって消えてしまう(実機で再現・確認済み)。
            let exp = min_positive.log10().floor();
            let decade_floor = 10f64.powf(exp);
            if crate::scale::is_exact_decade_boundary(min_positive) {
                let one_more = decade_floor / 10.0;
                if one_more.is_finite() && one_more > 0.0 {
                    one_more
                } else {
                    decade_floor
                }
            } else if decade_floor.is_finite() && decade_floor > 0.0 && decade_floor < min_positive
            {
                decade_floor
            } else {
                // decade_floor の計算が破綻した極端な入力(非正規化数近傍等)への防御。
                min_positive
            }
        } else {
            min_positive
        };
        (
            hard_min.unwrap_or(automatic_min),
            hard_max.unwrap_or(max_positive),
        )
    };

    if hard_min.is_none()
        && let Some(s) = axis.suggested_min
        && s.is_finite()
        && s > 0.0
        && s < domain_min
    {
        domain_min = s;
    }
    if hard_max.is_none()
        && let Some(s) = axis.suggested_max
        && s.is_finite()
        && s > 0.0
        && s > domain_max
    {
        domain_max = s;
    }
    if domain_max <= domain_min {
        if hard_min.is_some() {
            // hard min は維持し、交差した自動側または矛盾した hard max を上へ開く。
            let expanded = domain_min * 10.0;
            domain_max = if expanded.is_finite() && expanded > domain_min {
                expanded
            } else {
                f64::MAX
            };
        } else if hard_max.is_some() {
            // hard max は維持し、交差した自動 min を1 decade 下へ開く。
            let lower = domain_max / 10.0;
            if lower.is_finite() && lower > 0.0 && lower < domain_max {
                domain_min = lower;
            }
        } else {
            // 下端×10 が overflow するか丸めで変化しない場合は、上端÷10 で下側へ広げる。
            // これにより単一の f64::MAX でも幅のある有限 domain になる。
            let expanded = domain_min * 10.0;
            if expanded.is_finite() && expanded > domain_min {
                domain_max = expanded;
            } else {
                let lower = domain_max / 10.0;
                if lower.is_finite() && lower > 0.0 && lower < domain_max {
                    domain_min = lower;
                } else {
                    // 既知の有限端点を維持する最終 fallback。
                    domain_max = f64::MAX;
                }
            }
        }
    }
    (domain_min, domain_max)
}

/// Text laid from an axis start edge toward its end edge may overflow either
/// side depending on its anchor. Returns `(before_start, after_end)`.
fn aligned_title_overflow(
    measured_extent: f64,
    plot_extent: f64,
    align: AxisTitleAlign,
) -> (f64, f64) {
    let excess = (measured_extent - plot_extent).max(0.0);
    match align {
        AxisTitleAlign::Start => (0.0, excess),
        AxisTitleAlign::End => (excess, 0.0),
        AxisTitleAlign::Center => (excess / 2.0, excess / 2.0),
    }
}

/// spec から y ドメイン(線形軸: begin_at_zero尊重。対数軸は `value_domain` 参照)・
/// nice_ticks・y軸ラベル幅・プロット領域・凡例帯を計算。
pub fn compute(spec: &ChartSpec, m: &TextMeasurer) -> Frame {
    // y ドメイン。
    let (domain_min, domain_max) = value_domain(spec, &spec.y_axis);
    let is_log = spec.y_axis.scale_kind == ScaleKind::Logarithmic;
    let y_temporal_ticks = if is_temporal_scale(&spec.y_axis) {
        temporal_axis_ticks(
            &spec.y_axis,
            domain_min as i64,
            domain_max as i64,
            spec.height,
        )
    } else {
        Vec::new()
    };
    let (mut ticks, minor_ticks) = if is_temporal_scale(&spec.y_axis) {
        (
            NiceTicks {
                min: domain_min,
                max: domain_max,
                step: 0.0,
                ticks: y_temporal_ticks
                    .iter()
                    .map(|tick| tick.unix_millis as f64)
                    .collect(),
                overflow: Default::default(),
            },
            Vec::new(),
        )
    } else if is_log {
        crate::scale::log_axis_ticks_oriented(
            domain_min,
            domain_max,
            spec.y_axis.min,
            spec.y_axis.max,
            spec.y_axis.ticks.reverse,
        )
    } else {
        (
            crate::scale::configured_ticks(
                domain_min,
                domain_max,
                &spec.y_axis.ticks,
                spec.y_axis.min,
                spec.y_axis.max,
            ),
            Vec::new(),
        )
    };
    if !is_log && !is_temporal_scale(&spec.y_axis) {
        ticks = apply_hard_axis_bounds(ticks, &spec.y_axis);
        ticks = span_ungraced_range(ticks, &spec.y_axis, |plain| value_domain(spec, plain));
    }

    // y 軸ラベル幅。対数軸は fmt_num_log を使う(幅の広いラベルでクリップさせない)。
    let y_tick_margin = outside_tick_margin(&spec.y_axis);
    let y_axis_w = value_axis_band_width(spec, &spec.y_axis, &ticks, &y_temporal_ticks, m);
    // Extra value axes (Chart.js multi-axis): ticks, band widths and placement. Each side
    // stacks its axes outwards in declaration order, the primary first.
    let extra_axes: Vec<(NiceTicks, Vec<f64>, f64)> = spec
        .value_axes
        .as_ref()
        .map(|axes| {
            axes.extra
                .iter()
                .enumerate()
                .map(|(k, extra)| {
                    let (ticks, minor) = extra_value_axis_ticks(spec, &extra.axis, k + 1);
                    let width = value_axis_band_width(spec, &extra.axis, &ticks, &[], m);
                    (ticks, minor, width)
                })
                .collect()
        })
        .unwrap_or_default();
    let primary_side = spec
        .value_axes
        .as_ref()
        .map_or(crate::ir::AxisSide::Left, |axes| axes.primary_side);
    let axis_sides: Vec<(crate::ir::AxisSide, f64)> = std::iter::once((primary_side, y_axis_w))
        .chain(
            spec.value_axes
                .iter()
                .flat_map(|axes| axes.extra.iter())
                .zip(&extra_axes)
                .map(|(extra, (_, _, width))| (extra.side, *width)),
        )
        .collect();
    let side_total = |side: crate::ir::AxisSide| -> f64 {
        axis_sides
            .iter()
            .filter(|(axis_side, _)| *axis_side == side)
            .map(|(_, width)| width)
            .sum()
    };
    let left_axes_w = side_total(crate::ir::AxisSide::Left);
    let right_axes_w = side_total(crate::ir::AxisSide::Right);

    // 凡例の有無。
    let legend = has_legend(spec);
    let legend_title = legend_title(spec);
    let legend_font = legend_label_font_size(&spec.legend_options, spec.theme.font_size);
    let chartjs_legend = (legend && spec.legend_options.chartjs.is_some()).then(|| {
        super::chartjs_legend::Placed::new(
            spec,
            super::chartjs_legend::series_entries(spec),
            m,
            spec.theme.font_size,
        )
    });
    let horizontal_legend_height = match &chartjs_legend {
        Some(placed) => placed.thickness(),
        None => legend_horizontal_band_height(
            &spec.legend_options,
            spec.theme.font_size,
            legend_title.is_some(),
        ),
    };

    // プロット領域。
    let title_band = if spec.title.is_some() {
        TITLE_BAND
    } else {
        0.0
    };
    let legend_top = if legend && spec.legend == LegendPos::Top {
        horizontal_legend_height
    } else {
        0.0
    };
    let legend_bottom = if legend && spec.legend == LegendPos::Bottom {
        horizontal_legend_height
    } else {
        0.0
    };
    // Left/Right の凡例帯幅(系列名から算出)。Top/Bottom 時は 0。
    let mut series_names: Vec<String> = spec.series.iter().map(|s| s.name.clone()).collect();
    series_names.extend(legend_title.map(str::to_owned));
    let vertical_band = || match &chartjs_legend {
        Some(placed) => placed.thickness(),
        None => {
            legend_band_width_vertical_styled(m, &series_names, legend_font, &spec.legend_options)
        }
    };
    let legend_left = if legend && spec.legend == LegendPos::Left {
        vertical_band()
    } else {
        0.0
    };
    let legend_right = if legend && spec.legend == LegendPos::Right {
        vertical_band()
    } else {
        0.0
    };
    // A Chart.js legend wraps into columns within the canvas height.
    let vertical_legend_height = if legend
        && chartjs_legend.is_none()
        && matches!(spec.legend, LegendPos::Left | LegendPos::Right)
    {
        let row_height = legend_vertical_row_height(&spec.legend_options, spec.theme.font_size);
        spec.series.len() as f64 * row_height
            + if legend_title.is_some() {
                legend_vertical_title_height(&spec.legend_options, spec.theme.font_size)
            } else {
                0.0
            }
    } else {
        0.0
    };
    let vertical_legend_overflow = ((vertical_legend_height - spec.height) / 2.0).max(0.0);
    let (rotated_y_title_top_overflow, rotated_y_title_bottom_overflow) =
        if matches!(spec.size_mode, SizeMode::PlotArea) {
            spec.y_axis
                .title
                .as_ref()
                .map(|title| {
                    let font = axis_title_font(spec, title);
                    // Rotated -90° text is laid from bottom (axis Start) to top
                    // (axis End), so physical top/bottom reverse the helper tuple.
                    let (bottom, top) = aligned_title_overflow(
                        axis_title_width(m, title, font),
                        spec.height,
                        title.align,
                    );
                    (top, bottom)
                })
                .unwrap_or((0.0, 0.0))
        } else {
            (0.0, 0.0)
        };
    let plot_area_top_overflow = vertical_legend_overflow.max(rotated_y_title_top_overflow);
    let plot_area_bottom_overflow = vertical_legend_overflow.max(rotated_y_title_bottom_overflow);
    let x_label_font = tick_label_font(spec, &spec.x_axis) as f32;
    let x_labels_shown = !spec.x_axis.ticks.hide_labels;
    // Share of the `index`-th of `count` x labels left of its tick (centred, or by Chart.js
    // `ticks.align`).
    let x_left_share = |index: usize, count: usize| {
        anchor_left_share(x_tick_label_anchor(&spec.x_axis, index, count))
    };
    // Room the first and last temporal tick labels need past the plot edges when the ticks
    // are laid out over `plot_width`. A display format can make them longer than the input
    // labels, and a narrower plot can pick a coarser unit with a longer format.
    // PlotArea の幅はこの時点で確定しているため、scene 寸法より先に temporal tick を
    // 作れる。端ラベルが中央寄せされても scene から切れないよう、その半幅を
    // 左側の最低 plot offset と右側の最低余白として使う。
    let temporal_edge_pads = |plot_width: f64| -> (f64, f64) {
        if !x_labels_shown {
            return (0.0, 0.0);
        }
        let XPositions::Temporal { unix_millis } = &spec.x_positions else {
            return (0.0, 0.0);
        };
        let (min, max) = x_temporal_domain(spec, unix_millis);
        let ticks = temporal_axis_ticks(&spec.x_axis, min, max, plot_width);
        let count = ticks.len();
        let left = ticks.first().map_or(0.0, |tick| {
            m.width(&tick.label, x_label_font) as f64 * x_left_share(0, count)
        });
        let right = ticks.last().map_or(0.0, |tick| {
            m.width(&tick.label, x_label_font) as f64 * (1.0 - x_left_share(count - 1, count))
        });
        (left, right)
    };
    let x_tick_margin = if matches!(spec.x_positions, XPositions::Temporal { .. }) {
        outside_tick_margin(&spec.x_axis)
    } else {
        0.0
    };
    let (plot_area_title_left_overflow, plot_area_title_right_overflow) =
        if matches!(spec.size_mode, SizeMode::PlotArea) {
            let chart_title_side_overflow = spec
                .title
                .as_ref()
                .map(|title| {
                    ((m.width(title, TITLE_FONT as f32) as f64 - spec.width) / 2.0).max(0.0)
                })
                .unwrap_or(0.0);
            let (x_title_left_overflow, x_title_right_overflow) = spec
                .x_axis
                .title
                .as_ref()
                .map(|title| {
                    let font = axis_title_font(spec, title);
                    aligned_title_overflow(
                        axis_title_width(m, title, font),
                        spec.width,
                        title.align,
                    )
                })
                .unwrap_or((0.0, 0.0));
            (
                chart_title_side_overflow.max(x_title_left_overflow),
                chart_title_side_overflow.max(x_title_right_overflow),
            )
        } else {
            (0.0, 0.0)
        };
    // line(edge-to-edge)では先頭/末尾の点が plot_left/plot_right に乗り、中央寄せの
    // x ラベルが点の外側へ半幅はみ出してキャンバス端でクリップされる。chart.js が
    // chartArea を edge ラベル半幅ぶん内側へ取るのと同様に edge 余白を確保する。
    // 末尾は常に内側化し、先頭は y 軸ラベル幅で足りなければ拡張する。
    // offset:true の line は bar 同様 band 中心配置でラベルがプロット内に収まるため、
    // 端余白は取らない(bar と同じ chartArea を使う)。
    let (edge_pad_left, edge_pad_right) =
        if matches!(spec.kind, ChartKind::Line { .. } | ChartKind::Trail)
            && spec.categories.len() > 1
            && !spec.x_axis.offset
            && x_labels_shown
        {
            let lf = x_label_font;
            let count = spec.categories.len();
            let width = |c: &String| m.width(c, lf) as f64;
            let first = spec
                .categories
                .first()
                .filter(|c| !c.is_empty())
                .map_or(0.0, |c| width(c) * x_left_share(0, count));
            let last = spec
                .categories
                .last()
                .filter(|c| !c.is_empty())
                .map_or(0.0, |c| width(c) * (1.0 - x_left_share(count - 1, count)));
            (first, last)
        } else {
            (0.0, 0.0)
        };
    // 狭い幅 + 長い端ラベルで edge 余白が利用可能幅を超えると plot_right <= plot_left に
    // 反転し line_x が壊れる。余白合計を利用可能幅で比例縮小し、最後に plot_right >= plot_left
    // を保証する。
    // X 軸タイトルがあれば、x カテゴリラベル帯の下側にさらにタイトル帯を確保して plot_bottom を上へ押し上げる。
    let x_title_h = x_axis_title_band(spec);
    let mut index_layout = IndexLayout::default();
    let (
        scene_width,
        scene_height,
        plot_left,
        plot_right,
        plot_top,
        plot_bottom,
        chartjs_x,
        chartjs_time,
        chartjs_linear,
    ) = match spec.size_mode {
        SizeMode::Canvas | SizeMode::VegaView => {
            // Right value axes give way before the plot's minimum width, as left ones do.
            let right_axes_w = right_axes_w.min(
                (spec.width
                    - 2.0 * outer_pad(spec)
                    - legend_left
                    - legend_right
                    - y_tick_margin
                    - super::bar::MIN_HORIZONTAL_PLOT_WIDTH)
                    .max(0.0),
            );
            let base_right = spec.width - outer_pad(spec) - legend_right - right_axes_w;
            // Very wide y labels (for example from an axis number format) give way first,
            // so the plot keeps a positive width on the canvas.
            let base_left = (outer_pad(spec) + left_axes_w + legend_left)
                .min(base_right - super::bar::MIN_HORIZONTAL_PLOT_WIDTH)
                .max(0.0);
            // Chart.js x labels may turn, skip and need room past the plot edges.
            let chartjs_time = chartjs_x_time(spec, m, base_right - base_left);
            let chartjs_linear = chartjs_x_linear(spec, m, base_right - base_left);
            let chartjs_x = chartjs_x_labels(spec, m, base_right - base_left)
                .or_else(|| chartjs_time.as_ref().map(|time| time.labels))
                .or_else(|| chartjs_linear.as_ref().map(|linear| linear.labels));
            let x_band = chartjs_x.map_or_else(|| x_label_band(spec), |labels| labels.band);
            // Extra index scales (Chart.js `scales.x2`): their boxes, in declaration order
            // with `x_axis` among them, stack outwards from the plot on their side.
            let above = outer_pad(spec) + title_band + legend_top;
            let extra_boxes: Vec<(Option<ChartjsXLabels>, bool, f64)> = spec
                .index_axes
                .iter()
                .flat_map(|axes| axes.extra.iter())
                .map(|extra| {
                    let view = index_axis_view(spec, extra);
                    let labels = chartjs_x_labels(&view, m, base_right - base_left);
                    let band = labels.map_or_else(|| x_label_band(&view), |labels| labels.band);
                    (labels, extra.axis.top, band + x_axis_title_band(&view))
                })
                .collect();
            let primary_rank = spec
                .index_axes
                .as_ref()
                .map_or(0, |axes| axes.primary_rank.min(extra_boxes.len()));
            let (mut top_stack, mut bottom_stack) = (0.0, 0.0);
            let mut place = |top: bool, height: f64| {
                let stack = if top {
                    &mut top_stack
                } else {
                    &mut bottom_stack
                };
                let offset = *stack;
                *stack += height;
                offset
            };
            let mut extra_offsets = Vec::with_capacity(extra_boxes.len());
            for &(_, top, height) in &extra_boxes[..primary_rank] {
                extra_offsets.push(place(top, height));
            }
            index_layout.primary_offset =
                place(spec.x_axis.top, x_band + x_tick_margin + x_title_h);
            for &(_, top, height) in &extra_boxes[primary_rank..] {
                extra_offsets.push(place(top, height));
            }
            let primary_box = x_band + x_tick_margin + x_title_h;
            let (top_extra_h, bottom_extra_h) = if spec.x_axis.top {
                (top_stack - primary_box, bottom_stack)
            } else {
                (top_stack, bottom_stack - primary_box)
            };
            index_layout.box_top = above;
            index_layout.extra = extra_boxes
                .iter()
                .zip(extra_offsets)
                .map(|(&(labels, _, _), offset)| FrameIndexAxis { offset, labels })
                .collect();
            // Chart.js keeps the largest edge label room any horizontal box asks for.
            let chartjs_x = chartjs_x.map(|mut labels| {
                for (extra, _, _) in &extra_boxes {
                    if let Some(extra) = extra {
                        labels.pad_left = labels.pad_left.max(extra.pad_left);
                        labels.pad_right = labels.pad_right.max(extra.pad_right);
                    }
                }
                labels
            });
            // Leave the plot at least its minimum width, as the scatter and horizontal
            // bar layouts do.
            let max_edge_padding = ((base_right - base_left).max(0.0)
                - super::bar::MIN_HORIZONTAL_PLOT_WIDTH)
                .max(0.0);
            let plot_edges = |edge_pad_left: f64, edge_pad_right: f64| {
                let edge_total = edge_pad_left + edge_pad_right;
                let scale = if edge_total > 0.0 {
                    (max_edge_padding / edge_total).min(1.0)
                } else {
                    1.0
                };
                // Edge label and tick room give way before the plot's minimum width too.
                let outside = chartjs_outside(spec);
                let plot_left = base_left
                    .max(
                        outer_pad(spec)
                            + legend_left
                            + (edge_pad_left * scale - outside.left).max(0.0)
                            + y_tick_margin,
                    )
                    .min((base_right - super::bar::MIN_HORIZONTAL_PLOT_WIDTH).max(base_left));
                // The last x label may overhang into a right value axis band, as in
                // Chart.js.
                let plot_right = (base_right
                    - (edge_pad_right * scale - right_axes_w - outside.right).max(0.0))
                .max((plot_left + super::bar::MIN_HORIZONTAL_PLOT_WIDTH).min(base_right))
                .max(plot_left);
                (plot_left, plot_right)
            };
            let (plot_left, plot_right) = match chartjs_x {
                Some(labels) => plot_edges(labels.pad_left, labels.pad_right),
                None => {
                    // The temporal ticks are drawn over the final plot width, which the
                    // edge room itself narrows; a narrower plot may pick a longer label
                    // format. Grow the room until the drawn edge labels fit in it.
                    let (mut pad_left, mut pad_right) = temporal_edge_pads(base_right - base_left);
                    let mut edges =
                        plot_edges(edge_pad_left.max(pad_left), edge_pad_right.max(pad_right));
                    for _ in 0..4 {
                        let (left, right) = temporal_edge_pads(edges.1 - edges.0);
                        if left <= pad_left && right <= pad_right {
                            break;
                        }
                        pad_left = pad_left.max(left);
                        pad_right = pad_right.max(right);
                        edges =
                            plot_edges(edge_pad_left.max(pad_left), edge_pad_right.max(pad_right));
                    }
                    edges
                }
            };
            let (plot_top, plot_bottom) = if spec.x_axis.top {
                // The x axis box sits between the top boxes and the plot (Chart.js
                // `position: "top"`); it covers the value axes' top label overhang.
                let (top, bottom) = plot_vertical_edges(
                    spec,
                    above,
                    outer_pad(spec) + legend_bottom,
                    legend_bottom,
                    0.0,
                );
                // The value labels' half line and padding (Chart.js `paddingBottom`) need
                // room below the plot that a legend, a bottom title or the layout padding
                // (`outside.bottom`, already off this spec's height) does not give.
                let bottom = if legend_bottom > 0.0 {
                    bottom
                } else {
                    let kept = spec
                        .chartjs_auto_padding
                        .map_or(0.0, |auto| auto.outside.bottom);
                    let overhang = (chartjs_value_label_overhang(spec) - kept).max(0.0);
                    bottom.min(spec.height - overhang)
                };
                let bottom = if bottom_extra_h > 0.0 {
                    bottom.min(spec.height - outer_pad(spec) - legend_bottom - bottom_extra_h)
                } else {
                    bottom
                };
                let below_labels = top
                    .max(above + top_extra_h + x_band + x_tick_margin)
                    .min(bottom);
                let title = x_title_h.min((bottom - below_labels - MIN_PLOT_HEIGHT).max(0.0));
                ((below_labels + title).min(bottom), bottom)
            } else {
                let (top, bottom) = plot_vertical_edges(
                    spec,
                    above,
                    outer_pad(spec) + x_band + legend_bottom + x_tick_margin + bottom_extra_h,
                    legend_bottom,
                    x_title_h,
                );
                // Boxes above the plot cover the value axes' top label overhang.
                if top_extra_h > 0.0 {
                    (top.max(above + top_extra_h).min(bottom), bottom)
                } else {
                    (top, bottom)
                }
            };
            let (plot_left, plot_top, plot_right, plot_bottom) =
                chartjs_auto_padded_edges(spec, (plot_left, plot_top, plot_right, plot_bottom));
            (
                spec.width,
                spec.height,
                plot_left,
                plot_right,
                plot_top,
                plot_bottom,
                chartjs_x,
                chartjs_time,
                chartjs_linear,
            )
        }
        SizeMode::PlotArea => {
            let required_title_left_band = outer_pad(spec) + plot_area_title_left_overflow;
            let required_title_right_band = outer_pad(spec) + plot_area_title_right_overflow;
            // Chart.js x labels may turn and reach past the fixed-width plot's edges.
            let chartjs_time = chartjs_x_time(spec, m, spec.width);
            let chartjs_linear = chartjs_x_linear(spec, m, spec.width);
            let chartjs_x = chartjs_x_labels(spec, m, spec.width)
                .or_else(|| chartjs_time.as_ref().map(|time| time.labels))
                .or_else(|| chartjs_linear.as_ref().map(|linear| linear.labels));
            let (temporal_edge_pad_left, temporal_edge_pad_right) = if chartjs_time.is_some() {
                (0.0, 0.0)
            } else {
                temporal_edge_pads(spec.width)
            };
            let (label_left, label_right) = chartjs_x.map_or((0.0, 0.0), |labels| {
                (labels.overhang_left, labels.overhang_right)
            });
            let plot_left = (outer_pad(spec) + left_axes_w)
                .max(temporal_edge_pad_left)
                .max(required_title_left_band)
                .max(outer_pad(spec) + label_left);
            // The end tick labels of the vertical axes stay inside the scene, as on
            // a canvas (see `plot_vertical_edges`).
            let (label_top, label_bottom) = vertical_tick_label_overhang(spec);
            // A top legend band sits above the plot, as on a canvas.
            let band_above = outer_pad(spec) + title_band + legend_top + plot_area_top_overflow;
            let top_allowance = if band_above > outer_pad(spec) {
                (spec.theme.font_size * 0.4).min(outer_pad(spec))
            } else {
                outer_pad(spec)
            };
            let plot_top = band_above + (label_top - top_allowance).max(0.0);
            let plot_right = plot_left + spec.width;
            let plot_bottom = plot_top + spec.height;
            let trailing_band = (outer_pad(spec) + legend_right + right_axes_w)
                .max(temporal_edge_pad_right)
                .max(required_title_right_band)
                .max(outer_pad(spec) + label_right);
            let scene_width = plot_right + trailing_band;
            let scene_height = plot_bottom
                + chartjs_x.map_or_else(|| x_label_band(spec), |labels| labels.band)
                + x_title_h
                + x_tick_margin
                + outer_pad(spec)
                + legend_bottom
                + plot_area_bottom_overflow;
            let scene_height = scene_height.max(plot_bottom + label_bottom);
            (
                scene_width,
                scene_height,
                plot_left,
                plot_right,
                plot_top,
                plot_bottom,
                chartjs_x,
                chartjs_time,
                chartjs_linear,
            )
        }
    };

    // y スケール（上下反転）。対数軸は log10 空間の LinearScale を内側に持つ
    // ValueScale::Log。ticks.min/max は log_ticks_within(domain_min, domain_max) の
    // 戻り値で、渡した tight ドメイン(常に正、domain_min < domain_max)をそのまま
    // 折り返す(decade 境界には丸めない)。chart.js 実機は log 軸のピクセル写像を
    // tight データドメインでそのまま行う(scale.min/max がそれ)ため、これに合わせる
    // (PR #144 の自動レビュー P1 指摘)。floor は ValueScale::Log::map が
    // 0/負値/丸め誤差を log10 前にクランプする下限として使う。
    let y_values = spec
        .series
        .iter()
        // Only the primary axis's values shape its (timeseries) distribution.
        .filter(|series| series.value_axis == 0)
        .flat_map(|series| &series.values)
        .filter(|value| value.is_finite() && value.abs() <= 8.64e15)
        .map(|value| value.trunc() as i64)
        .collect::<Vec<_>>();
    let (y_start, y_end) = oriented(&spec.y_axis, plot_bottom, plot_top);
    let ys = if is_temporal_scale(&spec.y_axis) {
        let min = domain_min as i64;
        let max = domain_max as i64;
        ValueScale::Temporal(TemporalScale::with_domain(
            spec.y_axis.scale_kind,
            &y_values,
            min,
            max,
            y_start,
            y_end,
        ))
    } else if is_log {
        ValueScale::Log {
            inner: LinearScale::new(ticks.min.log10(), ticks.max.log10(), y_start, y_end),
            floor: ticks.min,
        }
    } else {
        ValueScale::Linear(LinearScale::of_axis(
            &spec.y_axis.ticks,
            (ticks.min, ticks.max),
            y_start,
            y_end,
        ))
    };
    let temporal_ticks = match (&spec.x_positions, &chartjs_time) {
        (XPositions::Temporal { .. }, Some(time)) => time.kept_ticks(),
        (XPositions::Temporal { unix_millis }, None) => {
            let (min, max) = x_temporal_domain(spec, unix_millis);
            temporal_axis_ticks(&spec.x_axis, min, max, plot_right - plot_left)
        }
        (XPositions::Category | XPositions::Linear { .. }, _) => Vec::new(),
    };
    let xs = match &spec.x_positions {
        XPositions::Temporal { .. } if chartjs_time.is_some() => {
            let time = chartjs_time.as_ref().expect("checked above");
            Some(TemporalScale::chartjs(
                spec.x_axis.scale_kind,
                time.axis.map.clone(),
                plot_left,
                plot_right,
            ))
        }
        XPositions::Temporal { unix_millis } => {
            let (min, max) = x_temporal_domain(spec, unix_millis);
            let kind = if is_temporal_scale(&spec.x_axis) {
                spec.x_axis.scale_kind
            } else {
                ScaleKind::Time
            };
            let (start, end) = vega_time_range(&spec.x_axis, plot_left, plot_right);
            Some(TemporalScale::with_domain(
                kind,
                unix_millis,
                min,
                max,
                start,
                end,
            ))
        }
        XPositions::Category | XPositions::Linear { .. } => None,
    };
    let x_linear = match &spec.x_positions {
        XPositions::Linear { values } => {
            // Chart.js auto-skip takes the skipped labels' ticks and grid lines with them.
            let all_ticks = chartjs_linear.as_ref().map_or_else(
                || linear_x_ticks(spec, values),
                |linear| linear.ticks.clone(),
            );
            let domain = linear_x_mapped_domain(&spec.x_axis, &all_ticks);
            let ticks = chartjs_linear
                .as_ref()
                .map_or(all_ticks, ChartjsXLinear::kept_ticks);
            let (start, end) = oriented(&spec.x_axis, plot_left, plot_right);
            let scale = LinearScale::of_axis(&spec.x_axis.ticks, domain, start, end);
            Some((ticks, scale))
        }
        _ => None,
    };
    let x_temporal_band_width = match (&spec.x_positions, &xs) {
        (XPositions::Temporal { unix_millis }, Some(scale)) => {
            let width = temporal_position_band_width(
                unix_millis,
                scale,
                spec.categories.len(),
                plot_left,
                plot_right,
            );
            // Chart.js `computeMinSampleSize` also measures the gaps between the ticks
            // that auto-skip kept.
            let tick_gap = chartjs_time.as_ref().and_then(|_| {
                temporal_ticks
                    .windows(2)
                    .map(|pair| {
                        (scale.map_millis(pair[1].unix_millis)
                            - scale.map_millis(pair[0].unix_millis))
                        .abs()
                    })
                    .filter(|gap| gap.is_finite() && *gap > 0.0)
                    .min_by(f64::total_cmp)
            });
            Some(tick_gap.map_or(width, |gap| width.min(gap)))
        }
        _ => None,
    };

    let (ticks, minor_ticks) = chartjs_log_vertical_skip(
        spec,
        &spec.y_axis,
        ticks,
        minor_ticks,
        plot_bottom - plot_top,
    );
    let value_axes = if spec.value_axes.is_some() {
        let mut offsets = (0.0_f64, 0.0_f64);
        let mut place = |side: crate::ir::AxisSide, width: f64| {
            let offset = match side {
                // A vertical chart's value axes are only on the left or the right.
                crate::ir::AxisSide::Left | crate::ir::AxisSide::Bottom => &mut offsets.0,
                crate::ir::AxisSide::Right | crate::ir::AxisSide::Top => &mut offsets.1,
            };
            let at = *offset;
            *offset += width;
            at
        };
        let mut axes = Vec::with_capacity(axis_sides.len());
        axes.push(FrameValueAxis {
            ticks: ticks.clone(),
            ys: ys.clone(),
            minor_ticks: minor_ticks.clone(),
            side: primary_side,
            offset: place(primary_side, y_axis_w),
            width: y_axis_w,
        });
        for (extra, (extra_ticks, extra_minor, width)) in spec
            .value_axes
            .iter()
            .flat_map(|axes| axes.extra.iter())
            .zip(extra_axes)
        {
            let (extra_ticks, extra_minor) = chartjs_log_vertical_skip(
                spec,
                &extra.axis,
                extra_ticks,
                extra_minor,
                plot_bottom - plot_top,
            );
            axes.push(FrameValueAxis {
                ys: value_scale_for(&extra.axis, &extra_ticks, plot_bottom, plot_top),
                ticks: extra_ticks,
                minor_ticks: extra_minor,
                side: extra.side,
                offset: place(extra.side, width),
                width,
            });
        }
        axes
    } else {
        Vec::new()
    };

    Frame {
        scene_width,
        scene_height,
        plot_left,
        plot_right,
        plot_top,
        plot_bottom,
        ticks,
        ys,
        xs,
        x_linear,
        x_temporal_band_width,
        minor_ticks,
        temporal_ticks,
        y_temporal_ticks,
        value_axes,
        chartjs_x_labels: chartjs_x,
        x_axis_offset: index_layout.primary_offset,
        extra_x_axes: index_layout.extra,
        x_box_top: index_layout.box_top,
    }
}

/// `spec` as seen by its extra index scale `extra`: that scale as `x_axis` and its labels
/// as the categories, so the x axis helpers lay it out and draw it.
///
/// The view leaves out the series and annotations, which the axis helpers never read, so
/// it costs no copy of the data.
pub(crate) fn index_axis_view(spec: &ChartSpec, extra: &crate::ir::ExtraIndexAxis) -> ChartSpec {
    x_axis_view(spec, &extra.axis, extra.labels.clone())
}

/// `spec` without its data, with `axis` as its x axis showing `categories`: the view an
/// extra x axis box is measured and drawn from.
pub(crate) fn x_axis_view(spec: &ChartSpec, axis: &AxisSpec, categories: Vec<String>) -> ChartSpec {
    ChartSpec {
        kind: spec.kind.clone(),
        series: Vec::new(),
        categories,
        x_positions: XPositions::Category,
        y_positions: spec.y_positions.clone(),
        x_axis: axis.clone(),
        y_axis: spec.y_axis.clone(),
        legend: spec.legend,
        legend_options: spec.legend_options.clone(),
        legend_title: spec.legend_title.clone(),
        title: spec.title.clone(),
        chartjs_title: spec.chartjs_title.clone(),
        chartjs_subtitle: spec.chartjs_subtitle.clone(),
        width: spec.width,
        height: spec.height,
        size_mode: spec.size_mode,
        view_frame: spec.view_frame,
        view_box: spec.view_box.clone(),
        clip_marks: spec.clip_marks,
        data_labels: spec.data_labels,
        theme: spec.theme.clone(),
        decimation: spec.decimation,
        radial_axis: spec.radial_axis,
        radial_scale: spec.radial_scale.clone(),
        value_axes: spec.value_axes.clone(),
        index_axes: None,
        layout_padding: spec.layout_padding,
        chartjs_auto_padding: spec.chartjs_auto_padding,
        vega_bar_rows: Vec::new(),
        chartjs_declaration_indices: Vec::new(),
        chartjs_canvas_fit: spec.chartjs_canvas_fit,
        chartjs_annotations: Vec::new(),
    }
}

/// Where the index scales' axis boxes go (see [`Frame::x_axis_offset`]).
#[derive(Default)]
struct IndexLayout {
    primary_offset: f64,
    extra: Vec<FrameIndexAxis>,
    box_top: f64,
}

/// n カテゴリ中 i 番目の x 中心。band_w=(plot_right-plot_left)/n。
pub fn category_center(frame: &Frame, i: usize, n: usize) -> f64 {
    let band_w = (frame.plot_right - frame.plot_left) / n.max(1) as f64;
    frame.plot_left + (i as f64 + 0.5) * band_w
}

/// Returns the center and local category band for a vertical index position.
/// Temporal bars use the nearest distinct timestamp gaps so irregular dates keep
/// their elapsed spacing; category charts keep their existing uniform bands.
pub(crate) fn x_index_band(
    spec: &ChartSpec,
    frame: &Frame,
    index: usize,
    count: usize,
) -> (f64, f64, f64) {
    let XPositions::Temporal { unix_millis } = &spec.x_positions else {
        let size = category_spacing(spec, frame, count);
        let center = category_x(spec, frame, index, count);
        return (center, center - size / 2.0, size);
    };
    let value = *unix_millis.get(index).unwrap_or(&0);
    let Some(scale) = frame.xs.as_ref() else {
        let center = temporal_x(
            frame,
            *unix_millis.iter().min().unwrap_or(&0),
            *unix_millis.iter().max().unwrap_or(&0),
            value,
        );
        let width = (frame.plot_right - frame.plot_left) / count.max(1) as f64;
        return (center, center - width / 2.0, width);
    };
    let band_width = frame
        .x_temporal_band_width
        .unwrap_or_else(|| (frame.plot_right - frame.plot_left) / count.max(1) as f64);
    temporal_position_band(
        unix_millis,
        scale,
        index,
        count,
        frame.plot_left,
        frame.plot_right,
        band_width,
    )
}

pub(crate) fn temporal_position_band_width(
    positions: &[i64],
    scale: &TemporalScale,
    count: usize,
    pixel_start: f64,
    pixel_end: f64,
) -> f64 {
    let mut unique = positions.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let fallback = (pixel_end - pixel_start) / count.max(1) as f64;
    let size = unique
        .windows(2)
        .map(|pair| (scale.map_millis(pair[1]) - scale.map_millis(pair[0])).abs())
        .filter(|gap| gap.is_finite() && *gap > 0.0)
        .min_by(f64::total_cmp)
        .unwrap_or(fallback);
    if size.is_finite() && size > 0.0 {
        size
    } else {
        fallback
    }
}

pub(crate) fn temporal_position_band(
    positions: &[i64],
    scale: &TemporalScale,
    index: usize,
    count: usize,
    pixel_start: f64,
    pixel_end: f64,
    band_width: f64,
) -> (f64, f64, f64) {
    let value = *positions.get(index).unwrap_or(&0);
    let center = scale.map_millis(value);
    let fallback = (pixel_end - pixel_start) / count.max(1) as f64;
    let size = if band_width.is_finite() && band_width > 0.0 {
        band_width
    } else {
        fallback
    };
    (center, center - size / 2.0, size)
}

/// The `i`-th of `n` categories without an offset, edge to edge, as Chart.js `offset:
/// false`; `reverse` runs them from the right edge. A lone category sits at the start of
/// the scale.
fn category_edge_x(frame: &Frame, i: usize, n: usize, reverse: bool) -> f64 {
    let step = if n > 1 {
        (frame.plot_right - frame.plot_left) / (n - 1) as f64
    } else {
        0.0
    };
    if reverse {
        frame.plot_right - i as f64 * step
    } else {
        frame.plot_left + i as f64 * step
    }
}

/// The x positions of a category scale's grid lines and tick marks, for the shown ticks
/// (every `step`-th category): on the ticks, or between them with Chart.js `grid.offset`.
fn category_grid_xs(spec: &ChartSpec, frame: &Frame, step: usize) -> Vec<f64> {
    let n = spec.categories.len().max(1);
    let offset_capable = supports_x_category_offset(spec);
    let ticks: Vec<f64> = (0..spec.categories.len())
        .step_by(step.max(1))
        .map(|i| {
            if offset_capable {
                category_x(spec, frame, i, n)
            } else {
                category_center(frame, i, n)
            }
        })
        .collect();
    // Band-centred boxplot / violin categories honour `grid.offset` too (the plugin's
    // controllers merge the bar overrides).
    let band_centred = matches!(
        spec.kind,
        ChartKind::BoxPlot | ChartKind::Violin { horizontal: false }
    );
    if spec.x_axis.grid.offset && (offset_capable || band_centred) {
        chartjs_offset_grid_lines(&ticks, frame.plot_left, frame.plot_right)
    } else {
        ticks
    }
}

/// Chart.js `getPixelForGridLine` with `offsetGridLines`: one line before each tick, half
/// way to the previous one (the first mirrors the gap to the second; a lone tick reaches the
/// farther edge), plus one after the last, dropping lines outside the scale.
pub(crate) fn chartjs_offset_grid_lines(ticks: &[f64], start: f64, end: f64) -> Vec<f64> {
    chartjs_offset_grid_lines_every(ticks, start, end, 1)
}

/// Chart.js `_computeGridLineItems` steps over its `ticks.length + offset` lines by
/// `ceil(lines / maxTicksLimit)`, whatever auto-skip kept: the step for `lines` lines.
pub(crate) fn chartjs_grid_line_step(axis: &AxisSpec, lines: usize) -> usize {
    axis.ticks
        .auto_skip_limit
        .filter(|&limit| limit > 0)
        .map_or(1, |limit| lines.div_ceil(limit).max(1))
}

/// [`chartjs_offset_grid_lines`] keeping every `step`-th line only.
pub(crate) fn chartjs_offset_grid_lines_every(
    ticks: &[f64],
    start: f64,
    end: f64,
    step: usize,
) -> Vec<f64> {
    const EPSILON: f64 = 1e-6;
    let length = ticks.len();
    (0..=length)
        .step_by(step.max(1))
        .filter_map(|index| {
            let valid = index.min(length.checked_sub(1)?);
            let pixel = ticks[valid];
            let offset = if length == 1 {
                (pixel - start).max(end - pixel)
            } else if index == 0 {
                (ticks[1] - pixel) / 2.0
            } else {
                (pixel - ticks[valid - 1]) / 2.0
            };
            let line = if valid < index {
                pixel + offset
            } else {
                pixel - offset
            };
            (line >= start - EPSILON && line <= end + EPSILON).then_some(line)
        })
        .collect()
}

fn supports_x_category_offset(spec: &ChartSpec) -> bool {
    matches!(
        spec.kind,
        ChartKind::Line { .. }
            | ChartKind::MatrixCells(_)
            | ChartKind::Trail
            | ChartKind::Bar {
                horizontal: false,
                ..
            }
            | ChartKind::Mixed {
                horizontal: false,
                ..
            }
    )
}

/// カテゴリ x 座標を x 軸の offset 設定に応じて選ぶ共有 helper。
/// offset:true は band 中心、false はプロット端を含む edge-to-edge 配置。
/// line の点・縦棒の box・対応する x ラベルとグリッドが同じ位置を参照する。
pub(crate) fn category_x(spec: &ChartSpec, frame: &Frame, i: usize, n: usize) -> f64 {
    if spec.x_axis.offset || !supports_x_category_offset(spec) {
        spec.x_axis
            .band_padding
            .position(i, n, frame.plot_left, frame.plot_right)
            .0
    } else {
        category_edge_x(frame, i, n, spec.x_axis.band_padding.reverse)
    }
}

/// カテゴリ位置間隔。offset:false の複数カテゴリは両端を含むため n-1 区間になる。
pub(crate) fn category_spacing(spec: &ChartSpec, frame: &Frame, n: usize) -> f64 {
    let plot_width = frame.plot_right - frame.plot_left;
    if supports_x_category_offset(spec) && !spec.x_axis.offset && n > 1 {
        plot_width / (n - 1) as f64
    } else {
        let bands = spec.x_axis.band_padding;
        bands.position(0, n, frame.plot_left, frame.plot_right).1
    }
}

/// line/area の x 座標。カテゴリは従来どおり等間隔、temporal は経過時間に比例させる。
pub fn line_x(spec: &ChartSpec, frame: &Frame, index: usize) -> f64 {
    match &spec.x_positions {
        XPositions::Category => category_x(spec, frame, index, spec.categories.len().max(1)),
        XPositions::Linear { values } => match (&frame.x_linear, values.get(index)) {
            (Some((_, scale)), Some(&value)) => scale.map(value),
            _ => frame.plot_left,
        },
        XPositions::Temporal { unix_millis } => {
            let value = unix_millis
                .get(index)
                .copied()
                .unwrap_or_else(|| *unix_millis.iter().min().unwrap_or(&0));
            frame
                .xs
                .as_ref()
                .map(|scale| scale.map_millis(value))
                .unwrap_or_else(|| {
                    let min = *unix_millis.iter().min().unwrap_or(&0);
                    let max = *unix_millis.iter().max().unwrap_or(&min);
                    temporal_x(frame, min, max, value)
                })
        }
    }
}

fn temporal_x(frame: &Frame, min: i64, max: i64, value: i64) -> f64 {
    if min == max {
        (frame.plot_left + frame.plot_right) / 2.0
    } else {
        let numerator = value as i128 - min as i128;
        let denominator = max as i128 - min as i128;
        let ratio = numerator as f64 / denominator as f64;
        frame.plot_left + ratio * (frame.plot_right - frame.plot_left)
    }
}

pub fn band_width(frame: &Frame, n: usize) -> f64 {
    (frame.plot_right - frame.plot_left) / n.max(1) as f64
}

fn categorical_tick_step(
    categories: &[String],
    slot_w: f64,
    m: &TextMeasurer,
    label_font: f64,
) -> usize {
    let required_width = categories
        .iter()
        .find(|category| !category.is_empty())
        .map(|label| m.width(label, label_font as f32) as f64 + 4.0)
        // 空ラベルだけでも subpixel ごとに grid を積まないよう、既存の label gap を最小幅にする。
        .unwrap_or(4.0);
    if slot_w > 0.0 && required_width > slot_w {
        ((required_width / slot_w).ceil() as usize).max(1)
    } else {
        1
    }
}

/// 共有フレーム描画: タイトル→横グリッド+yラベル→xベースライン→xカテゴリラベル→凡例。
/// チャート本体(bar/line)はこの後に重ねて描く。
pub fn draw_frame(items: &mut Vec<Prim>, spec: &ChartSpec, frame: &Frame, m: &TextMeasurer) {
    let title_band = if spec.title.is_some() {
        TITLE_BAND
    } else {
        0.0
    };

    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    // 1. タイトル。
    if let Some(title) = &spec.title {
        let title_x = match spec.size_mode {
            SizeMode::Canvas | SizeMode::VegaView => spec.width / 2.0,
            SizeMode::PlotArea => (frame.plot_left + frame.plot_right) / 2.0,
        };
        items.push(Prim::Text {
            x: title_x,
            y: outer_pad(spec) + TITLE_FONT,
            size: TITLE_FONT,
            anchor: Anchor::Middle,
            fill: ink,
            content: title.clone(),
            rotate_deg: None,
        });
    }

    if frame.value_axes.is_empty() {
        // 2. 横グリッド + y 軸ラベル(主目盛)。対数軸は fmt_num_log でラベルを描く。
        let grid_cfg = &spec.y_axis.grid;
        let grid_color = grid_cfg.color.unwrap_or(spec.theme.grid_color);
        let (y_label_x, y_label_anchor) = y_tick_label_anchor(
            &spec.y_axis,
            frame.plot_left,
            false,
            value_axis_widest_label(spec, &spec.y_axis, &frame.ticks, &frame.y_temporal_ticks, m),
            value_axis_band_width(spec, &spec.y_axis, &frame.ticks, &frame.y_temporal_ticks, m),
        );
        for (index, &t) in frame.ticks.ticks.iter().enumerate() {
            let y = frame.ys.map(t);
            if grid_cfg.display {
                items.push(Prim::Line {
                    x1: frame.plot_left,
                    y1: y,
                    x2: frame.plot_right,
                    y2: y,
                    stroke: grid_color,
                    stroke_width: grid_cfg.line_width,
                    dash: Vec::new(),
                });
            }
            if !spec.y_axis.ticks.hide_labels {
                let y_font = tick_label_font(spec, &spec.y_axis);
                items.push(tick_label_text(
                    &spec.y_axis,
                    Prim::Text {
                        x: y_label_x,
                        y: y_tick_label_baseline(&spec.y_axis, y, y_font),
                        size: y_font,
                        anchor: y_label_anchor,
                        fill: tick_label_ink(spec, &spec.y_axis),
                        content: axis_temporal_tick_label(
                            &spec.y_axis,
                            &frame.ticks,
                            &frame.y_temporal_ticks,
                            index,
                            t,
                        ),
                        rotate_deg: None,
                    },
                ));
            }
        }
        // 2b. 対数軸のラベルなし目盛(Chart.js の logarithmic formatter が空にした目盛)の
        // グリッド。線形軸では frame.minor_ticks が常に空なので no-op。Chart.js と同じく
        // ラベル付きの目盛と同じ色で描く。
        if grid_cfg.display {
            let minor_grid_color = Color {
                a: grid_color.a,
                ..grid_color
            };
            for &t in &frame.minor_ticks {
                let y = frame.ys.map(t);
                items.push(Prim::Line {
                    x1: frame.plot_left,
                    y1: y,
                    x2: frame.plot_right,
                    y2: y,
                    stroke: minor_grid_color,
                    stroke_width: grid_cfg.line_width,
                    dash: Vec::new(),
                });
            }
        }
    } else {
        // Several value axes: each draws its grid, labels, tick marks and title.
        for (index, placed) in frame.value_axes.iter().enumerate() {
            draw_value_axis(
                items,
                spec,
                frame,
                spec.value_axis(index),
                placed,
                index == 0,
                m,
            );
        }
    }

    let x_font = tick_label_font(spec, &spec.x_axis);
    let x_ink = tick_label_ink(spec, &spec.x_axis);
    // The x axis line, and the way out of the plot from it (Chart.js `position`).
    let (x_edge, x_out) = if spec.x_axis.top {
        (frame.plot_top - frame.x_axis_offset, -1.0)
    } else {
        (frame.plot_bottom + frame.x_axis_offset, 1.0)
    };
    let x_label_y = x_tick_label_baseline(spec, x_edge);
    // Category auto-skip step, shared by the grid, the tick marks and the labels so the
    // labels are measured once.
    let category_step = matches!(spec.x_positions, XPositions::Category).then(|| {
        if let Some(labels) = frame.chartjs_x_labels {
            return labels.step;
        }
        let slot_w = category_spacing(spec, frame, spec.categories.len().max(1));
        categorical_tick_step(&spec.categories, slot_w, m, x_font)
    });
    // 3. カテゴリカル x grid。baseline より先に置き、交点を border が覆うようにする。
    if matches!(spec.x_positions, XPositions::Category) && spec.x_axis.grid.display {
        let step = category_step.unwrap_or(1);
        let mut grid_path = String::new();
        for x in category_grid_xs(spec, frame, step) {
            if !grid_path.is_empty() {
                grid_path.push(' ');
            }
            grid_path.push_str(&format!(
                "M {} {} L {} {}",
                fmt_num(x),
                fmt_num(frame.plot_top),
                fmt_num(x),
                fmt_num(frame.plot_bottom)
            ));
        }
        if !grid_path.is_empty() {
            items.push(Prim::Path {
                d: grid_path,
                fill: None,
                stroke: Some(spec.x_axis.grid.color.unwrap_or(spec.theme.grid_color)),
                stroke_width: spec.x_axis.grid.line_width,
            });
        }
    }
    // 3a. Category x tick marks below the plot, at the grid line positions.
    if matches!(spec.x_positions, XPositions::Category) && spec.x_axis.grid.draws_tick_marks() {
        let step = category_step.unwrap_or(1);
        let x_grid = &spec.x_axis.grid;
        let tick_color = x_grid.resolved_tick_color(spec.theme.grid_color);
        let tick_width = x_grid.resolved_tick_width();
        for x in category_grid_xs(spec, frame, step) {
            items.push(Prim::Line {
                x1: x,
                y1: x_edge,
                x2: x,
                y2: x_edge + x_out * x_grid.tick_length,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }

    // 3b. x ベースライン。border.display / border.color / border.width / border.dash を反映。
    let border = &spec.x_axis.border;
    if border.display {
        let border_color = border.color.unwrap_or(ink);
        items.push(Prim::Line {
            x1: frame.plot_left,
            y1: x_edge,
            x2: frame.plot_right,
            y2: x_edge,
            stroke: border_color,
            stroke_width: border.width,
            dash: border.dash.clone(),
        });
    }
    // 3b. y 軸目盛(tick 刻み)。draw_ticks=true のとき、plot_left から外側へ短線を描く。
    // 色と線幅は tick 専用値があれば優先し、未指定なら grid 値を継承する。
    let ticks_cfg = &spec.y_axis.grid;
    if ticks_cfg.draws_tick_marks() && frame.value_axes.is_empty() {
        let tick_color = ticks_cfg.resolved_tick_color(spec.theme.grid_color);
        let tick_width = ticks_cfg.resolved_tick_width();
        // 対数軸の minor gridline にも対応する tick を描く。
        for &t in frame.ticks.ticks.iter().chain(frame.minor_ticks.iter()) {
            let y = frame.ys.map(t);
            items.push(Prim::Line {
                x1: frame.plot_left - ticks_cfg.tick_length,
                y1: y,
                x2: frame.plot_left,
                y2: y,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }

    match &spec.x_positions {
        XPositions::Category => {
            // 4a. x カテゴリラベル（auto-skip は表示 tick に適用）。
            let n = spec.categories.len().max(1);
            let step = category_step.unwrap_or(1);
            let shown_count = spec.categories.len().div_ceil(step);
            for (i, cat) in spec.categories.iter().enumerate() {
                if spec.x_axis.ticks.hide_labels {
                    break;
                }
                if i % step != 0 {
                    continue;
                }
                // line と縦棒は x 軸 offset に応じたカテゴリ位置へ grid/ラベルを揃える。
                // mixed とその他は従来どおり band 中心を使う。
                let x = if supports_x_category_offset(spec) {
                    category_x(spec, frame, i, n)
                } else {
                    category_center(frame, i, n)
                };
                if cat.is_empty() {
                    continue;
                }
                if let Some(labels) = frame.chartjs_x_labels.filter(|l| l.rotation != 0.0) {
                    items.push(chartjs_rotated_x_label(
                        spec,
                        x_edge,
                        labels.rotation,
                        x,
                        x_font,
                        x_ink,
                        cat,
                    ));
                    continue;
                }
                items.push(tick_label_text(
                    &spec.x_axis,
                    Prim::Text {
                        x,
                        y: x_label_y,
                        size: x_font,
                        anchor: x_tick_label_anchor(
                            &spec.x_axis,
                            visual_tick_index(&spec.x_axis, i / step, shown_count),
                            shown_count,
                        ),
                        fill: x_ink,
                        content: cat.clone(),
                        rotate_deg: None,
                    },
                ));
            }
        }
        // A Chart.js linear x axis; Vega-Lite's are drawn by `vega_axes`.
        XPositions::Linear { .. } => {
            if let (Some(labels), Some((ticks, scale))) = (frame.chartjs_x_labels, &frame.x_linear)
            {
                let x_grid = &spec.x_axis.grid;
                let tick_count = ticks.ticks.len();
                for (tick_index, &tick) in ticks.ticks.iter().enumerate() {
                    let x = scale.map(tick);
                    if x_grid.display {
                        items.push(Prim::Line {
                            x1: x,
                            y1: frame.plot_top,
                            x2: x,
                            y2: frame.plot_bottom,
                            stroke: x_grid.color.unwrap_or(spec.theme.grid_color),
                            stroke_width: x_grid.line_width,
                            dash: Vec::new(),
                        });
                    }
                    if x_grid.draws_tick_marks() {
                        items.push(Prim::Line {
                            x1: x,
                            y1: x_edge,
                            x2: x,
                            y2: x_edge + x_out * x_grid.tick_length,
                            stroke: x_grid.resolved_tick_color(spec.theme.grid_color),
                            stroke_width: x_grid.resolved_tick_width(),
                            dash: Vec::new(),
                        });
                    }
                    if spec.x_axis.ticks.hide_labels {
                        continue;
                    }
                    let text = format_axis_tick(&spec.x_axis, ticks, tick);
                    if labels.rotation != 0.0 {
                        items.push(chartjs_rotated_x_label(
                            spec,
                            x_edge,
                            labels.rotation,
                            x,
                            x_font,
                            x_ink,
                            &text,
                        ));
                    } else {
                        items.push(tick_label_text(
                            &spec.x_axis,
                            Prim::Text {
                                x,
                                y: x_label_y,
                                size: x_font,
                                anchor: x_tick_label_anchor(
                                    &spec.x_axis,
                                    // `inner` anchors the leftmost and rightmost labels.
                                    if spec.x_axis.ticks.reverse {
                                        tick_count - 1 - tick_index
                                    } else {
                                        tick_index
                                    },
                                    tick_count,
                                ),
                                fill: x_ink,
                                content: text,
                                rotate_deg: None,
                            },
                        ));
                    }
                }
            }
        }
        XPositions::Temporal { unix_millis } => {
            // 4b. temporal x 軸。grid/tick は全 tick を描き、ラベルだけ決定的に重なり回避する。
            let x_grid = &spec.x_axis.grid;
            let grid_color = x_grid.color.unwrap_or(spec.theme.grid_color);
            let mut last_label_right = f64::NEG_INFINITY;
            let tick_count = frame.temporal_ticks.len();
            let tick_x = |tick: &TemporalTick| {
                frame
                    .xs
                    .as_ref()
                    .map(|scale| scale.map_millis(tick.unix_millis))
                    .unwrap_or_else(|| {
                        let min = *unix_millis.iter().min().unwrap_or(&0);
                        let max = *unix_millis.iter().max().unwrap_or(&min);
                        temporal_x(frame, min, max, tick.unix_millis)
                    })
            };
            let grid_line = |items: &mut Vec<Prim>, x: f64| {
                if x_grid.display {
                    items.push(Prim::Line {
                        x1: x,
                        y1: frame.plot_top,
                        x2: x,
                        y2: frame.plot_bottom,
                        stroke: grid_color,
                        stroke_width: x_grid.line_width,
                        dash: Vec::new(),
                    });
                }
                if x_grid.draws_tick_marks() {
                    let tick_color = x_grid.resolved_tick_color(spec.theme.grid_color);
                    let tick_width = x_grid.resolved_tick_width();
                    items.push(Prim::Line {
                        x1: x,
                        y1: x_edge,
                        x2: x,
                        y2: x_edge + x_out * x_grid.tick_length,
                        stroke: tick_color,
                        stroke_width: tick_width,
                        dash: Vec::new(),
                    });
                }
            };
            // Chart.js `grid.offset` (on by default for a bar chart's index scale) moves the
            // grid lines and tick marks half way between the shown ticks.
            let offset_grid = x_grid.offset && is_chartjs(spec);
            if offset_grid {
                let tick_xs: Vec<f64> = frame.temporal_ticks.iter().map(tick_x).collect();
                for x in chartjs_offset_grid_lines(&tick_xs, frame.plot_left, frame.plot_right) {
                    grid_line(items, x);
                }
            }
            for (tick_index, tick) in frame.temporal_ticks.iter().enumerate() {
                let x = tick_x(tick);
                if !offset_grid {
                    grid_line(items, x);
                }
                if let Some(labels) = frame.chartjs_x_labels {
                    // A Chart.js time axis: auto-skip already chose the ticks.
                    if spec.x_axis.ticks.hide_labels || tick.label.is_empty() {
                        continue;
                    }
                    if labels.rotation != 0.0 {
                        items.push(chartjs_rotated_x_label(
                            spec,
                            x_edge,
                            labels.rotation,
                            x,
                            x_font,
                            x_ink,
                            &tick.label,
                        ));
                    } else {
                        items.push(tick_label_text(
                            &spec.x_axis,
                            Prim::Text {
                                x,
                                y: x_label_y,
                                size: x_font,
                                anchor: x_tick_label_anchor(&spec.x_axis, tick_index, tick_count),
                                fill: x_ink,
                                content: tick.label.clone(),
                                rotate_deg: None,
                            },
                        ));
                    }
                    continue;
                }
                let label_w = m.width(&tick.label, x_font as f32) as f64;
                let anchor = x_tick_label_anchor(&spec.x_axis, tick_index, tick_count);
                let label_left = x - label_w * anchor_left_share(anchor);
                if !spec.x_axis.ticks.hide_labels && label_left >= last_label_right + 4.0 {
                    items.push(tick_label_text(
                        &spec.x_axis,
                        Prim::Text {
                            x,
                            y: x_label_y,
                            size: x_font,
                            anchor,
                            fill: x_ink,
                            content: tick.label.clone(),
                            rotate_deg: None,
                        },
                    ));
                    last_label_right = label_left + label_w;
                }
            }
        }
    }

    // 4c. Extra index scales (Chart.js `scales.x2`), each in its own axis box.
    for (extra, placed) in spec
        .index_axes
        .iter()
        .flat_map(|axes| axes.extra.iter())
        .zip(&frame.extra_x_axes)
    {
        let view = index_axis_view(spec, extra);
        draw_extra_index_axis(items, &view, frame, placed);
    }

    // 4d. The y axis lines, over every x grid line as Chart.js draws its scales: each value
    // scale's border at its edge, from the top of the chart area to the bottom.
    if frame.value_axes.is_empty() {
        items.extend(y_axis_border(spec, &spec.y_axis, frame, frame.plot_left));
    } else {
        for (index, placed) in frame.value_axes.iter().enumerate() {
            let x = if placed.side == crate::ir::AxisSide::Right {
                frame.plot_right + placed.offset
            } else {
                frame.plot_left - placed.offset
            };
            items.extend(y_axis_border(spec, spec.value_axis(index), frame, x));
        }
    }

    // 5. Chart.js 凡例。
    if has_legend(spec) && spec.legend_options.chartjs.is_some() {
        let placed = super::chartjs_legend::Placed::new(
            spec,
            super::chartjs_legend::series_entries(spec),
            m,
            label_font,
        );
        draw_chartjs_legend(
            items,
            spec,
            &placed,
            title_band,
            (
                frame.plot_left,
                frame.plot_top,
                frame.plot_right,
                frame.plot_bottom,
            ),
            ink,
            m,
        );
    }

    // 5. 凡例(Top/Bottom: 横並び)。
    if has_legend(spec)
        && spec.legend_options.chartjs.is_none()
        && matches!(spec.legend, LegendPos::Top | LegendPos::Bottom)
    {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|series| (series.name.clone(), legend_entry_color(spec, series)))
            .collect();
        let legend_title = legend_title(spec);
        let legend_height =
            legend_horizontal_band_height(&spec.legend_options, label_font, legend_title.is_some());
        let legend_cy = if spec.legend == LegendPos::Top {
            outer_pad(spec) + title_band + legend_height / 2.0
        } else {
            spec.height - outer_pad(spec) - legend_height / 2.0
        };
        draw_horizontal_legend(
            items,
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
    if has_legend(spec)
        && spec.legend_options.chartjs.is_none()
        && matches!(spec.legend, LegendPos::Left | LegendPos::Right)
    {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|s| (s.name.clone(), legend_entry_color(spec, s)))
            .collect();
        let mut names: Vec<String> = entries.iter().map(|(n, _)| n.clone()).collect();
        let legend_title = legend_title(spec);
        names.extend(legend_title.map(str::to_owned));
        let band_w = legend_band_width_vertical_styled(
            m,
            &names,
            legend_label_font_size(&spec.legend_options, label_font),
            &spec.legend_options,
        );
        let band_x = if spec.legend == LegendPos::Left {
            outer_pad(spec)
        } else if matches!(spec.size_mode, SizeMode::PlotArea) {
            frame.plot_right + outer_pad(spec)
        } else {
            spec.width - outer_pad(spec) - band_w
        };
        draw_vertical_legend_styled(
            items,
            &entries,
            legend_title,
            band_x,
            frame.plot_top,
            frame.plot_bottom,
            ink,
            label_font,
            &spec.legend_options,
            Some(m),
        );
    }

    // 6. Y 軸タイトル(回転テキスト)。プロット左端外側、キャンバス左端(OUTER_PAD)寄りに
    // -90deg で描く。Chart.js の core.scale.js は `_alignStartEnd(align, bottom, top)` を
    // Y 軸に使う: 回転タイトルは bottom-to-top で読むため "start"=下端、"end"=上端が読みの起点/終点。
    // 加えて anchor + -90deg の幾何:
    //   Anchor::Start + -90deg → アンカーから上方向へ伸びる → cy=plot_bottom と組み合わせる
    //   Anchor::End   + -90deg → アンカーから下方向へ伸びる → cy=plot_top    と組み合わせる
    // これで文字列は常にプロット領域内へ収まる。
    if let Some(title) = spec
        .y_axis
        .title
        .as_ref()
        .filter(|_| frame.value_axes.is_empty())
    {
        let cy_center = (frame.plot_top + frame.plot_bottom) / 2.0;
        let (cy, anchor) = match title.align {
            crate::ir::AxisTitleAlign::Start => (frame.plot_bottom, Anchor::Start),
            crate::ir::AxisTitleAlign::End => (frame.plot_top, Anchor::End),
            crate::ir::AxisTitleAlign::Center => (cy_center, Anchor::Middle),
        };
        let x = outer_pad(spec) + y_axis_title_offset(spec, title);
        items.push(axis_title_prim(
            spec,
            title,
            x,
            cy,
            anchor,
            Some(-90.0),
            ink,
        ));
    }

    // 7. X 軸タイトル(水平テキスト)。X ラベル帯のさらに下に置く。
    // Chart.js の core.scale.js は X 軸で `_alignStartEnd(align, left, right)` を使い、
    // 左→右の自然な対応(Start=left, End=right)になる。Y 軸のような入れ替えは不要。
    if let Some(title) = &spec.x_axis.title {
        let (cx, anchor) = match title.align {
            crate::ir::AxisTitleAlign::Start => (frame.plot_left, Anchor::Start),
            crate::ir::AxisTitleAlign::End => (frame.plot_right, Anchor::End),
            crate::ir::AxisTitleAlign::Center => {
                ((frame.plot_left + frame.plot_right) / 2.0, Anchor::Middle)
            }
        };
        let label_band = frame
            .chartjs_x_labels
            .map_or_else(|| x_label_band(spec), |labels| labels.band);
        let y = match title.chartjs.filter(|_| spec.x_axis.top) {
            // Chart.js `drawTitle` on top: the title line sits `padding.top` below the
            // axis box's top edge, so `padding.bottom` above the labels. A box squeezed by
            // the plot's minimum height keeps the title at its top edge.
            Some(metrics) => (x_edge
                - label_band
                - metrics.padding_bottom
                - metrics.line_height / 2.0
                - metrics.extra_lines())
            .max(frame.x_box_top + metrics.padding_top + metrics.line_height / 2.0),
            None => x_axis_title_y(
                spec,
                title,
                x_edge,
                label_band,
                frame.scene_height,
                if has_legend(spec) && spec.legend == LegendPos::Bottom {
                    legend_band_height(spec, m, label_font)
                } else {
                    0.0
                },
            ),
        };
        items.push(axis_title_prim(spec, title, cx, y, anchor, None, ink));
    }
}

/// Draws an extra Chart.js category index scale: its grid over the plot, then its tick
/// marks, border, labels and title in its axis box. `view` is the chart as the scale sees
/// it ([`index_axis_view`]).
fn draw_extra_index_axis(
    items: &mut Vec<Prim>,
    view: &ChartSpec,
    frame: &Frame,
    placed: &FrameIndexAxis,
) {
    let axis = &view.x_axis;
    let (edge, out) = if axis.top {
        (frame.plot_top - placed.offset, -1.0)
    } else {
        (frame.plot_bottom + placed.offset, 1.0)
    };
    let step = placed.labels.map_or(1, |labels| labels.step.max(1));
    let grid_xs = category_grid_xs(view, frame, step);
    if axis.grid.display && !grid_xs.is_empty() {
        let d = grid_xs
            .iter()
            .map(|&x| {
                format!(
                    "M {} {} L {} {}",
                    fmt_num(x),
                    fmt_num(frame.plot_top),
                    fmt_num(x),
                    fmt_num(frame.plot_bottom)
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        items.push(Prim::Path {
            d,
            fill: None,
            stroke: Some(axis.grid.color.unwrap_or(view.theme.grid_color)),
            stroke_width: axis.grid.line_width,
        });
    }
    if axis.grid.draws_tick_marks() {
        let tick_color = axis.grid.resolved_tick_color(view.theme.grid_color);
        let tick_width = axis.grid.resolved_tick_width();
        for &x in &grid_xs {
            items.push(Prim::Line {
                x1: x,
                y1: edge,
                x2: x,
                y2: edge + out * axis.grid.tick_length,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }
    let ink = view.theme.text_color;
    if axis.border.display {
        items.push(Prim::Line {
            x1: frame.plot_left,
            y1: edge,
            x2: frame.plot_right,
            y2: edge,
            stroke: axis.border.color.unwrap_or(ink),
            stroke_width: axis.border.width,
            dash: axis.border.dash.clone(),
        });
    }
    let n = view.categories.len().max(1);
    let shown_count = view.categories.len().div_ceil(step);
    let font = tick_label_font(view, axis);
    let fill = tick_label_ink(view, axis);
    let label_y = x_tick_label_baseline(view, edge);
    for (i, label) in view.categories.iter().enumerate() {
        if axis.ticks.hide_labels {
            break;
        }
        if i % step != 0 || label.is_empty() {
            continue;
        }
        let x = category_x(view, frame, i, n);
        if let Some(labels) = placed.labels.filter(|labels| labels.rotation != 0.0) {
            items.push(chartjs_rotated_x_label(
                view,
                edge,
                labels.rotation,
                x,
                font,
                fill,
                label,
            ));
            continue;
        }
        items.push(tick_label_text(
            axis,
            Prim::Text {
                x,
                y: label_y,
                size: font,
                anchor: x_tick_label_anchor(axis, i / step, shown_count),
                fill,
                content: label.clone(),
                rotate_deg: None,
            },
        ));
    }
    if let Some(title) = &axis.title {
        let (cx, anchor) = match title.align {
            crate::ir::AxisTitleAlign::Start => (frame.plot_left, Anchor::Start),
            crate::ir::AxisTitleAlign::End => (frame.plot_right, Anchor::End),
            crate::ir::AxisTitleAlign::Center => {
                ((frame.plot_left + frame.plot_right) / 2.0, Anchor::Middle)
            }
        };
        let band = placed
            .labels
            .map_or_else(|| x_label_band(view), |labels| labels.band);
        let y = match title.chartjs {
            // The first line of a title on top sits above the others.
            Some(metrics) if axis.top => {
                edge - band
                    - metrics.padding_bottom
                    - metrics.line_height / 2.0
                    - metrics.extra_lines()
            }
            Some(metrics) => edge + band + metrics.padding_top + metrics.line_height / 2.0,
            None => x_axis_title_baseline(edge, band, axis_title_font(view, title), f64::INFINITY),
        };
        items.push(axis_title_prim(view, title, cx, y, anchor, None, ink));
    }
}

/// An x value axis box beyond the first of a horizontal bar chart (`view.x_axis`), `offset`
/// px out from the plot's bottom edge (top edge for an axis on top). With `grid`, its grid
/// lines and tick marks (Chart.js draws every scale's grid before any border); otherwise
/// its border, the labels of `ticks` (pixel x and text) and its title.
pub(crate) fn draw_x_value_axis(
    items: &mut Vec<Prim>,
    view: &ChartSpec,
    plot: (f64, f64, f64, f64),
    offset: f64,
    ticks: &[(f64, String)],
    grid: bool,
) {
    let (plot_left, plot_top, plot_right, plot_bottom) = plot;
    let axis = &view.x_axis;
    let (edge, out) = if axis.top {
        (plot_top - offset, -1.0)
    } else {
        (plot_bottom + offset, 1.0)
    };
    if grid {
        draw_x_value_axis_grid(items, view, (plot_top, plot_bottom), edge, out, ticks);
        return;
    }
    let ink = view.theme.text_color;
    if axis.border.display {
        items.push(Prim::Line {
            x1: plot_left,
            y1: edge,
            x2: plot_right,
            y2: edge,
            stroke: axis.border.color.unwrap_or(ink),
            stroke_width: axis.border.width,
            dash: axis.border.dash.clone(),
        });
    }
    if !axis.ticks.hide_labels {
        let font = tick_label_font(view, axis);
        let fill = tick_label_ink(view, axis);
        let label_y = x_tick_label_baseline(view, edge);
        let count = ticks.len();
        for (index, (x, label)) in ticks.iter().enumerate() {
            let visual = if axis.ticks.reverse {
                count - 1 - index
            } else {
                index
            };
            items.push(tick_label_text(
                axis,
                Prim::Text {
                    x: *x,
                    y: label_y,
                    size: font,
                    anchor: x_tick_label_anchor(axis, visual, count),
                    fill,
                    content: label.clone(),
                    rotate_deg: None,
                },
            ));
        }
    }
    if let Some(title) = &axis.title {
        let (cx, anchor) = match title.align {
            crate::ir::AxisTitleAlign::Start => (plot_left, Anchor::Start),
            crate::ir::AxisTitleAlign::End => (plot_right, Anchor::End),
            crate::ir::AxisTitleAlign::Center => ((plot_left + plot_right) / 2.0, Anchor::Middle),
        };
        let band = x_label_band(view);
        let y = match title.chartjs {
            // The first line of a title on top sits above the others.
            Some(metrics) if axis.top => {
                edge - band
                    - metrics.padding_bottom
                    - metrics.line_height / 2.0
                    - metrics.extra_lines()
            }
            Some(metrics) => edge + band + metrics.padding_top + metrics.line_height / 2.0,
            None => x_axis_title_baseline(edge, band, axis_title_font(view, title), f64::INFINITY),
        };
        items.push(axis_title_prim(view, title, cx, y, anchor, None, ink));
    }
}

/// The grid lines and tick marks of [`draw_x_value_axis`].
fn draw_x_value_axis_grid(
    items: &mut Vec<Prim>,
    view: &ChartSpec,
    (plot_top, plot_bottom): (f64, f64),
    edge: f64,
    out: f64,
    ticks: &[(f64, String)],
) {
    let axis = &view.x_axis;
    if axis.grid.display {
        for &(x, _) in ticks {
            items.push(Prim::Line {
                x1: x,
                y1: plot_top,
                x2: x,
                y2: plot_bottom,
                stroke: axis.grid.color.unwrap_or(view.theme.grid_color),
                stroke_width: axis.grid.line_width,
                dash: Vec::new(),
            });
        }
    }
    if axis.grid.draws_tick_marks() {
        let tick_color = axis.grid.resolved_tick_color(view.theme.grid_color);
        let tick_width = axis.grid.resolved_tick_width();
        for &(x, _) in ticks {
            items.push(Prim::Line {
                x1: x,
                y1: edge,
                x2: x,
                y2: edge + out * axis.grid.tick_length,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }
}

/// The Chart.js legend of a chart that lists its series, fitted to the canvas; `None` for
/// other frontends' legends.
pub(crate) fn chartjs_series_legend<'a>(
    spec: &'a ChartSpec,
    m: &TextMeasurer,
    label_font: f64,
) -> Option<super::chartjs_legend::Placed<'a>> {
    spec.legend_options.chartjs.as_ref()?;
    Some(super::chartjs_legend::Placed::new(
        spec,
        super::chartjs_legend::series_entries(spec),
        m,
        label_font,
    ))
}

/// The height of a top or bottom legend band of a chart that lists its series.
pub(crate) fn legend_band_height(spec: &ChartSpec, m: &TextMeasurer, label_font: f64) -> f64 {
    if spec.legend_options.chartjs.is_some() {
        super::chartjs_legend::Placed::new(
            spec,
            super::chartjs_legend::series_entries(spec),
            m,
            label_font,
        )
        .thickness()
    } else {
        legend_horizontal_band_height(
            &spec.legend_options,
            label_font,
            legend_title(spec).is_some(),
        )
    }
}

/// Draws a Chart.js legend in its band: at the top or bottom edge below / above `title_band`,
/// at the left or right edge, across the canvas (`fullSize`) or the plot `(left, top,
/// right, bottom)`.
pub(crate) fn draw_chartjs_legend(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    placed: &super::chartjs_legend::Placed<'_>,
    title_band: f64,
    plot: (f64, f64, f64, f64),
    ink: Color,
    m: &TextMeasurer,
) {
    let thickness = placed.thickness();
    let full = placed.full_size();
    let (plot_left, plot_top, plot_right, plot_bottom) = plot;
    let (inset_left, inset_top, inset_right, inset_bottom) = spec
        .legend_options
        .chartjs
        .as_deref()
        .map_or((0.0, 0.0, 0.0, 0.0), |legend| legend.canvas_inset);
    let horizontal_span = if full {
        (-inset_left, spec.width + inset_right)
    } else {
        (plot_left, plot_right)
    };
    let vertical_span = if full {
        (-inset_top, spec.height + inset_bottom)
    } else {
        (plot_top, plot_bottom)
    };
    match spec.legend {
        LegendPos::Top => placed.draw(items, outer_pad(spec) + title_band, horizontal_span, ink, m),
        LegendPos::Bottom => placed.draw(
            items,
            spec.height - outer_pad(spec) - thickness,
            horizontal_span,
            ink,
            m,
        ),
        LegendPos::Left => placed.draw(items, outer_pad(spec), vertical_span, ink, m),
        LegendPos::Right => {
            let left = if matches!(spec.size_mode, SizeMode::PlotArea) {
                plot_right + outer_pad(spec)
            } else {
                spec.width - outer_pad(spec) - thickness
            };
            placed.draw(items, left, vertical_span, ink, m);
        }
        LegendPos::None => {}
    }
}

/// The line of a vertical value axis at `x`, unless its `border.display` is off.
fn y_axis_border(spec: &ChartSpec, axis: &AxisSpec, frame: &Frame, x: f64) -> Option<Prim> {
    let border = &axis.border;
    border.display.then(|| Prim::Line {
        x1: x,
        y1: frame.plot_top,
        x2: x,
        y2: frame.plot_bottom,
        stroke: border.color.unwrap_or(spec.theme.text_color),
        stroke_width: border.width,
        dash: border.dash.clone(),
    })
}

/// Draws one value axis of a chart with several: grid lines across the plot, tick labels,
/// tick marks and the rotated title, on the axis's side and at its offset from the plot.
fn draw_value_axis(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    frame: &Frame,
    axis: &AxisSpec,
    placed: &FrameValueAxis,
    primary: bool,
    m: &TextMeasurer,
) {
    let ink = spec.theme.text_color;
    let label_font = tick_label_font(spec, axis);
    let right = placed.side == crate::ir::AxisSide::Right;
    // Outward direction from the plot, and the x of this axis's line.
    let out = if right { 1.0 } else { -1.0 };
    let axis_x = if right {
        frame.plot_right + placed.offset
    } else {
        frame.plot_left - placed.offset
    };
    let grid = &axis.grid;
    let grid_color = grid.color.unwrap_or(spec.theme.grid_color);
    let temporal: &[TemporalTick] = if primary {
        &frame.y_temporal_ticks
    } else {
        &[]
    };
    let (label_x, label_anchor) = y_tick_label_anchor(
        axis,
        axis_x,
        right,
        value_axis_widest_label(spec, axis, &placed.ticks, temporal, m),
        placed.width,
    );
    for (index, &t) in placed.ticks.ticks.iter().enumerate() {
        let y = placed.ys.map(t);
        if grid.display {
            items.push(Prim::Line {
                x1: frame.plot_left,
                y1: y,
                x2: frame.plot_right,
                y2: y,
                stroke: grid_color,
                stroke_width: grid.line_width,
                dash: Vec::new(),
            });
        }
        if !axis.ticks.hide_labels {
            items.push(tick_label_text(
                axis,
                Prim::Text {
                    x: label_x,
                    y: y_tick_label_baseline(axis, y, label_font),
                    size: label_font,
                    anchor: label_anchor,
                    fill: tick_label_ink(spec, axis),
                    content: axis_temporal_tick_label(axis, &placed.ticks, temporal, index, t),
                    rotate_deg: None,
                },
            ));
        }
    }
    if grid.display {
        let minor_grid_color = Color {
            a: grid_color.a,
            ..grid_color
        };
        for &t in &placed.minor_ticks {
            let y = placed.ys.map(t);
            items.push(Prim::Line {
                x1: frame.plot_left,
                y1: y,
                x2: frame.plot_right,
                y2: y,
                stroke: minor_grid_color,
                stroke_width: grid.line_width,
                dash: Vec::new(),
            });
        }
    }
    if grid.draws_tick_marks() {
        let tick_color = grid.resolved_tick_color(spec.theme.grid_color);
        let tick_width = grid.resolved_tick_width();
        for &t in placed.ticks.ticks.iter().chain(placed.minor_ticks.iter()) {
            let y = placed.ys.map(t);
            items.push(Prim::Line {
                x1: axis_x + out * grid.tick_length,
                y1: y,
                x2: axis_x,
                y2: y,
                stroke: tick_color,
                stroke_width: tick_width,
                dash: Vec::new(),
            });
        }
    }
    // Rotated title at the outer edge of the band. A left title reads bottom to top (-90°),
    // a right one top to bottom (+90°), as Chart.js draws them; `start` is the bottom on both.
    if let Some(title) = &axis.title {
        let (cy, anchor) = match (title.align, right) {
            (crate::ir::AxisTitleAlign::Start, false) => (frame.plot_bottom, Anchor::Start),
            (crate::ir::AxisTitleAlign::End, false) => (frame.plot_top, Anchor::End),
            (crate::ir::AxisTitleAlign::Start, true) => (frame.plot_bottom, Anchor::End),
            (crate::ir::AxisTitleAlign::End, true) => (frame.plot_top, Anchor::Start),
            (crate::ir::AxisTitleAlign::Center, _) => {
                ((frame.plot_top + frame.plot_bottom) / 2.0, Anchor::Middle)
            }
        };
        items.push(axis_title_prim(
            spec,
            title,
            axis_x + out * (placed.width - y_axis_title_offset(spec, title)),
            cy,
            anchor,
            Some(if right { 90.0 } else { -90.0 }),
            ink,
        ));
    }
}

const LEGEND_SWATCH_GAP: f64 = 4.0;
const LEGEND_BAND_SIDE_PAD: f64 = 16.0;
const LEGEND_ROW_GAP: f64 = LEGEND_ROW_H - 12.0;

pub fn legend_label_font_size(options: &LegendOptions, default_size: f64) -> f64 {
    options
        .labels_font_size
        .filter(|size| size.is_finite() && *size > 0.0)
        .map(|size| size.min(512.0))
        .unwrap_or(default_size.min(512.0))
}

pub fn legend_label_color(options: &LegendOptions, default_color: Color) -> Color {
    options.labels_color.unwrap_or(default_color)
}

pub(crate) fn legend_title_font_size(options: &LegendOptions, label_font_size: f64) -> f64 {
    options
        .title_font_size
        .filter(|size| size.is_finite() && *size > 0.0)
        .map(|size| size.min(512.0))
        .unwrap_or(label_font_size)
}

fn legend_box_width(options: &LegendOptions) -> f64 {
    options
        .labels_box_width
        .filter(|width| width.is_finite() && *width >= 0.0)
        .map(|width| width.min(10_000.0))
        .unwrap_or(12.0)
}

fn legend_box_height(options: &LegendOptions) -> f64 {
    options
        .labels_box_height
        .filter(|height| height.is_finite() && *height >= 0.0)
        .map(|height| height.min(10_000.0))
        .unwrap_or(12.0)
}

fn legend_labels_padding(options: &LegendOptions, default: f64) -> f64 {
    options
        .labels_padding
        .filter(|padding| padding.is_finite() && *padding >= 0.0)
        .map(|padding| padding.min(10_000.0))
        .unwrap_or(default)
}

pub(crate) fn legend_title_padding(options: &LegendOptions) -> crate::ir::LegendTitlePadding {
    let side = |value: f64| {
        if value.is_finite() && value >= 0.0 {
            value.min(10_000.0)
        } else {
            0.0
        }
    };
    crate::ir::LegendTitlePadding {
        top: side(options.title_padding.top),
        right: side(options.title_padding.right),
        bottom: side(options.title_padding.bottom),
        left: side(options.title_padding.left),
    }
}

fn legend_font_attrs(
    options: &LegendOptions,
    title: bool,
) -> (Option<String>, Option<String>, Option<String>) {
    if title {
        (
            options.title_font_family.clone(),
            options.title_font_weight.clone(),
            options.title_font_style.clone(),
        )
    } else {
        (
            options.labels_font_family.clone(),
            options.labels_font_weight.clone(),
            options.labels_font_style.clone(),
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn legend_text_prim(
    x: f64,
    y: f64,
    size: f64,
    anchor: Anchor,
    fill: Color,
    content: String,
    options: &LegendOptions,
    title: bool,
) -> Prim {
    let (font_family, font_weight, font_style) = legend_font_attrs(options, title);
    if font_family.is_some() || font_weight.is_some() || font_style.is_some() {
        Prim::StyledText(Box::new(StyledText {
            x,
            y,
            size,
            anchor,
            fill,
            content,
            rotate_deg: None,
            baseline: crate::ir::TextBaseline::Alphabetic,
            font_family,
            font_weight,
            font_style,
            stroke: None,
            shadow: None,
        }))
    } else {
        Prim::Text {
            x,
            y,
            size,
            anchor,
            fill,
            content,
            rotate_deg: None,
        }
    }
}

/// Vega-Lite's legend `symbolSize` 100: a 10 px stroke.
const LEGEND_STROKE_LENGTH: f64 = 10.0;

fn legend_marker(
    items: &mut Vec<Prim>,
    x: f64,
    y: f64,
    color: Color,
    index: usize,
    options: &LegendOptions,
) {
    let width = legend_box_width(options);
    let height = legend_box_height(options);
    if let Some(stroke) = options
        .legend_strokes
        .as_ref()
        .and_then(|strokes| strokes.get(index))
    {
        let cx = x + width / 2.0;
        let cy = y + height / 2.0;
        let half = LEGEND_STROKE_LENGTH.min(width) / 2.0;
        items.push(Prim::Line {
            x1: cx - half,
            y1: cy,
            x2: cx + half,
            y2: cy,
            stroke: color,
            stroke_width: stroke.width,
            dash: stroke.dash.clone(),
        });
        return;
    }
    if !options.labels_use_point_style {
        items.push(Prim::Rect {
            x,
            y,
            w: width,
            h: height,
            fill: color,
        });
        return;
    }
    legend_point_marker(items, x, y, width, height, color, options);
}

/// The point-style legend marker drawn inside the `width` × `height` box at `(x, y)`.
fn legend_point_marker(
    items: &mut Vec<Prim>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    color: Color,
    options: &LegendOptions,
) {
    let cx = x + width / 2.0;
    let cy = y + height / 2.0;
    let stroke_width = (width.min(height) / 7.0).max(1.0);
    let line = |x1, y1, x2, y2| Prim::Line {
        x1,
        y1,
        x2,
        y2,
        stroke: color,
        stroke_width,
        dash: Vec::new(),
    };
    let polygon = |points: &[(f64, f64)]| {
        let mut data = String::new();
        for (index, (px, py)) in points.iter().enumerate() {
            if index == 0 {
                data.push_str(&format!("M {} {}", fmt_num(*px), fmt_num(*py)));
            } else {
                data.push_str(&format!(" L {} {}", fmt_num(*px), fmt_num(*py)));
            }
        }
        data.push_str(" Z");
        Prim::Path {
            d: data,
            fill: Some(color),
            stroke: None,
            stroke_width: 0.0,
        }
    };
    match options
        .labels_point_style
        .unwrap_or(LegendPointStyle::Circle)
    {
        LegendPointStyle::Circle => items.push(Prim::Circle {
            cx,
            cy,
            r: width.min(height) / 2.0,
            fill: color,
            stroke: color,
            stroke_width: 0.0,
        }),
        LegendPointStyle::Cross => {
            items.push(line(cx, y, cx, y + height));
            items.push(line(x, cy, x + width, cy));
        }
        LegendPointStyle::CrossRot => {
            items.push(line(x, y, x + width, y + height));
            items.push(line(x, y + height, x + width, y));
        }
        LegendPointStyle::Dash => {
            let dash_width = width * 0.6;
            items.push(line(cx - dash_width / 2.0, cy, cx + dash_width / 2.0, cy));
        }
        LegendPointStyle::Line => items.push(line(x, cy, x + width, cy)),
        LegendPointStyle::Rect | LegendPointStyle::RectRounded => items.push(Prim::Rect {
            x,
            y,
            w: width,
            h: height,
            fill: color,
        }),
        LegendPointStyle::RectRot => items.push(polygon(&[
            (cx, y),
            (x + width, cy),
            (cx, y + height),
            (x, cy),
        ])),
        LegendPointStyle::Triangle => items.push(polygon(&[
            (cx, y),
            (x + width, y + height),
            (x, y + height),
        ])),
        LegendPointStyle::Star => {
            let radius = width.min(height) / 2.0;
            let points: Vec<(f64, f64)> = (0..10)
                .map(|index| {
                    let angle =
                        -std::f64::consts::FRAC_PI_2 + index as f64 * std::f64::consts::PI / 5.0;
                    let scale = if index % 2 == 0 { 1.0 } else { 0.45 };
                    (
                        cx + angle.cos() * radius * scale,
                        cy + angle.sin() * radius * scale,
                    )
                })
                .collect();
            items.push(polygon(&points));
        }
    }
}

/// Legend swatch color of a series. Chart.js draws a point-style legend with the first
/// point's style (`getStyle(0)`), so `pointBackgroundColor` colors it; a box legend keeps
/// the dataset color.
pub(crate) fn legend_entry_color(spec: &ChartSpec, series: &crate::ir::Series) -> Color {
    // Scatter and bubble controllers have no dataset element, so Chart.js's legend
    // `getStyle(undefined)` falls back to datum 0's point options for them.
    let point_controller = matches!(
        series.series_type,
        crate::ir::SeriesType::Scatter | crate::ir::SeriesType::Bubble
    );
    if point_controller || spec.legend_options.labels_use_point_style {
        series.legend_marker_fill()
    } else {
        series.fill_at(0)
    }
}

/// Chart.js `PointElement.size()`: the marker at its hover radius (`pointHoverRadius`, 4 by
/// default) plus its outline, doubled. Zero for a hidden point.
pub(crate) fn chartjs_point_size(series: &crate::ir::Series, index: usize) -> f64 {
    const DEFAULT_RADIUS: f64 = 3.0;
    let radius = series.marker_radius_at(index).unwrap_or(DEFAULT_RADIUS);
    chartjs_point_element_size(radius, series.marker_border_width_at(index))
}

/// Chart.js `PointElement.size()` of a point of `radius`: zero for a radius of 0 (or NaN,
/// which `radius || 0` turns into 0); any other radius, negative ones included, counts at
/// least the hover radius (4), and the border adds to it (`radius && borderWidth || 0`).
fn chartjs_point_element_size(radius: f64, border_width: f64) -> f64 {
    const HOVER_RADIUS: f64 = 4.0;
    if radius.is_nan() || radius == 0.0 {
        return 0.0;
    }
    let border_width = if border_width.is_nan() {
        0.0
    } else {
        border_width
    };
    (radius.max(HOVER_RADIUS) + border_width) * 2.0
}

/// Chart.js `LineController.getMaxOverflow()`: half the widest of the line and its first
/// and last points.
pub(crate) fn chartjs_line_overflow(series: &crate::ir::Series, point_count: usize) -> f64 {
    let border = series
        .line_style
        .as_ref()
        .and_then(|style| style.line_width)
        .unwrap_or(series.stroke_width)
        .max(0.0);
    let Some(last) = point_count.checked_sub(1) else {
        return border;
    };
    border
        .max(chartjs_point_size(series, 0))
        .max(chartjs_point_size(series, last))
        / 2.0
}

/// Chart.js `getMaxOverflow()` of every drawn dataset of `spec`, the widest of them, as
/// `Chart.update` reads it before the datasets are updated (see
/// [`chartjs_series_max_overflow`]).
pub(crate) fn chartjs_max_overflow(spec: &ChartSpec) -> f64 {
    chartjs_series_max_overflow(&spec.kind, &spec.series)
}

/// Chart.js `getMaxOverflow()` of `series` in a chart of `kind`, the widest of them: how far
/// points and lines may reach past the chart area. `Chart.update` asks for it before any
/// dataset is updated, when a line dataset's own options are not resolved yet, so on the
/// first render a line counts only its first and last points (its `borderWidth` reads as
/// 0, and a line without data as 0). Scatter points and bubbles count their widest point;
/// bars count nothing.
pub(crate) fn chartjs_series_max_overflow<'a>(
    kind: &ChartKind,
    series: impl IntoIterator<Item = &'a crate::ir::Series>,
) -> f64 {
    use crate::ir::SeriesType;
    const DEFAULT_BUBBLE_RADIUS: f64 = 3.0;
    let widest_point = |series: &crate::ir::Series, bubble: bool| {
        (0..series.points.len())
            .map(|index| {
                if !bubble {
                    return chartjs_point_size(series, index);
                }
                // `item.r && +item.r`, else the dataset `radius` (3 by default).
                let radius = series.points[index]
                    .r
                    .or(series.marker_radius_at(index))
                    .unwrap_or(DEFAULT_BUBBLE_RADIUS);
                chartjs_point_element_size(radius, series.marker_border_width_at(index))
            })
            .filter(|size| !size.is_nan())
            .fold(0.0, f64::max)
            / 2.0
    };
    let line = |series: &crate::ir::Series| {
        let count = if series.points.is_empty() {
            series.values.len()
        } else {
            series.points.len()
        };
        let Some(last) = count.checked_sub(1) else {
            return 0.0;
        };
        chartjs_point_size(series, 0).max(chartjs_point_size(series, last)) / 2.0
    };
    let shows_line = |series: &crate::ir::Series| {
        series
            .line_style
            .as_ref()
            .is_some_and(|style| style.show_line)
    };
    series
        .into_iter()
        .map(|series| {
            let own_type = match (kind, series.series_type) {
                (_, SeriesType::Line) => SeriesType::Line,
                (_, SeriesType::Scatter) => SeriesType::Scatter,
                (_, SeriesType::Bubble) => SeriesType::Bubble,
                (ChartKind::Line { .. }, SeriesType::Bar) => SeriesType::Line,
                (ChartKind::Scatter, SeriesType::Bar) => SeriesType::Scatter,
                (ChartKind::Bubble, SeriesType::Bar) => SeriesType::Bubble,
                // Bars, and the series of charts without Chart.js points or lines.
                _ => return 0.0,
            };
            match own_type {
                SeriesType::Line => line(series),
                SeriesType::Scatter if shows_line(series) => line(series),
                SeriesType::Scatter => widest_point(series, false),
                _ => widest_point(series, true),
            }
        })
        .filter(|overflow| overflow.is_finite())
        .fold(0.0, f64::max)
}

/// Chart.js `layout.autoPadding`: moves the plot edges (left, top, right, bottom) in so
/// each keeps at least the widest dataset overflow from the chart's edge, less the room a
/// padded parent already keeps there.
pub(crate) fn chartjs_auto_padded_edges(
    spec: &ChartSpec,
    (left, top, right, bottom): (f64, f64, f64, f64),
) -> (f64, f64, f64, f64) {
    // Only a canvas has the edges Chart.js pads from.
    let Some(auto) = spec
        .chartjs_auto_padding
        .filter(|auto| auto.enabled && matches!(spec.size_mode, SizeMode::Canvas))
    else {
        return (left, top, right, bottom);
    };
    let outside = auto.outside;
    let overflow = chartjs_max_overflow(spec).max(auto.hidden_overflow);
    if overflow <= 0.0 {
        return (left, top, right, bottom);
    }
    let room = |kept: f64| (overflow - kept).max(0.0);
    // A plot squeezed to its minimum size by the axes keeps that size: the padding gives
    // way rather than collapse it.
    let min = super::bar::MIN_HORIZONTAL_PLOT_WIDTH;
    let pad = |start: f64, end: f64, start_room: f64, end_limit: f64| {
        let (padded_start, padded_end) = (start.max(start_room), end.min(end_limit));
        if padded_end - padded_start >= min.min(end - start) {
            (padded_start, padded_end)
        } else {
            (start, end.max(start))
        }
    };
    let (left, right) = pad(
        left,
        right,
        room(outside.left),
        spec.width - room(outside.right),
    );
    let (top, bottom) = pad(
        top,
        bottom,
        room(outside.top),
        spec.height - room(outside.bottom),
    );
    (left, top, right, bottom)
}

/// Chart.js `defaultClip` rectangle of a line dataset: a side whose scale sets `min` or
/// `max` clips at the plot edge, the others allow `overflow` pixels past it (sides swap on a
/// reversed scale). Chart.js picks the sides by axis, not by pixel direction: `left` /
/// `right` take the x scale's start / end and `bottom` / `top` the y scale's.
///
/// `bounds` is (left, top, right, bottom) in the frame the line is drawn in. With
/// `transposed` (a horizontal chart drawn in a frame whose x is the canvas y), `x_axis` is
/// the canvas y scale and `y_axis` the canvas x scale, and the rectangle comes back in that
/// frame.
pub(crate) fn chartjs_default_clip_rect(
    bounds: (f64, f64, f64, f64),
    x_axis: &crate::ir::AxisSpec,
    y_axis: &crate::ir::AxisSpec,
    transposed: bool,
    overflow: f64,
) -> crate::scene::ClipRect {
    // (start, end) padding of one scale.
    let sides = |axis: &crate::ir::AxisSpec| {
        let min = if axis.min.is_some() || axis.ticks.min_set {
            0.0
        } else {
            overflow
        };
        let max = if axis.max.is_some() || axis.ticks.max_set {
            0.0
        } else {
            overflow
        };
        if axis.ticks.reverse {
            (max, min)
        } else {
            (min, max)
        }
    };
    let (left_pad, top_pad, right_pad, bottom_pad) = if transposed {
        // Canvas: left/right = y_axis start/end, bottom/top = x_axis start/end; the frame's
        // left is the canvas top and its top the canvas left.
        let (canvas_left, canvas_right) = sides(y_axis);
        let (canvas_bottom, canvas_top) = sides(x_axis);
        (canvas_top, canvas_left, canvas_bottom, canvas_right)
    } else {
        let (left, right) = sides(x_axis);
        let (bottom, top) = sides(y_axis);
        (left, top, right, bottom)
    };
    let (left, top, right, bottom) = bounds;
    let (left, top, right, bottom) = (
        left - left_pad,
        top - top_pad,
        right + right_pad,
        bottom + bottom_pad,
    );
    crate::scene::ClipRect {
        x: left,
        y: top,
        w: (right - left).max(0.0),
        h: (bottom - top).max(0.0),
    }
}

/// Like [`wrap_line_cap_join`], and also clips the styled lines at `clip`: a round or square
/// cap at an end cut back to the plot edge would otherwise reach past it, where Chart.js
/// clips the dataset. Default butt/miter lines are left as they are.
pub fn wrap_line_cap_join_clipped(
    items: &mut Vec<Prim>,
    start: usize,
    style: Option<&crate::ir::DatasetLineStyle>,
    clip: crate::scene::ClipRect,
) {
    let styled = style.is_some_and(|style| (style.cap, style.join) != Default::default())
        && items.len() > start;
    wrap_line_cap_join(items, start, style);
    if styled {
        let styled = items.pop().expect("wrapped above");
        items.push(Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: Some(Box::new(clip)),
            children: vec![styled],
        });
    }
}

/// Wrap the dataset line primitives drawn since `start` in a [`Prim::StrokeStyle`] when the
/// dataset sets a Chart.js `borderCapStyle` / `borderJoinStyle` other than butt / miter.
pub fn wrap_line_cap_join(
    items: &mut Vec<Prim>,
    start: usize,
    style: Option<&crate::ir::DatasetLineStyle>,
) {
    let Some(style) = style else {
        return;
    };
    if (style.cap, style.join) == Default::default() || items.len() <= start {
        return;
    }
    let children = items.drain(start..).collect();
    items.push(Prim::StrokeStyle {
        cap: style.cap,
        join: style.join,
        children,
    });
}

/// A Chart.js point marker, drawn like Chart.js `drawPoint`: every shape is inscribed in
/// the circle of radius `r` and turned by `rotation` degrees, `rect` is a square of half
/// side `r·√½`, `star` is the `cross` and `crossRot` strokes together, and `dash` runs
/// from the centre to the edge. The point is filled and then stroked only when its
/// `borderWidth` is positive, so the stroke-only shapes (`cross`, `crossRot`, `star`,
/// `dash`, `line`) draw nothing at width 0.
#[allow(clippy::too_many_arguments)]
pub fn chartjs_point_marker(
    items: &mut Vec<Prim>,
    cx: f64,
    cy: f64,
    r: f64,
    fill: Color,
    stroke: Color,
    stroke_width: f64,
    style: Option<DatasetPointStyle>,
    rotation: f64,
) {
    chartjs_point_marker_stretched(
        items,
        cx,
        cy,
        r,
        None,
        fill,
        stroke,
        stroke_width,
        style,
        rotation,
    );
}

/// [`chartjs_point_marker`] stretched to `width` like Chart.js `drawPointLegend(…, w)`
/// (a legend's `pointStyleWidth`): the horizontal offsets that Chart.js scales by the
/// radius are scaled by `w / 2` instead and the vertical ones are kept, so an upright
/// circle draws an ellipse `w` wide, `rect` a rectangle and `line` spans `w` across.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chartjs_point_marker_stretched(
    items: &mut Vec<Prim>,
    cx: f64,
    cy: f64,
    r: f64,
    width: Option<f64>,
    fill: Color,
    stroke: Color,
    stroke_width: f64,
    style: Option<DatasetPointStyle>,
    rotation: f64,
) {
    use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, PI};
    if r.is_nan() || r <= 0.0 || !r.is_finite() {
        return;
    }
    // `w / 2` when stretched (`if (w)`: a zero or NaN width draws the plain shape).
    let half_width = width.filter(|w| *w > 0.0 && w.is_finite()).map(|w| w / 2.0);
    let wide = |plain: f64| half_width.unwrap_or(plain);
    let stroked = stroke_width > 0.0;
    let line_width = if stroked { stroke_width } else { 0.0 };
    let rad = if rotation.is_finite() {
        rotation.to_radians()
    } else {
        0.0
    };
    // Chart.js adds every stroke of a shape to one path and strokes it once, so the
    // segments of `cross` / `star` share one path and never darken where they overlap.
    let segment = |strokes: &mut String, (x1, y1): (f64, f64), (x2, y2): (f64, f64)| {
        if !strokes.is_empty() {
            strokes.push(' ');
        }
        strokes.push_str(&format!(
            "M {} {} L {} {}",
            fmt_num(x1),
            fmt_num(y1),
            fmt_num(x2),
            fmt_num(y2)
        ));
    };
    let mut strokes = String::new();
    // The two strokes of Chart.js `cross` at angle `rad`.
    let cross = |strokes: &mut String, rad: f64| {
        let (sin, cos) = rad.sin_cos();
        let (xo, yo) = (cos * r, sin * r);
        let (xow, yow) = (cos * wide(r), sin * wide(r));
        segment(strokes, (cx - xow, cy - yo), (cx + xow, cy + yo));
        segment(strokes, (cx + yow, cy - xo), (cx - yow, cy + xo));
    };
    let polygon = |items: &mut Vec<Prim>, points: &[(f64, f64)]| {
        let mut d = String::new();
        for (index, (x, y)) in points.iter().enumerate() {
            let command = if index == 0 { "M" } else { " L" };
            d.push_str(&format!("{command} {} {}", fmt_num(*x), fmt_num(*y)));
        }
        d.push_str(" Z");
        items.push(Prim::Path {
            d,
            fill: Some(fill),
            stroke: stroked.then_some(stroke),
            stroke_width: line_width,
        });
    };
    let diamond = |items: &mut Vec<Prim>, rad: f64| {
        let (sin, cos) = rad.sin_cos();
        let (xo, yo) = (cos * r, sin * r);
        let (xow, yow) = (cos * wide(r), sin * wide(r));
        polygon(
            items,
            &[
                (cx - xow, cy - yo),
                (cx + yow, cy - xo),
                (cx + xow, cy + yo),
                (cx - yow, cy + xo),
            ],
        );
    };
    match style.unwrap_or(DatasetPointStyle::Circle) {
        DatasetPointStyle::Hidden => {}
        DatasetPointStyle::Triangle => {
            let half = wide(r);
            let corner = |rad: f64| (cx + rad.sin() * half, cy - rad.cos() * r);
            polygon(
                items,
                &[
                    corner(rad),
                    corner(rad + 2.0 * PI / 3.0),
                    corner(rad + 4.0 * PI / 3.0),
                ],
            );
        }
        DatasetPointStyle::RectRounded => {
            let corner_radius = r * 0.516;
            let size = r - corner_radius;
            let size_w = half_width.map_or(size, |half| half - corner_radius);
            let (sin, cos) = (rad + FRAC_PI_4).sin_cos();
            let (xo, yo) = (cos * size, sin * size);
            let (xow, yow) = (cos * size_w, sin * size_w);
            // Arc centres and start angles, clockwise from the top-left corner.
            let corners = [
                ((cx - xow, cy - yo), rad - PI),
                ((cx + yow, cy - xo), rad - FRAC_PI_2),
                ((cx + xow, cy + yo), rad),
                ((cx - yow, cy + xo), rad + FRAC_PI_2),
            ];
            let at = |(x, y): (f64, f64), angle: f64| {
                (
                    x + angle.cos() * corner_radius,
                    y + angle.sin() * corner_radius,
                )
            };
            let mut d = String::new();
            for (index, (centre, start)) in corners.iter().enumerate() {
                let (sx, sy) = at(*centre, *start);
                let (ex, ey) = at(*centre, start + FRAC_PI_2);
                let command = if index == 0 { "M" } else { " L" };
                d.push_str(&format!(
                    "{command} {} {} A {} {} 0 0 1 {} {}",
                    fmt_num(sx),
                    fmt_num(sy),
                    fmt_num(corner_radius),
                    fmt_num(corner_radius),
                    fmt_num(ex),
                    fmt_num(ey)
                ));
            }
            d.push_str(" Z");
            items.push(Prim::Path {
                d,
                fill: Some(fill),
                stroke: stroked.then_some(stroke),
                stroke_width: line_width,
            });
        }
        DatasetPointStyle::Rect if rotation == 0.0 || !rotation.is_finite() => {
            let size = FRAC_1_SQRT_2 * r;
            let half = wide(size);
            polygon(
                items,
                &[
                    (cx - half, cy - size),
                    (cx + half, cy - size),
                    (cx + half, cy + size),
                    (cx - half, cy + size),
                ],
            );
        }
        DatasetPointStyle::Rect => diamond(items, rad + FRAC_PI_4),
        DatasetPointStyle::RectRot => diamond(items, rad),
        DatasetPointStyle::Cross => cross(&mut strokes, rad),
        DatasetPointStyle::CrossRot => cross(&mut strokes, rad + FRAC_PI_4),
        DatasetPointStyle::Star => {
            cross(&mut strokes, rad);
            cross(&mut strokes, rad + FRAC_PI_4);
        }
        DatasetPointStyle::Line => {
            let (sin, cos) = rad.sin_cos();
            // Stretched, the line spans `w` across whatever its rotation.
            let xo = wide(cos * r);
            segment(
                &mut strokes,
                (cx - xo, cy - sin * r),
                (cx + xo, cy + sin * r),
            );
        }
        DatasetPointStyle::Dash => {
            let (sin, cos) = rad.sin_cos();
            segment(&mut strokes, (cx, cy), (cx + cos * wide(r), cy + sin * r));
        }
        // Circles, and the Vega-Lite shapes Chart.js never produces, draw as circles
        // like Chart.js's default branch; stretched, as an ellipse.
        _ => match half_width {
            Some(rx) => items.push(Prim::Path {
                d: format!(
                    "M {} {} A {} {} 0 1 0 {} {} A {} {} 0 1 0 {} {} Z",
                    fmt_num(cx - rx),
                    fmt_num(cy),
                    fmt_num(rx),
                    fmt_num(r),
                    fmt_num(cx + rx),
                    fmt_num(cy),
                    fmt_num(rx),
                    fmt_num(r),
                    fmt_num(cx - rx),
                    fmt_num(cy),
                ),
                fill: Some(fill),
                stroke: stroked.then_some(stroke),
                stroke_width: line_width,
            }),
            None => items.push(Prim::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
                stroke_width: line_width,
            }),
        },
    }
    if stroked && !strokes.is_empty() {
        items.push(Prim::Path {
            d: strokes,
            fill: None,
            stroke: Some(stroke),
            stroke_width,
        });
    }
}

/// Turn the primitives of a point marker by `degrees` around its center.
///
/// Markers are circles, lines and paths of absolute `M`, `L`, `C` and `Z` commands.
pub(super) fn rotate_marker(items: &mut [Prim], cx: f64, cy: f64, degrees: f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let turn = |x: f64, y: f64| {
        let (dx, dy) = (x - cx, y - cy);
        (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
    };
    for item in items {
        match item {
            Prim::Line { x1, y1, x2, y2, .. } => {
                (*x1, *y1) = turn(*x1, *y1);
                (*x2, *y2) = turn(*x2, *y2);
            }
            Prim::Path { d, .. } => {
                let mut turned = String::with_capacity(d.len());
                let mut x = None;
                for token in d.split(' ') {
                    let number = token.parse::<f64>().ok();
                    match (number, x.take()) {
                        (Some(number), None) => {
                            x = Some(number);
                            continue;
                        }
                        (Some(y), Some(known_x)) => {
                            let (x, y) = turn(known_x, y);
                            push_token(&mut turned, &fmt_num(x));
                            push_token(&mut turned, &fmt_num(y));
                        }
                        (None, _) => push_token(&mut turned, token),
                    }
                }
                *d = turned;
            }
            _ => {}
        }
    }
}

fn push_token(path: &mut String, token: &str) {
    if !path.is_empty() {
        path.push(' ');
    }
    path.push_str(token);
}

/// Add one Chart.js dataset marker centered at `(cx, cy)` with radius `r`.
#[allow(clippy::too_many_arguments)]
pub fn dataset_point_marker(
    items: &mut Vec<Prim>,
    cx: f64,
    cy: f64,
    r: f64,
    fill: Color,
    stroke: Color,
    stroke_width: f64,
    style: Option<DatasetPointStyle>,
) {
    if !r.is_finite() || r <= 0.0 {
        return;
    }

    let style = style.unwrap_or(DatasetPointStyle::Circle);
    if style == DatasetPointStyle::Hidden {
        return;
    }
    let line = |x1, y1, x2, y2| Prim::Line {
        x1,
        y1,
        x2,
        y2,
        stroke,
        stroke_width: if stroke_width > 0.0 {
            stroke_width
        } else {
            1.0
        },
        dash: Vec::new(),
    };
    let polygon = |points: &[(f64, f64)]| {
        let mut d = String::new();
        for (index, (x, y)) in points.iter().enumerate() {
            if index == 0 {
                d.push_str(&format!("M {} {}", fmt_num(*x), fmt_num(*y)));
            } else {
                d.push_str(&format!(" L {} {}", fmt_num(*x), fmt_num(*y)));
            }
        }
        d.push_str(" Z");
        Prim::Path {
            d,
            fill: Some(fill),
            stroke: (stroke_width > 0.0).then_some(stroke),
            stroke_width,
        }
    };

    match style {
        DatasetPointStyle::Hidden => {}
        DatasetPointStyle::Circle => items.push(Prim::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
            stroke_width,
        }),
        DatasetPointStyle::Cross => {
            items.push(line(cx - r, cy, cx + r, cy));
            items.push(line(cx, cy - r, cx, cy + r));
        }
        DatasetPointStyle::CrossRot => {
            items.push(line(cx - r, cy - r, cx + r, cy + r));
            items.push(line(cx - r, cy + r, cx + r, cy - r));
        }
        DatasetPointStyle::Dash | DatasetPointStyle::Line => {
            let half_length = if style == DatasetPointStyle::Dash {
                r * 0.6
            } else {
                r
            };
            items.push(line(cx - half_length, cy, cx + half_length, cy));
        }
        DatasetPointStyle::Rect => items.push(polygon(&[
            (cx - r, cy - r),
            (cx + r, cy - r),
            (cx + r, cy + r),
            (cx - r, cy + r),
        ])),
        DatasetPointStyle::RectRounded => {
            let x0 = cx - r;
            let x1 = cx + r;
            let y0 = cy - r;
            let y1 = cy + r;
            let radius = r * 0.25;
            let curve = radius * 0.552_284_749_830_793_6;
            let d = format!(
                "M {} {} L {} {} C {} {} {} {} {} {} L {} {} C {} {} {} {} {} {} L {} {} C {} {} {} {} {} {} L {} {} C {} {} {} {} {} {} Z",
                fmt_num(x0 + radius),
                fmt_num(y0),
                fmt_num(x1 - radius),
                fmt_num(y0),
                fmt_num(x1 - radius + curve),
                fmt_num(y0),
                fmt_num(x1),
                fmt_num(y0 + radius - curve),
                fmt_num(x1),
                fmt_num(y0 + radius),
                fmt_num(x1),
                fmt_num(y1 - radius),
                fmt_num(x1),
                fmt_num(y1 - radius + curve),
                fmt_num(x1 - radius + curve),
                fmt_num(y1),
                fmt_num(x1 - radius),
                fmt_num(y1),
                fmt_num(x0 + radius),
                fmt_num(y1),
                fmt_num(x0 + radius - curve),
                fmt_num(y1),
                fmt_num(x0),
                fmt_num(y1 - radius + curve),
                fmt_num(x0),
                fmt_num(y1 - radius),
                fmt_num(x0),
                fmt_num(y0 + radius),
                fmt_num(x0),
                fmt_num(y0 + radius - curve),
                fmt_num(x0 + radius - curve),
                fmt_num(y0),
                fmt_num(x0 + radius),
                fmt_num(y0),
            );
            items.push(Prim::Path {
                d,
                fill: Some(fill),
                stroke: (stroke_width > 0.0).then_some(stroke),
                stroke_width,
            });
        }
        DatasetPointStyle::RectRot => {
            items.push(polygon(&[
                (cx, cy - r),
                (cx + r, cy),
                (cx, cy + r),
                (cx - r, cy),
            ]));
        }
        DatasetPointStyle::Star => {
            let inner_radius = r * 0.45;
            let points: Vec<(f64, f64)> = (0..10)
                .map(|index| {
                    let angle =
                        -std::f64::consts::FRAC_PI_2 + index as f64 * std::f64::consts::PI / 5.0;
                    let radius = if index % 2 == 0 { r } else { inner_radius };
                    (cx + angle.cos() * radius, cy + angle.sin() * radius)
                })
                .collect();
            items.push(polygon(&points));
        }
        DatasetPointStyle::Triangle => {
            items.push(polygon(&[(cx, cy - r), (cx + r, cy + r), (cx - r, cy + r)]));
        }
        DatasetPointStyle::VegaCross => {
            let s = r * 0.4;
            items.push(polygon(&[
                (cx - r, cy - s),
                (cx - r, cy + s),
                (cx - s, cy + s),
                (cx - s, cy + r),
                (cx + s, cy + r),
                (cx + s, cy + s),
                (cx + r, cy + s),
                (cx + r, cy - s),
                (cx + s, cy - s),
                (cx + s, cy - r),
                (cx - s, cy - r),
                (cx - s, cy - s),
            ]));
        }
        DatasetPointStyle::VegaTriangleUp
        | DatasetPointStyle::VegaTriangleDown
        | DatasetPointStyle::VegaTriangleLeft
        | DatasetPointStyle::VegaTriangleRight => {
            let h = r * 3f64.sqrt() / 2.0;
            let points = match style {
                DatasetPointStyle::VegaTriangleUp => [(0.0, -h), (-r, h), (r, h)],
                DatasetPointStyle::VegaTriangleDown => [(0.0, h), (-r, -h), (r, -h)],
                DatasetPointStyle::VegaTriangleLeft => [(-h, 0.0), (h, -r), (h, r)],
                _ => [(h, 0.0), (-h, -r), (-h, r)],
            };
            items.push(polygon(&points.map(|(x, y)| (cx + x, cy + y))));
        }
        DatasetPointStyle::VegaPath(path) => items.push(Prim::Path {
            d: path.data(cx, cy, r),
            fill: Some(fill),
            stroke: (stroke_width > 0.0).then_some(stroke),
            stroke_width,
        }),
    }
}

pub fn legend_entry_width_styled(
    m: &TextMeasurer,
    name: &str,
    font_size: f64,
    options: &LegendOptions,
) -> f64 {
    legend_box_width(options)
        + LEGEND_SWATCH_GAP
        + m.width(name, font_size.min(512.0) as f32) as f64
}

pub fn legend_band_width_vertical_styled(
    m: &TextMeasurer,
    names: &[String],
    font_size: f64,
    options: &LegendOptions,
) -> f64 {
    let measure_font_size = if options.title_display {
        font_size.max(legend_title_font_size(options, font_size))
    } else {
        font_size
    };
    let max_w = names
        .iter()
        .map(String::as_str)
        .chain(
            options
                .hidden_entries
                .iter()
                .map(|entry| entry.name.as_str()),
        )
        .map(|name| m.width(name, measure_font_size.min(512.0) as f32) as f64)
        .fold(0.0, f64::max);
    let padding = legend_title_padding(options);
    legend_box_width(options)
        + LEGEND_SWATCH_GAP
        + max_w
        + LEGEND_BAND_SIDE_PAD
        + padding.left
        + padding.right
}

/// 凡例用の上側/下側帯高。既存の 26px 帯を下限にし、タイトルと指定 font/box に応じて広げる。
pub fn legend_horizontal_band_height(
    options: &LegendOptions,
    default_font_size: f64,
    has_title: bool,
) -> f64 {
    let font_size = legend_label_font_size(options, default_font_size);
    let labels_height = LEGEND_BAND
        .max(font_size + 8.0)
        .max(legend_box_height(options) + 8.0);
    if has_title {
        let title_font = legend_title_font_size(options, font_size);
        let padding = legend_title_padding(options);
        labels_height + title_font + padding.top + padding.bottom + 4.0
    } else {
        labels_height
    }
}

fn legend_vertical_row_height(options: &LegendOptions, default_font_size: f64) -> f64 {
    let font_size = legend_label_font_size(options, default_font_size);
    let gap = legend_labels_padding(options, LEGEND_ROW_GAP);
    let content_height = font_size.max(legend_box_height(options));
    if options.labels_padding.is_some() {
        content_height + gap
    } else {
        LEGEND_ROW_H.max(content_height + gap)
    }
}

fn legend_vertical_title_height(options: &LegendOptions, default_font_size: f64) -> f64 {
    let font_size =
        legend_title_font_size(options, legend_label_font_size(options, default_font_size));
    let padding = legend_title_padding(options);
    (font_size + LEGEND_ROW_GAP + padding.top + padding.bottom).max(LEGEND_ROW_H)
}

/// Legend entries with the hidden Chart.js datasets' entries put back at their positions:
/// name, color and whether the entry is struck through.
fn legend_rows<'a>(
    entries: &'a [(String, Color)],
    options: &'a LegendOptions,
) -> Vec<(&'a str, Color, bool)> {
    let hidden = &options.hidden_entries;
    let mut rows = Vec::with_capacity(entries.len() + hidden.len());
    let mut shown = entries.iter();
    let mut hidden_iter = hidden.iter().peekable();
    for position in 0..entries.len() + hidden.len() {
        if hidden_iter
            .peek()
            .is_some_and(|entry| entry.position <= position)
        {
            let entry = hidden_iter.next().expect("peeked");
            rows.push((entry.name.as_str(), entry.color, true));
        } else if let Some((name, color)) = shown.next() {
            rows.push((name.as_str(), *color, false));
        } else if let Some(entry) = hidden_iter.next() {
            rows.push((entry.name.as_str(), entry.color, true));
        }
    }
    rows
}

/// Chart.js `decorateText` strikethrough: a 2px line in the text color across the label,
/// halfway up its glyphs (taken as the cap height, about 0.7 em).
pub(crate) fn legend_strikethrough(
    x: f64,
    baseline: f64,
    width: f64,
    font_size: f64,
    color: Color,
) -> Prim {
    let y = baseline - font_size * LEGEND_STRIKE_HEIGHT_RATIO;
    Prim::Line {
        x1: x,
        y1: y,
        x2: x + width,
        y2: y,
        stroke: color,
        stroke_width: 2.0,
        dash: Vec::new(),
    }
}

/// Half the cap height of the legend font, in em: where Chart.js strikes a label through.
const LEGEND_STRIKE_HEIGHT_RATIO: f64 = 0.35;

/// The order in which legend entries are drawn: `options.order` when it is a
/// permutation of the entries, otherwise the series order; then `reverse`.
fn legend_indices(options: &LegendOptions, len: usize) -> Vec<usize> {
    let mut indices: Vec<usize> = match &options.order {
        Some(order)
            if order.len() == len && {
                let mut seen = vec![false; len];
                order
                    .iter()
                    .all(|&index| index < len && !std::mem::replace(&mut seen[index], true))
            } =>
        {
            order.clone()
        }
        _ => (0..len).collect(),
    };
    if options.reverse {
        indices.reverse();
    }
    indices
}

/// Top/Bottom 凡例を横並びに描く。
#[allow(clippy::too_many_arguments)]
pub fn draw_horizontal_legend(
    items: &mut Vec<Prim>,
    entries: &[(String, Color)],
    title: Option<&str>,
    canvas_width: f64,
    band_center_y: f64,
    default_font_size: f64,
    default_ink: Color,
    m: &TextMeasurer,
    options: &LegendOptions,
) {
    let font_size = legend_label_font_size(options, default_font_size);
    let label_ink = legend_label_color(options, default_ink);
    let box_width = legend_box_width(options);
    let box_height = legend_box_height(options);
    let gap = legend_labels_padding(options, LEGEND_BAND_SIDE_PAD);
    let entries = legend_rows(entries, options);
    let widths: Vec<f64> = entries
        .iter()
        .map(|(name, _, _)| legend_entry_width_styled(m, name, font_size, options))
        .collect();
    let total_width = widths.iter().sum::<f64>() + gap * entries.len().saturating_sub(1) as f64;
    let start_x = match options.align {
        LegendAlign::Start => 0.0,
        LegendAlign::Center => (canvas_width - total_width) / 2.0,
        LegendAlign::End => canvas_width - total_width,
    };

    let band_height = legend_horizontal_band_height(options, default_font_size, title.is_some());
    let title_height = if let Some(title) = title {
        let title_size = legend_title_font_size(options, font_size);
        let padding = legend_title_padding(options);
        let title_block_height = title_size + padding.top + padding.bottom + 4.0;
        let band_top = band_center_y - band_height / 2.0;
        let title_y = band_top + padding.top + title_size / 2.0 + title_size * TEXT_BASELINE_RATIO;
        let title_ink = options.title_color.unwrap_or(label_ink);
        let title_x = match options.align {
            LegendAlign::Start => padding.left,
            LegendAlign::Center => canvas_width / 2.0,
            LegendAlign::End => canvas_width - padding.right,
        };
        let anchor = match options.align {
            LegendAlign::Start => Anchor::Start,
            LegendAlign::Center => Anchor::Middle,
            LegendAlign::End => Anchor::End,
        };
        items.push(legend_text_prim(
            title_x,
            title_y,
            title_size,
            anchor,
            title_ink,
            title.to_string(),
            options,
            true,
        ));
        title_block_height
    } else {
        0.0
    };
    let label_band_center =
        band_center_y - band_height / 2.0 + title_height + (band_height - title_height) / 2.0;

    let indices = legend_indices(options, entries.len());
    let mut cursor_x = start_x;
    for index in indices {
        let (name, color, struck) = entries[index];
        legend_marker(
            items,
            cursor_x,
            label_band_center - box_height / 2.0,
            color,
            index,
            options,
        );
        let text_x = cursor_x + box_width + LEGEND_SWATCH_GAP;
        let baseline = label_band_center + font_size * TEXT_BASELINE_RATIO;
        items.push(legend_text_prim(
            text_x,
            baseline,
            font_size,
            Anchor::Start,
            label_ink,
            name.to_string(),
            options,
            false,
        ));
        if struck {
            items.push(legend_strikethrough(
                text_x,
                baseline,
                m.width(name, font_size.min(512.0) as f32) as f64,
                font_size,
                label_ink,
            ));
        }
        cursor_x += widths[index] + gap;
    }
}

/// 縦置き凡例(Left/Right)の帯幅。空名も幅計算に含める。
pub fn legend_band_width_vertical(m: &TextMeasurer, names: &[String], font_size: f64) -> f64 {
    legend_band_width_vertical_styled(m, names, font_size, &LegendOptions::default())
}

/// 縦置き凡例。既存の利用側に対する既定スタイルの互換 wrapper。
#[allow(clippy::too_many_arguments)]
pub fn draw_vertical_legend(
    items: &mut Vec<Prim>,
    entries: &[(String, Color)],
    title: Option<&str>,
    band_x: f64,
    plot_top: f64,
    plot_bottom: f64,
    ink: Color,
    font_size: f64,
) {
    draw_vertical_legend_styled(
        items,
        entries,
        title,
        band_x,
        plot_top,
        plot_bottom,
        ink,
        font_size,
        &LegendOptions::default(),
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_vertical_legend_styled(
    items: &mut Vec<Prim>,
    entries: &[(String, Color)],
    title: Option<&str>,
    band_x: f64,
    plot_top: f64,
    plot_bottom: f64,
    default_ink: Color,
    default_font_size: f64,
    options: &LegendOptions,
    m: Option<&TextMeasurer>,
) {
    let font_size = legend_label_font_size(options, default_font_size);
    let ink = legend_label_color(options, default_ink);
    let box_height = legend_box_height(options);
    let row_height = legend_vertical_row_height(options, default_font_size);
    let padding = legend_title_padding(options);
    let title_size = legend_title_font_size(options, font_size);
    let title_height = title.map_or(0.0, |_| legend_vertical_title_height(options, font_size));
    let entries = legend_rows(entries, options);
    let group_h = entries.len() as f64 * row_height + title_height;
    let start_y = match options.align {
        LegendAlign::Start => plot_top,
        LegendAlign::Center => (plot_top + plot_bottom - group_h) / 2.0,
        LegendAlign::End => plot_bottom - group_h,
    };
    if let Some(title) = title {
        let title_y = start_y + title_height / 2.0 + title_size * TEXT_BASELINE_RATIO;
        let title_ink = options.title_color.unwrap_or(ink);
        items.push(legend_text_prim(
            band_x + padding.left,
            title_y,
            title_size,
            Anchor::Start,
            title_ink,
            title.to_string(),
            options,
            true,
        ));
    }
    let indices = legend_indices(options, entries.len());
    for (row, index) in indices.into_iter().enumerate() {
        let (name, color, struck) = entries[index];
        let row_top = start_y + title_height + row as f64 * row_height;
        let row_center = row_top + row_height / 2.0;
        legend_marker(
            items,
            band_x,
            row_center - box_height / 2.0,
            color,
            index,
            options,
        );
        let text_x = band_x + legend_box_width(options) + LEGEND_SWATCH_GAP;
        let baseline = row_center + font_size * TEXT_BASELINE_RATIO;
        items.push(legend_text_prim(
            text_x,
            baseline,
            font_size,
            Anchor::Start,
            ink,
            name.to_string(),
            options,
            false,
        ));
        if struck && let Some(m) = m {
            let width = m.width(name, font_size.min(512.0) as f32) as f64;
            items.push(legend_strikethrough(
                text_x, baseline, width, font_size, ink,
            ));
        }
    }
}

/// 凡例 1 エントリの占有幅。既定では swatch(12) + gap(4) + label + trailing(16)。
pub fn legend_entry_width(m: &TextMeasurer, name: &str, font_size: f64) -> f64 {
    legend_entry_width_styled(m, name, font_size, &LegendOptions::default()) + LEGEND_BAND_SIDE_PAD
}

/// 値ラベルの Prim::Text を生成する(フォント=size、内容=fmt_num(v)/fmt_num_log(v))。
/// 全チャート種でデータラベル生成を一元化する。x/y/anchor/fill/size は呼び出し側が決める。
/// `is_log` は値軸が対数スケールかどうか(対数軸を持ちうるのは Bar/Line のみ。
/// pie/mixed/radial 等、対数軸を取りえない呼び出し元は常に `false` を渡す)。
/// `false` なら従来通り `fmt_num`(小数2桁丸め)、`true` なら `fmt_num_log`
/// (有効数字ベース、広レンジ対応)を使う — 対数軸では `fmt_num` の丸めにより
/// 0.0003 のような小さい実値のラベルが "0" に潰れてしまうため(実機バグ、
/// PR #144 の自動レビューで指摘)。
pub fn value_label(
    x: f64,
    y: f64,
    size: f64,
    anchor: Anchor,
    fill: Color,
    v: f64,
    is_log: bool,
) -> Prim {
    Prim::Text {
        x,
        y,
        size,
        anchor,
        fill,
        content: if is_log {
            crate::num::fmt_num_log(v)
        } else {
            fmt_num(v)
        },
        rotate_deg: None,
    }
}

/// Categories the series has no datum for (Chart.js object data); see
/// [`crate::ir::DatasetLineStyle::absent_categories`].
pub(crate) fn absent_categories(series: &crate::ir::Series) -> &[bool] {
    series
        .line_style
        .as_deref()
        .map_or(&[], |style| style.absent_categories.as_slice())
}

/// Mark the categories a line, area or trail series has no record for, which its path
/// passes over instead of breaking.
pub(crate) fn set_absent_categories(series: &mut crate::ir::Series, absent: Vec<bool>) {
    if absent.contains(&true) {
        line_style(series).absent_categories = absent;
    } else if let Some(style) = &mut series.line_style {
        style.absent_categories.clear();
    }
}

/// Fill what `prim` fills with the gradient of `series`, if it has one.
pub(crate) fn with_gradient(prim: Prim, series: &crate::ir::Series) -> Prim {
    let gradient = series.line_style.as_ref();
    match gradient.and_then(|style| style.gradient.as_ref()) {
        Some(gradient) => gradient_filled(prim, gradient),
        None => prim,
    }
}

fn gradient_filled(prim: Prim, gradient: &std::sync::Arc<crate::ir::VegaGradient>) -> Prim {
    let shape = |d: String, opacity: f32| {
        Prim::GradientShape(Box::new(crate::scene::GradientShape {
            d,
            gradient: gradient.clone(),
            opacity,
        }))
    };
    match prim {
        Prim::Rect { x, y, w, h, fill } => {
            let [left, top, right, bottom] = [x, y, x + w, y + h].map(fmt_num);
            let d =
                format!("M {left} {top} L {right} {top} L {right} {bottom} L {left} {bottom} Z");
            shape(d, fill.a)
        }
        Prim::Path {
            d,
            fill: Some(fill),
            stroke: None,
            ..
        } => shape(d, fill.a),
        // The outline is a piece of its own over the gradient.
        Prim::Path {
            d,
            fill: Some(fill),
            stroke,
            stroke_width,
        } => Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: None,
            children: vec![
                shape(d.clone(), fill.a),
                Prim::Path {
                    d,
                    fill: None,
                    stroke,
                    stroke_width,
                },
            ],
        },
        Prim::Group {
            translate_x,
            translate_y,
            clip,
            children,
        } => Prim::Group {
            translate_x,
            translate_y,
            clip,
            children: children
                .into_iter()
                .map(|child| gradient_filled(child, gradient))
                .collect(),
        },
        other => other,
    }
}

/// The series' line style, created with the look of a series without one.
pub(crate) fn line_style(series: &mut crate::ir::Series) -> &mut crate::ir::DatasetLineStyle {
    series.line_style.get_or_insert_with(|| {
        Box::new(crate::ir::DatasetLineStyle {
            show_line: true,
            point_style: None,
            border_dash: Vec::new(),
            border_dash_offset: 0.0,
            chartjs: false,
            line_width: None,
            absent_categories: Vec::new(),
            row_categories: Vec::new(),
            ordered: false,
            path_groups: Vec::new(),
            vega_path: None,
            points: Default::default(),
            cap: Default::default(),
            join: Default::default(),
            clip: None,
            window_context: None,
            fill: None,
            offset: (0.0, 0.0),
            gradient: None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_skip_spacing_needs_majors_spaced_like_the_first_index() {
        // Chart.js `getEvenSpacing` starts from the first major's index: [6, 30, 54] is
        // not even, so the spacing is 72 / 18.
        assert_eq!(super::auto_skip_spacing(&[6, 30, 54], 72, 18.0), 4.0);
        // [24, 48] is even (24): the first factor of 24 above 72 / 18 is 6.
        assert_eq!(super::auto_skip_spacing(&[24, 48], 72, 18.0), 6.0);
    }

    #[test]
    fn an_x_axis_on_top_draws_its_box_above_the_plot() {
        // Chart.js 4.6.2, legend on top: the x box (28.4 tall) moves from below
        // the chart area to above it, and the value labels' half line and padding (10.2)
        // stay under it.
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let parse = |position: &str| {
            crate::frontend::chartjs::parse(
                &format!(
                    r#"{{"type":"line","data":{{"labels":["Jan","Feb","Mar"],
                        "datasets":[{{"label":"a","data":[3,5,2]}}]}},
                        "options":{{"scales":{{"x":{{"position":"{position}",
                          "title":{{"display":true,"text":"Month"}}}}}}}}}}"#
                ),
                true,
            )
            .unwrap()
        };
        let below = parse("bottom");
        let above = parse("top");
        assert!(above.x_axis.top && !below.x_axis.top);
        let (below_frame, above_frame) = (compute(&below, &m), compute(&above, &m));
        let label_band = 28.4;
        let title_band = 22.4;
        assert!(
            (above_frame.plot_top - below_frame.plot_top - label_band - title_band).abs() < 1e-9
        );
        assert!((above_frame.plot_bottom - (above.height - 10.2)).abs() < 1e-9);

        let mut items = Vec::new();
        draw_frame(&mut items, &above, &above_frame, &m);
        let top = above_frame.plot_top;
        let text_y = |content: &str| {
            items.iter().find_map(|item| match item {
                Prim::Text { y, content: c, .. } if c == content => Some(*y),
                Prim::StyledText(text) if text.content == content => Some(text.y),
                _ => None,
            })
        };
        // Label middle 18.2 above the chart area (tick 8, padding 3, half line 7.2).
        let label = text_y("Jan").unwrap();
        assert!((label - (top - 18.2 + 12.0 * TEXT_BASELINE_RATIO)).abs() < 1e-9);
        // Title middle `padding.bottom` (4) and half a line (7.2) above the labels.
        let title = text_y("Month").unwrap();
        assert!((title - (top - label_band - 4.0 - 7.2)).abs() < 1e-9);
        // Tick marks rise from the chart area's top edge.
        assert!(items.iter().any(|item| matches!(
            item,
            Prim::Line { y1, y2, .. } if *y1 == top && (*y2 - (top - 8.0)).abs() < 1e-9
        )));
    }

    #[test]
    fn extra_x_scales_stack_their_boxes_in_declaration_order() {
        // Chart.js 4.6.2: `x2` (declared first), `x` (titled) and `x3` all at the bottom
        // stack outwards from the chart area in that order: boxes 28.4, 50.8 and 28.4 tall.
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let parse = |scales: &str| {
            crate::frontend::chartjs::parse(
                &format!(
                    r#"{{"type":"line","data":{{"labels":["Jan","Feb","Mar"],
                        "datasets":[{{"label":"a","data":[3,5,2]}}]}},
                        "options":{{"scales":{{{scales}}}}}}}"#
                ),
                true,
            )
            .unwrap()
        };
        let x = r#""x":{"title":{"display":true,"text":"Month"}}"#;
        let alone = parse(x);
        let stacked = parse(&format!(
            r#""x2":{{"axis":"x","labels":["one","two","three"]}},{x},"x3":{{"axis":"x","labels":["a","b"]}}"#
        ));
        let (alone_frame, frame) = (compute(&alone, &m), compute(&stacked, &m));
        assert!((alone_frame.plot_bottom - frame.plot_bottom - 2.0 * 28.4).abs() < 1e-9);
        assert!((frame.x_axis_offset - 28.4).abs() < 1e-9);
        let offsets: Vec<f64> = frame.extra_x_axes.iter().map(|axis| axis.offset).collect();
        assert!((offsets[0] - 0.0).abs() < 1e-9 && (offsets[1] - 28.4 - 50.8).abs() < 1e-9);

        let mut items = Vec::new();
        draw_frame(&mut items, &stacked, &frame, &m);
        let text_y = |content: &str| {
            items.iter().find_map(|item| match item {
                Prim::Text { y, content: c, .. } if c == content => Some(*y),
                Prim::StyledText(text) if text.content == content => Some(text.y),
                _ => None,
            })
        };
        let baseline = |edge: f64| edge + 11.0 + 7.2 + 12.0 * TEXT_BASELINE_RATIO;
        let bottom = frame.plot_bottom;
        assert!((text_y("one").unwrap() - baseline(bottom)).abs() < 1e-9);
        assert!((text_y("Jan").unwrap() - baseline(bottom + 28.4)).abs() < 1e-9);
        assert!((text_y("Month").unwrap() - (bottom + 2.0 * 28.4 + 4.0 + 7.2)).abs() < 1e-9);
        assert!((text_y("a").unwrap() - baseline(bottom + 28.4 + 50.8)).abs() < 1e-9);
        // `x3` has two labels: its ends sit at the plot's edges, as `x`'s first and last.
        let text_x = |content: &str| {
            items.iter().find_map(|item| match item {
                Prim::Text { x, content: c, .. } if c == content => Some(*x),
                _ => None,
            })
        };
        assert_eq!(text_x("a"), text_x("Jan"));
        assert_eq!(text_x("b"), text_x("Mar"));
    }

    #[test]
    fn a_squeezed_top_x_title_stays_in_its_box() {
        // A title too large for the canvas: the plot keeps its minimum height, and the
        // title keeps to the top of the axis box, where Chart.js `drawTitle` puts it.
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"line","data":{"labels":["Jan","Feb"],"datasets":[{"data":[3,5]}]},
              "options":{"plugins":{"legend":{"display":false}},
                "scales":{"x":{"position":"top",
                  "title":{"display":true,"text":"Huge","font":{"size":400}}}}}}"#,
            true,
        )
        .unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let title = items.iter().find_map(|item| match item {
            Prim::StyledText(text) if text.content == "Huge" => Some(text.y),
            _ => None,
        });
        assert!(title.unwrap() >= frame.x_box_top + 4.0 + 400.0 * 1.2 / 2.0 - 1e-9);
    }

    #[test]
    fn bars_on_two_x_scales_split_each_category() {
        // Chart.js 4.6.2 `_getAxisCount`: each dataset is alone on its scale, but the
        // category still holds two bars, the `x2` one second; `x2`'s box sits on top.
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"bar","data":{"labels":["Jan","Feb"],"datasets":[
                {"data":[3,5]},{"data":[2,3],"xAxisID":"x2"}]},
              "options":{"scales":{"x":{},"x2":{"position":"top","labels":["Q1","Q2"]}}}}"#,
            true,
        )
        .unwrap();
        let slots = BarSlots::of(&spec);
        assert_eq!(slots.at(&spec, 0, 0), (0, 2));
        assert_eq!(slots.at(&spec, 1, 0), (1, 2));
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let label_y = items.iter().find_map(|item| match item {
            Prim::Text { y, content, .. } if content == "Q1" => Some(*y),
            _ => None,
        });
        let top = frame.plot_top;
        assert!((label_y.unwrap() - (top - 18.2 + 12.0 * TEXT_BASELINE_RATIO)).abs() < 1e-9);
        assert!((frame.extra_x_axes[0].offset - 0.0).abs() < 1e-9);
    }

    #[test]
    fn bars_on_an_extra_x_scale_group_by_their_stack_ids() {
        // Chart.js 4.6.2 `_getStacks` reads the bar's own index scale: `x2` leaves
        // `stacked` unset, so its two bars of stack "s" share one slot although
        // `x.stacked` is false (centres 147.26 / 300.85 / 300.85, width 138.23).
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[3,5]},
                {"data":[2,3],"xAxisID":"x2","stack":"s"},{"data":[1,2],"xAxisID":"x2","stack":"s"}]},
              "options":{"scales":{"x":{"stacked":false},"x2":{"position":"top"},"y":{"stacked":false}}}}"#,
            true,
        )
        .unwrap();
        let slots = BarSlots::of(&spec);
        assert_eq!(slots.at(&spec, 0, 0), (0, 2));
        assert_eq!(slots.at(&spec, 1, 0), (1, 2));
        assert_eq!(slots.at(&spec, 2, 0), (1, 2));
        // Chart.js paints datasets last to first, so the first `x2` bar ends on top.
        assert!(bars_may_overlap(&spec));

        // All bars on one scale besides `x`: its own (unset) `stacked` groups them.
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[2],"xAxisID":"x2","stack":"s"},
                {"data":[1],"xAxisID":"x2","stack":"s"}]},
              "options":{"scales":{"x":{"stacked":false},"x2":{}}}}"#,
            true,
        )
        .unwrap();
        let slots = BarSlots::of(&spec);
        assert_eq!(slots.at(&spec, 0, 0), (0, 1));
        assert_eq!(slots.at(&spec, 1, 0), (0, 1));

        // Without a scale `x`, the first declared x scale's `stacked: true` puts bars
        // without a stack id in one slot.
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[2]},{"data":[1]}]},
              "options":{"scales":{"xa":{"axis":"x","stacked":true}}}}"#,
            true,
        )
        .unwrap();
        let slots = BarSlots::of(&spec);
        assert_eq!(slots.at(&spec, 0, 0), (0, 1));
        assert_eq!(slots.at(&spec, 1, 0), (0, 1));
        // The same with both datasets naming that scale.
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[2],"xAxisID":"x2"},
                {"data":[1],"xAxisID":"x2"}]},
              "options":{"scales":{"x2":{"axis":"x","stacked":true},"y":{"stacked":false}}}}"#,
            true,
        )
        .unwrap();
        let slots = BarSlots::of(&spec);
        assert_eq!(slots.at(&spec, 0, 0), (0, 1));
        assert_eq!(slots.at(&spec, 1, 0), (0, 1));
    }

    #[test]
    fn a_time_axis_without_ticks_keeps_only_the_tick_length() {
        // Chart.js 4.6.2: `unit: day` with two points inside one day has no tick and an
        // x scale 8px tall (the tick length alone).
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"line","data":{"labels":[1704103200000,1704117600000],
                "datasets":[{"data":[1,2]}]},
                "options":{"scales":{"x":{"type":"time","time":{"unit":"day"}}}}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let time = chartjs_x_time(&spec, &m, 700.0).unwrap();
        assert!(time.kept.is_empty());
        assert_eq!(time.labels.band, 8.0);
    }

    #[test]
    fn huge_x_titles_keep_a_positive_plot_height() {
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let data =
            r#"{"values":[{"a":"A","b":28},{"a":"B","b":55},{"a":"C","b":43},{"a":"D","b":91}]}"#;
        let plot_height = |mark: &str, height: u32, encoding: &str| {
            let json = format!(
                r#"{{"width":300,"height":{height},"mark":"{mark}","data":{data},"encoding":{encoding}}}"#
            );
            let spec = crate::frontend::vegalite::parse(&json, true).unwrap();
            let (top, bottom) = match spec.kind {
                ChartKind::Scatter => {
                    let l = crate::layout::scatter::compute_scatter_layout(&spec, &m);
                    (l.plot_top, l.plot_bottom)
                }
                ChartKind::Bar {
                    horizontal: true, ..
                } => {
                    let l = crate::layout::bar::horizontal_bar_layout(&spec, &m);
                    (l.plot_top, l.plot_bottom)
                }
                _ => {
                    let f = compute(&spec, &m);
                    (f.plot_top, f.plot_bottom)
                }
            };
            bottom - top
        };
        let title = r#","axis":{"title":"T","titleFontSize":160}"#;
        for (mark, encoding) in [
            (
                "bar",
                r#"{"x":{"field":"a","type":"nominal"TITLE},"y":{"field":"b","type":"quantitative"}}"#,
            ),
            (
                "point",
                r#"{"x":{"field":"b","type":"quantitative"TITLE},"y":{"field":"b","type":"quantitative"}}"#,
            ),
            (
                "bar",
                r#"{"y":{"field":"a","type":"nominal"},"x":{"field":"b","type":"quantitative"TITLE}}"#,
            ),
        ] {
            // From roomy canvases down to ones barely taller than their x labels.
            for height in [200, 100, 80, 70] {
                let untitled = plot_height(mark, height, &encoding.replace("TITLE", ""));
                let titled = plot_height(mark, height, &encoding.replace("TITLE", title));
                assert!(untitled > 0.0, "{height} {encoding}: no room even untitled");
                // The title never takes the plot below MIN_PLOT_HEIGHT, nor below what
                // the canvas leaves without a title when that is smaller.
                assert!(
                    titled >= untitled.min(MIN_PLOT_HEIGHT) - 1e-9,
                    "{height} {encoding}: {titled} vs {untitled}"
                );
            }
        }
    }
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::ir::{
        AxisBorder, AxisGrid, AxisSpec, AxisTitle, AxisTitleAlign, ChartKind, ChartSpec, Color,
        LegendPos, LineInterpolation, Point, ScaleKind, Series, SeriesType, SizeMode, XPositions,
    };
    use crate::text::TextMeasurer;

    fn make_bar_spec(n: usize, width: f64) -> ChartSpec {
        let palette = crate::palette::PALETTE.to_vec();
        ChartSpec {
            kind: ChartKind::Bar {
                horizontal: false,
                placement_stacked: false,
                value_stacked: false,
                group_explicit_stacks: false,
                implicit_value_stacks: false,
            },
            categories: (0..n).map(|i| format!("Cat{i:04}")).collect(),
            x_positions: XPositions::Category,
            y_positions: XPositions::Category,
            series: vec![Series {
                legend_stroke: None,
                name: String::new(),
                values: vec![1.0; n],
                points: Vec::<Point>::new(),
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
                begin_at_zero: true,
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
                begin_at_zero: true,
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
            width,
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
    fn apply_hard_axis_bounds_does_not_apply_chartjs_default_limit_to_other_frontends() {
        let mut spec = make_bar_spec(1, 100.0);
        spec.x_axis.ticks = crate::ir::AxisTickOptions::default();
        let ticks = NiceTicks {
            min: 0.0,
            max: 11.0,
            step: 1.0,
            ticks: (0..=11).map(f64::from).collect(),
            overflow: Default::default(),
        };

        let bounded = apply_hard_axis_bounds(ticks, &spec.x_axis);

        assert_eq!(bounded.ticks.len(), 12);
    }

    #[test]
    fn apply_hard_axis_bounds_caps_ticks_when_limit_is_explicit() {
        let mut spec = make_bar_spec(1, 100.0);
        spec.x_axis.ticks.max_ticks_limit = Some(3);
        let ticks = NiceTicks {
            min: 0.0,
            max: 11.0,
            step: 1.0,
            ticks: (0..=11).map(f64::from).collect(),
            overflow: Default::default(),
        };

        let bounded = apply_hard_axis_bounds(ticks, &spec.x_axis);

        assert_eq!(bounded.ticks, vec![0.0, 6.0, 11.0]);
        assert_eq!(bounded.step, 6.0);
    }

    fn temporal_spec(unix_millis: Vec<i64>) -> ChartSpec {
        let mut spec = make_bar_spec(unix_millis.len(), 720.0);
        spec.kind = ChartKind::Line {
            stacked: false,
            stacked_missing_values_are_gaps: false,
            layered_overlays: false,
            implicit_stacks: false,
        };
        spec.categories = unix_millis
            .iter()
            .map(|millis| format!("source-{millis}"))
            .collect();
        spec.x_positions = XPositions::Temporal { unix_millis };
        spec.series[0].name = "regressions".into();
        spec.series[0].series_type = SeriesType::Line;
        spec.series[0].stroke = spec.series[0].fill.clone();
        spec.size_mode = SizeMode::PlotArea;
        spec
    }

    fn temporal_dogfood_spec() -> ChartSpec {
        let day = 86_400_000;
        let mut spec = temporal_spec(vec![0, 2 * day, 4 * day]);
        spec.height = 320.0;
        spec.legend = LegendPos::Right;
        spec.legend_title = Some("metric".into());
        spec.x_axis.title = Some(AxisTitle {
            text: "date".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        spec.y_axis.title = Some(AxisTitle {
            text: "subtests".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        let grid = Color {
            r: 224,
            g: 224,
            b: 224,
            a: 0.15,
        };
        spec.x_axis.grid.color = Some(grid);
        spec.x_axis.grid.draw_ticks = true;
        spec.x_axis.grid.tick_color = Some(spec.theme.text_color);
        spec.x_axis.grid.tick_length = 4.0;
        spec.y_axis.grid.color = Some(grid);
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_color = Some(spec.theme.text_color);
        spec.y_axis.grid.tick_length = 4.0;
        spec
    }

    #[test]
    fn temporal_x_distances_follow_elapsed_time() {
        let spec = temporal_spec(vec![0, 86_400_000, 3 * 86_400_000]);
        let frame = compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let x0 = line_x(&spec, &frame, 0);
        let x1 = line_x(&spec, &frame, 1);
        let x2 = line_x(&spec, &frame, 2);
        assert!(((x1 - x0) / (x2 - x0) - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn chartjs_timeseries_x_spaces_irregular_dates_equally() {
        let mut spec = temporal_spec(vec![0, 86_400_000, 4 * 86_400_000]);
        spec.x_axis.scale_kind = ScaleKind::Timeseries;
        let frame = compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let x0 = line_x(&spec, &frame, 0);
        let x1 = line_x(&spec, &frame, 1);
        let x2 = line_x(&spec, &frame, 2);

        assert!(((x1 - x0) / (x2 - x0) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn chartjs_temporal_y_supports_time_and_timeseries_mapping() {
        let day = 86_400_000_i64;
        let mut time_spec = temporal_spec(vec![0, day, 2 * day]);
        time_spec.y_axis.scale_kind = ScaleKind::Time;
        time_spec.y_axis.time = Some(crate::ir::TimeOptions::default());
        time_spec.series[0].values = vec![0.0, day as f64, (4 * day) as f64];
        let time_frame = compute(&time_spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let time_y0 = time_frame.ys.map(0.0);
        let time_y1 = time_frame.ys.map(day as f64);
        let time_y4 = time_frame.ys.map((4 * day) as f64);
        assert!(((time_y0 - time_y1) / (time_y0 - time_y4) - 0.25).abs() < 1e-9);

        let mut timeseries_spec = time_spec;
        timeseries_spec.y_axis.scale_kind = ScaleKind::Timeseries;
        let timeseries_frame = compute(&timeseries_spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let y0 = timeseries_frame.ys.map(0.0);
        let y1 = timeseries_frame.ys.map(day as f64);
        let y4 = timeseries_frame.ys.map((4 * day) as f64);
        assert!(((y0 - y1) / (y0 - y4) - 0.5).abs() < 1e-9);
        assert!(matches!(timeseries_frame.ys, ValueScale::Temporal(_)));
    }

    #[test]
    fn temporal_x_handles_full_i64_domain() {
        let spec = temporal_spec(vec![i64::MIN, 0, i64::MAX]);
        let frame = compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let left = line_x(&spec, &frame, 0);
        let middle = line_x(&spec, &frame, 1);
        let right = line_x(&spec, &frame, 2);

        assert_eq!(left, frame.plot_left);
        assert_eq!(right, frame.plot_right);
        assert!(((middle - left) / (right - left) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn plot_area_mode_preserves_requested_plot_size() {
        let spec = temporal_dogfood_spec();
        let frame = compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        assert_eq!(frame.plot_right - frame.plot_left, 720.0);
        assert_eq!(frame.plot_bottom - frame.plot_top, 320.0);
        assert!(frame.scene_width > 720.0);
        assert!(frame.scene_height > 320.0);
    }

    #[test]
    fn plot_area_contains_long_start_and_end_x_axis_titles() {
        const TITLE: &str = "a long horizontal axis title that exceeds the plot width";
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();

        for (align, expected_anchor) in [
            (AxisTitleAlign::Start, Anchor::Start),
            (AxisTitleAlign::End, Anchor::End),
        ] {
            let mut spec = temporal_spec(vec![0, 1_000]);
            spec.width = 24.0;
            spec.x_axis.title = Some(AxisTitle {
                text: TITLE.into(),
                color: None,
                font_size: None,
                align,
                ..Default::default()
            });
            let frame = compute(&spec, &m);
            let mut items = Vec::new();
            draw_frame(&mut items, &spec, &frame, &m);
            let (x, size, anchor) = items
                .iter()
                .find_map(|item| match item {
                    Prim::Text {
                        x,
                        size,
                        anchor,
                        content,
                        rotate_deg: None,
                        ..
                    } if content == TITLE => Some((*x, *size, *anchor)),
                    _ => None,
                })
                .expect("x-axis title");
            assert_eq!(anchor, expected_anchor);
            let width = m.width(TITLE, size as f32) as f64;
            let (left, right) = if anchor == Anchor::Start {
                (x, x + width)
            } else {
                assert_eq!(anchor, Anchor::End);
                (x - width, x)
            };
            assert!(left >= 0.0, "{align:?}: left={left}");
            assert!(
                right <= frame.scene_width,
                "{align:?}: right={right}, scene={}",
                frame.scene_width
            );
            assert_eq!(frame.plot_right - frame.plot_left, spec.width);
            assert_eq!(frame.plot_bottom - frame.plot_top, spec.height);
        }
    }

    #[test]
    fn plot_area_contains_long_start_and_end_rotated_y_axis_titles() {
        const TITLE: &str = "a long rotated axis title that exceeds the plot height";
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();

        for (align, expected_anchor) in [
            (AxisTitleAlign::Start, Anchor::Start),
            (AxisTitleAlign::End, Anchor::End),
        ] {
            let mut spec = temporal_spec(vec![0, 1_000]);
            spec.height = 24.0;
            spec.y_axis.title = Some(AxisTitle {
                text: TITLE.into(),
                color: None,
                font_size: None,
                align,
                ..Default::default()
            });
            let frame = compute(&spec, &m);
            let mut items = Vec::new();
            draw_frame(&mut items, &spec, &frame, &m);
            let (y, size, anchor) = items
                .iter()
                .find_map(|item| match item {
                    Prim::Text {
                        y,
                        size,
                        anchor,
                        content,
                        rotate_deg: Some(-90.0),
                        ..
                    } if content == TITLE => Some((*y, *size, *anchor)),
                    _ => None,
                })
                .expect("rotated y-axis title");
            assert_eq!(anchor, expected_anchor);
            let height = m.width(TITLE, size as f32) as f64;
            let (top, bottom) = if anchor == Anchor::Start {
                (y - height, y)
            } else {
                assert_eq!(anchor, Anchor::End);
                (y, y + height)
            };
            assert!(top >= 0.0, "{align:?}: top={top}");
            assert!(
                bottom <= frame.scene_height,
                "{align:?}: bottom={bottom}, scene={}",
                frame.scene_height
            );
            assert_eq!(frame.plot_right - frame.plot_left, spec.width);
            assert_eq!(frame.plot_bottom - frame.plot_top, spec.height);
        }
    }

    #[test]
    fn plot_area_scene_contains_tall_right_legend() {
        let mut spec = temporal_spec(vec![0, 1]);
        spec.height = 18.0;
        spec.legend = LegendPos::Right;
        spec.legend_title = Some("metric".into());
        let template = spec.series[0].clone();
        spec.series = (0..6)
            .map(|i| {
                let mut series = template.clone();
                series.name = format!("series-{i}");
                series
            })
            .collect();

        let frame = compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let group_h = (spec.series.len() + 1) as f64 * LEGEND_ROW_H;
        let start_y = (frame.plot_top + frame.plot_bottom - group_h) / 2.0;
        assert!(start_y >= 0.0);
        assert!(start_y + group_h <= frame.scene_height);
        assert_eq!(frame.plot_bottom - frame.plot_top, spec.height);
    }

    #[test]
    fn plot_area_scene_contains_last_temporal_tick_label() {
        let spec = temporal_spec(vec![100, 900]);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let (x, label) = items
            .iter()
            .find_map(|item| match item {
                Prim::Text { x, content, .. } if content == ".900" => Some((*x, content)),
                _ => None,
            })
            .expect("last temporal tick label");
        let right = x + m.width(label, spec.theme.font_size as f32) as f64 / 2.0;
        assert!(
            right <= frame.scene_width,
            "label right {right} exceeds scene width {}",
            frame.scene_width
        );
    }

    #[test]
    fn plot_area_scene_contains_wide_first_temporal_tick_label() {
        let mut spec = temporal_spec(vec![1_788_220_800_000, 1_819_756_800_000]);
        spec.theme.font_size = 32.0;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let first = frame.temporal_ticks.first().expect("first temporal tick");
        assert_eq!(first.label, "September");

        let x = temporal_x(
            &frame,
            1_788_220_800_000,
            1_819_756_800_000,
            first.unix_millis,
        );
        let left = x - m.width(&first.label, spec.theme.font_size as f32) as f64 / 2.0;
        assert!(left >= 0.0, "label left {left} is outside the scene");
        assert_eq!(frame.plot_right - frame.plot_left, spec.width);
        assert_eq!(frame.plot_bottom - frame.plot_top, spec.height);
    }

    #[test]
    fn plot_area_chart_title_is_centered_over_plot() {
        let mut spec = temporal_dogfood_spec();
        spec.title = Some("plot title".into());
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let title_x = items.iter().rev().find_map(|item| match item {
            Prim::Text { x, content, .. } if content == "plot title" => Some(*x),
            _ => None,
        });
        assert_eq!(title_x, Some((frame.plot_left + frame.plot_right) / 2.0));
    }

    #[test]
    fn singleton_temporal_domain_maps_to_plot_center() {
        let spec = temporal_spec(vec![42]);
        let frame = compute(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        assert_eq!(
            line_x(&spec, &frame, 0),
            (frame.plot_left + frame.plot_right) / 2.0
        );
    }

    #[test]
    fn temporal_position_band_width_uses_smallest_mapped_data_gap() {
        let positions = [0, 10, 100];
        let time = TemporalScale::new(ScaleKind::Time, &positions, 0.0, 1_000.0);
        let timeseries = TemporalScale::new(ScaleKind::Timeseries, &positions, 0.0, 1_000.0);

        assert_eq!(
            temporal_position_band_width(&positions, &time, 3, 0.0, 1_000.0),
            100.0
        );
        assert_eq!(
            temporal_position_band_width(&positions, &timeseries, 3, 0.0, 1_000.0),
            500.0
        );
    }

    #[test]
    fn temporal_frame_draws_ticks_titles_and_titled_right_legend() {
        let spec = temporal_dogfood_spec();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let vertical_grids = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Line {
                        x1,
                        y1,
                        x2,
                        y2,
                        stroke,
                        ..
                    } if (*x1 - *x2).abs() < 1e-9
                        && (*y1 - frame.plot_top).abs() < 1e-9
                        && (*y2 - frame.plot_bottom).abs() < 1e-9
                        && (stroke.a - 0.15).abs() < f32::EPSILON
                )
            })
            .count();
        assert_eq!(vertical_grids, frame.temporal_ticks.len());
        let bottom_ticks = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Line {
                        x1,
                        y1,
                        x2,
                        y2,
                        stroke,
                        ..
                    } if (*x1 - *x2).abs() < 1e-9
                        && (*y1 - frame.plot_bottom).abs() < 1e-9
                        && (*y2 - frame.plot_bottom - 4.0).abs() < 1e-9
                        && *stroke == spec.theme.text_color
                )
            })
            .count();
        assert_eq!(bottom_ticks, frame.temporal_ticks.len());

        let labels: Vec<&str> = items
            .iter()
            .filter_map(|item| match item {
                Prim::Text { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect();
        for tick in &frame.temporal_ticks {
            assert!(labels.contains(&tick.label.as_str()));
        }
        assert!(labels.contains(&"1970"));
        assert!(
            spec.categories
                .iter()
                .all(|source_label| !labels.contains(&source_label.as_str()))
        );
        assert!(labels.contains(&"date"));
        assert!(labels.contains(&"subtests"));
        assert!(labels.contains(&"metric"));

        let legend_title_y = items.iter().find_map(|item| match item {
            Prim::Text { y, content, .. } if content == "metric" => Some(*y),
            _ => None,
        });
        let legend_entry_y = items.iter().find_map(|item| match item {
            Prim::Text { y, content, .. } if content == "regressions" => Some(*y),
            _ => None,
        });
        assert!(legend_title_y.unwrap() < legend_entry_y.unwrap());
    }

    #[test]
    fn categorical_canvas_ignores_legend_title_without_changing_scene() {
        let mut baseline = make_bar_spec(3, 600.0);
        baseline.series[0].name = "series".into();
        baseline.legend = LegendPos::Right;
        let mut titled = baseline.clone();
        titled.legend_title = Some("unsupported title".into());

        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let baseline_scene = crate::layout::build_scene(&baseline, &m);
        let titled_scene = crate::layout::build_scene(&titled, &m);
        assert_eq!(titled_scene, baseline_scene);
    }

    #[test]
    fn categorical_canvas_title_does_not_activate_unnamed_legend() {
        let mut baseline = make_bar_spec(3, 600.0);
        baseline.series[0].name.clear();
        baseline.legend = LegendPos::Right;
        let mut titled = baseline.clone();
        titled.legend_title = Some("unsupported title".into());

        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let titled_frame = compute(&titled, &m);
        let baseline_frame = compute(&baseline, &m);
        assert_eq!(titled_frame.scene_width, baseline_frame.scene_width);
        assert_eq!(titled_frame.scene_height, baseline_frame.scene_height);
        assert_eq!(titled_frame.plot_left, baseline_frame.plot_left);
        assert_eq!(titled_frame.plot_right, baseline_frame.plot_right);
        assert_eq!(titled_frame.plot_top, baseline_frame.plot_top);
        assert_eq!(titled_frame.plot_bottom, baseline_frame.plot_bottom);
        assert_eq!(titled_frame.ticks, baseline_frame.ticks);
        assert_eq!(titled_frame.temporal_ticks, baseline_frame.temporal_ticks);
        assert_eq!(
            titled_frame.ys.map(titled_frame.ticks.min),
            baseline_frame.ys.map(baseline_frame.ticks.min)
        );
        assert_eq!(
            titled_frame.ys.map(titled_frame.ticks.max),
            baseline_frame.ys.map(baseline_frame.ticks.max)
        );
        let titled_midpoint =
            titled_frame.ticks.min + (titled_frame.ticks.max - titled_frame.ticks.min) / 2.0;
        let baseline_midpoint =
            baseline_frame.ticks.min + (baseline_frame.ticks.max - baseline_frame.ticks.min) / 2.0;
        assert_eq!(
            titled_frame.ys.map(titled_midpoint),
            baseline_frame.ys.map(baseline_midpoint)
        );
        assert_eq!(
            crate::layout::build_scene(&titled, &m),
            crate::layout::build_scene(&baseline, &m)
        );
    }

    #[test]
    fn label_autoskip_fires_for_dense_categories() {
        let n = 100;
        let spec = make_bar_spec(n, 600.0);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        // title=None・legend=None なので anchor=Middle は x カテゴリラベルのみ。
        let x_label_count = items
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
        assert!(
            x_label_count < n,
            "dense spec (n={n}, width=600) でラベルが間引かれるべき: 実際 {x_label_count} 個"
        );
    }

    #[test]
    fn label_autoskip_no_panic_on_minimal_width() {
        // plot_left >= plot_right になりうる極小 width でパニックしないことを確認。
        let spec = make_bar_spec(10, 1.0);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
    }

    #[test]
    fn value_domain_sums_stacked_line_series_independently_by_sign() {
        let mut spec = make_bar_spec(2, 720.0);
        spec.kind = ChartKind::Line {
            stacked: true,
            stacked_missing_values_are_gaps: false,
            layered_overlays: false,
            implicit_stacks: false,
        };
        spec.series = vec![
            Series {
                legend_stroke: None,
                name: "a".to_string(),
                values: vec![10.0, 20.0],
                points: Vec::<Point>::new(),
                fill: vec![crate::palette::PALETTE[0]],
                stroke: vec![crate::palette::PALETTE[0]],
                stroke_width: 2.0,
                area: true,
                area_fill: None,
                interpolation: LineInterpolation::Linear,
                span_gaps: false,
                step_mode: None,
                line_style: None,
                stack: None,
                bar_geometry: None,
                series_type: SeriesType::Line,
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
            },
            Series {
                legend_stroke: None,
                name: "b".to_string(),
                values: vec![5.0, -8.0],
                points: Vec::<Point>::new(),
                fill: vec![crate::palette::PALETTE[1]],
                stroke: vec![crate::palette::PALETTE[1]],
                stroke_width: 2.0,
                area: true,
                area_fill: None,
                interpolation: LineInterpolation::Linear,
                span_gaps: false,
                step_mode: None,
                line_style: None,
                stack: None,
                bar_geometry: None,
                series_type: SeriesType::Line,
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
            },
            Series {
                legend_stroke: None,
                name: "c".to_string(),
                values: vec![8.0, -3.0],
                points: Vec::<Point>::new(),
                fill: vec![crate::palette::PALETTE[2]],
                stroke: vec![crate::palette::PALETTE[2]],
                stroke_width: 2.0,
                area: true,
                area_fill: None,
                interpolation: LineInterpolation::Linear,
                span_gaps: false,
                step_mode: None,
                line_style: None,
                stack: None,
                bar_geometry: None,
                series_type: SeriesType::Line,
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
            },
        ];
        let (lo, hi) = value_domain(&spec, &spec.y_axis);
        // cat0: 10+5+8=23(正のみ)。個別値の最大 20 ではなく積み上げ和が上限になる
        // ことを検証(非 stacked パスならここが 20 になってしまう)。
        // cat1: 20 が正、-8 と -3 が負 -> 負側も個別和ではなくサム(-11)になる
        // ことを検証(個別値の最小は -8 だが、負サムの合計 -11 が下限になるべき)。
        assert_eq!((lo, hi), (-11.0, 23.0));
    }

    #[test]
    fn value_domain_sums_stacked_lines_per_stack_id_and_sign() {
        let mut spec = crate::frontend::chartjs::parse(
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[
              {"stack":"warm","data":[2,-3]},
              {"stack":"warm","data":[4,-5]},
              {"stack":"cool","data":[10,-1]},
              {"stack":"cool","data":[20,-2]}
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

        assert_eq!(value_domain(&spec, &spec.y_axis), (-8.0, 30.0));
    }

    #[test]
    fn value_domain_sums_stacked_bars_per_stack_id_and_sign() {
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[
              {"stack":"warm","data":[2,-3]},
              {"stack":"warm","data":[4,-5]},
              {"stack":"cool","data":[10,-1]},
              {"stack":"cool","data":[20,-2]}
            ]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":true}}}}"#,
            false,
        )
        .unwrap();

        assert_eq!(value_domain(&spec, &spec.y_axis), (-8.0, 30.0));
    }

    #[test]
    fn log_value_domain_sums_stacked_bars_per_stack_id() {
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A"],"datasets":[
              {"stack":"small","data":[10]},
              {"stack":"small","data":[20]},
              {"stack":"large","data":[100]},
              {"stack":"large","data":[200]}
            ]},"options":{"scales":{"x":{"stacked":true},"y":{"stacked":true,"type":"logarithmic","beginAtZero":false}}}}"#,
            false,
        )
        .unwrap();

        assert_eq!(value_domain(&spec, &spec.y_axis), (10.0, 300.0));
    }

    #[test]
    fn log_value_domain_includes_positive_stacked_line_totals_per_stack_id() {
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[
              {"stack":"small","data":[10]},
              {"stack":"small","data":[20]},
              {"stack":"large","data":[100]},
              {"stack":"large","data":[200]}
            ]},"options":{"scales":{"y":{"stacked":true,"type":"logarithmic","beginAtZero":false}}}}"#,
            false,
        )
        .unwrap();

        assert_eq!(value_domain(&spec, &spec.y_axis), (10.0, 300.0));
    }

    #[test]
    fn value_domain_suggested_min_expands_below_data() {
        // suggestedMin がデータより小さい場合 → ドメインが広がる。
        // データは 1.0、begin_at_zero=true なので data_min は 0.0 に引き上げられる。
        // suggested_min=-20 はその 0.0 より小さいのでドメインが -20 まで広がる。
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.suggested_min = Some(-20.0);
        let (min, _max) = value_domain(&spec, &spec.y_axis);
        assert!(
            min <= -20.0,
            "suggested_min=-20 はドメインを下方向に広げるべき: 実際 min={min}"
        );
    }

    #[test]
    fn value_domain_suggested_min_noop_when_data_lower() {
        // suggestedMin がデータより大きい場合 → no-op（データが優先）。
        // データは 1.0、begin_at_zero=true なので domain_min=0.0。
        // suggested_min=50 は domain_min(0.0) より大きいが、データ側が優先されるので無視。
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.suggested_min = Some(50.0);
        let (min, _max) = value_domain(&spec, &spec.y_axis);
        assert!(
            min <= 0.0,
            "suggested_min=50 はデータの下端(0.0)を縮小してはいけない: 実際 min={min}"
        );
    }

    #[test]
    fn value_domain_hard_min_max_override_data_suggestions_and_begin_at_zero() {
        let mut spec = make_bar_spec(2, 600.0);
        spec.series[0].values = vec![10.0, 90.0];
        spec.y_axis.min = Some(20.0);
        spec.y_axis.max = Some(80.0);
        spec.y_axis.suggested_min = Some(-50.0);
        spec.y_axis.suggested_max = Some(150.0);
        // make_bar_spec の既定 begin_at_zero=true も hard bound に負ける。

        assert_eq!(value_domain(&spec, &spec.y_axis), (20.0, 80.0));
    }

    #[test]
    fn temporal_value_domain_ignores_values_outside_javascript_date_range() {
        let mut spec = make_bar_spec(3, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Time;
        spec.y_axis.begin_at_zero = false;
        spec.series[0].values = vec![1_000.0, 10_000.0, 8.64e15 + 1.0];

        assert_eq!(value_domain(&spec, &spec.y_axis), (1_000.0, 10_000.0));
    }

    #[test]
    fn compute_preserves_hard_min_max_after_nice_tick_rounding() {
        let mut spec = make_bar_spec(2, 600.0);
        spec.series[0].values = vec![20.0, 80.0];
        spec.y_axis.begin_at_zero = false;
        spec.y_axis.min = Some(13.0);
        spec.y_axis.max = Some(87.0);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();

        let frame = compute(&spec, &measurer);

        assert_eq!((frame.ticks.min, frame.ticks.max), (13.0, 87.0));
    }

    #[test]
    fn log_value_domain_hard_min_max_override_data_and_suggestions() {
        let mut spec = make_bar_spec(2, 600.0);
        spec.series[0].values = vec![10.0, 1000.0];
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = false;
        spec.y_axis.min = Some(20.0);
        spec.y_axis.max = Some(800.0);
        spec.y_axis.suggested_min = Some(1.0);
        spec.y_axis.suggested_max = Some(10_000.0);

        assert_eq!(value_domain(&spec, &spec.y_axis), (20.0, 800.0));

        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &measurer);
        assert_eq!((frame.ticks.min, frame.ticks.max), (20.0, 800.0));
        assert_eq!(frame.ys.map(20.0), frame.plot_bottom);
        assert_eq!(frame.ys.map(800.0), frame.plot_top);
    }

    #[test]
    fn log_value_domain_hard_max_wins_over_conflicting_suggestion_without_positive_data() {
        let mut spec = make_bar_spec(2, 600.0);
        spec.series[0].values = vec![0.0, -5.0];
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.max = Some(10.0);
        spec.y_axis.suggested_min = Some(20.0);

        assert_eq!(value_domain(&spec, &spec.y_axis), (1.0, 10.0));
    }

    #[test]
    fn log_value_domain_uses_min_positive_and_max() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        // beginAtZero:false を明示: このテストの主眼は「素の min_positive/max を
        // そのまま使う」ことの検証であり、beginAtZero の decade floor 丸めは
        // 別テストで個別に検証している。
        spec.y_axis.begin_at_zero = false;
        spec.series[0].values = vec![5.0, 50.0, 500.0];
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!(min, 5.0);
        assert_eq!(max, 500.0);
    }

    #[test]
    fn log_value_domain_includes_positive_stacked_bar_totals() {
        let mut spec = make_bar_spec(2, 600.0);
        spec.kind = ChartKind::Bar {
            horizontal: false,
            placement_stacked: true,
            value_stacked: true,
            group_explicit_stacks: false,
            implicit_value_stacks: false,
        };
        spec.series[0].values = vec![10.0, 20.0];
        let mut second = spec.series[0].clone();
        second.values = vec![30.0, -7.0];
        spec.series.push(second);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = false;

        let (min, max) = value_domain(&spec, &spec.y_axis);

        assert_eq!((min, max), (10.0, 40.0));
    }

    #[test]
    fn log_value_domain_stacked_bar_preserves_hard_max() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.kind = ChartKind::Bar {
            horizontal: false,
            placement_stacked: true,
            value_stacked: true,
            group_explicit_stacks: false,
            implicit_value_stacks: false,
        };
        spec.series[0].values = vec![10.0];
        let mut second = spec.series[0].clone();
        second.values = vec![30.0];
        spec.series.push(second);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = false;
        spec.y_axis.min = Some(8.0);
        spec.y_axis.max = Some(35.0);

        assert_eq!(value_domain(&spec, &spec.y_axis), (8.0, 35.0));
    }

    #[test]
    fn log_value_domain_substitutes_zero_with_decade_below_min_positive() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.series[0].values = vec![0.0, 30.0];
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!(min, 3.0); // 30 の1桁下
        assert_eq!(max, 30.0);
    }

    #[test]
    fn log_value_domain_begin_at_zero_rounds_non_boundary_min_down_to_decade_floor() {
        // begin_at_zero=true でも 0 は含めない(対数軸に存在しえないため)。
        //
        // 実機バグ回帰テスト: chart.js 実測(tools/ で 40/80/11/5/2/10/100/999/12/99
        // 等、多数の値で確認)により、beginAtZero:true は min_positive がちょうど
        // decade 境界か否かによらず常に "decade floor"
        // (10^floor(log10(min_positive)))へドメイン下端を切り下げることが
        // 判明した。40 は decade 境界ではないが、床は 10 になる。
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = true;
        spec.series[0].values = vec![40.0, 80.0];
        let (min, _max) = value_domain(&spec, &spec.y_axis);
        assert_eq!(min, 10.0);
    }

    #[test]
    fn log_value_domain_begin_at_zero_false_leaves_non_boundary_min_untouched() {
        // beginAtZero:false では decade floor への切り下げは起きず、min_positive を
        // そのまま使う(上のテストとの対比、線形パスとの一貫性確認)。
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = false;
        spec.series[0].values = vec![40.0, 80.0];
        let (min, _max) = value_domain(&spec, &spec.y_axis);
        assert_eq!(min, 40.0);
    }

    /// chart.js 実測(tools/ で node chart.js を実行し、複数の min_positive 値について
    /// beginAtZero:true の scale.min を直接比較して確認)を網羅的に固定する。
    /// 規則: 常に decade floor(10^floor(log10(min_positive)))へ切り下げ、
    /// その床がちょうど min_positive 自身と一致する場合のみさらに1桁下げる。
    #[test]
    fn log_value_domain_begin_at_zero_decade_floor_rule_matches_chartjs_measurements() {
        let cases: &[(f64, f64)] = &[
            (40.0, 10.0),
            (80.0, 10.0),
            (11.0, 10.0),
            (5.0, 1.0),
            (2.0, 1.0),
            (10.0, 1.0),
            (100.0, 10.0),
            (999.0, 100.0),
            (12.0, 10.0),
            (99.0, 10.0),
        ];
        for &(min_positive, expected_min) in cases {
            let mut spec = make_bar_spec(1, 600.0);
            spec.y_axis.scale_kind = ScaleKind::Logarithmic;
            spec.y_axis.begin_at_zero = true;
            spec.series[0].values = vec![min_positive, min_positive * 10.0];
            let (min, _max) = value_domain(&spec, &spec.y_axis);
            assert_eq!(
                min, expected_min,
                "min_positive={min_positive}: expected beginAtZero min={expected_min}, got {min}"
            );
        }
    }

    /// 実機バグ回帰テスト: beginAtZero:true(縦棒の既定)かつ最小正値がちょうど
    /// decade 境界(10^n)のとき、そのままだとドメイン下端(=軸の描画上の床)と
    /// 最小値が完全一致し、そのバーの高さが 0 になって消えてしまう(実機
    /// レンダリングで再現・確認済み)。chart.js 実測(tools/ で node chart.js
    /// 実行して確認: [10,100] beginAtZero:true → min=1)に合わせ、この場合のみ
    /// さらに1桁下げる。PR #144 の自動レビュー(P1)で指摘。
    #[test]
    fn log_value_domain_begin_at_zero_widens_by_one_decade_when_min_is_exact_boundary() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = true;
        spec.series[0].values = vec![10.0, 100.0];
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!((min, max), (1.0, 100.0));
    }

    #[test]
    fn log_value_domain_begin_at_zero_false_does_not_widen_exact_boundary() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = false;
        spec.series[0].values = vec![10.0, 100.0];
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!((min, max), (10.0, 100.0));
    }

    #[test]
    fn log_value_domain_ignores_non_positive_suggested_bounds() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.suggested_min = Some(-10.0);
        spec.y_axis.suggested_max = Some(0.0);
        spec.series[0].values = vec![10.0, 20.0];
        let (min, max) = value_domain(&spec, &spec.y_axis);
        // make_bar_spec の y_axis は begin_at_zero:true(縦棒の既定)で、最小正値 10.0 は
        // ちょうど decade 境界(10^1)なので、beginAtZero 特例で1桁下がって 1.0 になる
        // (chart.js 実測: [10,100] beginAtZero:true → min=1、下記コメント参照)。
        // 非正の suggested_min/suggested_max(-10/0)が無視されている点は変わらず検証できる。
        assert_eq!(min, 1.0);
        assert_eq!(max, 20.0);
    }

    #[test]
    fn log_value_domain_positive_suggested_bounds_widen_domain() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.suggested_min = Some(0.5);
        spec.y_axis.suggested_max = Some(1000.0);
        spec.series[0].values = vec![10.0, 20.0];
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!((min, max), (0.5, 1000.0));
    }

    #[test]
    fn log_value_domain_falls_back_when_all_non_positive() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.series[0].values = vec![0.0, -5.0]; // 非正値はドメインから除外される
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!((min, max), (1.0, 10.0));
    }

    /// 実機バグ回帰テスト: データが空/0のみ/負のみの場合、正の
    /// suggested_min/suggested_max が指定されていてもハードコードされた 1..10 に
    /// 潰れ、明示的に設定した軸オプションが無視されていた(PR #144 の自動レビューで
    /// 指摘)。線形版(データなし → suggested を初期シードにする)と同じ契約に揃える。
    #[test]
    fn log_value_domain_honors_suggested_bounds_when_no_positive_data() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.series[0].values = vec![0.0]; // 正データなし
        spec.y_axis.suggested_min = Some(0.01);
        spec.y_axis.suggested_max = Some(100.0);
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!((min, max), (0.01, 100.0));
    }

    #[test]
    fn log_value_domain_honors_single_suggested_bound_when_no_positive_data() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.series[0].values = vec![0.0];
        spec.y_axis.suggested_max = Some(500.0);
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!(
            (min, max),
            (50.0, 500.0),
            "suggested_min 未指定時は suggested_max の1桁下を使う"
        );
    }

    /// 実機バグ回帰テスト: suggested_max のみがサブユニット(1.0未満)で指定された
    /// 場合、以前は固定の lo=1.0 と比較されて hi<=lo に落ち、lo*10.0=10.0 に潰れて
    /// suggested_max=0.01 の指定が完全に無視されていた。lo は常に hi の1桁下から
    /// 導出すべき(PR #144 の自動レビューで指摘)。
    #[test]
    fn log_value_domain_honors_sub_unit_suggested_max_when_no_positive_data() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.series[0].values = vec![0.0];
        spec.y_axis.suggested_max = Some(0.01);
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!((min, max), (0.001, 0.01));
    }

    #[test]
    fn log_value_domain_degenerate_domain_near_f64_max_stays_finite() {
        // domain_min == domain_max == 5e307 (> f64::MAX/10) だと、線形版の
        // `+1.0` に相当する縮退補正が単純な ×10 だと +inf にオーバーフローする。
        // 上端から下へ広げて、有限で幅を持つことを固定する回帰テスト。
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = false;
        spec.series[0].values = vec![5e307, 5e307];
        let (min, max) = value_domain(&spec, &spec.y_axis);
        assert_eq!(min, 5e306);
        assert!(max.is_finite(), "max should stay finite, got {max}");
        assert_eq!(max, 5e307);
    }

    #[test]
    fn log_value_domain_single_f64_max_widens_downward() {
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.y_axis.begin_at_zero = false;
        spec.series[0].values = vec![f64::MAX];

        let (min, max) = value_domain(&spec, &spec.y_axis);

        assert_eq!(max, f64::MAX);
        assert_eq!(min, f64::MAX / 10.0);
        assert!(
            max > min,
            "domain must have a positive width: [{min}, {max}]"
        );
    }

    #[test]
    fn log_value_domain_zero_substitution_never_produces_non_positive_min() {
        // min_positive が最小の非正規化数(subnormal)近傍だと ÷10 が 0.0 へ
        // アンダーフローしうる。ドメイン下端は常に正であるべき。
        let mut spec = make_bar_spec(1, 600.0);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.series[0].values = vec![0.0, 5e-324];
        let (min, _max) = value_domain(&spec, &spec.y_axis);
        assert!(min > 0.0, "min should stay positive, got {min}");
    }

    /// 対数 y 軸の ChartSpec を組み立てる共通ヘルパ。
    fn log_spec(values: Vec<f64>, width: f64) -> ChartSpec {
        let mut spec = make_bar_spec(1, width);
        spec.y_axis.scale_kind = ScaleKind::Logarithmic;
        spec.series[0].values = values;
        spec
    }

    /// 対数軸の compute() が返す `Frame` を検証する共通ヘルパ。
    fn compute_log_frame(values: Vec<f64>, width: f64) -> Frame {
        let spec = log_spec(values, width);
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        compute(&spec, &m)
    }

    #[test]
    fn compute_log_scale_ys_is_log_variant_with_ticks_min_as_floor() {
        let frame = compute_log_frame(vec![1.0, 100_000.0], 600.0);
        match &frame.ys {
            ValueScale::Log { inner: _, floor } => {
                assert_eq!(*floor, frame.ticks.min);
            }
            ValueScale::Temporal(_) => panic!("expected ValueScale::Log for a logarithmic axis"),
            ValueScale::Linear(_) => panic!("expected ValueScale::Log for a logarithmic axis"),
        }
        // 軸は上下反転しているので、最小 tick はプロット下端、最大 tick は上端。
        assert_eq!(frame.ys.map(frame.ticks.min), frame.plot_bottom);
        assert_eq!(frame.ys.map(frame.ticks.max), frame.plot_top);
        // 中間の decade(10^2 = 100)は下端と上端の間、かつ単調減少の位置に来るべき。
        let mid_y = frame.ys.map(100.0);
        assert!(
            mid_y > frame.plot_top && mid_y < frame.plot_bottom,
            "mid_y={mid_y} should be strictly between plot_top={} and plot_bottom={}",
            frame.plot_top,
            frame.plot_bottom
        );
    }

    #[test]
    fn compute_log_scale_step_carries_the_chartjs_label_delta() {
        // Log ticks have no constant step; `step` holds the `calculateDelta` that the
        // Chart.js numeric formatter turns into label decimals (ticks[2] - ticks[1]).
        let frame = compute_log_frame(vec![1.0, 100.0], 600.0);
        assert!(frame.ticks.step > 0.0, "{}", frame.ticks.step);
    }

    #[test]
    fn compute_log_scale_minor_ticks_populated_and_bracketed_by_majors() {
        let frame = compute_log_frame(vec![1.0, 1000.0], 600.0);
        assert!(
            !frame.minor_ticks.is_empty(),
            "minor ticks should be populated for a multi-decade log domain"
        );
        for &t in &frame.minor_ticks {
            assert!(
                t > frame.ticks.min && t < frame.ticks.max,
                "minor tick {t} should lie strictly inside [{}, {}]",
                frame.ticks.min,
                frame.ticks.max
            );
        }
    }

    #[test]
    fn compute_linear_scale_minor_ticks_stays_empty() {
        // 線形軸では常に minor_ticks が空であることを固定する回帰テスト
        // (log 専用フィールドが線形パスへ意図せず漏れ出さないことの保証)。
        let spec = make_bar_spec(3, 400.0);
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        assert!(frame.minor_ticks.is_empty());
        assert!(matches!(frame.ys, ValueScale::Linear(_)));
    }

    #[test]
    fn compute_log_scale_realistic_domains_produce_reasonable_tick_counts() {
        // fulgur-chart-8so(log_ticks の目盛数上限未実装)は既知の追跡issueだが、
        // それはドメインが極端(数百 decade)に広い/縮退した場合の話であり、
        // ここで確認するのは「現実的な」ドメイン(1..100000 や 0.01..1000 のような
        // 数桁レンジ)では目盛数が数十本程度に収まり、数千本には爆発しないこと。
        // After Chart.js autoSkip a 600px chart keeps at most about one tick per label
        // height (14.4 + 3 px).
        for values in [vec![1.0, 100_000.0], vec![0.01, 1000.0], vec![42.0, 1337.0]] {
            let frame = compute_log_frame(values.clone(), 600.0);
            let total = frame.ticks.ticks.len() + frame.minor_ticks.len();
            let fit = ((frame.plot_bottom - frame.plot_top) / 17.4 + 1.0).floor() as usize;
            assert!(
                total <= fit,
                "values={values:?}: {total} ticks exceed {fit}"
            );
            assert!(!frame.ticks.ticks.is_empty(), "values={values:?}");
        }
    }

    #[test]
    fn draw_frame_log_scale_labels_follow_the_chartjs_formatter() {
        let spec = log_spec(vec![1.0, 100_000.0], 600.0);
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let y_labels: Vec<&String> = items
            .iter()
            .filter_map(|p| match p {
                Prim::Text { x, content, .. } if (*x - (frame.plot_left - 6.0)).abs() < 0.01 => {
                    Some(content)
                }
                _ => None,
            })
            .collect();
        // Blank-label ticks draw no text. The bar's floor is 0.1, so the delta (0.1) gives
        // every label one decimal, grouped the en-US way, as Chart.js 4.6.2 draws them.
        assert_eq!(y_labels.len(), frame.ticks.ticks.len());
        assert!(
            y_labels.iter().any(|s| s.as_str() == "100,000.0"),
            "{y_labels:?}"
        );
        assert!(y_labels.iter().any(|s| s.as_str() == "1.0"), "{y_labels:?}");
        assert!(y_labels.iter().all(|s| !s.is_empty()), "{y_labels:?}");
    }

    #[test]
    fn draw_frame_log_scale_grid_includes_major_and_minor_lines() {
        let spec = log_spec(vec![1.0, 100.0], 600.0);
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let horizontal_grid_lines = items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { y1, y2, x1, x2, .. }
                        if (y1 - y2).abs() < 0.01
                            && (*x1 - frame.plot_left).abs() < 0.01
                            && (*x2 - frame.plot_right).abs() < 0.01
                )
            })
            .count();
        // major(frame.ticks.ticks) + minor(frame.minor_ticks) 本のグリッド線 + baseline 1本。
        assert_eq!(
            horizontal_grid_lines,
            frame.ticks.ticks.len() + frame.minor_ticks.len() + 1
        );
    }

    #[test]
    fn draw_frame_log_scale_grid_display_false_skips_major_and_minor_lines() {
        let mut spec = log_spec(vec![1.0, 100.0], 600.0);
        spec.y_axis.grid.display = false;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let horizontal_grid_lines = items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { y1, y2, x1, x2, .. }
                        if (y1 - y2).abs() < 0.01
                            && (*x1 - frame.plot_left).abs() < 0.01
                            && (*x2 - frame.plot_right).abs() < 0.01
                )
            })
            .count();
        // baseline (border) の 1 本だけが残る。
        assert_eq!(horizontal_grid_lines, 1);
    }

    #[test]
    fn draw_frame_log_scale_draw_ticks_covers_major_and_minor() {
        // gridline(2b)は major/minor 両方に描く一方、tick 刻み(3b)が major だけだと
        // 「グリッド線はあるのに対応する軸の刻みが無い」という見た目の不整合が生じる。
        // 対数軸では tick 刻みも major+minor の本数だけ描かれることを固定する。
        let mut spec = log_spec(vec![1.0, 100.0], 600.0);
        spec.y_axis.grid.draw_ticks = true;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let tick_count = items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, .. }
                        if (y1 - y2).abs() < 0.01
                            && ((*x2 - *x1) - spec.y_axis.grid.tick_length).abs() < 1e-9
                            && (*x2 - frame.plot_left).abs() < 0.01
                )
            })
            .count();
        assert_eq!(
            tick_count,
            frame.ticks.ticks.len() + frame.minor_ticks.len(),
            "log 軸の tick 刻み数は major+minor の本数と一致すべき"
        );
    }

    #[test]
    fn compute_log_scale_widens_plot_left_for_full_precision_labels() {
        // Step 4: y 軸ラベル幅計算も fmt_num_log を使うべき。fmt_num(0.0001) は
        // 小数2桁丸めで "0" に潰れる(幅が狭い)が、fmt_num_log(0.0001) は
        // "0.0001" をそのまま返す(幅が広い)。fmt_num のままだと "0.0001" ラベルが
        // 左マージンからはみ出してクリップされる。fmt_num と fmt_num_log で
        // 結果が分岐する値を使わない限り、この Step 4 の分岐は誤って fmt_num の
        // ままでもテストが通ってしまう(実際に一度そのバグを作って確認済み)。
        let mut spec = log_spec(vec![0.0001, 1.0], 600.0);
        // beginAtZero:false を明示: 最小値 0.0001 はちょうど decade 境界(10^-4)なので、
        // 既定の beginAtZero:true のままだとドメインが1桁広がり(0.00001 まで)、
        // このテストの主眼(ラベル幅計算)から逸れる余分な major tick が増えてしまう。
        spec.y_axis.begin_at_zero = false;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);

        let font = spec.theme.font_size as f32;
        assert_eq!(fmt_num(0.0001), "0", "sanity: fmt_num rounds this to 0");
        assert_eq!(
            crate::num::fmt_num_log(0.0001),
            "0.0001",
            "sanity: fmt_num_log keeps full precision"
        );
        let narrow_w = m.width("0", font) as f64;
        let wide_w = m.width("0.0001", font) as f64;
        assert!(
            wide_w > narrow_w,
            "test fixture assumption: {wide_w} > {narrow_w}"
        );

        // plot_left は Step 4 の fmt_num_log 経由の幅計算に一致する
        // (OUTER_PAD + max_w + 10.0; make_bar_spec は Canvas サイズモード・
        // 凡例なし・y軸タイトルなしなので legend_left/y_title_w は 0)。
        let expected_plot_left = OUTER_PAD + wide_w + 10.0;
        assert!(
            (frame.plot_left - expected_plot_left).abs() < 1e-6,
            "plot_left={} should match fmt_num_log-based width {expected_plot_left}",
            frame.plot_left
        );
        // fmt_num の(誤った)幅を使っていたら plot_left はこれより狭くなる。
        let plot_left_if_fmt_num_were_used = OUTER_PAD + narrow_w + 10.0;
        assert!(
            frame.plot_left > plot_left_if_fmt_num_were_used,
            "plot_left={} should exceed the fmt_num-based (narrower) width {plot_left_if_fmt_num_were_used}",
            frame.plot_left
        );
    }

    #[test]
    fn grid_display_false_produces_no_grid_lines() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.grid.display = false;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        // Baseline (border) は 1 本残る。gridline は 0。プロット両端の x を持つ y=const な水平線を数える。
        let horizontal_lines = items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { y1, y2, x1, x2, .. }
                        if (y1 - y2).abs() < 0.01
                            && ((*x1 - frame.plot_left).abs() < 0.01
                                && (*x2 - frame.plot_right).abs() < 0.01)
                )
            })
            .count();
        assert_eq!(
            horizontal_lines, 1,
            "grid.display=false → gridline 0 本、baseline 1 本のみ"
        );
    }

    #[test]
    fn grid_color_override_reaches_prim() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.grid.color = Some(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 1.0,
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let red_gridline = items.iter().any(|p| {
            matches!(p,
                Prim::Line { stroke: Color { r: 255, g: 0, b: 0, .. }, y1, y2, .. }
                    if (y1 - y2).abs() < 0.01
            )
        });
        assert!(
            red_gridline,
            "grid.color=red は Prim::Line の stroke に反映されるべき"
        );
    }

    #[test]
    fn grid_line_width_reaches_prim() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.grid.line_width = 3.0;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        // 少なくとも 1 本の水平線が stroke_width=3.0 のはず。
        let thick = items.iter().any(|p| {
            matches!(p,
                Prim::Line { stroke_width, y1, y2, .. }
                    if (stroke_width - 3.0).abs() < 1e-9 && (y1 - y2).abs() < 0.01
            )
        });
        assert!(
            thick,
            "grid.line_width=3.0 は stroke_width に反映されるべき"
        );
    }

    #[test]
    fn categorical_x_grid_uses_category_centers_and_style() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.offset = true;
        let grid = Color {
            r: 12,
            g: 34,
            b: 56,
            a: 1.0,
        };
        spec.x_axis.grid.color = Some(grid);
        spec.x_axis.grid.line_width = 2.5;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let paths: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(stroke),
                    stroke_width,
                } if *stroke == grid && (*stroke_width - 2.5).abs() < 1e-9 => Some(d),
                _ => None,
            })
            .collect();

        let plot_width = frame.plot_right - frame.plot_left;
        let expected = [
            frame.plot_left + plot_width / 6.0,
            frame.plot_left + plot_width / 2.0,
            frame.plot_left + plot_width * 5.0 / 6.0,
        ];
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].matches("M ").count(), expected.len());
        let expected_path = expected
            .iter()
            .map(|x| {
                format!(
                    "M {} {} L {} {}",
                    fmt_num(*x),
                    fmt_num(frame.plot_top),
                    fmt_num(*x),
                    fmt_num(frame.plot_bottom)
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(paths[0], &expected_path);
    }

    #[test]
    fn categorical_x_grid_precedes_x_axis_border() {
        let mut spec = make_bar_spec(3, 400.0);
        let grid = Color {
            r: 12,
            g: 34,
            b: 56,
            a: 1.0,
        };
        let border = Color {
            r: 65,
            g: 43,
            b: 21,
            a: 1.0,
        };
        spec.x_axis.grid.color = Some(grid);
        spec.x_axis.border.color = Some(border);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let grid_index = items
            .iter()
            .position(
                |item| matches!(item, Prim::Path { stroke: Some(color), .. } if *color == grid),
            )
            .expect("categorical grid path");
        let border_index = items
            .iter()
            .position(|item| {
                matches!(item,
                    Prim::Line { x1, y1, x2, y2, stroke, .. }
                        if (*x1 - frame.plot_left).abs() < 0.01
                            && (*y1 - frame.plot_bottom).abs() < 0.01
                            && (*x2 - frame.plot_right).abs() < 0.01
                            && (*y2 - frame.plot_bottom).abs() < 0.01
                            && *stroke == border
                )
            })
            .expect("x-axis border");
        assert!(
            grid_index < border_index,
            "the x-axis border must be painted over categorical grid endpoints"
        );
    }

    #[test]
    fn categorical_x_grid_display_false_keeps_labels_without_lines() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.grid.display = false;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let grid_paths = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Path {
                        fill: None,
                        stroke: Some(_),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(grid_paths, 0);
        for label in ["Cat0000", "Cat0001", "Cat0002"] {
            assert!(
                items
                    .iter()
                    .any(|item| { matches!(item, Prim::Text { content, .. } if content == label) })
            );
        }
    }

    #[test]
    fn categorical_x_grid_line_offset_false_uses_plot_edges() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.kind = ChartKind::Line {
            stacked: false,
            stacked_missing_values_are_gaps: false,
            layered_overlays: false,
            implicit_stacks: false,
        };
        spec.series[0].series_type = SeriesType::Line;
        spec.x_axis.offset = false;
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let paths: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(_),
                    ..
                } => Some(d),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].matches("M ").count(), 3);
        assert!(paths[0].starts_with(&format!(
            "M {} {} L {} {}",
            fmt_num(frame.plot_left),
            fmt_num(frame.plot_top),
            fmt_num(frame.plot_left),
            fmt_num(frame.plot_bottom),
        )));
        assert!(paths[0].ends_with(&format!(
            "M {} {} L {} {}",
            fmt_num(frame.plot_right),
            fmt_num(frame.plot_top),
            fmt_num(frame.plot_right),
            fmt_num(frame.plot_bottom),
        )));
    }

    #[test]
    fn categorical_x_grid_follows_auto_skipped_ticks() {
        let spec = make_bar_spec(20, 80.0);
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let grid_path = items
            .iter()
            .find_map(|item| match item {
                Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(_),
                    ..
                } => Some(d),
                _ => None,
            })
            .expect("visible categorical ticks should share one grid path");
        let label_count = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Text {
                        anchor: Anchor::Middle,
                        ..
                    }
                )
            })
            .count();
        assert!(
            label_count < 20,
            "dense category labels must be auto-skipped"
        );
        assert_eq!(
            grid_path.matches("M ").count(),
            label_count,
            "x-axis grid subpaths must follow the visible category ticks"
        );
    }

    #[test]
    fn categorical_x_grid_keeps_tick_for_empty_label() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.categories[1] = String::new();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let grid_path = items
            .iter()
            .find_map(|item| match item {
                Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(_),
                    ..
                } => Some(d),
                _ => None,
            })
            .expect("visible categorical ticks should share one grid path");
        let label_count = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Text {
                        anchor: Anchor::Middle,
                        ..
                    }
                )
            })
            .count();

        assert_eq!(grid_path.matches("M ").count(), 3);
        assert_eq!(label_count, 2);
    }

    #[test]
    fn categorical_x_grid_skips_empty_labels_by_geometry() {
        let mut spec = make_bar_spec(100, 80.0);
        for category in &mut spec.categories {
            category.clear();
        }
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let grid_path = items
            .iter()
            .find_map(|item| match item {
                Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(_),
                    ..
                } => Some(d),
                _ => None,
            })
            .expect("empty category ticks should still produce a grid path");
        let label_count = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Prim::Text {
                        anchor: Anchor::Middle,
                        ..
                    }
                )
            })
            .count();

        assert!(
            grid_path.matches("M ").count() <= 20,
            "the 4px minimum tick spacing must cap this 80px-wide chart at 20 grid segments"
        );
        assert_eq!(label_count, 0);
    }

    #[test]
    fn border_display_false_produces_no_baseline() {
        // baseline (ink 色) と 最下段 gridline (theme.grid_color 色) は
        // 幾何 (y=plot_bottom, x=plot_left..plot_right) が一致するため、
        // baseline のみを識別するには stroke 色でも絞り込む必要がある。
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.border.display = false;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let ink = spec.theme.text_color;
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let baseline_count = items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { y1, y2, x1, x2, stroke, .. }
                        if (y1 - y2).abs() < 0.01
                            && (*y1 - frame.plot_bottom).abs() < 0.01
                            && (*x1 - frame.plot_left).abs() < 0.01
                            && (*x2 - frame.plot_right).abs() < 0.01
                            && stroke.r == ink.r && stroke.g == ink.g && stroke.b == ink.b
                )
            })
            .count();
        assert_eq!(baseline_count, 0, "border.display=false → baseline なし");
    }

    #[test]
    fn border_dash_reaches_baseline() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.border.dash = vec![4.0, 4.0];
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let has_dashed_baseline = items.iter().any(|p| {
            matches!(p,
                Prim::Line { y1, y2, dash, .. }
                    if (y1 - y2).abs() < 0.01
                        && (*y1 - frame.plot_bottom).abs() < 0.01
                        && dash == &vec![4.0, 4.0]
            )
        });
        assert!(
            has_dashed_baseline,
            "border.dash が baseline に伝わっていない"
        );
    }

    #[test]
    fn border_color_and_width_reach_baseline() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.border.color = Some(Color {
            r: 0,
            g: 100,
            b: 0,
            a: 1.0,
        });
        spec.x_axis.border.width = 2.5;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let has_custom_baseline = items.iter().any(|p| {
            matches!(p,
                Prim::Line { y1, y2, stroke, stroke_width, .. }
                    if (y1 - y2).abs() < 0.01
                        && (*y1 - frame.plot_bottom).abs() < 0.01
                        && stroke.r == 0 && stroke.g == 100 && stroke.b == 0
                        && (stroke_width - 2.5).abs() < 1e-9
            )
        });
        assert!(has_custom_baseline);
    }

    #[test]
    fn grid_draw_ticks_true_adds_tick_marks() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.grid.draw_ticks = true;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        // tick 短線: x1 = plot_left - 8, x2 = plot_left, y1 == y2
        let tick_count = items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, .. }
                        if (y1 - y2).abs() < 0.01
                            && ((*x2 - *x1) - 8.0).abs() < 1e-9
                            && (*x2 - frame.plot_left).abs() < 0.01
                )
            })
            .count();
        assert!(
            tick_count > 0,
            "draw_ticks=true で tick 刻み描画されるべき: 実際 {tick_count}"
        );
        assert_eq!(
            tick_count,
            frame.ticks.ticks.len(),
            "tick 数は y ticks 数と一致"
        );
    }

    #[test]
    fn grid_tick_style_fields_reach_common_tick_primitives() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.color = Some(Color {
            r: 0,
            g: 0,
            b: 255,
            a: 1.0,
        });
        spec.y_axis.grid.line_width = 1.0;
        spec.y_axis.grid.tick_color = Some(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 1.0,
        });
        spec.y_axis.grid.tick_width = Some(2.5);
        spec.y_axis.grid.tick_length = 7.0;
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);

        let ticks = items
            .iter()
            .filter(|item| {
                matches!(item,
                    Prim::Line { x1, x2, y1, y2, stroke, stroke_width, .. }
                        if (y1 - y2).abs() < 0.01
                            && ((*x2 - *x1) - 7.0).abs() < 1e-9
                            && (*x2 - frame.plot_left).abs() < 0.01
                            && stroke.r == 255 && stroke.g == 0 && stroke.b == 0
                            && (*stroke_width - 2.5).abs() < 1e-9
                )
            })
            .count();
        assert_eq!(ticks, frame.ticks.ticks.len());
    }

    #[test]
    fn tick_lengths_reserve_canvas_margins_and_expand_plot_area_scenes() {
        let mut spec = temporal_spec(vec![0, 86_400_000, 2 * 86_400_000]);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        spec.size_mode = SizeMode::Canvas;
        let canvas_before = compute(&spec, &measurer);
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_length = 13.0;
        spec.x_axis.grid.draw_ticks = true;
        spec.x_axis.grid.tick_length = 17.0;
        let canvas_after = compute(&spec, &measurer);

        assert_eq!(canvas_after.scene_width, canvas_before.scene_width);
        assert_eq!(canvas_after.scene_height, canvas_before.scene_height);
        assert!((canvas_after.plot_left - canvas_before.plot_left - 13.0).abs() < 1e-9);
        assert!((canvas_before.plot_bottom - canvas_after.plot_bottom - 17.0).abs() < 1e-9);

        spec.size_mode = SizeMode::PlotArea;
        let plot_area_before = compute(&spec, &measurer);
        spec.y_axis.grid.draw_ticks = false;
        spec.x_axis.grid.draw_ticks = false;
        let plot_area_without_ticks = compute(&spec, &measurer);
        spec.y_axis.grid.draw_ticks = true;
        spec.x_axis.grid.draw_ticks = true;
        let plot_area_after = compute(&spec, &measurer);

        assert_eq!(
            plot_area_after.plot_right - plot_area_after.plot_left,
            plot_area_before.plot_right - plot_area_before.plot_left
        );
        assert_eq!(
            plot_area_after.plot_bottom - plot_area_after.plot_top,
            plot_area_before.plot_bottom - plot_area_before.plot_top
        );
        assert!(
            (plot_area_after.scene_width - plot_area_without_ticks.scene_width - 13.0).abs() < 1e-9
        );
        assert!(
            (plot_area_after.scene_height - plot_area_without_ticks.scene_height - 17.0).abs()
                < 1e-9
        );
    }

    #[test]
    fn y_tick_margin_is_added_outside_line_edge_label_padding() {
        let mut spec = make_bar_spec(3, 700.0);
        spec.kind = ChartKind::Line {
            stacked: false,
            stacked_missing_values_are_gaps: false,
            layered_overlays: false,
            implicit_stacks: false,
        };
        spec.series[0].series_type = SeriesType::Line;
        spec.categories = vec![
            "edge-padding-label-a".into(),
            "middle".into(),
            "edge-padding-label-c".into(),
        ];
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let before = compute(&spec, &measurer);
        spec.y_axis.grid.draw_ticks = true;
        spec.y_axis.grid.tick_length = 11.0;
        let after = compute(&spec, &measurer);

        assert!((after.plot_left - before.plot_left - 11.0).abs() < 1e-9);
    }

    #[test]
    fn grid_draw_ticks_false_produces_no_tick_marks() {
        let spec = make_bar_spec(3, 400.0); // default: draw_ticks=false
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let tick_count = items
            .iter()
            .filter(|p| {
                matches!(p,
                    Prim::Line { x1, x2, y1, y2, .. }
                        if (y1 - y2).abs() < 0.01
                            && ((*x2 - *x1) - 4.0).abs() < 1e-9
                            && (*x2 - frame.plot_left).abs() < 0.01
                )
            })
            .count();
        assert_eq!(tick_count, 0, "draw_ticks=false は tick 刻みを描かない");
    }

    #[test]
    fn y_axis_title_shifts_plot_left_right() {
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let spec_no_title = make_bar_spec(3, 400.0);
        let mut spec_with_title = make_bar_spec(3, 400.0);
        spec_with_title.y_axis.title = Some(AxisTitle {
            text: "売上 (円)".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        let f_no = compute(&spec_no_title, &m);
        let f_ti = compute(&spec_with_title, &m);
        assert!(
            f_ti.plot_left > f_no.plot_left,
            "Y 軸タイトル分だけ plot_left が右にシフトすべき: no={} ti={}",
            f_no.plot_left,
            f_ti.plot_left
        );
    }

    #[test]
    fn y_axis_title_renders_rotated_text() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.title = Some(AxisTitle {
            text: "売上".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let has_rotated = items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, rotate_deg: Some(deg), .. }
                    if content == "売上" && (deg.abs() - 90.0).abs() < 0.1
            )
        });
        assert!(has_rotated, "Y 軸タイトルは -90deg で描画されるべき");
    }

    #[test]
    fn y_axis_title_align_start_positions_at_plot_bottom() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.title = Some(AxisTitle {
            text: "T".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Start,
            ..Default::default()
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let found = items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, y, rotate_deg: Some(_), .. }
                    if content == "T" && (y - frame.plot_bottom).abs() < 0.1
            )
        });
        assert!(
            found,
            "Chart.js 準拠: align=Start は Y 軸下端(bottom-to-top 読みの起点)"
        );
    }

    #[test]
    fn y_axis_title_align_end_positions_at_plot_top() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.title = Some(AxisTitle {
            text: "E".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::End,
            ..Default::default()
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let found = items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, y, rotate_deg: Some(_), .. }
                    if content == "E" && (y - frame.plot_top).abs() < 0.1
            )
        });
        assert!(found, "Chart.js 準拠: align=End は Y 軸上端");
    }

    #[test]
    fn y_axis_title_color_and_font_size_override() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.y_axis.title = Some(AxisTitle {
            text: "X".into(),
            color: Some(Color {
                r: 128,
                g: 0,
                b: 128,
                a: 1.0,
            }),
            font_size: Some(20.0),
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let found = items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, size, fill, rotate_deg: Some(_), .. }
                    if content == "X"
                        && (size - 20.0).abs() < 1e-9
                        && fill.r == 128 && fill.b == 128
            )
        });
        assert!(found);
    }

    #[test]
    fn no_y_axis_title_produces_no_rotated_text() {
        let spec = make_bar_spec(3, 400.0); // title=None default
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let any_rotated = items.iter().any(|p| {
            matches!(
                p,
                Prim::Text {
                    rotate_deg: Some(_),
                    ..
                }
            )
        });
        assert!(!any_rotated, "title=None なら rotated text は無し");
    }

    #[test]
    fn x_axis_title_shifts_plot_bottom_up() {
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let a = make_bar_spec(3, 400.0);
        let mut b = make_bar_spec(3, 400.0);
        b.x_axis.title = Some(AxisTitle {
            text: "時刻".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        let fa = compute(&a, &m);
        let fb = compute(&b, &m);
        assert!(
            fb.plot_bottom < fa.plot_bottom,
            "X タイトルぶん plot_bottom が上にシフトすべき: fa={} fb={}",
            fa.plot_bottom,
            fb.plot_bottom
        );
    }

    #[test]
    fn x_axis_title_renders_horizontal_text() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.title = Some(AxisTitle {
            text: "時刻".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let has_horizontal_title = items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, rotate_deg, .. }
                    if content == "時刻" && rotate_deg.is_none()
            )
        });
        assert!(has_horizontal_title, "X タイトルは rotate なしで描画");
    }

    #[test]
    fn x_axis_title_align_start_positions_at_plot_left() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.title = Some(AxisTitle {
            text: "T".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Start,
            ..Default::default()
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let found = items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, x, rotate_deg: None, .. }
                    if content == "T" && (x - frame.plot_left).abs() < 0.1
            )
        });
        assert!(found, "Chart.js 準拠: X の Start は plot_left");
    }

    #[test]
    fn x_axis_title_align_end_positions_at_plot_right() {
        let mut spec = make_bar_spec(3, 400.0);
        spec.x_axis.title = Some(AxisTitle {
            text: "T".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::End,
            ..Default::default()
        });
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        let found = items.iter().any(|p| {
            matches!(p,
                Prim::Text { content, x, rotate_deg: None, .. }
                    if content == "T" && (x - frame.plot_right).abs() < 0.1
            )
        });
        assert!(found, "Chart.js 準拠: X の End は plot_right");
    }

    #[test]
    fn no_x_axis_title_produces_no_extra_horizontal_text_below_labels() {
        // plot_bottom がシフトしないことは x_axis_title_shifts_plot_bottom_up で担保。
        // ここでは title=None で下側バンドの余分な text が生えないことを assert する。
        let spec = make_bar_spec(3, 400.0); // title=None
        let m = TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let frame = compute(&spec, &m);
        let mut items = Vec::new();
        draw_frame(&mut items, &spec, &frame, &m);
        // plot_bottom + X_LABEL_BAND + font * 0.9 に近い y を持つ text がないこと
        let expected_y = frame.plot_bottom + X_LABEL_BAND + spec.theme.font_size * 1.1 * 0.9;
        let stray = items.iter().any(|p| {
            matches!(p,
                Prim::Text { y, rotate_deg: None, .. } if (y - expected_y).abs() < 1.0
            )
        });
        assert!(!stray, "title=None なら x-title 位置に余分な text は無い");
    }
}

#[cfg(test)]
mod radial_domain_tests {
    use super::resolve_radial_domain;
    use crate::ir::RadialAxis;

    fn ra(
        min: Option<f64>,
        max: Option<f64>,
        suggested_min: Option<f64>,
        suggested_max: Option<f64>,
        begin_at_zero: bool,
    ) -> RadialAxis {
        RadialAxis {
            min,
            max,
            suggested_min,
            suggested_max,
            begin_at_zero,
            grace: None,
        }
    }

    /// 有限データが無い場合、片側だけの `suggested*` を暫定レンジとして使う。
    /// 0 で埋めると `suggestedMin: 100` が expand-only 判定 (s < lo) で捨てられ、
    /// 100 付近ではなく 0 付近のドメインになってしまう。
    ///
    /// レンダリング経由では観測できない (データが無い radar はリングを等間隔に
    /// 描くだけなので SVG が同一になる) ため、resolver を直接検証する。
    #[test]
    fn empty_data_seeds_domain_from_one_sided_suggestion() {
        let (lo, hi) = resolve_radial_domain(
            &ra(None, None, Some(100.0), None, false),
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        assert!(
            lo > 90.0 && hi > 100.0 && hi > lo,
            "suggestedMin:100 は 100 付近へ展開されるべき: [{lo}, {hi}]"
        );

        // 対称ケース: suggestedMax のみ。
        let (lo, hi) = resolve_radial_domain(
            &ra(None, None, None, Some(-100.0), false),
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        assert!(
            hi < -90.0 && lo < -100.0 && hi > lo,
            "suggestedMax:-100 は -100 付近へ展開されるべき: [{lo}, {hi}]"
        );

        // suggestion が無い場合は従来通り 0 起点。
        let (lo, hi) = resolve_radial_domain(
            &ra(None, None, None, None, true),
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        assert_eq!((lo, hi), (0.0, 1.0));
    }

    /// hard bound と自動側が逆転している場合、自動側を hard 側へ寄せてから展開する。
    /// chart.js の `getMinMax` → `handleTickRangeOptions` と同じ順序。
    /// 寄せずに無効な自動側を base にすると、5% 展開後もまだ hard bound の反対側に
    /// 留まり、最終救済で 1ULP 幅のドメインになってしまう。
    #[test]
    fn inverted_range_expands_from_the_hard_bound() {
        // min: 100 (hard) / データ最大 50 → [100, 105] になるべき (1ULP 幅ではなく)。
        let (lo, hi) = resolve_radial_domain(&ra(Some(100.0), None, None, None, false), 10.0, 50.0);
        assert_eq!(lo, 100.0, "hard min は動かさない");
        assert!(
            hi > 100.0 && (hi - lo) > 1.0,
            "hard min から 5% 展開されるべき: [{lo}, {hi}]"
        );

        // 対称ケース: max: -100 (hard) / データ最小 -50 → [-105, -100] 相当。
        let (lo, hi) =
            resolve_radial_domain(&ra(None, Some(-100.0), None, None, false), -50.0, -10.0);
        assert_eq!(hi, -100.0, "hard max は動かさない");
        assert!(
            lo < -100.0 && (hi - lo) > 1.0,
            "hard max から 5% 展開されるべき: [{lo}, {hi}]"
        );
    }

    /// f64::MAX 近傍の縮退ドメインでも、有限かつ幅のあるドメインになること。
    /// `base + offset` はオーバーフローし、`lo + 1.0` は丸めで lo に戻るため、
    /// 素朴な実装だと幅 0 のまま描画が消える。
    #[test]
    fn degenerate_domain_near_f64_max_keeps_finite_width() {
        let v = f64::MAX;
        let (lo, hi) = resolve_radial_domain(&ra(None, None, None, None, false), v, v);
        assert!(
            lo.is_finite() && hi.is_finite(),
            "有限であること: [{lo}, {hi}]"
        );
        assert!(hi > lo, "幅を持つこと: [{lo}, {hi}]");

        // 両側 hard で min == max == f64::MAX の矛盾指定でも壊れないこと。
        let (lo, hi) = resolve_radial_domain(&ra(Some(v), Some(v), None, None, false), v, v);
        assert!(lo.is_finite() && hi.is_finite() && hi > lo, "[{lo}, {hi}]");
    }
}

#[cfg(test)]
mod legend_marker_path_tests {
    use super::*;

    #[test]
    fn polygon_legend_markers_separate_svg_commands_from_coordinates() {
        for style in [
            LegendPointStyle::RectRot,
            LegendPointStyle::Triangle,
            LegendPointStyle::Star,
        ] {
            let options = LegendOptions {
                labels_use_point_style: true,
                labels_point_style: Some(style),
                ..LegendOptions::default()
            };
            let mut items = Vec::new();
            legend_marker(
                &mut items,
                1.0,
                2.0,
                Color {
                    r: 20,
                    g: 40,
                    b: 60,
                    a: 1.0,
                },
                0,
                &options,
            );

            let [Prim::Path { d, .. }] = items.as_slice() else {
                panic!("polygon marker produces one SVG path")
            };
            let tokens = d.split_ascii_whitespace().collect::<Vec<_>>();
            assert_eq!(tokens.first(), Some(&"M"));
            assert!(tokens.contains(&"L"));
            assert_eq!(tokens.last(), Some(&"Z"));
            assert!(tokens.iter().all(|token| {
                matches!(*token, "M" | "L" | "Z") || token.parse::<f64>().is_ok()
            }));
        }
    }
}
