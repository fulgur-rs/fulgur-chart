//! chartjs-chart-financial 0.2.1 `candlestick` / `ohlc` charts. Expected values come from
//! Chart.js 4.6.2 with the plugin and chartjs-adapter-date-fns rendering the same specs at
//! 800×400 (TZ=UTC).

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

const DAY: i64 = 86_400_000;
/// 2024-03-01T00:00:00Z.
const MAR_1: i64 = 1_709_251_200_000;
/// (open, high, low, close) per day from Mar 1.
const PRICES: [(f64, f64, f64, f64); 5] = [
    (100.0, 101.6, 96.8, 97.9),
    (97.9, 100.6, 97.7, 98.7),
    (98.7, 101.2, 94.1, 94.8),
    (94.8, 97.8, 91.3, 94.8),
    (94.8, 96.8, 90.8, 95.4),
];

fn measurer() -> TextMeasurer<'static> {
    TextMeasurer::new(DEFAULT_FONT).unwrap()
}

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &measurer())
}

fn data() -> String {
    let points: Vec<String> = PRICES
        .iter()
        .enumerate()
        .map(|(i, (o, h, l, c))| {
            format!(
                r#"{{"x":{},"o":{o},"h":{h},"l":{l},"c":{c}}}"#,
                MAR_1 + i as i64 * DAY
            )
        })
        .collect();
    format!("[{}]", points.join(","))
}

fn financial(kind: &str, dataset_extra: &str, options_extra: &str) -> String {
    format!(
        r#"{{"type":"{kind}","width":800,"height":400,
            "data":{{"datasets":[{{"label":"A","data":{}{dataset_extra}}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}}{options_extra}}}}}"#,
        data()
    )
}

/// Texts on one row, left to right.
fn texts_on_bottom_row(scene: &Scene) -> Vec<String> {
    let mut items: Vec<(f64, f64, String)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { x, y, content, .. } => Some((*x, *y, content.clone())),
            _ => None,
        })
        .collect();
    let bottom = items.iter().map(|item| item.1).fold(f64::MIN, f64::max);
    items.retain(|item| (item.1 - bottom).abs() < 1.0);
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    items.into_iter().map(|item| item.2).collect()
}

/// The y tick labels, top to bottom.
fn y_labels(scene: &Scene) -> Vec<String> {
    let bottom = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { y, .. } => Some(*y),
            _ => None,
        })
        .fold(f64::MIN, f64::max);
    let mut items: Vec<(f64, String)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { y, content, .. } if (y - bottom).abs() >= 1.0 => {
                Some((*y, content.clone()))
            }
            _ => None,
        })
        .collect();
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    items.into_iter().map(|item| item.1).collect()
}

struct PathPrim {
    d: Vec<f64>,
    fill: Option<String>,
    stroke: Option<String>,
    stroke_width: f64,
    clipped: bool,
}

/// The data paths (anything with path data), in paint order.
fn paths(scene: &Scene) -> Vec<PathPrim> {
    let numbers = |d: &str| -> Vec<f64> {
        d.split_whitespace()
            .filter_map(|token| token.parse().ok())
            .collect()
    };
    let hex = |color: &fulgur_chart::ir::Color| {
        format!("#{:02x}{:02x}{:02x}/{}", color.r, color.g, color.b, color.a)
    };
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Path {
                d,
                fill,
                stroke,
                stroke_width,
            } => Some(PathPrim {
                d: numbers(d),
                fill: fill.as_ref().map(hex),
                stroke: stroke.as_ref().map(hex),
                stroke_width: *stroke_width,
                clipped: false,
            }),
            Prim::ClippedPath {
                d,
                fill,
                stroke,
                stroke_width,
                ..
            } => Some(PathPrim {
                d: numbers(d),
                fill: fill.as_ref().map(hex),
                stroke: stroke.as_ref().map(hex),
                stroke_width: *stroke_width,
                clipped: true,
            }),
            _ => None,
        })
        .collect()
}

const UP_FILL: &str = "#4bc0c0/0.5";
const DOWN_FILL: &str = "#ff6384/0.5";
const UNCHANGED_FILL: &str = "#c9cbcf/0.5";
const UP: &str = "#4bc0c0/1";
const DOWN: &str = "#ff6384/1";
const UNCHANGED: &str = "#c9cbcf/1";

#[test]
fn candlestick_axes_follow_the_plugin_overrides() {
    // A timeseries x scale with data ticks and a linear y scale without beginAtZero.
    let scene = scene(&financial("candlestick", "", ""));
    assert_eq!(
        texts_on_bottom_row(&scene),
        ["Mar 1", "Mar 2", "Mar 3", "Mar 4", "Mar 5"]
    );
    assert_eq!(
        y_labels(&scene),
        ["102", "100", "98", "96", "94", "92", "90"]
    );
}

#[test]
fn candlestick_draws_a_wick_then_a_body_per_datum_colored_by_direction() {
    let scene = scene(&financial("candlestick", "", ""));
    let paths = paths(&scene);
    assert_eq!(paths.len(), 10, "a wick and a body per datum");
    // Close below open: down colors. Close above open: up. Equal: unchanged.
    let expected = [
        (DOWN, DOWN_FILL),
        (UP, UP_FILL),
        (DOWN, DOWN_FILL),
        (UNCHANGED, UNCHANGED_FILL),
        (UP, UP_FILL),
    ];
    for (datum, pair) in paths.chunks(2).enumerate() {
        let (wick, body) = (&pair[0], &pair[1]);
        assert_eq!(wick.fill, None);
        assert_eq!(wick.stroke.as_deref(), Some(expected[datum].0), "{datum}");
        assert_eq!(body.stroke.as_deref(), Some(expected[datum].0), "{datum}");
        assert_eq!(body.fill.as_deref(), Some(expected[datum].1), "{datum}");
        assert_eq!(wick.stroke_width, 1.0);
        assert_eq!(body.stroke_width, 1.0);
        assert!(!wick.clipped && !body.clipped);
    }
    // The wick runs from the high down to the body and from the low up to it.
    let (wick, body) = (&paths[0].d, &paths[1].d);
    let (top, bottom) = (body[1], body[5]);
    assert_eq!(wick[0], wick[2], "vertical");
    assert!((wick[3] - top).abs() < 1e-9 && (wick[7] - bottom).abs() < 1e-9);
    assert!(wick[1] < top && wick[5] > bottom);
    // Chart.js: open 70.43, close 133.68, high 22.25, low 166.81 on a 339.6 px tall area,
    // so the body spans (133.68 - 70.43) / (166.81 - 22.25) of the wick.
    let ratio = (bottom - top) / (wick[5] - wick[1]);
    assert!(
        (ratio - (133.68 - 70.43) / (166.81 - 22.25)).abs() < 0.005,
        "{ratio}"
    );
}

