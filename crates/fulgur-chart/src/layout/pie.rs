//! pie / doughnut チャート。軸・グリッドを持たず、タイトルと凡例(カテゴリ別)を自前で描く。

use super::common;
use super::d3_arc::{D3Arc, arc_path};
use super::datalabels;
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
    // Chart.js lays the doughnut out in the chart area left by its boxes, with no outer
    // padding (`layout.padding` defaults to 0).
    let pad = if vega.is_none() {
        0.0
    } else {
        common::outer_pad(spec)
    };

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
            y: common::outer_pad(spec) + common::TITLE_FONT,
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
                pad + legend_left,
                pad + title_band + legend_top,
                spec.width - pad - legend_right,
                spec.height - pad - legend_bottom,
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
            common::outer_pad(spec) + title_band + legend_height / 2.0
        } else {
            spec.height - common::outer_pad(spec) - legend_height / 2.0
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
            common::outer_pad(spec)
        } else {
            spec.width - common::outer_pad(spec) - band_w
        };
        // 円の縦スパン(area_top..area_bottom)中央に揃える。
        let area_top = common::outer_pad(spec) + title_band + legend_top;
        let area_bottom = spec.height - common::outer_pad(spec) - legend_bottom;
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
    let area_top = pad + title_band + legend_top;
    let area_bottom = spec.height - pad - legend_bottom;
    let area_left = pad + legend_left;
    let area_right = spec.width - pad - legend_right;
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
    let rings = chartjs_rings(
        spec,
        dataset_options,
        cutout,
        rotation_rad,
        circumference_rad,
        (area_right - area_left).max(0.0),
        (area_bottom - area_top).max(0.0),
    );

    // 4. データセットごとの同心円リング。dataset[0] が最外周。
    let mut label_targets: Vec<datalabels::LabelTarget> = Vec::new();
    let first_slice = items.len();
    {
        for (dataset_index, dataset) in spec.series.iter().enumerate() {
            let Some(ring) = rings.get(dataset_index) else {
                continue;
            };
            let (ring_outer, ring_inner) = (ring.outer, ring.inner);
            if ring_outer <= ring_inner {
                continue;
            }
            // `getRatioAndOffset` moves a partial circle's center to fill the area.
            let (cx, cy) = (cx + ring.offset_x, cy + ring.offset_y);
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
                    // Chart.js keeps a zero-width element for a zero value, which the
                    // datalabels plugin labels at the slice's start angle.
                    if value == 0.0 && dataset.data_label.is_some() {
                        label_targets.push(datalabels::LabelTarget {
                            series: dataset_index,
                            index: i,
                            geometry: datalabels::LabelGeometry::Arc {
                                x: cx,
                                y: cy,
                                start: a0,
                                end: a0,
                                inner: ring_inner,
                                outer: ring_outer,
                            },
                        });
                    }
                    continue; // v<=0 は角度を進めずスキップ。
                }
                let sweep = (value / total) * circumference_rad.abs();
                let a1 = normalized_angle(a0 + normalized_angle(sweep));
                let fill = dataset.fill_at(i);
                let border = (dataset.stroke_at(i), dataset.arc_border_width_at(i));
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
                    push_full_circle(&mut items, &geom, a0, fill, border);
                } else if sweep > 0.0
                    && let Some(slice) = make_configured_slice(
                        &geom,
                        a0,
                        a0 + sweep,
                        fill,
                        border,
                        arc_spacing,
                        border_radius,
                    )
                {
                    items.push(slice);
                }

                if dataset.data_label.is_some() {
                    // The plugin reads the element's own centre and radii: the arc's
                    // `offset` and `spacing` only move it when drawn.
                    label_targets.push(datalabels::LabelTarget {
                        series: dataset_index,
                        index: i,
                        geometry: datalabels::LabelGeometry::Arc {
                            x: cx,
                            y: cy,
                            start: a0,
                            end: a0 + sweep,
                            inner: ring_inner,
                            outer: ring_outer,
                        },
                    });
                }
                a0 = a1;
            }
        }
    }
    bevel_arc_borders(&mut items, first_slice);

    // chartjs-plugin-datalabels draws after every dataset (`afterDatasetsDraw`).
    items.extend(datalabels::draw(
        spec,
        &label_targets,
        datalabels::Area {
            left: area_left,
            top: area_top,
            right: area_right,
            bottom: area_bottom,
        },
        m,
    ));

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
                stroke: None,
                shadow: None,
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

/// The white 1 px outline of the slices that take no Chart.js arc border.
pub(crate) const PLAIN_SLICE_BORDER: (Color, f64) = (SLICE_STROKE, 1.0);

