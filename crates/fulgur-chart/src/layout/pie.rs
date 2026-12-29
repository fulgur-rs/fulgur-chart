//! pie / doughnut チャート。軸・グリッドを持たず、タイトルと凡例(カテゴリ別)を自前で描く。

use super::common;
use super::d3_arc::{D3Arc, arc_path};
use crate::ir::{
    ArcBorderRadius, ChartKind, ChartSpec, Color, LegendPos, PieCutout, VegaArcGeometry,
    VegaLabelRadius, VegaTextAlign,
};
use crate::num::fmt_num;
use crate::scene::{Anchor, Prim, Scene, StyledText};
use crate::text::TextMeasurer;
use std::f64::consts::{PI, TAU};
use std::fmt::Write;

/// スライス境界の白線（chart.js 風）。
pub(crate) const SLICE_STROKE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 1.0,
};

/// データラベルの文字色(スライス上で読めるよう白)。
pub(crate) const LABEL_COLOR: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 1.0,
};

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let mut items: Vec<Prim> = Vec::new();

    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    // doughnut の内径比。
    let no_dataset_options: &[crate::ir::PieGeometryOptions] = &[];
    let (cutout, dataset_options, rotation_rad, circumference_rad, vega) = match &spec.kind {
        ChartKind::Pie {
            cutout,
            dataset_options,
            rotation_rad,
            circumference_rad,
            vega,
        } => (
            *cutout,
            dataset_options.as_slice(),
            *rotation_rad,
            *circumference_rad,
            vega.as_ref(),
        ),
        _ => (
            PieCutout::Percent(0.0),
            no_dataset_options,
            0.0,
            2.0 * PI,
            None,
        ),
    };

    let series = spec.series.first();

    // 1. タイトル。
    let PieBands {
        title_band,
        has_legend,
        legend_title,
        legend_height,
        legend_top,
        legend_bottom,
        legend_left,
        legend_right,
    } = pie_bands(spec, m, label_font);
    if let Some(title) = &spec.title {
        items.push(Prim::Text {
            x: spec.width / 2.0,
            y: common::OUTER_PAD + common::TITLE_FONT,
            size: common::TITLE_FONT,
            anchor: Anchor::Middle,
            fill: ink,
            content: title.clone(),
            rotate_deg: None,
        });
    }

    if has_legend && let Some(placed) = chartjs_pie_legend(spec, series, m, label_font) {
        common::draw_chartjs_legend(
            &mut items,
            spec,
            &placed,
            title_band,
            (
                common::OUTER_PAD + legend_left,
                common::OUTER_PAD + title_band + legend_top,
                spec.width - common::OUTER_PAD - legend_right,
                spec.height - common::OUTER_PAD - legend_bottom,
            ),
            ink,
            m,
        );
    }

    if has_legend
        && spec.legend_options.chartjs.is_none()
        && matches!(spec.legend, LegendPos::Top | LegendPos::Bottom)
    {
        let entries: Vec<(String, Color)> = spec
            .categories
            .iter()
            .enumerate()
            .map(|(index, category)| {
                let color = legend_swatch(spec, series, index, ink);
                (category.clone(), color)
            })
            .collect();
        let legend_cy = if spec.legend == LegendPos::Top {
            common::OUTER_PAD + title_band + legend_height / 2.0
        } else {
            spec.height - common::OUTER_PAD - legend_height / 2.0
        };
        common::draw_horizontal_legend(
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

    // 2b. 凡例(Left/Right: 縦並び、カテゴリ別)。
    if has_legend
        && spec.legend_options.chartjs.is_none()
        && matches!(spec.legend, LegendPos::Left | LegendPos::Right)
    {
        let entries: Vec<(String, Color)> = spec
            .categories
            .iter()
            .enumerate()
            .map(|(i, cat)| {
                let swatch = legend_swatch(spec, series, i, ink);
                (cat.clone(), swatch)
            })
            .collect();
        let band_w = if spec.legend == LegendPos::Left {
            legend_left
        } else {
            legend_right
        };
        let band_x = if spec.legend == LegendPos::Left {
            common::OUTER_PAD
        } else {
            spec.width - common::OUTER_PAD - band_w
        };
        // 円の縦スパン(area_top..area_bottom)中央に揃える。
        let area_top = common::OUTER_PAD + title_band + legend_top;
        let area_bottom = spec.height - common::OUTER_PAD - legend_bottom;
        common::draw_vertical_legend_styled(
            &mut items,
            &entries,
            legend_title,
            band_x,
            area_top,
            area_bottom,
            ink,
            label_font,
            &spec.legend_options,
            Some(m),
        );
    }

    // 3. 円の領域。
    let area_top = common::OUTER_PAD + title_band + legend_top;
    let area_bottom = spec.height - common::OUTER_PAD - legend_bottom;
    let area_left = common::OUTER_PAD + legend_left;
    let area_right = spec.width - common::OUTER_PAD - legend_right;
    let cx = (area_left + area_right) / 2.0;
    let cy = (area_top + area_bottom) / 2.0;
    if let Some(geometry) = vega {
        let view_radius = ((area_right - area_left).min(area_bottom - area_top) / 2.0).max(0.0);
        draw_vega_arcs(&mut items, spec, geometry, cx, cy, view_radius, label_font);
        return Scene {
            width: spec.width,
            height: spec.height,
            items,
        };
    }
    let spacing_reserve = dataset_options
        .iter()
        .map(|options| {
            if options.spacing.is_finite() {
                options.spacing.max(0.0)
            } else {
                0.0
            }
        })
        .fold(0.0_f64, f64::max)
        / 2.0;
    let max_offset = spec
        .series
        .iter()
        .enumerate()
        .flat_map(|(dataset_index, dataset)| {
            let options = dataset_options.get(dataset_index);
            (0..dataset.values.len())
                .filter_map(move |index| options.map(|options| options.offset_at(index)))
        })
        .filter(|offset| offset.is_finite())
        .map(|offset| offset.abs())
        .fold(0.0_f64, f64::max);
    let offset_reserve = max_offset / 2.0;
    let radius = ((area_right - area_left).min(area_bottom - area_top) / 2.0 * 0.9
        - spacing_reserve
        - offset_reserve)
        .max(0.0);
    let inner = cutout.inner_radius(radius);

    // 4. データセットごとの同心円リング。dataset[0] が最外周。
    let mut labels: Vec<Prim> = Vec::new();
    if radius > inner && !spec.series.is_empty() {
        let ring_thickness = (radius - inner) / spec.series.len() as f64;
        for (dataset_index, dataset) in spec.series.iter().enumerate() {
            let ring_outer = radius - ring_thickness * dataset_index as f64;
            let ring_inner = if dataset_index + 1 == spec.series.len() {
                inner
            } else {
                radius - ring_thickness * (dataset_index + 1) as f64
            };
            let total: f64 = dataset
                .values
                .iter()
                .filter(|value| value.is_finite() && **value > 0.0)
                .sum();
            if !(total.is_finite() && total > 0.0) {
                continue;
            }

            let geometry_options = dataset_options.get(dataset_index);
            let spacing = geometry_options
                .map(|options| options.spacing)
                .filter(|spacing| spacing.is_finite())
                .unwrap_or(0.0)
                .max(0.0);
            let arc_spacing = spacing / 2.0;
            // Reduce rotation before adding the 12 o'clock offset so huge finite values do not
            // round away that offset or later slice sweeps.
            let mut a0 = normalized_angle(-PI / 2.0 + normalized_angle(rotation_rad));
            for (i, &value) in dataset.values.iter().enumerate() {
                if !(value.is_finite() && value > 0.0) {
                    continue; // v<=0 は角度を進めずスキップ。
                }
                let sweep = (value / total) * circumference_rad.abs();
                let a1 = normalized_angle(a0 + normalized_angle(sweep));
                let fill = dataset.fill_at(i);
                let offset = geometry_options
                    .map(|options| options.offset_at(i))
                    .filter(|offset| offset.is_finite())
                    .unwrap_or(0.0);
                let border_radius = geometry_options
                    .map(|options| options.border_radius_at(i))
                    .unwrap_or(ArcBorderRadius::Uniform(0.0));
                let label_angle = normalized_angle(a0 + normalized_angle(sweep / 2.0));
                let offset_x = (offset / 4.0) * label_angle.cos();
                let offset_y = (offset / 4.0) * label_angle.sin();
                let radius_offset = (offset / 4.0) * (1.0 - sweep.min(PI).sin());
                let radial_adjustment = arc_spacing + radius_offset;
                let geom = Geom {
                    cx: cx + offset_x,
                    cy: cy + offset_y,
                    r_outer: (ring_outer + radial_adjustment).max(0.0),
                    r_inner: if ring_inner > 0.0 {
                        (ring_inner + radial_adjustment)
                            .max(0.0)
                            .min((ring_outer + radial_adjustment).max(0.0))
                    } else {
                        0.0
                    },
                };

                // SVG cannot draw an arc whose endpoints are the same. Draw one turn at most for
                // each data slice, splitting full circles into two semicircles. Keep a0 advancing
                // by the full sweep below so later slices retain their angular positions.
                if sweep >= TAU {
                    let midpoint = a0 + PI;
                    items.push(make_slice(&geom, a0, midpoint, fill));
                    items.push(make_slice(&geom, midpoint, a0 + TAU, fill));
                } else if sweep > 0.0
                    && let Some(slice) = make_configured_slice(
                        &geom,
                        a0,
                        a0 + sweep,
                        fill,
                        arc_spacing,
                        border_radius,
                    )
                {
                    items.push(slice);
                }

                if spec.data_labels && sweep > 0.0 {
                    let label_radius = (ring_inner + ring_outer) / 2.0;
                    labels.push(common::value_label(
                        cx + offset_x + label_radius * label_angle.cos(),
                        cy + offset_y
                            + label_radius * label_angle.sin()
                            + label_font * common::TEXT_BASELINE_RATIO,
                        label_font,
                        Anchor::Middle,
                        LABEL_COLOR,
                        value,
                        false, // pie/doughnut に対数軸の概念はない
                    ));
                }
                a0 = a1;
            }
        }
    }

    // ラベルは全スライスの上に描く（最後に push）。
    items.extend(labels);

    Scene {
        width: spec.width,
        height: spec.height,
        items,
    }
}

/// Vega-Lite `arc` slices, resolved by the frontend and drawn by d3-shape without an
/// outline. `view_radius` is Vega-Lite's default outer radius, `min(width, height) / 2`.
fn draw_vega_arcs(
    items: &mut Vec<Prim>,
    spec: &ChartSpec,
    geometry: &VegaArcGeometry,
    cx: f64,
    cy: f64,
    view_radius: f64,
    label_font: f64,
) {
    let Some(dataset) = spec.series.first() else {
        return;
    };
    // The frontend only produces finite values; a hand-built IR with NaN or infinities falls
    // back to the Vega defaults instead of drawing a distorted path.
    let finite_or = |value: f64, fallback: f64| if value.is_finite() { value } else { fallback };
    let outer_radius = geometry
        .outer_radius
        .filter(|radius| radius.is_finite())
        .unwrap_or(view_radius);
    let inner_radius = finite_or(geometry.inner_radius, 0.0);
    let pad_angle = finite_or(geometry.pad_angle, 0.0);
    let corner_radius = finite_or(geometry.corner_radius, 0.0);
    let range_max = geometry.radius_range.max.unwrap_or(view_radius);
    let scaled = |t: f64| {
        let radius = geometry.radius_range.min + t * (range_max - geometry.radius_range.min);
        // Vega's scale is unclamped: a value below the domain gives a negative radius,
        // which d3-shape draws through the centre, as Vega does.
        if radius.is_finite() { radius } else { 0.0 }
    };
    let arcs_start = items.len();
    let mut labels = Vec::new();
    // Data order when the frontend gives one (a permutation of the slices), else slice order.
    let mut order = geometry.paint_order.clone();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    if !sorted.iter().copied().eq(0..geometry.slices.len()) {
        order = (0..geometry.slices.len()).collect();
    }
    for index in order {
        let Some(Some(slice)) = geometry.slices.get(index) else {
            continue;
        };
        let inner_radius = slice.inner.map_or(inner_radius, scaled);
        let outer = slice.outer.map_or(outer_radius, scaled);
        let arc = D3Arc {
            cx,
            cy,
            inner_radius,
            outer_radius: outer,
            start_angle: slice.start_angle,
            end_angle: slice.end_angle,
            pad_angle,
            corner_radius,
        };
        items.push(Prim::Path {
            d: arc_path(&arc),
            fill: Some(dataset.fill_at(index)),
            stroke: None,
            stroke_width: 0.0,
        });
        if spec.data_labels
            && let Some(&value) = dataset.values.get(index)
        {
            let radius = (inner_radius + outer) / 2.0;
            let angle = (slice.start_angle + slice.end_angle) / 2.0 - PI / 2.0;
            labels.push(common::value_label(
                cx + radius * angle.cos(),
                cy + radius * angle.sin() + label_font * common::TEXT_BASELINE_RATIO,
                label_font,
                Anchor::Middle,
                LABEL_COLOR,
                value,
                false,
            ));
        }
    }
    items.extend(labels);
    let label_items: Vec<Prim> = geometry
        .labels
        .iter()
        .map(|label| {
            let radius = match label.radius {
                VegaLabelRadius::Pixels(radius) => radius,
                VegaLabelRadius::Scaled(t) => scaled(t),
            } + label.radius_offset;
            let angle = label.angle - PI / 2.0;
            Prim::StyledText(Box::new(StyledText {
                x: cx + radius * angle.cos() + label.dx,
                y: cy + radius * angle.sin() + label.dy,
                size: label.size,
                anchor: match label.align {
                    VegaTextAlign::Left => Anchor::Start,
                    VegaTextAlign::Center => Anchor::Middle,
                    VegaTextAlign::Right => Anchor::End,
                },
                fill: label.fill,
                content: label.text.clone(),
                rotate_deg: None,
                baseline: label.baseline,
                font_family: label.font_family.clone(),
                font_weight: label.font_weight.clone(),
                font_style: label.font_style.clone(),
            }))
        })
        .collect();
    // Text layers keep their place in the layer order around the arc layer.
    let (below, above): (Vec<_>, Vec<_>) = geometry
        .labels
        .iter()
        .zip(label_items)
        .partition(|(label, _)| label.below_arcs);
    items.splice(
        arcs_start..arcs_start,
        below.into_iter().map(|(_, item)| item),
    );
    items.extend(above.into_iter().map(|(_, item)| item));
}

fn normalized_angle(angle: f64) -> f64 {
    if angle.abs() > TAU {
        angle.sin().atan2(angle.cos())
    } else {
        angle
    }
}

/// 円スライスのジオメトリ（中心と内外半径）。
pub(crate) struct Geom {
    pub(crate) cx: f64,
    pub(crate) cy: f64,
    pub(crate) r_outer: f64,
    pub(crate) r_inner: f64,
}

/// 1 スライス分の Path プリミティブを生成する。
pub(crate) fn make_slice(g: &Geom, a0: f64, a1: f64, fill: Color) -> Prim {
    Prim::Path {
        d: slice_path(g, a0, a1),
        fill: Some(fill),
        stroke: Some(SLICE_STROKE),
        stroke_width: 1.0,
    }
}

fn make_configured_slice(
    g: &Geom,
    a0: f64,
    a1: f64,
    fill: Color,
    spacing: f64,
    border_radius: ArcBorderRadius,
) -> Option<Prim> {
    let sweep = a1 - a0;
    if !(sweep.is_finite() && sweep > 0.0) {
        return None;
    }
    if spacing == 0.0 && border_radius_is_zero(border_radius) {
        return Some(make_slice(g, a0, a1, fill));
    }

    let average_radius = (g.r_outer + g.r_inner) / 2.0;
    let trim_limit = (sweep / 2.0 - 1e-6).max(0.0);
    let spacing_trim = if spacing > 0.0 && average_radius > 0.0 {
        if spacing > average_radius {
            return None;
        }
        (spacing / average_radius).asin().min(trim_limit)
    } else {
        0.0
    };
    let start = a0 + spacing_trim;
    let end = a1 - spacing_trim;
    if end <= start {
        return None;
    }

    Some(Prim::Path {
        d: rounded_sector_path(g, start, end, border_radius),
        fill: Some(fill),
        stroke: Some(SLICE_STROKE),
        stroke_width: 1.0,
    })
}

fn border_radius_is_zero(radius: ArcBorderRadius) -> bool {
    match radius {
        ArcBorderRadius::Uniform(value) => value == 0.0,
        ArcBorderRadius::Corners {
            outer_start,
            outer_end,
            inner_start,
            inner_end,
        } => outer_start == 0.0 && outer_end == 0.0 && inner_start == 0.0 && inner_end == 0.0,
    }
}

fn rounded_sector_path(g: &Geom, start: f64, end: f64, radius: ArcBorderRadius) -> String {
    let Geom {
        cx,
        cy,
        r_outer,
        r_inner,
    } = *g;
    let sweep = end - start;
    let half_thickness = ((r_outer - r_inner) / 2.0).max(0.0);
    let outer_angle_limit = |value: f64| {
        let sweep = sweep.max(0.0);
        let chartjs_limit = (r_outer - half_thickness.min(value.max(0.0))) * sweep / 2.0;
        let non_crossing_limit = if sweep < PI {
            let sin_half_sweep = (sweep / 2.0).sin();
            r_outer * sin_half_sweep / (1.0 + sin_half_sweep)
        } else {
            half_thickness
        };
        half_thickness
            .min(chartjs_limit)
            .min(non_crossing_limit)
            .max(0.0)
    };
    let inner_angle_limit = (sweep.max(0.0) * r_inner / 2.0)
        .min(half_thickness)
        .max(0.0);
    let requested = match radius {
        ArcBorderRadius::Uniform(value) => (value, value, value, value),
        ArcBorderRadius::Corners {
            outer_start,
            outer_end,
            inner_start,
            inner_end,
        } => (outer_start, outer_end, inner_start, inner_end),
    };
    let clean = |value: f64, limit: f64| {
        if value.is_finite() {
            value.max(0.0).min(half_thickness).min(limit)
        } else {
            0.0
        }
    };
    let outer_start = clean(requested.0, outer_angle_limit(requested.0));
    let outer_end = clean(requested.1, outer_angle_limit(requested.1));
    let inner_start = clean(requested.2, inner_angle_limit);
    let inner_end = clean(requested.3, inner_angle_limit);

    let outer_start_delta = corner_angle(outer_start, r_outer - outer_start);
    let outer_end_delta = corner_angle(outer_end, r_outer - outer_end);
    let inner_start_delta = corner_angle(inner_start, r_inner + inner_start);
    let inner_end_delta = corner_angle(inner_end, r_inner + inner_end);

    let outer_start_contact = polar(
        cx,
        cy,
        (r_outer - outer_start) * outer_start_delta.cos(),
        start,
    );
    let outer_start_arc = polar(cx, cy, r_outer, start + outer_start_delta);
    let outer_end_arc = polar(cx, cy, r_outer, end - outer_end_delta);
    let outer_end_contact = polar(cx, cy, (r_outer - outer_end) * outer_end_delta.cos(), end);

    let mut path = String::new();
    write!(
        path,
        "M {} {}",
        fmt_num(outer_start_contact.0),
        fmt_num(outer_start_contact.1)
    )
    .unwrap();
    if outer_start > 0.0 {
        write!(
            path,
            " A {} {} 0 0 1 {} {}",
            fmt_num(outer_start),
            fmt_num(outer_start),
            fmt_num(outer_start_arc.0),
            fmt_num(outer_start_arc.1)
        )
        .unwrap();
    }
    write!(
        path,
        " A {} {} 0 {} 1 {} {}",
        fmt_num(r_outer),
        fmt_num(r_outer),
        i32::from(end - outer_end_delta - start - outer_start_delta > PI),
        fmt_num(outer_end_arc.0),
        fmt_num(outer_end_arc.1)
    )
    .unwrap();
    if outer_end > 0.0 {
        write!(
            path,
            " A {} {} 0 0 1 {} {}",
            fmt_num(outer_end),
            fmt_num(outer_end),
            fmt_num(outer_end_contact.0),
            fmt_num(outer_end_contact.1)
        )
        .unwrap();
    } else {
        write!(
            path,
            " L {} {}",
            fmt_num(outer_end_contact.0),
            fmt_num(outer_end_contact.1)
        )
        .unwrap();
    }

    if r_inner > 0.0 {
        let inner_end_contact = polar(cx, cy, (r_inner + inner_end) * inner_end_delta.cos(), end);
        let inner_end_arc = polar(cx, cy, r_inner, end - inner_end_delta);
        let inner_start_arc = polar(cx, cy, r_inner, start + inner_start_delta);
        let inner_start_contact = polar(
            cx,
            cy,
            (r_inner + inner_start) * inner_start_delta.cos(),
            start,
        );
        write!(
            path,
            " L {} {}",
            fmt_num(inner_end_contact.0),
            fmt_num(inner_end_contact.1)
        )
        .unwrap();
        if inner_end > 0.0 {
            write!(
                path,
                " A {} {} 0 0 1 {} {}",
                fmt_num(inner_end),
                fmt_num(inner_end),
                fmt_num(inner_end_arc.0),
                fmt_num(inner_end_arc.1)
            )
            .unwrap();
        }
        write!(
            path,
            " A {} {} 0 {} 0 {} {}",
            fmt_num(r_inner),
            fmt_num(r_inner),
            i32::from(end - inner_end_delta - start - inner_start_delta > PI),
            fmt_num(inner_start_arc.0),
            fmt_num(inner_start_arc.1)
        )
        .unwrap();
        if inner_start > 0.0 {
            write!(
                path,
                " A {} {} 0 0 1 {} {}",
                fmt_num(inner_start),
                fmt_num(inner_start),
                fmt_num(inner_start_contact.0),
                fmt_num(inner_start_contact.1)
            )
            .unwrap();
        }
        write!(
            path,
            " L {} {} Z",
            fmt_num(outer_start_contact.0),
            fmt_num(outer_start_contact.1)
        )
        .unwrap();
    } else {
        write!(
            path,
            " L {} {} L {} {} Z",
            fmt_num(cx),
            fmt_num(cy),
            fmt_num(outer_start_contact.0),
            fmt_num(outer_start_contact.1)
        )
        .unwrap();
    }
    path
}

fn corner_angle(radius: f64, radial_distance: f64) -> f64 {
    if radius > 0.0 && radial_distance > 0.0 {
        (radius / radial_distance).clamp(0.0, 1.0).asin()
    } else {
        0.0
    }
}

fn polar(cx: f64, cy: f64, radius: f64, angle: f64) -> (f64, f64) {
    (cx + radius * angle.cos(), cy + radius * angle.sin())
}

/// 円弧スライスの SVG path data を生成する。`a1 > a0` かつ `a1-a0 < 2π` を前提とする。
/// 角度増加方向は SVG 座標(y 下向き)で時計回り＝sweep 1。
fn slice_path(g: &Geom, a0: f64, a1: f64) -> String {
    let Geom {
        cx,
        cy,
        r_outer,
        r_inner,
    } = *g;
    let laf = if (a1 - a0) > PI { 1 } else { 0 };
    let o0 = (cx + r_outer * a0.cos(), cy + r_outer * a0.sin());
    let o1 = (cx + r_outer * a1.cos(), cy + r_outer * a1.sin());
    let mut d = String::new();
    if r_inner > 0.0 {
        // doughnut: 外弧 a0→a1 (sweep 1)、内弧 a1→a0 (sweep 0) で戻る。
        let i0 = (cx + r_inner * a0.cos(), cy + r_inner * a0.sin());
        let i1 = (cx + r_inner * a1.cos(), cy + r_inner * a1.sin());
        write!(
            d,
            "M {} {} A {} {} 0 {} 1 {} {} L {} {} A {} {} 0 {} 0 {} {} Z",
            fmt_num(o0.0),
            fmt_num(o0.1),
            fmt_num(r_outer),
            fmt_num(r_outer),
            laf,
            fmt_num(o1.0),
            fmt_num(o1.1),
            fmt_num(i1.0),
            fmt_num(i1.1),
            fmt_num(r_inner),
            fmt_num(r_inner),
            laf,
            fmt_num(i0.0),
            fmt_num(i0.1),
        )
        .unwrap();
    } else {
        // pie: 中心→外周→外弧→閉じる。
        write!(
            d,
            "M {} {} L {} {} A {} {} 0 {} 1 {} {} Z",
            fmt_num(cx),
            fmt_num(cy),
            fmt_num(o0.0),
            fmt_num(o0.1),
            fmt_num(r_outer),
            fmt_num(r_outer),
            laf,
            fmt_num(o1.0),
            fmt_num(o1.1),
        )
        .unwrap();
    }
    d
}

/// Title and legend bands around the pie area.
struct PieBands<'a> {
    title_band: f64,
    has_legend: bool,
    legend_title: Option<&'a str>,
    legend_height: f64,
    legend_top: f64,
    legend_bottom: f64,
    legend_left: f64,
    legend_right: f64,
}

