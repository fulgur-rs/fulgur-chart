//! polarArea チャート。角度等分・半径が値に比例する極座標チャート。

use super::chartjs_radial::{self, RadialScale};
use super::common;
use super::datalabels;
use super::pie::{Geom, PLAIN_SLICE_BORDER, bevel_arc_borders, make_slice, push_full_circle};
use crate::ir::{ChartSpec, LegendPos};
use crate::scene::{Anchor, Prim, Scene};
use crate::text::TextMeasurer;
use std::f64::consts::PI;

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let mut items: Vec<Prim> = Vec::new();

    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    let series = spec.series.first();
    let empty: Vec<f64> = Vec::new();
    let values = series.map(|s| &s.values).unwrap_or(&empty);

    // 1. タイトル。
    let title_band = if spec.title.is_some() {
        common::TITLE_BAND
    } else {
        0.0
    };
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

    // 2. 凡例(カテゴリ別、pie.rs と同構造)。
    let legend_title = common::legend_title(spec);
    let has_legend = matches!(
        spec.legend,
        LegendPos::Top | LegendPos::Bottom | LegendPos::Left | LegendPos::Right
    ) && (spec.categories.iter().any(|c| !c.is_empty()) || legend_title.is_some());
    let legend_font = common::legend_label_font_size(&spec.legend_options, label_font);
    let chartjs_legend = spec.legend_options.chartjs.as_ref().map(|_| {
        super::chartjs_legend::Placed::new(
            spec,
            super::chartjs_legend::category_entries(spec, |index| {
                series.map(|series| series.fill_at(index)).unwrap_or(ink)
            }),
            m,
            label_font,
        )
    });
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
    if has_legend && let Some(placed) = &chartjs_legend {
        common::draw_chartjs_legend(
            &mut items,
            spec,
            placed,
            title_band,
            (
                common::outer_pad(spec) + legend_left,
                common::outer_pad(spec) + title_band + legend_top,
                spec.width - common::outer_pad(spec) - legend_right,
                spec.height - common::outer_pad(spec) - legend_bottom,
            ),
            ink,
            m,
        );
    }
    if has_legend
        && chartjs_legend.is_none()
        && matches!(spec.legend, LegendPos::Top | LegendPos::Bottom)
    {
        let entries: Vec<(String, crate::ir::Color)> = spec
            .categories
            .iter()
            .enumerate()
            .map(|(index, category)| {
                let color = series.map(|series| series.fill_at(index)).unwrap_or(ink);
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
    if has_legend
        && chartjs_legend.is_none()
        && matches!(spec.legend, LegendPos::Left | LegendPos::Right)
    {
        let entries: Vec<(String, crate::ir::Color)> = spec
            .categories
            .iter()
            .enumerate()
            .map(|(i, cat)| {
                let swatch = series.map(|s| s.fill_at(i)).unwrap_or(ink);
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
    let area_top = common::outer_pad(spec) + title_band + legend_top;
    let area_bottom = spec.height - common::outer_pad(spec) - legend_bottom;
    let area_left = common::outer_pad(spec) + legend_left;
    let area_right = spec.width - common::outer_pad(spec) - legend_right;

    // 4. 値スケール (Chart.js radialLinear、polarArea の既定: 0 起点・円グリッド・
    //    角度線とポイントラベル無し)。
    let n = values.len();
    if area_right <= area_left || area_bottom <= area_top {
        return Scene {
            width: spec.width,
            height: spec.height,
            items,
        };
    }
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    for &v in values.iter() {
        if v.is_finite() {
            data_min = data_min.min(v);
            data_max = data_max.max(v);
        }
    }
    let axis = spec
        .radial_axis
        .unwrap_or_else(|| chartjs_radial::default_radial_axis(&spec.kind));
    let scale = RadialScale::new(
        spec,
        chartjs_radial::style_of(spec),
        &axis,
        (area_left, area_top, area_right, area_bottom),
        data_min,
        data_max,
        spec.categories.clone(),
        m,
    );
    scale.draw(&mut items);
    if n == 0 {
        return Scene {
            width: spec.width,
            height: spec.height,
            items,
        };
    }

    // 5. スライス: 角度等分 (先頭は動径軸の startAngle)、半径は値の位置。
    let angle_per = 2.0 * PI / n as f64;
    let (cx, cy) = (scale.x_center, scale.y_center);
    let mut label_targets: Vec<datalabels::LabelTarget> = Vec::new();
    let mut a0 = scale.index_angle(0) - PI / 2.0;
    let first_slice = items.len();
    for (i, &v) in values.iter().enumerate() {
        let a1 = a0 + angle_per;
        let r = if v.is_finite() {
            scale.distance(v)
        } else {
            0.0
        };
        if r > 0.0 {
            let fill = series.map(|s| s.fill_at(i)).unwrap_or(ink);
            let border = series.map_or(PLAIN_SLICE_BORDER, |s| {
                (s.stroke_at(i), s.arc_border_width_at(i))
            });
            let g = Geom {
                cx,
                cy,
                r_outer: r,
                r_inner: 0.0,
            };
            if angle_per >= 2.0 * PI - 1e-9 {
                push_full_circle(&mut items, &g, a0, fill, border);
            } else {
                items.push(make_slice(&g, a0, a1, fill, border));
            }
        }
        // chartjs-plugin-datalabels: the `arc` positioner over the element, which keeps
        // radius 0 for a zero value.
        if v.is_finite() && series.is_some_and(|series| series.data_label.is_some()) {
            label_targets.push(datalabels::LabelTarget {
                series: 0,
                index: i,
                geometry: datalabels::LabelGeometry::Arc {
                    x: cx,
                    y: cy,
                    start: a0,
                    end: a1,
                    inner: 0.0,
                    outer: r,
                },
            });
        }
        a0 = a1;
    }
    bevel_arc_borders(&mut items, first_slice);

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