#[test]
fn candlesticks_sit_where_the_equivalent_floating_bars_do() {
    let candles = paths(&scene(&financial("candlestick", "", "")));
    let labels: Vec<String> = (0..5).map(|i| (MAR_1 + i * DAY).to_string()).collect();
    let bars: Vec<String> = PRICES
        .iter()
        .map(|(_, h, l, _)| format!("[{l},{h}]"))
        .collect();
    let floating = scene(&format!(
        r#"{{"type":"bar","width":800,"height":400,
            "data":{{"labels":[{}],"datasets":[{{"label":"A","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{
              "x":{{"type":"timeseries","offset":true,"ticks":{{"source":"data","maxRotation":0,
                    "autoSkipPadding":75,"major":{{"enabled":true}}}}}},
              "y":{{"beginAtZero":false}}}}}}}}"#,
        labels.join(","),
        bars.join(",")
    ));
    let rects: Vec<(f64, f64)> = floating
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Rect { x, w, h, .. } if *h > 20.0 => Some((*x, *w)),
            _ => None,
        })
        .collect();
    assert_eq!(rects.len(), 5);
    for (body, (x, w)) in candles.chunks(2).map(|pair| &pair[1].d).zip(rects) {
        assert!(
            (body[0] - x).abs() < 0.01 && (body[2] - (x + w)).abs() < 0.01,
            "{body:?} vs {x} {w}"
        );
    }
}

#[test]
fn ohlc_draws_one_two_pixel_stroke_with_arms_of_four_tenths_of_the_bar() {
    let scene = scene(&financial("ohlc", "", ""));
    let paths = paths(&scene);
    assert_eq!(paths.len(), 5);
    let colors = [DOWN, UP, DOWN, UNCHANGED, UP];
    for (path, color) in paths.iter().zip(colors) {
        assert_eq!(path.fill, None);
        assert_eq!(path.stroke.as_deref(), Some(color));
        assert_eq!(path.stroke_width, 2.0);
    }
    // M x high L x low M x-arm open L x open M x+arm close L x close
    let d = &paths[0].d;
    let (x, arm) = (d[0], d[0] - d[4]);
    // Path coordinates are written with two decimals.
    assert!((d[8] - x - arm).abs() < 0.02, "{d:?}");
    // The OHLC bars keep the bar controller's sizes: same width as the candlesticks
    // (Chart.js: 110.3 px for both).
    let candles = paths_of("candlestick");
    let width = candles[1].d[2] - candles[1].d[0];
    assert!((arm - width * 0.4).abs() < 0.02, "{arm} vs {width}");
}

fn paths_of(kind: &str) -> Vec<PathPrim> {
    paths(&scene(&financial(kind, "", "")))
}

#[test]
fn a_reversed_scale_swaps_up_and_down() {
    // The plugin compares pixels: on a reversed scale a rising close is drawn below.
    let paths = paths(&scene(&financial(
        "candlestick",
        "",
        r#","scales":{"y":{"reverse":true}}"#,
    )));
    assert_eq!(paths[1].fill.as_deref(), Some(UP_FILL));
    assert_eq!(paths[3].fill.as_deref(), Some(DOWN_FILL));
}

#[test]
fn dataset_colors_and_border_width() {
    let paths = paths(&scene(&financial(
        "candlestick",
        r##","borderColors":"#000","borderWidth":3,
           "backgroundColors":{"up":"#00ff00","down":"#ff0000","unchanged":"#0000ff"}"##,
        "",
    )));
    assert_eq!(paths[0].stroke.as_deref(), Some("#000000/1"));
    assert_eq!(paths[0].stroke_width, 3.0);
    assert_eq!(paths[1].fill.as_deref(), Some("#ff0000/1"));
    assert_eq!(paths[3].fill.as_deref(), Some("#00ff00/1"));
    // The element reads an unchanged body's fill from itself, so it stays the default.
    assert_eq!(paths[7].fill.as_deref(), Some(UNCHANGED_FILL));
    assert_eq!(paths[6].stroke.as_deref(), Some("#000000/1"));
}

#[test]
fn ohlc_ignores_a_border_color_string_and_its_own_line_width() {
    let paths = paths(&scene(&financial(
        "ohlc",
        r##","borderColors":"#000","lineWidth":5,
           "borderColor":"#123456","borderWidth":4"##,
        "",
    )));
    assert_eq!(paths[0].stroke.as_deref(), Some(DOWN));
    assert_eq!(paths[0].stroke_width, 2.0);
}

#[test]
fn a_user_bound_clips_the_marks_to_the_chart_area() {
    let paths = paths(&scene(&financial(
        "candlestick",
        "",
        r#","scales":{"y":{"min":95}}"#,
    )));
    // The third and later candles reach below 95.
    assert!(paths[4].clipped && paths[5].clipped);
    assert!(!paths[2].clipped && !paths[3].clipped);
}

#[test]
fn datasets_with_different_days_share_one_time_axis() {
    // (A dataset needs two data: with fewer the plugin spans the scales 0..1.)
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[
              {{"label":"A","data":{}}},
              {{"label":"B","data":[{{"x":{},"o":90,"h":92,"l":89,"c":91}},
                {{"x":{},"o":91,"h":93,"l":90,"c":92}}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}}}}}}"#,
        data(),
        MAR_1 + 4 * DAY,
        MAR_1 + 5 * DAY
    );
    let scene = scene(&json);
    let labels = texts_on_bottom_row(&scene);
    assert_eq!(
        labels.last().map(String::as_str),
        Some("Mar 6"),
        "{labels:?}"
    );
    assert_eq!(paths(&scene).len(), 14);
}