/// 1 スライス分の Path プリミティブを生成する。`border` is the outline's color and width;
/// a width of 0 draws none.
pub(crate) fn make_slice(g: &Geom, a0: f64, a1: f64, fill: Color, border: (Color, f64)) -> Prim {
    slice_prim(slice_path(g, a0, a1), fill, border)
}

/// A whole turn starting at `a0`: SVG cannot draw an arc whose ends meet, so the fill
/// takes two half turns, and the border one path traced like Chart.js `pathArc`: round
/// the outside, in to the inner circle (or the center) at `a0`, round the inside back.
pub(crate) fn push_full_circle(
    items: &mut Vec<Prim>,
    g: &Geom,
    a0: f64,
    fill: Color,
    border: (Color, f64),
) {
    let midpoint = a0 + PI;
    items.push(make_slice(g, a0, midpoint, fill, (border.0, 0.0)));
    items.push(make_slice(g, midpoint, a0 + TAU, fill, (border.0, 0.0)));
    let (color, width) = border;
    if !(width.is_finite() && width > 0.0) {
        return;
    }
    let at = |radius: f64, angle: f64| {
        format!(
            "{} {}",
            fmt_num(g.cx + radius * angle.cos()),
            fmt_num(g.cy + radius * angle.sin())
        )
    };
    let (r, ri) = (fmt_num(g.r_outer), fmt_num(g.r_inner));
    let mut d = format!(
        "M {} A {r} {r} 0 0 1 {} A {r} {r} 0 0 1 {}",
        at(g.r_outer, a0),
        at(g.r_outer, midpoint),
        at(g.r_outer, a0)
    );
    if g.r_inner > 0.0 {
        write!(
            d,
            " L {} A {ri} {ri} 0 0 0 {} A {ri} {ri} 0 0 0 {} Z",
            at(g.r_inner, a0),
            at(g.r_inner, midpoint),
            at(g.r_inner, a0)
        )
        .unwrap();
    } else {
        write!(d, " L {} {} Z", fmt_num(g.cx), fmt_num(g.cy)).unwrap();
    }
    items.push(Prim::Path {
        d,
        fill: None,
        stroke: Some(color),
        stroke_width: width,
    });
}

fn slice_prim(d: String, fill: Color, (color, width): (Color, f64)) -> Prim {
    let stroked = width.is_finite() && width > 0.0;
    Prim::Path {
        d,
        fill: Some(fill),
        stroke: stroked.then_some(color),
        stroke_width: if stroked { width } else { 0.0 },
    }
}

/// Wraps the slices pushed since `start` in Chart.js's arc line join: `borderJoinStyle`
/// is unset, so `drawBorder` bevels the corners of a center-aligned border.
pub(crate) fn bevel_arc_borders(items: &mut Vec<Prim>, start: usize) {
    if items.len() <= start {
        return;
    }
    let children = items.drain(start..).collect();
    items.push(Prim::StrokeStyle {
        cap: crate::scene::LineCap::Butt,
        join: crate::scene::LineJoin::Bevel,
        children,
    });
}

