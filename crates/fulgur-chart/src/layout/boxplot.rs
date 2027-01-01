//! BoxPlot チャートのレイアウト。

use crate::ir::{ChartSpec, Color};
use crate::num::fmt_num;
use crate::scene::{Prim, Scene};
use crate::text::TextMeasurer;

/// chartjs-chart-boxplot routes the mean and outlier colors to Chart.js's global
/// `backgroundColor` / `borderColor` (`rgba(0,0,0,0.1)`), not to the dataset's colors.
const STATS_DOT_COLOR: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0.1,
};
/// `meanRadius` / `meanBorderWidth` defaults.
const MEAN_RADIUS: f64 = 3.0;
const MEAN_BORDER_WIDTH: f64 = 1.0;
/// `outlierRadius` / `outlierBorderWidth` defaults.
const OUTLIER_RADIUS: f64 = 2.0;
const OUTLIER_BORDER_WIDTH: f64 = 1.0;

/// The value range of the boxes: the plugin's `getMinMax` reads each box's `min` and `max`
/// (outliers included). User suggested bounds are kept and widened by the data.
fn aux_spec(spec: &ChartSpec) -> ChartSpec {
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    for ser in &spec.series {
        for bp in ser.box_points.iter().filter(|bp| bp.is_drawable()) {
            data_min = data_min.min(bp.min);
            data_max = data_max.max(bp.max);
        }
    }
    let mut aux = spec.clone();
    if spec.y_axis.scale_kind == crate::ir::ScaleKind::Logarithmic {
        if data_min.is_finite() && data_max.is_finite() {
            let (min, max) = chartjs_log_range(&spec.y_axis, data_min, data_max);
            aux.y_axis.suggested_min = Some(min);
            aux.y_axis.suggested_max = Some(max);
        }
        return aux;
    }
    if data_min.is_finite() {
        let prev = aux
            .y_axis
            .suggested_min
            .filter(|s| s.is_finite())
            .unwrap_or(data_min);
        aux.y_axis.suggested_min = Some(data_min.min(prev));
    }
    if data_max.is_finite() {
        let prev = aux
            .y_axis
            .suggested_max
            .filter(|s| s.is_finite())
            .unwrap_or(data_max);
        aux.y_axis.suggested_max = Some(data_max.max(prev));
    }
    aux
}

/// Chart.js `LogarithmicScale.determineDataLimits` / `handleTickRangeOptions` on the
/// boxes' range, after `Scale.getMinMax` has merged in the user and suggested bounds.
fn chartjs_log_range(axis: &crate::ir::AxisSpec, data_min: f64, data_max: f64) -> (f64, f64) {
    // `LogarithmicScale.parse`: 0 sets `_zero` and reads as unset, other non-positive
    // values read as unset.
    let parse = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0);
    let zero = axis.begin_at_zero
        || [axis.min, axis.max, axis.suggested_min, axis.suggested_max].contains(&Some(0.0));
    let (user_min, user_max) = (parse(axis.min), parse(axis.max));
    let suggested_min = parse(axis.suggested_min);
    // `getUserBounds` / `getMinMax`.
    let mut min = user_min.or(suggested_min).unwrap_or(f64::INFINITY);
    let mut max = user_max
        .or(parse(axis.suggested_max))
        .unwrap_or(f64::NEG_INFINITY);
    if user_min.is_none() {
        min = min.min(data_min);
    }
    if user_max.is_none() {
        max = max.max(data_max);
    }
    if user_max.is_some() && min > max {
        min = max;
    }
    if user_min.is_some() && min > max {
        max = min;
    }
    // `determineDataLimits`.
    let (mut min, mut max) = (min.max(0.0), max.max(0.0));
    if zero && Some(min) != suggested_min && user_min.is_none() {
        let floor = crate::scale::chartjs_change_exponent(min, 0.0);
        min = if min == floor {
            crate::scale::chartjs_change_exponent(min, -1.0)
        } else {
            floor
        };
    }
    // `handleTickRangeOptions`: a user bound is never moved.
    let (min_defined, max_defined) = (user_min.is_some(), user_max.is_some());
    let change_exponent = crate::scale::chartjs_change_exponent;
    if min == max {
        if min <= 0.0 {
            if !min_defined {
                min = 1.0;
            }
            if !max_defined {
                max = 10.0;
            }
        } else {
            let (lo, hi) = (change_exponent(min, -1.0), change_exponent(max, 1.0));
            if !min_defined {
                min = lo;
            }
            if !max_defined {
                max = hi;
            }
        }
    }
    if min <= 0.0 && !min_defined {
        min = change_exponent(max, -1.0);
    }
    if max <= 0.0 && !max_defined {
        max = change_exponent(min, 1.0);
    }
    (min, max)
}