#[test]
fn strict_mode_rejects_what_the_plugin_cannot_read() {
    let point = r#"{"x":1709251200000,"o":1,"h":2,"l":0,"c":1}"#;
    let cases = [
        // parsing is off: a date string is no timestamp.
        r#"{"type":"candlestick","data":{"datasets":[{"data":[{"x":"2024-03-01","o":1,"h":2,"l":0,"c":1}]}]}}"#.to_string(),
        format!(r#"{{"type":"candlestick","data":{{"labels":["a"],"datasets":[{{"data":[{point}]}}]}}}}"#),
        format!(r#"{{"type":"candlestick","data":{{"datasets":[{{"type":"line","data":[{point}]}}]}}}}"#),
        format!(r#"{{"type":"ohlc","data":{{"datasets":[{{"data":[{point}]}}]}},"options":{{"indexAxis":"y"}}}}"#),
        format!(r#"{{"type":"ohlc","data":{{"datasets":[{{"data":[{point}]}}]}},"options":{{"scales":{{"x":{{"type":"category"}}}}}}}}"#),
        format!(r#"{{"type":"candlestick","data":{{"datasets":[{{"data":[{point}],"backgroundColors":{{"rise":"red"}}}}]}}}}"#),
        format!(r#"{{"type":"candlestick","data":{{"datasets":[{{"data":[{point}],"unknownKey":1}}]}}}}"#),
    ];
    for json in cases {
        assert!(chartjs::parse(&json, true).is_err(), "{json}");
    }
}

#[test]
fn lenient_mode_skips_unreadable_data() {
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[{{"data":[{{"x":"bad","o":1,"h":2,"l":0,"c":1}}, null,
              {{"x":{MAR_1},"o":1,"h":2,"l":0,"c":1.5}}]}}]}}}}"#
    );
    let spec = chartjs::parse(&json, false).unwrap();
    let scene = build_scene(&spec, &measurer());
    assert_eq!(paths(&scene).len(), 2);
}

#[test]
fn hidden_datasets_leave_the_time_axis_to_the_visible_ones() {
    // Chart.js builds the timeseries table from visible datasets only.
    let later: Vec<String> = (5..10)
        .map(|i| {
            format!(
                r#"{{"x":{},"o":100,"h":107,"l":99,"c":101}}"#,
                MAR_1 + i * DAY
            )
        })
        .collect();
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[{{"label":"A","data":{}}},
              {{"label":"B","hidden":true,"data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}}}}}}"#,
        data(),
        later.join(",")
    );
    let scene = scene(&json);
    assert_eq!(
        texts_on_bottom_row(&scene),
        ["Mar 1", "Mar 2", "Mar 3", "Mar 4", "Mar 5"]
    );
    assert_eq!(paths(&scene).len(), 10);
}

#[test]
fn x_bounds_narrow_the_value_range_to_min_inclusive_max_exclusive() {
    // `FinancialController.getMinMax` keeps data with min <= x < max: with max on Mar 3,
    // only Mar 1 and Mar 2 count (lows 96.8 / 97.7, highs 101.6 / 100.6): Chart.js 96..102.
    let scene = scene(&financial(
        "candlestick",
        "",
        &format!(r#","scales":{{"x":{{"max":{}}}}}"#, MAR_1 + 2 * DAY),
    ));
    let labels = y_labels(&scene);
    assert_eq!(
        labels.first().map(String::as_str),
        Some("102"),
        "{labels:?}"
    );
    assert_eq!(labels.last().map(String::as_str), Some("96"), "{labels:?}");
}

#[test]
fn a_zero_border_width_still_strokes_one_pixel() {
    // Canvas ignores `lineWidth = 0`, so the plugin keeps drawing 1 px outlines.
    let paths = paths(&scene(&financial("candlestick", r#","borderWidth":0"#, "")));
    assert_eq!(paths[0].stroke_width, 1.0);
    assert!(paths[1].stroke.is_some());
}

#[test]
fn element_options_apply_under_the_dataset() {
    let paths = paths(&scene(&financial(
        "ohlc",
        r##","borderColors":{"down":"#0000ff"}"##,
        r##","elements":{"ohlc":{"borderColors":{"up":"#00ff00","down":"#ff0000"}}}"##,
    )));
    // Members resolve scope by scope: the dataset's down, the element's up.
    assert_eq!(paths[0].stroke.as_deref(), Some("#0000ff/1"));
    assert_eq!(paths[1].stroke.as_deref(), Some("#00ff00/1"));
    let paths = paths_with(
        "candlestick",
        r##","elements":{"candlestick":{"borderColors":"#000000","borderWidth":2}}"##,
    );
    assert_eq!(paths[0].stroke.as_deref(), Some("#000000/1"));
    assert_eq!(paths[0].stroke_width, 2.0);
    assert!(
        chartjs::parse(
            &financial(
                "candlestick",
                "",
                r#","elements":{"bar":{"borderWidth":2}}"#
            ),
            true
        )
        .is_err()
    );
}

fn paths_with(kind: &str, options_extra: &str) -> Vec<PathPrim> {
    paths(&scene(&financial(kind, "", options_extra)))
}

#[test]
fn a_huge_dataset_by_timestamp_grid_is_rejected_before_it_is_built() {
    let datasets: Vec<String> = (0..200)
        .map(|d| {
            let points: Vec<String> = (0..5_001)
                .map(|i| {
                    format!(
                        r#"{{"x":{},"o":1,"h":2,"l":0,"c":1}}"#,
                        (d * 5_001 + i) as i64 * DAY
                    )
                })
                .collect();
            format!(r#"{{"data":[{}]}}"#, points.join(","))
        })
        .collect();
    let json = format!(
        r#"{{"type":"candlestick","data":{{"datasets":[{}]}}}}"#,
        datasets.join(",")
    );
    let error = chartjs::parse(&json, false).err().unwrap();
    assert!(error.contains("data slots"), "{error}");
}

#[test]
fn stacked_scales_are_rejected_in_strict_mode_and_dropped_otherwise() {
    let json = financial("candlestick", "", r#","scales":{"y":{"stacked":true}}"#);
    assert!(chartjs::parse(&json, true).is_err());
    let spec = chartjs::parse(&json, false).unwrap();
    let scene = build_scene(&spec, &measurer());
    assert_eq!(
        y_labels(&scene),
        ["102", "100", "98", "96", "94", "92", "90"]
    );
}

#[test]
fn date_string_x_bounds_narrow_the_value_range_like_numbers() {
    // `TimeScale.parse` reads a date string bound like epoch milliseconds, so "2024-03-03"
    // keeps Mar 1 and Mar 2 like the numeric bound above: Chart.js 96..102.
    let ends = |x: &str| {
        let labels = y_labels(&scene(&financial(
            "candlestick",
            "",
            &format!(r#","scales":{{"x":{x}}}"#),
        )));
        (labels.first().cloned(), labels.last().cloned())
    };
    let narrow = (Some("102".to_string()), Some("96".to_string()));
    assert_eq!(ends(r#"{"max":"2024-03-03T00:00:00Z"}"#), narrow);
    // `time.round` rounds the bound down to Mar 3 even with parsing off; without it the
    // noon bound keeps Mar 3 as well.
    assert_eq!(
        ends(r#"{"max":"2024-03-03T12:00:00Z","time":{"round":"day"}}"#),
        narrow
    );
    assert_ne!(ends(r#"{"max":"2024-03-03T12:00:00Z"}"#), narrow);
    // `round: false` is Chart.js's default and rounds nothing.
    assert_eq!(
        ends(r#"{"max":1709424000000,"time":{"round":false}}"#),
        narrow
    );
    // Without `time.round` a numeric bound keeps its fraction, so Mar 3 stays in.
    assert_ne!(ends(r#"{"max":1709424000000.5}"#), narrow);
}

#[test]
fn datasets_on_other_scales_are_rejected_in_strict_mode_and_moved_to_y_otherwise() {
    let json = financial(
        "candlestick",
        r#","yAxisID":"p""#,
        r#","scales":{"p":{"position":"left"}}"#,
    );
    assert!(chartjs::parse(&json, true).is_err());
    let json = financial("candlestick", "", r#","scales":{"p":{"position":"right"}}"#);
    assert!(chartjs::parse(&json, true).is_err());
    let json = financial(
        "candlestick",
        r#","yAxisID":"p""#,
        r#","scales":{"p":{"stacked":true}}"#,
    );
    let scene = build_scene(&chartjs::parse(&json, false).unwrap(), &measurer());
    assert_eq!(
        y_labels(&scene),
        ["102", "100", "98", "96", "94", "92", "90"]
    );
}

#[test]
fn negative_prices_keep_the_wick_outside_the_body() {
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[{{"data":[
              {{"x":{MAR_1},"o":-8,"h":-2,"l":-10,"c":-4}},
              {{"x":{},"o":-4,"h":-1,"l":-6,"c":-5}}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}}}}}}"#,
        MAR_1 + DAY
    );
    let paths = paths(&scene(&json));
    let (wick, body) = (&paths[0].d, &paths[1].d);
    let (top, bottom) = (body[1], body[5]);
    // M x high L x top M x low L x bottom
    assert!(
        wick[1] < top && (wick[3] - top).abs() < 1e-9,
        "{wick:?} {body:?}"
    );
    assert!(
        wick[5] > bottom && (wick[7] - bottom).abs() < 1e-9,
        "{wick:?} {body:?}"
    );
}

#[test]
fn an_explicit_parsing_false_is_accepted() {
    let json = financial("ohlc", r#","parsing":false"#, r#","parsing":false"#);
    assert_eq!(paths(&scene(&json)).len(), 5);
    assert!(
        chartjs::parse(
            &financial("ohlc", r#","parsing":{"yAxisKey":"c"}"#, ""),
            true
        )
        .is_err()
    );
}

#[test]
fn time_round_leaves_the_timestamps_alone() {
    // With parsing off Chart.js keeps each datum's x, so two candles on one day stay apart.
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[{{"data":[
              {{"x":{MAR_1},"o":1,"h":2,"l":0,"c":1.5}},
              {{"x":{},"o":1,"h":2,"l":0,"c":0.5}}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},
              "scales":{{"x":{{"time":{{"round":"day"}}}}}}}}}}"#,
        MAR_1 + DAY / 2
    );
    let paths = paths(&scene(&json));
    assert_eq!(paths.len(), 4);
    assert!(paths[0].d[0] < paths[2].d[0]);
}

#[test]
fn data_labels_write_the_datum_objects_halfway_between_the_low_and_the_middle() {
    // Checked in Chromium with chartjs-plugin-datalabels 2.2.0: the default formatter lists
    // the datum's keys, and the `bar` positioner runs from the element's base (the low) to
    // its y (halfway between the low and the high), so a label sits a quarter of the way up.
    let json = |kind: &str, options: &str| {
        format!(
            r#"{{"type":"{kind}","width":800,"height":400,"data":{{"datasets":[{{"label":"A","data":[
                {{"x":1709251200000,"o":10,"h":14,"l":8,"c":12}},
                {{"x":1709337600000,"o":12,"h":13,"l":9,"c":10}},
                {{"x":1709424000000,"o":10,"h":11.5,"l":7.25,"c":11}}]}}]}},
                "options":{{"plugins":{{"legend":{{"display":false}},"datalabels":{options}}}}}}}"#
        )
    };
    let labels = |json: &str| -> Vec<(String, f64)> {
        fn walk(items: &[Prim], out: &mut Vec<(String, f64)>) {
            for item in items {
                match item {
                    Prim::StyledText(text) if text.content.starts_with("x: ") => {
                        out.push((text.content.clone(), text.y));
                    }
                    Prim::Group { children, .. } => walk(children, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&scene(json).items, &mut out);
        out
    };
    for kind in ["candlestick", "ohlc"] {
        let mut drawn = labels(&json(kind, "{}"));
        drawn.sort_by(|a, b| a.0.cmp(&b.0));
        let expected = [
            ("x: 1709251200000, o: 10, h: 14, l: 8, c: 12", 242.53),
            ("x: 1709337600000, o: 12, h: 13, l: 9, c: 10", 216.71),
            ("x: 1709424000000, o: 10, h: 11.5, l: 7.25, c: 11", 303.84),
        ];
        assert_eq!(drawn.len(), 3, "{kind}");
        for ((text, y), (want, want_y)) in drawn.iter().zip(expected) {
            assert_eq!(text, want);
            assert!((y - want_y).abs() < 0.05, "{kind} {text}: {y}");
        }
        // `anchor: "end"` puts it at the middle of the element, not at the high.
        let end = labels(&json(kind, r#"{"anchor":"end"}"#));
        let first = end.iter().find(|(text, _)| text.contains("h: 14")).unwrap();
        assert!((first.1 - 165.09).abs() < 0.05, "{kind}: {}", first.1);
    }
    // `false` turns the plugin off, on the chart or on a dataset.
    assert!(labels(&json("ohlc", "false")).is_empty());
    let off = json("candlestick", "{}").replace(r#""label":"A","#, r#""datalabels":false,"#);
    assert!(labels(&off).is_empty());
}

fn one_candle(candle: &str, y: &str, dataset_extra: &str) -> String {
    format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[{{"label":"A","data":[{{"x":{MAR_1},{candle}}},{{"x":{},"o":5,"h":8,"l":2,"c":6}}]{dataset_extra}}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"y":{y}}}}}}}"#,
        MAR_1 + DAY
    )
}

#[test]
fn a_thick_border_at_the_axis_bounds_is_clipped() {
    let json = one_candle(
        r#""o":0,"h":10,"l":0,"c":10"#,
        r#"{"min":0,"max":10}"#,
        r#","borderWidth":20"#,
    );
    let paths = paths(&scene(&json));
    // The first candle spans the whole axis: its 20px outline spills 10px past both ends.
    assert!(paths[0].clipped && paths[1].clipped);
}

#[test]
fn a_candle_below_a_log_axis_minimum_keeps_its_shape() {
    let json = one_candle(
        r#""o":20,"h":40,"l":15,"c":30"#,
        r#"{"type":"logarithmic","min":10}"#,
        "",
    );
    let paths = paths(&scene(&json));
    // The second candle (o 5, h 8, l 2, c 6) sits wholly below 10: it is clipped, and its
    // body keeps a height instead of collapsing onto the floor.
    let body = &paths[3];
    assert!(body.clipped);
    let ys = [body.d[1], body.d[5]];
    assert!((ys[0] - ys[1]).abs() > 1.0, "{:?}", body.d);
    assert_eq!(body.fill.as_deref(), Some(UP_FILL));
}

#[test]
fn dataset_stack_ids_do_not_stack_the_prices() {
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[{{"label":"A","stack":"s","data":{0}}},{{"label":"B","stack":"s","data":{0}}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}}}}}}"#,
        data()
    );
    let stacked = scene(&json);
    let labels = y_labels(&stacked);
    let top: f64 = labels.first().unwrap().replace(',', "").parse().unwrap();
    assert!(top < 110.0, "{labels:?}");
    // One shared stack is one slot, like Chart.js `_getStacks`: both datasets' candles
    // take the single-dataset geometry.
    let single = paths(&scene(&financial("candlestick", "", "")));
    let stacked = paths(&stacked);
    assert_eq!(stacked[1].d, single[1].d);
    assert_eq!(stacked[single.len() + 1].d, single[1].d);
}

#[test]
fn directional_colors_merge_member_by_member_over_the_element_scope() {
    let paths = paths(&scene(&financial(
        "candlestick",
        r##","borderColors":{"up":"#aaaaaa"},"backgroundColors":{"down":"#111111"}"##,
        r##","elements":{"candlestick":{"borderColors":{"down":"#bbbbbb"},"backgroundColors":{"up":"#222222"}}}"##,
    )));
    // Candle 0 goes down, candle 1 up.
    assert_eq!(paths[1].stroke.as_deref(), Some("#bbbbbb/1"));
    assert_eq!(paths[1].fill.as_deref(), Some("#111111/1"));
    assert_eq!(paths[3].stroke.as_deref(), Some("#aaaaaa/1"));
    assert_eq!(paths[3].fill.as_deref(), Some("#222222/1"));
    // Members neither scope sets keep the defaults.
    assert_eq!(paths[7].stroke.as_deref(), Some(UNCHANGED));
}

#[test]
fn strict_mode_still_requires_an_object_y_scale() {
    for y in ["5", r#""abc""#, "[]"] {
        let json = financial("candlestick", "", &format!(r#","scales":{{"y":{y}}}"#));
        assert!(chartjs::parse(&json, true).is_err(), "{y}");
    }
}

#[test]
fn element_scope_errors_name_the_element_type() {
    let error = chartjs::parse(
        &financial(
            "candlestick",
            "",
            r#","elements":{"candlestick":{"backgroundColors":{"up":"nocolor"}}}"#,
        ),
        true,
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("options.elements.candlestick.backgroundColors.up"),
        "{error}"
    );
    let error = chartjs::parse(
        &financial(
            "candlestick",
            "",
            r#","elements":{"candlestick":{"borderWidth":"x"}}"#,
        ),
        true,
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("options.elements.candlestick.borderWidth"),
        "{error}"
    );
}

#[test]
fn an_explicitly_unstacked_index_scale_keeps_one_slot_per_dataset() {
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,
            "data":{{"datasets":[{{"label":"A","stack":"s","data":{0}}},{{"label":"B","stack":"s","data":{0}}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{{"stacked":false}}}}}}}}"#,
        data()
    );
    // Chart.js `_getStacks` counts one stack per dataset when the index scale sets
    // `stacked: false`, so each candle takes half the single-dataset width.
    let width = |path: &PathPrim| path.d[2] - path.d[0];
    let single = paths(&scene(&financial("candlestick", "", "")));
    let split = paths(&scene(&json));
    assert!((width(&split[1]) - width(&single[1]) / 2.0).abs() < 1.0);
    // `_getStackIndex` takes `indexOf` of the stack id, so both datasets sit in the first
    // slot (Chromium: both candles of a day at one x) and overlap, the first on top.
    let marked = json.replace(
        r#""label":"B","#,
        r##""label":"B","borderColors":"#0000ff","##,
    );
    let split = paths(&scene(&marked));
    let bodies: Vec<&PathPrim> = split.iter().filter(|path| path.fill.is_some()).collect();
    assert_eq!(bodies.len(), 2 * PRICES.len());
    let (later, first) = bodies.split_at(PRICES.len());
    for (b, a) in later.iter().zip(first) {
        assert_eq!(a.d, b.d);
        assert_eq!(b.stroke.as_deref(), Some("#0000ff/1"));
        assert_ne!(a.stroke.as_deref(), Some("#0000ff/1"));
    }
    // Without stack ids every dataset keeps its own slot.
    let apart = paths(&scene(&json.replace(r#""stack":"s","#, "")));
    let bodies: Vec<&PathPrim> = apart.iter().filter(|path| path.fill.is_some()).collect();
    assert_ne!(bodies[0].d, bodies[PRICES.len()].d);
}

#[test]
fn the_legend_box_takes_the_element_scope_border_width() {
    // Chart.js 4.6.2 + the plugin: legend item lineWidth 4.
    let json = financial(
        "candlestick",
        "",
        r#","elements":{"candlestick":{"borderWidth":4}}"#,
    );
    let spec = chartjs::parse(&json, true).unwrap();
    let stroke = spec.series[0].legend_stroke.as_ref().unwrap();
    assert_eq!(stroke.width, 4.0);
    assert_eq!(spec.series[0].financial.as_ref().unwrap().border_width, 4.0);
}

#[test]
fn an_element_scope_zero_border_leaves_the_legend_box_unoutlined() {
    let json = financial(
        "candlestick",
        "",
        r#","elements":{"candlestick":{"borderWidth":0}}"#,
    );
    let spec = chartjs::parse(&json, true).unwrap();
    assert!(spec.series[0].legend_stroke.is_none());
    // Canvas ignores lineWidth 0, so the candles still draw 1 px.
    assert_eq!(spec.series[0].financial.as_ref().unwrap().border_width, 1.0);
}

#[test]
fn a_dataset_with_fewer_than_two_data_spans_both_scales_zero_to_one() {
    // Checked in Chromium: one candle alone gives x 0..1 ms and y 0..1, the candle
    // lying past the time scale.
    let one = r#"{"type":"candlestick","width":800,"height":400,
        "data":{"datasets":[{"label":"a","data":[{"x":1704067200000,"o":10,"h":14,"l":8,"c":12}]}]},
        "options":{"plugins":{"legend":{"display":false}}}}"#;
    let drawn = scene(one);
    assert_eq!(
        texts_on_bottom_row(&drawn),
        ["12:00:00 a.m.", "12:00:00.001 a.m."]
    );
    assert_eq!(y_labels(&drawn).first().map(String::as_str), Some("1.0"));
    assert_eq!(y_labels(&drawn).last().map(String::as_str), Some("0"));
    assert!(paths(&drawn).is_empty());

    // Next to a full dataset, the short one still adds 0..1 and leaves its own datum out
    // of the value range: x from 1970 with the full dataset's days, y 0..16.
    let two = r#"{"type":"candlestick","width":800,"height":400,
        "data":{"datasets":[
          {"label":"a","data":[{"x":1704067200000,"o":10,"h":14,"l":8,"c":12},
            {"x":1704153600000,"o":12,"h":15,"l":11,"c":13},
            {"x":1704240000000,"o":13,"h":16,"l":9,"c":10}]},
          {"label":"b","data":[{"x":1704153600000,"o":20,"h":22,"l":18,"c":21}]}]},
        "options":{"plugins":{"legend":{"display":false}}}}"#;
    let drawn = scene(two);
    assert_eq!(
        texts_on_bottom_row(&drawn),
        ["1970", "2024", "2024", "2024"]
    );
    let y = y_labels(&drawn);
    assert_eq!(
        (y.first().map(String::as_str), y.last().map(String::as_str)),
        (Some("16"), Some("0"))
    );

    // The short dataset's candle is still drawn, clipped above the chart area.
    let marks = paths(&drawn);
    assert_eq!(marks.len(), 8);
    assert!(marks[6].clipped && marks[7].clipped);

    // A `time` scale keeps its data ticks on real timestamps: no 1970 tick.
    let time = two.replace(
        r#""options":{"#,
        r#""options":{"scales":{"x":{"type":"time"}},"#,
    );
    assert!(!texts_on_bottom_row(&scene(&time)).contains(&"1970".to_string()));

    // A hidden short dataset takes no part.
    let hidden = two.replace(r#""label":"b","#, r#""label":"b","hidden":true,"#);
    let drawn = scene(&hidden);
    assert_eq!(
        texts_on_bottom_row(&drawn).first().map(String::as_str),
        Some("Jan 1")
    );
}

#[test]
fn a_short_dataset_on_log_y_and_under_a_suggested_x_bound() {
    // Checked in Chromium. On a log scale the placeholder's `min: 0` puts the minimum a
    // decade below the maximum's: 0.1..1 alone, 100..2000 next to data up to 2000.
    let one = r#"{"type":"candlestick","width":800,"height":400,
        "data":{"datasets":[{"label":"a","data":[{"x":1704067200000,"o":10,"h":14,"l":8,"c":12}]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"type":"logarithmic"}}}}"#;
    let y = y_labels(&scene(one));
    assert_eq!(
        (y.first().map(String::as_str), y.last().map(String::as_str)),
        (Some("1.00"), Some("0.10"))
    );
    let wide = r#"{"type":"candlestick","width":800,"height":400,
        "data":{"datasets":[
          {"label":"a","data":[{"x":1704067200000,"o":10,"h":2000,"l":5,"c":12},
            {"x":1704153600000,"o":12,"h":15,"l":11,"c":11}]},
          {"label":"b","data":[]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"type":"logarithmic"}}}}"#;
    let y = y_labels(&scene(wide));
    assert_eq!(
        (y.first().map(String::as_str), y.last().map(String::as_str)),
        (Some("2,000"), Some("100"))
    );

    // `suggestedMax` widens the time scale past 1, so the candle at 2 ms stays drawn.
    let suggested = r#"{"type":"candlestick","width":800,"height":400,
        "data":{"datasets":[{"label":"a","data":[{"x":2,"o":0.3,"h":0.8,"l":0.2,"c":0.6}]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"x":{"suggestedMax":4}}}}"#;
    let drawn = scene(suggested);
    assert_eq!(texts_on_bottom_row(&drawn).len(), 3);
    assert_eq!(paths(&drawn).len(), 2);
    // A user `min` past the placeholder's end pulls the end to it, then the scale keeps
    // 1 ms each side (Chromium: 3..5 with the candle drawn at 4).
    let crossed = suggested
        .replace(r#""x":2,"#, r#""x":4,"#)
        .replace(r#""suggestedMax":4"#, r#""min":4"#);
    let drawn = scene(&crossed);
    assert_eq!(texts_on_bottom_row(&drawn).len(), 3);
    assert_eq!(paths(&drawn).len(), 2);
    // A datum at -0 sits on the 0 end.
    let zero = suggested.replace(r#""x":2,"#, r#""x":-0.0,"#);
    assert_eq!(paths(&scene(&zero)).len(), 2);
    // A `suggestedMin` only lowers the start: past 1 it changes nothing.
    let low_only = suggested.replace(r#""suggestedMax":4"#, r#""suggestedMin":5"#);
    assert!(paths(&scene(&low_only)).is_empty());
}

#[test]
fn element_options_resolve_through_the_chart_option_scopes() {
    // Checked in Chromium: `datasets.<type>`, then `elements.<type>`, then the options
    // themselves; object members layer scope by scope.
    let options = r##","datasets":{"candlestick":{"borderColors":{"up":"#0000ff"},"borderWidth":4}},
        "elements":{"candlestick":{"borderColors":{"down":"#ff00ff"}}},
        "borderColors":{"up":"#00ff00","down":"#00ff00"},"borderWidth":7"##;
    let marks = paths(&scene(&financial("candlestick", "", options)));
    // The first candle falls, the second rises.
    assert_eq!(marks[0].stroke.as_deref(), Some("#ff00ff/1"));
    assert_eq!(marks[2].stroke.as_deref(), Some("#0000ff/1"));
    assert_eq!(marks[0].stroke_width, 4.0);

    // `datasets.<type>.elements.<type>` comes first of all.
    let nearest = options.replace(
        r##""borderWidth":4}"##,
        r##""borderWidth":4,"elements":{"candlestick":{"borderColors":{"down":"#00aa00"}}}}"##,
    );
    let marks = paths(&scene(&financial("candlestick", "", &nearest)));
    assert_eq!(marks[0].stroke.as_deref(), Some("#00aa00/1"));
    assert_eq!(marks[2].stroke.as_deref(), Some("#0000ff/1"));

    // The options themselves, below everything else.
    let marks = paths(&scene(&financial(
        "candlestick",
        "",
        r##","borderColors":{"up":"#00ff00"},"borderWidth":7"##,
    )));
    assert_eq!(marks[2].stroke.as_deref(), Some("#00ff00/1"));
    assert_eq!(marks[2].stroke_width, 7.0);
    // The dataset still wins.
    let marks = paths(&scene(&financial(
        "candlestick",
        r#","borderWidth":2"#,
        r#","datasets":{"candlestick":{"borderWidth":4}}"#,
    )));
    assert_eq!(marks[0].stroke_width, 2.0);
}

#[test]
fn the_data_slot_cap_follows_the_callers_limits() {
    // Five days and two days, six distinct timestamps: 2 × 6 slots.
    let json = format!(
        r#"{{"type":"candlestick","data":{{"datasets":[{{"data":{}}},{{"data":[
            {{"x":{},"o":1,"h":2,"l":0,"c":1}},{{"x":{},"o":1,"h":2,"l":0,"c":1}}]}}]}}}}"#,
        data(),
        MAR_1 + 4 * DAY,
        MAR_1 + 5 * DAY
    );
    let tight = fulgur_chart::guard::InputLimits {
        max_total_data_points: 11,
        ..Default::default()
    };
    let error = chartjs::parse_with_limits(&json, false, &tight)
        .err()
        .unwrap();
    assert!(error.contains("exceed 11 data slots"), "{error}");
    let enough = fulgur_chart::guard::InputLimits {
        max_total_data_points: 12,
        ..Default::default()
    };
    assert!(chartjs::parse_with_limits(&json, false, &enough).is_ok());
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(chartjs::parse_value_with_limits(value, false, &tight).is_err());
}