fn make_configured_slice(
    g: &Geom,
    a0: f64,
    a1: f64,
    fill: Color,
    border: (Color, f64),
    spacing: f64,
    border_radius: ArcBorderRadius,
) -> Option<Prim> {
    let sweep = a1 - a0;
    if !(sweep.is_finite() && sweep > 0.0) {
        return None;
    }
    if spacing == 0.0 && border_radius_is_zero(border_radius) {
        return Some(make_slice(g, a0, a1, fill, border));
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

    Some(slice_prim(
        rounded_sector_path(g, start, end, border_radius),
        fill,
        border,
    ))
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

/// One dataset's ring in Chart.js `DoughnutController.update`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ChartJsRing {
    outer: f64,
    inner: f64,
    offset_x: f64,
    offset_y: f64,
}

/// Chart.js `_normalizeAngle`.
fn chartjs_normalize_angle(angle: f64) -> f64 {
    (angle % TAU + TAU) % TAU
}

/// Chart.js `_angleBetween(angle, start, end, true)`.
fn chartjs_angle_between(angle: f64, start: f64, end: f64) -> bool {
    let a = chartjs_normalize_angle(angle);
    let s = chartjs_normalize_angle(start);
    let e = chartjs_normalize_angle(end);
    let angle_to_start = chartjs_normalize_angle(s - a);
    let angle_to_end = chartjs_normalize_angle(e - a);
    let start_to_angle = chartjs_normalize_angle(a - s);
    let end_to_angle = chartjs_normalize_angle(a - e);
    a == s || a == e || s == e || (angle_to_start > angle_to_end && start_to_angle < end_to_angle)
}

/// Chart.js `getRatioAndOffset`: how much of a unit circle's box a partial circle (from
/// `rotation`, over `circumference`, with the cutout ratio) fills, and the center shift
/// that centers it, both in radii.
fn chartjs_ratio_and_offset(
    rotation: f64,
    circumference: f64,
    cutout: f64,
) -> (f64, f64, f64, f64) {
    if circumference >= TAU {
        return (1.0, 1.0, 0.0, 0.0);
    }
    let start = rotation;
    let end = start + circumference;
    let (start_x, start_y) = (start.cos(), start.sin());
    let (end_x, end_y) = (end.cos(), end.sin());
    let calc_max = |angle: f64, a: f64, b: f64| {
        if chartjs_angle_between(angle, start, end) {
            1.0
        } else {
            a.max(a * cutout).max(b).max(b * cutout)
        }
    };
    let calc_min = |angle: f64, a: f64, b: f64| {
        if chartjs_angle_between(angle, start, end) {
            -1.0
        } else {
            a.min(a * cutout).min(b).min(b * cutout)
        }
    };
    let max_x = calc_max(0.0, start_x, end_x);
    let max_y = calc_max(PI / 2.0, start_y, end_y);
    let min_x = calc_min(PI, start_x, end_x);
    let min_y = calc_min(PI + PI / 2.0, start_y, end_y);
    (
        (max_x - min_x) / 2.0,
        (max_y - min_y) / 2.0,
        -(max_x + min_x) / 2.0,
        -(max_y + min_y) / 2.0,
    )
}

fn finite_non_negative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Chart.js `DoughnutController.update` for every dataset in an area of `width` ×
/// `height`: each keeps room for the widest border of the first dataset, its own largest
/// offset and its spacing, then takes its equal-weight share of the ring between the
/// outer radius and the cutout.
fn chartjs_rings(
    spec: &ChartSpec,
    dataset_options: &[crate::ir::PieGeometryOptions],
    cutout: PieCutout,
    rotation_rad: f64,
    circumference_rad: f64,
    width: f64,
    height: f64,
) -> Vec<ChartJsRing> {
    // `getMaxBorderWidth()` reads every arc of the first visible dataset.
    let border_width = spec.series.first().map_or(0.0, |dataset| {
        (0..dataset.values.len())
            .map(|i| dataset.arc_border_width_at(i))
            .fold(0.0, f64::max)
    });
    let count = spec.series.len().max(1) as f64;
    // `_getRotation()` is `rotation - 90°`; `_getRotationExtents()` starts its min at TAU
    // and its max at -TAU, so a start past one turn or an end before minus one turn is cut
    // to that bound.
    let rotation = rotation_rad - PI / 2.0;
    let extent_start = rotation.min(TAU);
    let extent_end = (rotation + circumference_rad).max(-TAU);
    spec.series
        .iter()
        .enumerate()
        .map(|(index, dataset)| {
            let options = dataset_options.get(index);
            let max_offset = options.map_or(0.0, |options| {
                (0..dataset.values.len())
                    .map(|i| finite_non_negative(options.offset_at(i)))
                    .fold(0.0, f64::max)
            });
            let spacing_option =
                options.map_or(0.0, |options| finite_non_negative(options.spacing));
            let spacing = border_width + max_offset + spacing_option;
            let max_size = ((width.min(height) - spacing) / 2.0).max(0.0);
            let cutout_ratio = match cutout {
                PieCutout::Percent(percent) => percent / 100.0,
                PieCutout::Pixels(pixels) => pixels / max_size,
            };
            let cutout_ratio = if cutout_ratio.is_finite() {
                cutout_ratio.min(1.0)
            } else if cutout_ratio > 0.0 {
                1.0
            } else {
                0.0
            };
            let (ratio_x, ratio_y, offset_x, offset_y) =
                chartjs_ratio_and_offset(extent_start, extent_end - extent_start, cutout_ratio);
            let max_width = (width - spacing) / ratio_x;
            let max_height = (height - spacing) / ratio_y;
            let outer_radius = finite_non_negative(max_width.min(max_height) / 2.0);
            let inner_radius = (outer_radius * cutout_ratio).max(0.0);
            let radius_length = (outer_radius - inner_radius) / count;
            let outer = outer_radius - radius_length * index as f64;
            ChartJsRing {
                outer,
                inner: (outer - radius_length).max(0.0),
                offset_x: finite_or_zero(offset_x * outer_radius),
                offset_y: finite_or_zero(offset_y * outer_radius),
            }
        })
        .collect()
}

fn finite_or_zero(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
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
        common::outer_pad(spec) + bands.legend_left,
        common::outer_pad(spec) + bands.title_band + bands.legend_top,
        spec.width - common::outer_pad(spec) - bands.legend_right,
        spec.height - common::outer_pad(spec) - bands.legend_bottom,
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

    /// The scene's primitives, with the arcs' line-join wrapper opened.
    fn flat_items(items: &[Prim]) -> Vec<&Prim> {
        items
            .iter()
            .flat_map(|item| match item {
                Prim::StrokeStyle { children, .. } => children.iter().collect(),
                other => vec![other],
            })
            .collect()
    }
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;

    fn rings_of(json: &str, width: f64, height: f64) -> Vec<ChartJsRing> {
        let spec = chartjs::parse(json, false).unwrap();
        let ChartKind::Pie {
            cutout,
            dataset_options,
            rotation_rad,
            circumference_rad,
            ..
        } = &spec.kind
        else {
            panic!("pie expected");
        };
        chartjs_rings(
            &spec,
            dataset_options,
            *cutout,
            *rotation_rad,
            *circumference_rad,
            width,
            height,
        )
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn chartjs_rings_fill_the_chart_area_like_doughnut_controller() {
        // Chart.js 4.6.2, 450 × 383.6 area: (383.6 - borderWidth 2) / 2 = 190.8.
        let pie = rings_of(
            r#"{"type":"pie","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]}}"#,
            450.0,
            383.6,
        );
        assert!(close(pie[0].outer, 190.8) && pie[0].inner == 0.0, "{pie:?}");
        assert_eq!((pie[0].offset_x, pie[0].offset_y), (0.0, 0.0));
        // Half doughnut over 450 × 418: dataset 0 keeps room for borderWidth 6 + spacing 4
        // (outer 220, center 110 px below the area's middle); dataset 1 for borderWidth 6 +
        // offset 10, so its own outer radius is 217 and its ring the inner half of that.
        let half = rings_of(
            r#"{"type":"doughnut","data":{"labels":["a","b","c"],"datasets":[
              {"data":[1,2,3],"borderWidth":6,"spacing":4},{"data":[2,2,2],"offset":10}]},
              "options":{"rotation":-90,"circumference":180}}"#,
            450.0,
            418.0,
        );
        assert!(
            close(half[0].outer, 220.0) && close(half[0].inner, 165.0),
            "{half:?}"
        );
        assert!(
            close(half[0].offset_y, 110.0) && close(half[0].offset_x, 0.0),
            "{half:?}"
        );
        assert!(
            close(half[1].outer, 162.75) && close(half[1].inner, 108.5),
            "{half:?}"
        );
        // A pixel cutout is a share of maxSize; a 270° doughnut from 45° grows to 224 px.
        let partial = rings_of(
            r#"{"type":"doughnut","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
              "options":{"cutout":60,"circumference":270,"rotation":45}}"#,
            450.0,
            450.0,
        );
        assert!(
            close(partial[0].outer, 224.0) && close(partial[0].inner, 60.0),
            "{partial:?}"
        );
        assert!(close(partial[0].offset_y, -32.8), "{partial:?}");
        // Rotation extents are cut at one turn: rotation 1000° makes Chart.js lay a half
        // circle out as a full one (208 px in 450 × 418 with borderWidth 2).
        let turned = rings_of(
            r#"{"type":"doughnut","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},
              "options":{"rotation":1000,"circumference":180}}"#,
            450.0,
            418.0,
        );
        assert!(close(turned[0].outer, 208.0), "{turned:?}");
        assert_eq!((turned[0].offset_x, turned[0].offset_y), (0.0, 0.0));
    }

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
        let paths: Vec<_> = flat_items(&scene.items)
            .into_iter()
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
        let paths: Vec<_> = flat_items(&scene.items)
            .into_iter()
            .filter_map(|item| match item {
                Prim::Path { d, fill, .. } if fill.is_some() => Some(d.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);
        // One border goes round the whole turn and in to the center, like Chart.js.
        let borders: Vec<_> = flat_items(&scene.items)
            .into_iter()
            .filter_map(|item| match item {
                Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(_),
                    stroke_width,
                } => Some((d.as_str(), *stroke_width)),
                _ => None,
            })
            .filter(|(d, _)| d.contains(" A "))
            .collect();
        assert_eq!(borders.len(), 1);
        assert_eq!(borders[0].1, 2.0);
        assert_eq!(borders[0].0.matches(" A ").count(), 2);
        assert!(borders[0].0.ends_with(" Z"));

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
        let paths: Vec<_> = flat_items(&scene.items)
            .into_iter()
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
            flat_items(&scene.items)
                .into_iter()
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
                PLAIN_SLICE_BORDER,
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
            make_configured_slice(
                &geom,
                0.0,
                4.0,
                fill,
                PLAIN_SLICE_BORDER,
                100.0,
                ArcBorderRadius::Uniform(0.0),
            )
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
                PLAIN_SLICE_BORDER,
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
