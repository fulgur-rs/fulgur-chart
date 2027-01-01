//! radar(レーダー)チャート。極座標でカテゴリをスポークに割り当て、系列ごとに
//! 多角形を重ねる。軸・グリッドは多角形状(chart.js 既定)。`common::compute` は
//! 直交カテゴリ x を前提とするため使わず、pie.rs と同様に自前でタイトル・凡例・
//! 極座標ジオメトリを構築する。

use super::chartjs_radial::{self, RadialScale};
use super::common;
use super::datalabels;
use crate::ir::{ChartSpec, Color, LegendPos};
use crate::num::fmt_num;
use crate::scene::{Anchor, Prim, Scene};
use crate::text::TextMeasurer;
use std::fmt::Write;

/// 頂点マーカー(点)の半径。
const MARKER_R: f64 = 3.0;

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let mut items: Vec<Prim> = Vec::new();

    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    let legend_title = common::legend_title(spec);
    // 凡例の有無(系列ベース: Top/Bottom/Left/Right かつ名前付き系列またはタイトルあり)。
    let has_legend = matches!(
        spec.legend,
        LegendPos::Top | LegendPos::Bottom | LegendPos::Left | LegendPos::Right
    ) && (spec.series.iter().any(|s| !s.name.is_empty())
        || legend_title.is_some());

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

    // 2. 凡例の帯を確保(系列ベース)。
    let legend_font = common::legend_label_font_size(&spec.legend_options, label_font);
    let chartjs_legend = common::chartjs_series_legend(spec, m, label_font);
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
    let mut series_names: Vec<String> = spec.series.iter().map(|s| s.name.clone()).collect();
    series_names.extend(legend_title.map(str::to_owned));
    let vertical_band = || {
        chartjs_legend.as_ref().map_or_else(
            || {
                common::legend_band_width_vertical_styled(
                    m,
                    &series_names,
                    legend_font,
                    &spec.legend_options,
                )
            },
            |placed| placed.thickness(),
        )
    };
    let legend_left = if has_legend && spec.legend == LegendPos::Left {
        vertical_band()
    } else {
        0.0
    };
    let legend_right = if has_legend && spec.legend == LegendPos::Right {
        vertical_band()
    } else {
        0.0
    };

    // 2. Chart.js 凡例。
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

    // 2a. 凡例(Top/Bottom: 横並び、系列別)。draw_frame の横並び実装に倣う。
    if has_legend
        && chartjs_legend.is_none()
        && matches!(spec.legend, LegendPos::Top | LegendPos::Bottom)
    {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|series| (series.name.clone(), series.fill_at(0)))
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

    // 2b. 凡例(Left/Right: 縦並び、系列別)。
    if has_legend
        && chartjs_legend.is_none()
        && matches!(spec.legend, LegendPos::Left | LegendPos::Right)
    {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|s| (s.name.clone(), s.fill_at(0)))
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

    // 3. プロット(円)領域。タイトル・凡例を除いた残り。
    let area_top = common::outer_pad(spec) + title_band + legend_top;
    let area_bottom = spec.height - common::outer_pad(spec) - legend_bottom;
    let area_left = common::outer_pad(spec) + legend_left;
    let area_right = spec.width - common::outer_pad(spec) - legend_right;
    let n = spec.categories.len();
    if n == 0 || area_right <= area_left || area_bottom <= area_top {
        // スポークが無い/領域が無い → タイトル・凡例のみの有効 SVG を返す。
        return Scene {
            width: spec.width,
            height: spec.height,
            items,
        };
    }

    // 4. 値スケール (Chart.js radialLinear)。データ範囲は全系列の有限値。
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    for ser in &spec.series {
        for &v in &ser.values {
            if v.is_finite() {
                data_min = data_min.min(v);
                data_max = data_max.max(v);
            }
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

    // 5. 軸 (ポイントラベル・グリッド・角度線・目盛ラベル) はデータセットより先に描く。
    scale.draw(&mut items);

    // 6. 系列(重ねる多角形)。Chart.js は最後のデータセットから描くので、先頭が最前面になる。
    for ser in spec.series.iter().rev() {
        let verts: Vec<(f64, f64)> = (0..n)
            .map(
                |i| match ser.values.get(i).copied().filter(|v| v.is_finite()) {
                    Some(v) => scale.value_position(i, v),
                    None => (scale.x_center, scale.y_center),
                },
            )
            .collect();

        // 多角形(閉path)。半透明塗り + 系列ストローク。
        let mut d = String::new();
        for (i, (x, y)) in verts.iter().enumerate() {
            let cmd = if i == 0 { 'M' } else { 'L' };
            write!(d, "{} {} {} ", cmd, fmt_num(*x), fmt_num(*y)).unwrap();
        }
        d.push('Z');
        // Chart.js radar lines with `tension` curve all the way round (`_fullLoop`), when
        // every label has a value.
        if let crate::ir::LineInterpolation::CatmullRom { tension } = ser.interpolation
            && ser.line_style.as_deref().is_some_and(|style| style.chartjs)
            && n >= 2
            && (0..n).all(|i| ser.values.get(i).is_some_and(|v| v.is_finite()))
        {
            d = super::chartjs_spline::spline_loop_path(
                &verts,
                tension,
                super::chartjs_spline::CapArea::new(area_left, area_right, area_top, area_bottom),
            );
        }
        let Some(style) = ser.line_style.as_deref().filter(|style| style.chartjs) else {
            items.push(Prim::Path {
                d,
                fill: Some(ser.fill_at(0)),
                stroke: Some(ser.stroke_at(0)),
                stroke_width: ser.stroke_width,
            });
            // 頂点マーカー。
            for (x, y) in &verts {
                items.push(Prim::Circle {
                    cx: *x,
                    cy: *y,
                    r: MARKER_R,
                    fill: ser.stroke_at(0),
                    stroke: ser.stroke_at(0),
                    stroke_width: 0.0,
                });
            }
            continue;
        };

        // Chart.js radar datasets: the fill, then the closed line with the dataset's line
        // options, then the points with their own options (like a line dataset).
        let line_width = style.line_width.unwrap_or(ser.stroke_width);
        items.push(Prim::Path {
            d: d.clone(),
            fill: Some(ser.fill_at(0)),
            stroke: None,
            stroke_width: 0.0,
        });
        let line_start = items.len();
        if style.show_line && line_width > 0.0 {
            if style.border_dash.is_empty() {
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
                    dash: style.border_dash.clone(),
                    dash_offset: style.border_dash_offset,
                });
            }
        }
        common::wrap_line_cap_join(&mut items, line_start, Some(style));
        for (index, &(x, y)) in verts.iter().enumerate() {
            // Chart.js skips the point of a missing or non-numeric value.
            if !ser.values.get(index).is_some_and(|value| value.is_finite()) {
                continue;
            }
            let radius = ser.marker_radius_at(index).unwrap_or(MARKER_R);
            if radius.is_nan() || radius <= 0.0 {
                continue;
            }
            common::chartjs_point_marker(
                &mut items,
                x,
                y,
                radius,
                ser.marker_fill_at(index),
                ser.marker_stroke_at(index),
                ser.marker_border_width_at(index),
                ser.marker_style_at(index),
                ser.marker_rotation_at(index),
            );
        }
    }

    // chartjs-plugin-datalabels, after the datasets: the `point` positioner, pointing away
    // from the radial scale's centre. Labels follow the dataset input order whatever the
    // drawing order above.
    let mut targets = Vec::new();
    for (series_index, ser) in spec.series.iter().enumerate() {
        if ser.data_label.is_none() {
            continue;
        }
        for index in 0..n {
            let Some(value) = ser.values.get(index).copied().filter(|v| v.is_finite()) else {
                continue;
            };
            let (x, y) = scale.value_position(index, value);
            // Chart.js keeps the point element of a hidden (radius 0) point; `max` also turns
            // a NaN radius into 0.
            let radius = ser.marker_radius_at(index).unwrap_or(MARKER_R).max(0.0);
            targets.push(datalabels::LabelTarget {
                series: series_index,
                index,
                geometry: datalabels::LabelGeometry::RadialPoint {
                    x,
                    y,
                    radius,
                    center_x: scale.x_center,
                    center_y: scale.y_center,
                },
            });
        }
    }
    if !targets.is_empty() {
        items.extend(datalabels::draw(
            spec,
            &targets,
            datalabels::Area {
                left: area_left,
                top: area_top,
                right: area_right,
                bottom: area_bottom,
            },
            m,
        ));
    }

    Scene {
        width: spec.width,
        height: spec.height,
        items,
    }
}