fn pie_bands<'a>(spec: &'a ChartSpec, m: &TextMeasurer, label_font: f64) -> PieBands<'a> {
    let title_band = if spec.title.is_some() {
        common::TITLE_BAND
    } else {
        0.0
    };
    // 2. 凡例(カテゴリ別)。
    let legend_title = common::legend_title(spec);
    let has_legend = matches!(
        spec.legend,
        LegendPos::Top | LegendPos::Bottom | LegendPos::Left | LegendPos::Right
    ) && (spec.categories.iter().any(|c| !c.is_empty()) || legend_title.is_some());
    let legend_font = common::legend_label_font_size(&spec.legend_options, label_font);
    let series = spec.series.first();
    let chartjs_legend = chartjs_pie_legend(spec, series, m, label_font);
    let legend_height = chartjs_legend.as_ref().map_or_else(
        || {
            common::legend_horizontal_band_height(
                &spec.legend_options,
                label_font,
                legend_title.is_some(),
            )
        },
        |placed| placed.thickness(),
    );
    let legend_top = if has_legend && spec.legend == LegendPos::Top {
        legend_height
    } else {
        0.0
    };
    let legend_bottom = if has_legend && spec.legend == LegendPos::Bottom {
        legend_height
    } else {
        0.0
    };
    // Left/Right の凡例帯幅(カテゴリ名から算出)。
    let legend_left = if has_legend && spec.legend == LegendPos::Left {
        match &chartjs_legend {
            Some(placed) => placed.thickness(),
            None => {
                let mut names = spec.categories.clone();
                names.extend(legend_title.map(str::to_owned));
                common::legend_band_width_vertical_styled(
                    m,
                    &names,
                    legend_font,
                    &spec.legend_options,
                )
            }
        }
    } else {
        0.0
    };
    let legend_right = if has_legend && spec.legend == LegendPos::Right {
        match &chartjs_legend {
            Some(placed) => placed.thickness(),
            None => {
                let mut names = spec.categories.clone();
                names.extend(legend_title.map(str::to_owned));
                common::legend_band_width_vertical_styled(
                    m,
                    &names,
                    legend_font,
                    &spec.legend_options,
                )
            }
        }
    } else {
        0.0
    };
    PieBands {
        title_band,
        has_legend,
        legend_title,
        legend_height,
        legend_top,
        legend_bottom,
        legend_left,
        legend_right,
    }
}