#[test]
fn the_schema_and_the_strict_parser_take_the_same_financial_options() {
    use fulgur_chart::schema::chartjs::ChartJsSpec;
    let both = |options: &str| {
        let json = financial("candlestick", "", options);
        (
            serde_json::from_str::<ChartJsSpec>(&json).is_ok(),
            chartjs::parse(&json, true).is_ok(),
        )
    };
    for options in [
        r##","elements":{"candlestick":{"borderColors":{"up":"#0000ff"},"borderWidth":2}}"##,
        // The other type's scopes are read by no element here.
        r##","elements":{"ohlc":{"borderColors":"#0000ff"}}"##,
        r##","datasets":{"candlestick":{"borderWidth":2,"armLength":3,
            "elements":{"candlestick":{"backgroundColors":{"down":"#00ff00"}},"ohlc":{}}},
            "ohlc":{"lineWidth":1,"elements":{"ohlc":{"borderWidth":1}}}}"##,
        r##","borderColors":{"up":"#00ff00"},"backgroundColors":"#123456","borderWidth":3,
            "lineWidth":1,"armLength":2,"armLengthRatio":0.5"##,
        r#","parsing":false,"indexAxis":"x""#,
        r#","scales":{"x":{"type":"time"},"y":{"beginAtZero":true}}"#,
        r#","datasets":null,"elements":null"#,
        r#","datasets":{"candlestick":null,"ohlc":null}"#,
        r#","datasets":{"candlestick":{"elements":null,"borderWidth":2}}"#,
        r#","datasets":{"candlestick":{"elements":null}}"#,
    ] {
        assert_eq!(both(options), (true, true), "{options}");
    }
    for options in [
        r##","elements":{"bar":{"backgroundColor":"#0000ff"}}"##,
        r##","elements":{"candlestick":{"backgroundColor":"#0000ff"}}"##,
        r##","elements":{"ohlc":{"color":"#0000ff"}}"##,
        r#","datasets":{"bar":{"barPercentage":0.5}}"#,
        r#","datasets":{"ohlc":{"hidden":true}}"#,
        r#","datasets":{"candlestick":{"elements":{"bar":{}}}}"#,
        r#","parsing":true"#,
        r#","indexAxis":"y""#,
        r#","scales":{"y2":{}}"#,
    ] {
        assert_eq!(both(options), (false, false), "{options}");
    }
    // The same on an OHLC chart.
    let ohlc = |options: &str| {
        let json = financial("ohlc", "", options);
        (
            serde_json::from_str::<ChartJsSpec>(&json).is_ok(),
            chartjs::parse(&json, true).is_ok(),
        )
    };
    let other = r##","elements":{"candlestick":{"backgroundColors":"#0000ff"}},
        "datasets":{"candlestick":{"borderWidth":1},"ohlc":{"elements":{"candlestick":{}}}}"##;
    assert_eq!(ohlc(other), (true, true));
    assert_eq!(
        ohlc(r#","elements":{"candlestick":{"x":1}}"#),
        (false, false)
    );
    let labels = r#"{"type":"ohlc","data":{"datasets":[{"data":[]}]},
        "options":{"plugins":{"datalabels":false}}}"#;
    assert!(serde_json::from_str::<ChartJsSpec>(labels).is_ok());
    assert!(chartjs::parse(labels, true).is_ok());
    let labels = labels.replace("false", r#"{"anchor":"end"}"#);
    assert!(serde_json::from_str::<ChartJsSpec>(&labels).is_ok());
    assert!(chartjs::parse(&labels, true).is_ok());
}

