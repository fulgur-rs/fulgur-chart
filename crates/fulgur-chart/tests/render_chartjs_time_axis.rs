//! Chart.js time / timeseries x axes: tick generation, unit choice, default date-fns
//! labels, `ticks.source` and auto-skip. Expected labels come from Chart.js 4.6.2 with
//! chartjs-adapter-date-fns rendering the same specs at the same size (TZ=UTC).

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn scene(json: &str) -> Scene {
    let spec = chartjs::parse(json, true).unwrap();
    build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
}

/// Texts drawn below the plot (the x tick labels), left to right.
fn x_labels(scene: &Scene) -> Vec<String> {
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

fn days(start_day: u32, count: u32, step: u32) -> String {
    let labels: Vec<String> = (0..count)
        .map(|i| {
            let ms = (19_723 + i64::from(start_day) + i64::from(i * step)) * 86_400_000;
            format!("{ms}")
        })
        .collect();
    format!("[{}]", labels.join(","))
}

fn chart(kind: &str, labels: &str, count: usize, x: &str) -> Scene {
    let data: Vec<String> = (0..count).map(|i| i.to_string()).collect();
    scene(&format!(
        r#"{{"type":"{kind}","width":800,"height":400,
            "data":{{"labels":{labels},"datasets":[{{"label":"a","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{x}}}}}}}"#,
        data.join(",")
    ))
}

#[test]
fn timeseries_auto_skips_daily_ticks_to_every_other_day() {
    // 40 days from 2024-01-01: Chart.js keeps Jan 1, Jan 3, … Feb 8.
    let scene = chart("line", &days(0, 40, 1), 40, r#"{"type":"timeseries"}"#);
    let labels = x_labels(&scene);
    assert_eq!(
        labels.first().map(String::as_str),
        Some("Jan 1"),
        "{labels:?}"
    );
    assert_eq!(
        labels.last().map(String::as_str),
        Some("Feb 8"),
        "{labels:?}"
    );
    assert_eq!(labels.len(), 20, "{labels:?}");
}

#[test]
fn time_axis_picks_month_unit_with_the_default_month_format() {
    // 12 points 30 days apart from 2023-01-15: Chart.js labels Feb 2023 … Dec 2023.
    let labels = {
        let values: Vec<String> = (0..12)
            .map(|i| format!("{}", (19_372 + i * 30) * 86_400_000_i64))
            .collect();
        format!("[{}]", values.join(","))
    };
    let scene = chart("line", &labels, 12, r#"{"type":"time"}"#);
    let labels = x_labels(&scene);
    let expected: Vec<String> = [
        "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .map(|month| format!("{month} 2023"))
    .collect();
    assert_eq!(labels, expected);
}

#[test]
fn sparse_bar_dates_get_generated_day_ticks() {
    // Three bars months apart: Chart.js steps 6 days from Jan 5 and labels
    // every generated tick, not only the data.
    let scene = chart(
        "bar",
        r#"["2024-01-05","2024-03-10","2024-07-01"]"#,
        3,
        r#"{"type":"time"}"#,
    );
    let labels = x_labels(&scene);
    assert_eq!(
        labels.first().map(String::as_str),
        Some("Jan 5"),
        "{labels:?}"
    );
    assert_eq!(
        labels.get(1).map(String::as_str),
        Some("Jan 11"),
        "{labels:?}"
    );
    assert_eq!(
        labels.last().map(String::as_str),
        Some("Jun 27"),
        "{labels:?}"
    );
    assert_eq!(labels.len(), 30, "{labels:?}");
}

#[test]
fn ticks_source_data_labels_each_point() {
    // Ten consecutive days with `source: data` on a bar chart: the range is under the
    // day capacity, so Chart.js picks the hour unit and every label reads 12AM.
    let scene = chart(
        "bar",
        &days(0, 10, 1),
        10,
        r#"{"type":"time","ticks":{"source":"data"}}"#,
    );
    let labels = x_labels(&scene);
    assert_eq!(labels, vec!["12AM".to_string(); 10]);
}

#[test]
fn ticks_source_is_rejected_when_unknown_in_strict_mode() {
    let json = r#"{"type":"line","data":{"labels":["2024-01-01","2024-01-02"],
        "datasets":[{"data":[1,2]}]},
        "options":{"scales":{"x":{"type":"time","ticks":{"source":"weeks"}}}}}"#;
    assert!(chartjs::parse(json, true).is_err());
}

#[test]
fn a_unit_with_no_tick_inside_the_range_draws_no_labels() {
    // Two points four hours apart with `unit: day`: both day starts fall outside the
    // range, so Chart.js draws no x labels.
    let scene = chart(
        "line",
        "[1704103200000,1704117600000]",
        2,
        r#"{"type":"time","time":{"unit":"day"}}"#,
    );
    assert!(!x_labels(&scene).iter().any(|label| label.contains("Jan")));
    let empty = scene_from_labels_source();
    assert!(!x_labels(&empty).iter().any(|label| label.contains("Jan")));
}

fn scene_from_labels_source() -> Scene {
    scene(
        r#"{"type":"line","data":{"labels":[],"datasets":[{"data":[]}]},
            "options":{"scales":{"x":{"type":"time","ticks":{"source":"labels"}}}}}"#,
    )
}

#[test]
fn an_explicit_max_ticks_limit_caps_auto_skip() {
    // Chart.js: ten days with `unit: day` and `maxTicksLimit: 2` keep Jan 1 and Jan 6.
    let scene = chart(
        "line",
        &days(0, 10, 1),
        10,
        r#"{"type":"time","time":{"unit":"day"},"ticks":{"maxTicksLimit":2}}"#,
    );
    assert_eq!(x_labels(&scene), vec!["Jan 1", "Jan 6"]);
}

#[test]
fn data_ticks_skip_labels_past_the_data() {
    // Three daily labels but one data point: Chart.js `source: data` keeps one tick.
    let scene = scene(
        r#"{"type":"line","width":800,"height":400,
            "data":{"labels":["2024-01-01","2024-01-02","2024-01-03"],
              "datasets":[{"label":"a","data":[1]}]},
            "options":{"plugins":{"legend":{"display":false}},"scales":{"x":{"type":"time",
              "time":{"unit":"day"},"ticks":{"source":"data","autoSkip":false}}}}}"#,
    );
    assert_eq!(x_labels(&scene), vec!["Jan 1"]);
}

#[test]
fn time_bar_charts_offset_the_index_scale_by_default() {
    // Chart.js: two daily bars on an 800px canvas sit at about x 224 and 608, each
    // about 276 wide, inside the chart area.
    let scene = chart(
        "bar",
        r#"["2024-01-01","2024-01-02"]"#,
        2,
        r#"{"type":"time","time":{"unit":"day"}}"#,
    );
    let bars: Vec<(f64, f64)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Rect { x, w, .. } if *w > 100.0 && *w < 400.0 => Some((*x, *w)),
            _ => None,
        })
        .collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    // Each bar is 0.8 × 0.9 of the gap between their centres (Chart.js 276.31 / 383.76).
    let center = |(x, w): (f64, f64)| x + w / 2.0;
    let gap = (center(bars[1]) - center(bars[0])).abs();
    for &(x, w) in &bars {
        assert!(
            x >= 0.0 && x + w <= 800.0,
            "bar {x} + {w} leaves the canvas"
        );
        assert!((w / gap - 0.72).abs() < 0.01, "{bars:?}");
    }
}

#[test]
fn long_day_axes_keep_every_month_start_as_a_major_candidate() {
    // Three years with `unit: day` and majors: Chart.js generates every day, then
    // auto-skip keeps the month starts Jan 2021, Mar 2021, … Jan 2024.
    let scene = chart(
        "line",
        r#"["2021-01-01","2024-01-01"]"#,
        2,
        r#"{"type":"time","time":{"unit":"day"},"ticks":{"major":{"enabled":true}}}"#,
    );
    let labels = x_labels(&scene);
    assert_eq!(labels.len(), 19, "{labels:?}");
    assert_eq!(labels[1], "Mar 2021", "{labels:?}");
    assert_eq!(labels.last().map(String::as_str), Some("Jan 2024"));
}

/// Five daily labels from 2024-01-01 with the scale `x` options given.
fn january(x: &str) -> String {
    format!(
        r#"{{"type":"line","data":{{"labels":["2024-01-01","2024-01-02","2024-01-03","2024-01-04","2024-01-05"],
            "datasets":[{{"label":"s","data":[1,3,2,5,4]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{x}}}}}}}"#
    )
}