/// The area the pie is drawn in: the Vega-Lite view of an arc mark.
pub(crate) fn plot_rect(spec: &ChartSpec, m: &TextMeasurer) -> (f64, f64, f64, f64) {
    let bands = pie_bands(spec, m, spec.theme.font_size);
    (
        common::OUTER_PAD + bands.legend_left,
        common::OUTER_PAD + bands.title_band + bands.legend_top,
        spec.width - common::OUTER_PAD - bands.legend_right,
        spec.height - common::OUTER_PAD - bands.legend_bottom,
    )
}

/// Legend swatch of category `index`: Chart.js takes it from dataset 0 even when that
/// ring is hidden.
/// The Chart.js legend of a pie: its categories, colored by dataset 0.
pub(crate) fn chartjs_pie_legend<'a>(
    spec: &'a ChartSpec,
    series: Option<&crate::ir::Series>,
    m: &TextMeasurer,
    label_font: f64,
) -> Option<super::chartjs_legend::Placed<'a>> {
    spec.legend_options.chartjs.as_ref()?;
    let ink = spec.theme.text_color;
    Some(super::chartjs_legend::Placed::new(
        spec,
        super::chartjs_legend::category_entries(spec, |index| {
            legend_swatch(spec, series, index, ink)
        }),
        m,
        label_font,
    ))
}