#[test]
fn data_labels_paint_in_the_order_of_each_datasets_own_data() {
    // chartjs-plugin-datalabels `layout.prepare` sorts labels by their element's index in
    // its own dataset (last first), then by dataset (last first): the time slot does not
    // count.
    let datum =
        |day: i64, c: i64| format!(r#"{{"x":{},"o":1,"h":9,"l":0,"c":{c}}}"#, MAR_1 + day * DAY);
    let json = format!(
        r#"{{"type":"candlestick","width":800,"height":400,"data":{{"datasets":[
            {{"data":[{},{},{}]}},{{"data":[{},{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}},"datalabels":{{}}}}}}}}"#,
        datum(0, 10),
        datum(1, 11),
        datum(2, 12),
        datum(2, 20),
        datum(3, 21)
    );
    fn walk(items: &[Prim], out: &mut Vec<String>) {
        for item in items {
            match item {
                Prim::StyledText(text) if text.content.starts_with("x: ") => {
                    let c = text.content.rsplit("c: ").next().unwrap().to_string();
                    out.push(c);
                }
                Prim::Group { children, .. } => walk(children, out),
                _ => {}
            }
        }
    }
    let mut painted = Vec::new();
    walk(&scene(&json).items, &mut painted);
    assert_eq!(painted, ["12", "21", "11", "20", "10"]);
}