#[test]
fn date_string_bounds_limit_a_time_scale() {
    // Chart.js 4.6.2 + date-fns (TZ=UTC): min Jan 2 (epoch ms) and max "2024-01-04" leave
    // the ticks Jan 2, Jan 3 and Jan 4.
    let labels = |x: &str| x_labels(&scene(&january(x)));
    let expected = ["Jan 2", "Jan 3", "Jan 4"];
    assert_eq!(
        labels(r#"{"type":"time","min":1704153600000,"max":"2024-01-04","time":{"unit":"day"}}"#),
        expected
    );
    assert_eq!(
        labels(
            r#"{"type":"time","min":"2024-01-02T00:00:00Z","max":"2024-01-04","time":{"unit":"day"}}"#
        ),
        expected
    );
}

#[test]
fn an_unreadable_time_bound_leaves_the_scale_unbounded() {
    // The adapter returns null, so Chart.js keeps the data range; strict mode rejects it.
    let json = january(r#"{"type":"time","max":"soon","time":{"unit":"day"}}"#);
    let spec = chartjs::parse(&json, false).unwrap();
    let labels = x_labels(&build_scene(
        &spec,
        &TextMeasurer::new(DEFAULT_FONT).unwrap(),
    ));
    assert_eq!(
        labels.last().map(String::as_str),
        Some("Jan 5"),
        "{labels:?}"
    );
    let error = chartjs::parse(&json, true).unwrap_err();
    assert!(error.contains("options.scales.x.max"), "{error}");
}

#[test]
fn an_unreadable_bound_names_the_scale_it_is_on() {
    // The only value scale is `y1`, so strict mode points at its option path.
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],
        "datasets":[{"label":"s","yAxisID":"y1","data":["2024-01-01","2024-01-03","2024-01-02"]}]},
        "options":{"scales":{"y1":{"type":"time","max":"soon","time":{"unit":"day"}}}}}"#;
    let error = chartjs::parse(json, true).unwrap_err();
    assert!(error.contains("options.scales.y1.max"), "{error}");
}

#[test]
fn an_unreadable_bound_names_the_index_scale_it_is_on() {
    // Without a scale `x` the first declared x scale, `x1`, becomes the index scale.
    let json = r#"{"type":"line","data":{"labels":["2024-01-01","2024-01-02","2024-01-03"],
        "datasets":[{"label":"s","xAxisID":"x1","data":[1,3,2]}]},
        "options":{"scales":{"x1":{"type":"time","max":"soon","time":{"unit":"day"}}}}}"#;
    let error = chartjs::parse(json, true).unwrap_err();
    assert!(error.contains("options.scales.x1.max"), "{error}");
}