/// model.rs の compute_axes から再利用できるよう Frame を公開する。
pub fn compute_frame(spec: &ChartSpec, m: &TextMeasurer) -> super::common::Frame {
    super::common::compute(&aux_spec(spec), m)
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64, stroke: Color, stroke_width: f64) -> Prim {
    Prim::Line {
        x1,
        y1,
        x2,
        y2,
        stroke,
        stroke_width,
        dash: Vec::new(),
    }
}

fn stats_dot(cx: f64, cy: f64, r: f64, stroke_width: f64) -> Prim {
    Prim::Circle {
        cx,
        cy,
        r,
        fill: STATS_DOT_COLOR,
        stroke: STATS_DOT_COLOR,
        stroke_width,
    }
}

/// Draws the boxes like chartjs-chart-boxplot's `BoxAndWiskers.draw`: box fill, median line,
/// box outline, whiskers as wide as the box with a stem to the box, outliers, mean dot.
/// Boxes sit in the bar ruler's slots (`categoryPercentage` 0.8, `barPercentage` 0.9) and
/// Chart.js paints datasets last to first.
pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let frame = compute_frame(spec, m);

    let mut items: Vec<Prim> = Vec::new();
    super::common::draw_frame(&mut items, spec, &frame, m);

    let n = spec.categories.len().max(1);
    let series_count = spec.series.len();
    let band_w = super::common::band_width(&frame, n);
    let clamped = |value: f64| {
        frame
            .ys
            .map(super::common::clip_axis_value(value, &frame.ticks))
    };
    let in_range = |value: f64| {
        let (lo, hi) = (
            frame.ticks.min.min(frame.ticks.max),
            frame.ticks.min.max(frame.ticks.max),
        );
        (lo..=hi).contains(&value)
    };

    for (sidx, ser) in spec.series.iter().enumerate().rev() {
        for i in 0..spec.categories.len() {
            let Some(bp) = ser.box_points.get(i) else {
                continue;
            };
            if !bp.is_drawable() {
                continue;
            }
            let center = super::common::category_center(&frame, i, n);
            let (left, width) =
                super::bar::category_bar_bounds(center, band_w, sidx, series_count, None);
            let x = left + width / 2.0;
            let right = left + width;
            let stroke_w = ser.stroke_width;
            let stroke = ser.point_stroke_at(i);

            let y_q1 = clamped(bp.q1);
            let y_q3 = clamped(bp.q3);
            let box_top = y_q1.min(y_q3);
            let box_bottom = y_q1.max(y_q3);
            if box_bottom > box_top {
                items.push(Prim::Rect {
                    x: left,
                    y: box_top,
                    w: width,
                    h: box_bottom - box_top,
                    fill: ser.point_fill_at(i),
                });
            }
            let y_median = clamped(bp.median);
            items.push(line(left, y_median, right, y_median, stroke, stroke_w));
            items.push(Prim::Path {
                d: format!(
                    "M{} {}H{}V{}H{}Z",
                    fmt_num(left),
                    fmt_num(box_top),
                    fmt_num(right),
                    fmt_num(box_bottom),
                    fmt_num(left)
                ),
                fill: None,
                stroke: Some(stroke),
                stroke_width: stroke_w,
            });
            let y_whisker_min = clamped(bp.whisker_min);
            let y_whisker_max = clamped(bp.whisker_max);
            items.push(line(
                left,
                y_whisker_min,
                right,
                y_whisker_min,
                stroke,
                stroke_w,
            ));
            items.push(line(x, y_whisker_min, x, y_q1, stroke, stroke_w));
            items.push(line(
                left,
                y_whisker_max,
                right,
                y_whisker_max,
                stroke,
                stroke_w,
            ));
            items.push(line(x, y_whisker_max, x, y_q3, stroke, stroke_w));

            for &outlier in bp.outliers.iter().filter(|&&value| in_range(value)) {
                items.push(stats_dot(
                    x,
                    frame.ys.map(outlier),
                    OUTLIER_RADIUS,
                    OUTLIER_BORDER_WIDTH,
                ));
            }
            if bp.mean.is_finite() && in_range(bp.mean) {
                items.push(stats_dot(
                    x,
                    frame.ys.map(bp.mean),
                    MEAN_RADIUS,
                    MEAN_BORDER_WIDTH,
                ));
            }
        }
    }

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

    fn boxplot_spec() -> ChartSpec {
        let json = r#"{
            "type": "boxplot",
            "data": {
                "labels": ["A", "B"],
                "datasets": [{
                    "label": "S1",
                    "data": [
                        [10, 25, 50, 75, 90],
                        [5, 20, 45, 70, 95]
                    ]
                }]
            }
        }"#;
        chartjs::parse(json, false).expect("parse error")
    }

    #[test]
    fn boxplot_scene_has_rect_and_lines() {
        let spec = boxplot_spec();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rects: Vec<_> = scene
            .items
            .iter()
            .filter(|p| matches!(p, Prim::Rect { .. }))
            .collect();
        assert!(!rects.is_empty(), "should have at least one Rect (box)");
        let lines: Vec<_> = scene
            .items
            .iter()
            .filter(|p| matches!(p, Prim::Line { .. }))
            .collect();
        assert!(
            !lines.is_empty(),
            "should have at least one Line (whisker/median)"
        );
    }

    #[test]
    fn boxplot_scene_width_height_match_spec() {
        let spec = boxplot_spec();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        assert_eq!(scene.width, spec.width);
        assert_eq!(scene.height, spec.height);
    }

    #[test]
    fn boxplot_box_top_is_above_box_bottom() {
        // Q3 > Q1 (値空間) → スクリーン座標ではQ3のy座標 < Q1のy座標 (上が小さい)
        // box_top = min(y_q3, y_q1) なのでbox_topはbox_bottom(max)より小さいはず
        let spec = boxplot_spec();
        let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build(&spec, &m);
        let rect = scene
            .items
            .iter()
            .find_map(|p| {
                if let Prim::Rect { y, h, .. } = p {
                    Some((*y, *h))
                } else {
                    None
                }
            })
            .expect("should have at least one Rect");
        let (box_top, h) = rect;
        assert!(h > 0.0, "box height must be positive (Q1 != Q3)");
        assert!(box_top > 0.0, "box_top should be within the plot area");
    }

    #[test]
    fn boxplot_geometry_stays_inside_hard_y_bounds() {
        let spec = chartjs::parse(
            r#"{"type":"boxplot","data":{"labels":["A"],"datasets":[{"data":[[1,20,50,90,100]]}]},
               "options":{"scales":{"y":{"min":13,"max":87}}}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute_frame(&spec, &measurer);

        let scene = build(&spec, &measurer);

        for item in &scene.items {
            match item {
                Prim::Rect { y, h, .. } => {
                    assert!(*y >= frame.plot_top - 1e-9, "box top escaped plot: y={y}");
                    assert!(
                        *y + *h <= frame.plot_bottom + 1e-9,
                        "box bottom escaped plot: y={y}, h={h}"
                    );
                }
                // Tick marks below the x axis sit outside the plot by design.
                Prim::Line { y1, y2, .. }
                    if (*y1 - frame.plot_bottom).abs() < 1e-9 && *y2 > frame.plot_bottom => {}
                Prim::Line { y1, y2, .. } => {
                    assert!(*y1 >= frame.plot_top - 1e-9 && *y1 <= frame.plot_bottom + 1e-9);
                    assert!(*y2 >= frame.plot_top - 1e-9 && *y2 <= frame.plot_bottom + 1e-9);
                }
                _ => {}
            }
        }
    }

    /// Geometry read from chartjs-chart-boxplot 4.4.5: the box spans the bar ruler's slot,
    /// the whiskers are as wide as the box with a stem to it, the median line uses the
    /// border width, and the mean and outliers are rgba(0,0,0,0.1) dots.
    #[test]
    fn box_whiskers_mean_and_outliers_follow_the_plugin() {
        let spec = chartjs::parse(
            r#"{"type":"boxplot","data":{"labels":["A","B"],"datasets":[
                {"label":"S","borderWidth":3,"borderColor":"green","data":[[1,2,3,4,5,30],[2,4,6,8,10]]},
                {"label":"T","data":[[1,2,3],null]}]}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute_frame(&spec, &measurer);
        let scene = build(&spec, &measurer);
        let band = super::super::common::band_width(&frame, 2);
        let slot = band * 0.8 / 2.0;
        let width = slot * 0.9;
        let center = super::super::common::category_center(&frame, 0, 2);
        let left = center - slot + (slot - width) / 2.0;
        let x = left + width / 2.0;
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;

        let green = Color {
            r: 0,
            g: 128,
            b: 0,
            a: 1.0,
        };
        let lines: Vec<_> = scene
            .items
            .iter()
            .filter_map(|p| match p {
                Prim::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    stroke,
                    stroke_width,
                    ..
                } if *stroke == green => Some((*x1, *y1, *x2, *y2, *stroke_width)),
                _ => None,
            })
            .collect();
        // First box: median, two whiskers and two stems; second box the same.
        assert_eq!(lines.len(), 10);
        assert!(lines.iter().all(|line| line.4 == 3.0));
        let y = |v: f64| frame.ys.map(v);
        let (median, low, low_stem, high, high_stem) =
            (lines[0], lines[1], lines[2], lines[3], lines[4]);
        assert!(close(median.0, left) && close(median.2, left + width));
        assert!(close(median.1, y(3.5)));
        assert!(close(low.0, left) && close(low.2, left + width) && close(low.1, y(1.0)));
        assert!(close(low_stem.0, x) && close(low_stem.1, y(1.0)) && close(low_stem.3, y(2.25)));
        assert!(close(high.1, y(5.0)) && close(high_stem.3, y(4.75)));

        let dots: Vec<_> = scene
            .items
            .iter()
            .filter_map(|p| match p {
                Prim::Circle {
                    cx, cy, r, fill, ..
                } => Some((*cx, *cy, *r, *fill)),
                _ => None,
            })
            .collect();
        // Dataset T paints first (last to first): its mean; then S: outlier 30, mean, mean.
        assert_eq!(dots.len(), 4);
        assert!(dots.iter().all(|dot| dot.3 == STATS_DOT_COLOR));
        let outlier = dots[1];
        assert!(close(outlier.0, x) && close(outlier.1, y(30.0)) && outlier.2 == 2.0);
        let mean = dots[2];
        assert!(close(mean.1, y(7.5)) && mean.2 == 3.0);
    }

    #[test]
    fn identical_quartiles_draw_no_box_fill() {
        let spec = chartjs::parse(
            r#"{"type":"boxplot","data":{"labels":["A"],"datasets":[{"data":[[5,5,5]]}]}}"#,
            false,
        )
        .unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let frame = compute_frame(&spec, &measurer);
        let scene = build(&spec, &measurer);
        assert!(!scene.items.iter().any(|p| matches!(
            p,
            Prim::Rect { y, h, .. } if *y >= frame.plot_top && *y + *h <= frame.plot_bottom && *h < 1.0
        )));
    }
}