#[test]
fn a_null_option_stops_at_its_scope_and_the_element_draws_its_defaults() {
    // Checked in Chromium (Chart.js 4.6.2 + chartjs-chart-financial 0.2.1): the resolver
    // passes over `undefined` only. A dataset `null` hides `options.elements.candlestick`,
    // and the element draws its global defaults; `lineWidth = null` is ignored (1 px); the
    // legend reads `null` as no outline.
    let json = financial(
        "candlestick",
        r#","borderColors":null,"borderWidth":null,"backgroundColors":null"#,
        r##","elements":{"candlestick":{"borderColors":"#00ff00","borderWidth":5,
            "backgroundColors":{"up":"#0000ff","down":"#0000ff"}}}"##,
    );
    let spec = chartjs::parse(&json, true).unwrap();
    let marks = paths(&build_scene(&spec, &measurer()));
    let single = paths(&scene(&financial("candlestick", "", "")));
    assert_eq!(marks.len(), single.len());
    for (mark, default) in marks.iter().zip(&single) {
        assert_eq!(mark.stroke, default.stroke);
        assert_eq!(mark.fill, default.fill);
        assert_eq!(mark.stroke_width, 1.0);
    }
    let legend_width = |spec: &fulgur_chart::ir::ChartSpec| {
        spec.series[0]
            .legend_stroke
            .as_ref()
            .map_or(0.0, |stroke| stroke.width)
    };
    assert_eq!(legend_width(&spec), 0.0);

    // The same `null` in a farther scope hides the root options.
    let spec = chartjs::parse(
        &financial(
            "candlestick",
            "",
            r#","elements":{"candlestick":{"borderWidth":null}},"borderWidth":5"#,
        ),
        true,
    )
    .unwrap();
    let marks = paths(&build_scene(&spec, &measurer()));
    assert!(marks.iter().all(|mark| mark.stroke_width == 1.0));
    assert_eq!(legend_width(&spec), 0.0);
    // Chromium: a root `null` with no nearer scope gives no legend outline either.
    let spec = chartjs::parse(
        &financial("candlestick", "", r#","borderWidth":null"#),
        true,
    )
    .unwrap();
    assert_eq!(legend_width(&spec), 0.0);
}