fn legend_swatch(
    spec: &ChartSpec,
    series: Option<&crate::ir::Series>,
    index: usize,
    ink: Color,
) -> Color {
    match &spec.legend_options.hidden_first_fills {
        Some(fills) => crate::ir::color_at(fills, index),
        None => series.map(|series| series.fill_at(index)).unwrap_or(ink),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;

    #[test]
    fn non_pie_spec_uses_default_pie_layout_fallback() {
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["A"],"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap();
        let scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        assert!(!scene.items.is_empty());
    }

    #[test]
    fn chartjs_rotation_and_partial_circumference_set_slice_angles() {
        let spec = chartjs::parse(
            r#"{"type":"pie","data":{"labels":["A","B"],"datasets":[{"data":[1,1]}]},"options":{"rotation":90,"circumference":180}}"#,
            false,
        )
        .unwrap();
        let scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let paths: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                // Unfilled paths are the outlines of the legend boxes.
                Prim::Path { d, fill, .. } if fill.is_some() => Some(d.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);

        let first: Vec<_> = paths[0].split_whitespace().collect();
        let second: Vec<_> = paths[1].split_whitespace().collect();
        assert_eq!(first[0], "M");
        assert_eq!(first[3], "L");
        assert_eq!(first[6], "A");
        assert_eq!(second[0], "M");
        assert_eq!(second[3], "L");
        assert_eq!(second[6], "A");

        let cx: f64 = first[1].parse().unwrap();
        let cy: f64 = first[2].parse().unwrap();
        let radius: f64 = first[7].parse().unwrap();
        let first_start_x: f64 = first[4].parse().unwrap();
        let first_start_y: f64 = first[5].parse().unwrap();
        let first_end_x: f64 = first[12].parse().unwrap();
        let first_end_y: f64 = first[13].parse().unwrap();
        let last_end_x: f64 = second[12].parse().unwrap();
        let last_end_y: f64 = second[13].parse().unwrap();

        // 90° rotation starts at the right edge; a 180° sweep ends at the left edge.
        assert!((first_start_x - (cx + radius)).abs() < 0.01);
        assert!((first_start_y - cy).abs() < 0.01);
        assert!((first_end_x - cx).abs() < 0.01);
        assert!((first_end_y - (cy + radius)).abs() < 0.01);
        assert!((last_end_x - (cx - radius)).abs() < 0.01);
        assert!((last_end_y - cy).abs() < 0.01);
    }

    #[test]
    fn negative_circumference_uses_the_same_sweep_as_positive() {
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let positive = chartjs::parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1,1]}]},"options":{"rotation":90,"circumference":180}}"#,
            false,
        )
        .unwrap();
        let negative = chartjs::parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1,1]}]},"options":{"rotation":90,"circumference":-180}}"#,
            false,
        )
        .unwrap();

        let paths = |spec: &ChartSpec| {
            build(spec, &measurer)
                .items
                .into_iter()
                .filter_map(|item| match item {
                    Prim::Path { d, .. } => Some(d),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        assert_eq!(paths(&negative), paths(&positive));
    }

    #[test]
    fn overfull_circumference_draws_valid_full_circle_arcs() {
        let spec = chartjs::parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1]}]},"options":{"circumference":720}}"#,
            false,
        )
        .unwrap();
        let scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let paths: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Path { d, .. } => Some(d.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);

        for path in paths {
            let tokens: Vec<_> = path.split_whitespace().collect();
            let start_x: f64 = tokens[4].parse().unwrap();
            let start_y: f64 = tokens[5].parse().unwrap();
            let radius: f64 = tokens[7].parse().unwrap();
            let end_x: f64 = tokens[12].parse().unwrap();
            let end_y: f64 = tokens[13].parse().unwrap();
            let arc_chord = ((end_x - start_x).powi(2) + (end_y - start_y).powi(2)).sqrt();

            // A full circle is split into two valid semicircles with opposite endpoints.
            assert!((arc_chord - 2.0 * radius).abs() < 0.01);
        }
    }

    #[test]
    fn extreme_rotation_keeps_adjacent_slices_distinct() {
        let spec = chartjs::parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1,1]}]},"options":{"rotation":1e300,"circumference":180}}"#,
            false,
        )
        .unwrap();
        let scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        let paths: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Path { d, .. } => Some(d),
                _ => None,
            })
            .collect();

        assert_eq!(paths.len(), 2);
        assert_ne!(paths[0], paths[1]);
    }

    #[test]
    fn non_finite_spacing_falls_back_to_unspaced_arcs() {
        let mut spec = chartjs::parse(
            r#"{"type":"pie","data":{"datasets":[{"data":[1,1],"spacing":1}]}}"#,
            false,
        )
        .unwrap();
        if let ChartKind::Pie {
            dataset_options, ..
        } = &mut spec.kind
        {
            dataset_options[0].spacing = f64::NAN;
        }

        let scene = build(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        assert!(
            scene
                .items
                .iter()
                .any(|item| matches!(item, Prim::Path { .. }))
        );
    }

    #[test]
    fn configured_slice_rejects_non_finite_sweeps() {
        let fill = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let geom = Geom {
            cx: 0.0,
            cy: 0.0,
            r_outer: 100.0,
            r_inner: 50.0,
        };
        assert!(
            make_configured_slice(
                &geom,
                0.0,
                f64::INFINITY,
                fill,
                1.0,
                ArcBorderRadius::Uniform(2.0),
            )
            .is_none()
        );
    }

    #[test]
    fn configured_slice_rejects_spacing_larger_than_radius() {
        let fill = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let geom = Geom {
            cx: 0.0,
            cy: 0.0,
            r_outer: 180.0,
            r_inner: 0.0,
        };
        assert!(
            make_configured_slice(&geom, 0.0, 4.0, fill, 100.0, ArcBorderRadius::Uniform(0.0),)
                .is_none()
        );
    }

    #[test]
    fn configured_slice_discards_spacing_trimmed_degenerate_arcs() {
        let fill = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let geom = Geom {
            cx: 0.0,
            cy: 0.0,
            r_outer: 100.0,
            r_inner: 50.0,
        };
        assert!(
            make_configured_slice(
                &geom,
                1.0e16,
                1.0e16 + 4.0,
                fill,
                75.0,
                ArcBorderRadius::Uniform(0.0),
            )
            .is_none()
        );
    }

    #[test]
    fn non_finite_border_radius_is_cleaned_to_zero() {
        let geom = Geom {
            cx: 0.0,
            cy: 0.0,
            r_outer: 100.0,
            r_inner: 50.0,
        };
        let path = rounded_sector_path(
            &geom,
            0.0,
            PI / 2.0,
            ArcBorderRadius::Uniform(f64::INFINITY),
        );
        assert!(!path.contains("inf"));
        assert!(!path.contains("NaN"));
    }

    #[test]
    fn narrow_sweep_outer_border_radius_matches_chartjs_limit() {
        let geom = Geom {
            cx: 0.0,
            cy: 0.0,
            r_outer: 100.0,
            r_inner: 50.0,
        };
        let path = rounded_sector_path(&geom, 0.0, 0.2, ArcBorderRadius::Uniform(50.0));
        let tokens: Vec<&str> = path.split_whitespace().collect();
        let arc_radii: Vec<f64> = tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| **token == "A")
            .map(|(index, _)| tokens[index + 1].parse().unwrap())
            .collect();

        // Chart.js parseBorderRadius: min(halfThickness,
        // (outerRadius - min(halfThickness, requested)) * angleDelta / 2).
        assert!((arc_radii[0] - 7.5).abs() < 1e-9, "path={path}");
        // Inner corners use min(halfThickness, angleDelta * innerRadius / 2).
        assert!((arc_radii[3] - 5.0).abs() < 1e-9, "path={path}");
    }

    #[test]
    fn narrow_sweep_outer_corner_arcs_do_not_cross() {
        let geom = Geom {
            cx: 0.0,
            cy: 0.0,
            r_outer: 100.0,
            r_inner: 50.0,
        };
        let sweep: f64 = 0.5;
        let path = rounded_sector_path(&geom, 0.0, sweep, ArcBorderRadius::Uniform(20.0));
        let tokens: Vec<&str> = path.split_whitespace().collect();
        let first_arc = tokens.iter().position(|token| *token == "A").unwrap();
        let corner_radius: f64 = tokens[first_arc + 1].parse().unwrap();

        // The SVG outer-circle arc must have nonnegative angular width after both corners.
        let corner_angle = (corner_radius / (geom.r_outer - corner_radius)).asin();
        assert!(
            2.0 * corner_angle <= sweep + 1e-9,
            "outer corner arcs cross: radius={corner_radius}, sweep={sweep}, path={path}"
        );
    }
}