#[test]
fn lenient_text_border_widths_convert_as_javascript_numbers() {
    // Chromium: `"3"` draws 3 px lines with a 3 px legend outline; `"abc"` and `"0"` draw
    // 1 px lines (the canvas ignores them) and no legend outline, even over a wider scope.
    let cases = [
        (r#","borderWidth":"3""#, "", 3.0, 3.0),
        (
            "",
            r#","elements":{"candlestick":{"borderWidth":"abc"}}"#,
            1.0,
            0.0,
        ),
        (
            r#","borderWidth":"0""#,
            r#","elements":{"candlestick":{"borderWidth":4}}"#,
            1.0,
            0.0,
        ),
    ];
    for (dataset, options, lines, legend) in cases {
        let json = financial("candlestick", dataset, options);
        assert!(chartjs::parse(&json, true).is_err(), "{dataset}{options}");
        let spec = chartjs::parse(&json, false).unwrap();
        let marks = paths(&build_scene(&spec, &measurer()));
        assert!(
            marks.iter().all(|mark| mark.stroke_width == lines),
            "{dataset}{options}"
        );
        let width = spec.series[0]
            .legend_stroke
            .as_ref()
            .map_or(0.0, |stroke| stroke.width);
        assert_eq!(width, legend, "{dataset}{options}");
    }
}
