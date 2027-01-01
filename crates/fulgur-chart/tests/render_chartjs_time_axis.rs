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

/// A horizontal bar chart over `labels` on a time y axis (`y`), 800 × 400.
fn horizontal(labels: &str, data: &str, y: &str) -> Scene {
    scene(&format!(
        r#"{{"type":"bar","width":800,"height":400,
            "data":{{"labels":{labels},"datasets":[{{"label":"a","data":{data}}}]}},
            "options":{{"indexAxis":"y","plugins":{{"legend":{{"display":false}}}},
                "scales":{{"y":{y}}}}}}}"#
    ))
}

/// The y tick labels (right-aligned texts left of the plot), top to bottom.
fn y_labels(scene: &Scene) -> Vec<String> {
    let mut items: Vec<(f64, String)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text {
                y,
                content,
                anchor: fulgur_chart::scene::Anchor::End,
                ..
            } => Some((*y, content.clone())),
            _ => None,
        })
        .collect();
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    items.into_iter().map(|item| item.1).collect()
}

#[test]
fn horizontal_time_bars_run_up_from_the_earliest_date() {
    // Chart.js: daily ticks Jan 1 (bottom) to Jan 6 (top), half a day of offset at each
    // end, bars 43.37 high (0.72 of a day, the smallest tick gap) with tops at 319.80,
    // 199.33 and 18.63, and the grid lines between the ticks.
    let scene = horizontal(
        r#"["2024-01-01","2024-01-03","2024-01-06"]"#,
        "[3,5,2]",
        r#"{"type":"time","time":{"unit":"day"}}"#,
    );
    assert_eq!(
        y_labels(&scene),
        ["Jan 6", "Jan 5", "Jan 4", "Jan 3", "Jan 2", "Jan 1"]
    );
    let bars: Vec<(f64, f64)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Rect { y, h, w, .. } if *w > 100.0 && *h < 100.0 => Some((*y, *h)),
            _ => None,
        })
        .collect();
    let expected = [319.80, 199.33, 18.63];
    assert_eq!(bars.len(), 3, "{bars:?}");
    for ((y, h), top) in bars.iter().zip(expected) {
        assert!((h - 43.37).abs() < 0.05, "{bars:?}");
        assert!((y - top).abs() < 0.05, "{bars:?}");
    }
    let mut grid: Vec<f64> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Line { y1, y2, x1, x2, .. } if y1 == y2 && x2 - x1 > 500.0 => Some(*y1),
            _ => None,
        })
        .collect();
    grid.sort_by(f64::total_cmp);
    // The x axis border runs along the bottom grid line.
    grid.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let expected = [10.2, 70.43, 130.67, 190.9, 251.13, 311.37, 371.6];
    assert_eq!(grid.len(), expected.len(), "{grid:?}");
    for (y, want) in grid.iter().zip(expected) {
        assert!((y - want).abs() < 0.05, "{grid:?}");
    }
}

#[test]
fn horizontal_time_axes_auto_skip_by_the_labels_height() {
    // 40 dates three days apart, from a date-string `suggestedMin` of Dec 1: Chart.js
    // keeps every eighth day from Dec 1, bottom to top.
    let labels: Vec<String> = (0..40)
        .map(|i| format!("{}", (19_723 + i * 3) * 86_400_000_i64))
        .collect();
    let data: Vec<String> = (0..40).map(|i| ((i * 7) % 11 + 1).to_string()).collect();
    let scene = horizontal(
        &format!("[{}]", labels.join(",")),
        &format!("[{}]", data.join(",")),
        r#"{"type":"time","suggestedMin":"2023-12-01"}"#,
    );
    let mut labels = y_labels(&scene);
    labels.reverse();
    assert_eq!(
        labels,
        [
            "Dec 1", "Dec 9", "Dec 17", "Dec 25", "Jan 2", "Jan 10", "Jan 18", "Jan 26", "Feb 3",
            "Feb 11", "Feb 19", "Feb 27", "Mar 6", "Mar 14", "Mar 22", "Mar 30", "Apr 7", "Apr 15",
            "Apr 23"
        ]
    );
}

#[test]
fn an_unreadable_suggested_bound_names_its_scale() {
    let json = r#"{"type":"bar","data":{"labels":["2024-01-01","2024-01-02"],
        "datasets":[{"label":"s","data":[1,2]}]},
        "options":{"indexAxis":"y","scales":{"y":{"type":"time","suggestedMax":"soon"}}}}"#;
    let error = chartjs::parse(json, true).unwrap_err();
    assert!(error.contains("options.scales.y.suggestedMax"), "{error}");
    assert!(chartjs::parse(json, false).is_ok());
}

#[test]
fn horizontal_time_labels_are_measured_on_the_ticks_the_plot_height_picks() {
    // A tall x title leaves a short plot: Chart.js picks month labels over it, and the
    // y label gutter fits them (nothing starts left of the canvas).
    let labels: Vec<String> = (0..32)
        .map(|i| format!("{}", (19_723 + i * 20) * 86_400_000_i64))
        .collect();
    let data: Vec<String> = (0..32).map(|i| ((i * 7) % 11 + 1).to_string()).collect();
    let json = format!(
        r#"{{"type":"bar","width":800,"height":400,
            "data":{{"labels":[{}],"datasets":[{{"label":"a","data":[{}]}}]}},
            "options":{{"indexAxis":"y","plugins":{{"legend":{{"display":false}}}},
                "scales":{{"x":{{"title":{{"display":true,"text":"value","font":{{"size":100}}}}}},
                    "y":{{"type":"time"}}}}}}}}"#,
        labels.join(","),
        data.join(",")
    );
    let scene = scene(&json);
    let mut labels = y_labels(&scene);
    labels.reverse();
    assert_eq!(
        labels,
        [
            "Jan 2024", "Mar 2024", "May 2024", "Jul 2024", "Sep 2024", "Nov 2024", "Jan 2025",
            "Mar 2025", "May 2025", "Jul 2025", "Sep 2025"
        ]
    );
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for prim in &scene.items {
        if let Prim::Text {
            x,
            size,
            content,
            anchor: fulgur_chart::scene::Anchor::End,
            ..
        } = prim
        {
            let width = f64::from(m.width(content, *size as f32));
            assert!(x - width >= 0.0, "{content} starts at {}", x - width);
        }
    }
}

/// Weekly ticks of a line chart from 2024-01-03 (a Wednesday) to 2024-02-20.
fn week_labels(time: &str) -> Vec<String> {
    let lenient = |json: String| {
        let spec = chartjs::parse(&json, false).unwrap();
        build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
    };
    x_labels(&lenient(format!(
        r#"{{"type":"line","width":800,"height":400,
            "data":{{"datasets":[{{"label":"a","data":[
                {{"x":"2024-01-03","y":1}},{{"x":"2024-02-20","y":3}}]}}]}},
            "options":{{"plugins":{{"legend":false}},
                "scales":{{"x":{{"type":"time","time":{time},"grid":{{"drawBorder":false}}}}}}}}}}"#
    )))
}

/// A scatter chart whose x values are dates.
fn scatter_time(x: &str) -> Vec<String> {
    x_labels(&scene(&format!(
        r#"{{"type":"scatter","width":800,"height":400,
            "data":{{"datasets":[{{"label":"a","data":[
                {{"x":"2024-01-03","y":1}},{{"x":"2024-02-20","y":3}},
                {{"x":"2024-03-11","y":2}},{{"x":"2024-05-29","y":5}}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{x}}}}}}}"#
    )))
}

#[test]
fn iso_weekday_sets_the_day_weekly_ticks_start_on() {
    // Chart.js 4.6.2 with chartjs-adapter-date-fns: Sundays by default, Mondays for
    // `true`, the given day for a number.
    let sundays = week_labels(r#"{"unit":"week"}"#);
    assert_eq!(
        sundays.first().map(String::as_str),
        Some("Jan 7, 2024"),
        "{sundays:?}"
    );
    let mondays = week_labels(r#"{"unit":"week","isoWeekday":true,"tooltipFormat":"PP"}"#);
    assert_eq!(
        mondays,
        [
            "Jan 8, 2024",
            "Jan 15, 2024",
            "Jan 22, 2024",
            "Jan 29, 2024",
            "Feb 5, 2024",
            "Feb 12, 2024",
            "Feb 19, 2024"
        ]
    );
    // `round: week` moves the data to the same week starts: Feb 20 to Wednesday Feb 14.
    let wednesdays = week_labels(r#"{"unit":"week","isoWeekday":3,"round":"week"}"#);
    assert_eq!(
        wednesdays,
        [
            "Jan 3, 2024",
            "Jan 10, 2024",
            "Jan 17, 2024",
            "Jan 24, 2024",
            "Jan 31, 2024",
            "Feb 7, 2024",
            "Feb 14, 2024"
        ]
    );
    assert_eq!(
        week_labels(r#"{"unit":"week","isoWeekday":false}"#),
        sundays
    );
}

#[test]
fn iso_weekday_must_be_a_day_of_the_week() {
    let json = |day: &str| {
        format!(
            r#"{{"type":"line","data":{{"datasets":[{{"data":[{{"x":"2024-01-03","y":1}}]}}]}},
                "options":{{"scales":{{"x":{{"type":"time","time":{{"isoWeekday":{day}}}}}}}}}}}"#
        )
    };
    // date-fns refuses a day past 0..=6 after truncating it.
    for day in ["7", "-1", "6.5e1"] {
        for strict in [false, true] {
            let error = chartjs::parse(&json(day), strict).err().unwrap_or_default();
            assert!(error.contains("isoWeekday"), "{day}: {error}");
        }
    }
    // The adapter truncates a fraction, and Chart.js ignores what is not a number; the
    // schema and strict mode take only whole days and booleans.
    for day in ["1.5", "-0.5", "\"1\""] {
        assert!(chartjs::parse(&json(day), false).is_ok(), "{day}");
        let error = chartjs::parse(&json(day), true).err().unwrap_or_default();
        assert!(error.contains("isoWeekday"), "{day}: {error}");
    }
    for day in ["1.0", "-0"] {
        assert!(chartjs::parse(&json(day), true).is_ok(), "{day}");
    }
    let half = week_labels(r#"{"unit":"week","isoWeekday":1.5}"#);
    assert_eq!(half, week_labels(r#"{"unit":"week","isoWeekday":1}"#));
    let text = week_labels(r#"{"unit":"week","isoWeekday":"1"}"#);
    assert_eq!(text, week_labels(r#"{"unit":"week"}"#));
}

#[test]
fn scatter_time_axes_tick_like_the_time_scale() {
    // Chart.js 4.6.2 picks days every 5 from Jan 3, turned to fit, as on a line chart.
    let labels = scatter_time(r#"{"type":"time"}"#);
    assert_eq!(labels.len(), 30, "{labels:?}");
    assert_eq!(labels[..4], ["Jan 3", "Jan 8", "Jan 13", "Jan 18"]);
    assert_eq!(labels.last().map(String::as_str), Some("May 27"));
    // A timeseries scale ticks on the data; reversed, the latest comes first.
    let labels = scatter_time(r#"{"type":"timeseries","reverse":true,"min":"2024-01-10"}"#);
    assert_eq!(labels, ["May 29", "Mar 11", "Feb 20", "Jan 10"]);
}

#[test]
fn scatter_time_y_axes_tick_like_the_time_scale() {
    // Chart.js 4.6.2: a day tick on each date from Sep 18 to Sep 25, bottom to top.
    let scene = scene(
        r#"{"type":"scatter","width":800,"height":400,
            "data":{"datasets":[{"label":"Observations","data":[
                {"x":"2026-09-17","y":"2026-09-18T00:00:00Z"},
                {"x":1790208000000,"y":1790294400000},{"x":"2026-09-21","y":"2026-09-24"}]}]},
            "options":{"scales":{"x":{"type":"time","time":{"unit":"day"}},
                "y":{"type":"time","time":{"unit":"day"}}}}}"#,
    );
    let mut left: Vec<(f64, String)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { x, y, content, .. } if *x < 60.0 => Some((*y, content.clone())),
            _ => None,
        })
        .collect();
    left.sort_by(|a, b| b.0.total_cmp(&a.0));
    let labels: Vec<&str> = left.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Sep 17", "Sep 18", "Sep 19", "Sep 20", "Sep 21", "Sep 22", "Sep 23", "Sep 24",
            "Sep 25"
        ]
    );
    assert_eq!(
        x_labels(&scene),
        [
            "Sep 17", "Sep 18", "Sep 19", "Sep 20", "Sep 21", "Sep 22", "Sep 23", "Sep 24"
        ]
    );
}

#[test]
fn scatter_time_y_axes_fit_the_labels_auto_skip_keeps() {
    // Many month ticks on a short y axis: the skipped labels take no room.
    let json = |y: &str, sample: &str| {
        format!(
            r#"{{"type":"scatter","width":800,"height":160,
                "data":{{"datasets":[{{"label":"a","data":[
                    {{"x":1,"y":"2024-02-01"}},{{"x":2,"y":"2024-12-31"}}]}}]}},
                "options":{{"plugins":{{"legend":{{"display":false}}}},
                    "scales":{{"y":{{"type":"time","time":{{"unit":"month",
                        "displayFormats":{{"month":"{y}"}}}}{sample}}}}}}}}}"#
        )
    };
    let spec = chartjs::parse(&json("%B", ""), true).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let layout = fulgur_chart::layout::scatter::compute_scatter_layout(&spec, &m);
    let kept = layout.y_temporal_ticks.len();
    assert!(kept < 12, "{kept}");
    let names: std::collections::BTreeSet<&str> = layout
        .y_temporal_ticks
        .iter()
        .map(|tick| tick.label.as_str())
        .collect();
    assert!(!names.contains("September"), "{names:?}");
    let widest = layout
        .y_temporal_ticks
        .iter()
        .map(|tick| m.width(&tick.label, 12.0))
        .fold(0.0_f32, f32::max);
    assert!((layout.y_label_width - f64::from(widest)).abs() < 1e-9);
    // `ticks.sampleSize: 1` measures only the first kept label.
    let spec = chartjs::parse(&json("%B", r#","ticks":{"sampleSize":1}"#), true).unwrap();
    let layout = fulgur_chart::layout::scatter::compute_scatter_layout(&spec, &m);
    let first = &layout.y_temporal_ticks[0].label;
    assert!(
        f64::from(m.width(first, 12.0)) < f64::from(widest),
        "{first}"
    );
    assert!((layout.y_label_width - f64::from(m.width(first, 12.0))).abs() < 1e-9);
}

#[test]
fn scatter_time_axes_read_the_chart_labels() {
    // Chart.js 4.6.2: a scatter chart's time scale reads `data.labels` too. They widen
    // the scale, and `ticks.source: "labels"` ticks on them.
    let json = |source: &str| {
        format!(
            r#"{{"type":"scatter","width":800,"height":400,
                "data":{{"labels":["2024-01-01","2024-03-01","2024-06-01","not a date"],
                    "datasets":[{{"label":"a","data":[
                        {{"x":"2024-02-01","y":1}},{{"x":"2024-04-01","y":3}}]}}]}},
                "options":{{"plugins":{{"legend":{{"display":false}}}},
                    "scales":{{"x":{{"type":"time","ticks":{{"source":"{source}"}}}}}}}}}}"#
        )
    };
    assert_eq!(
        x_labels(&scene(&json("labels"))),
        ["Jan 1", "Mar 1", "Jun 1"]
    );
    let auto = x_labels(&scene(&json("auto")));
    assert_eq!(auto.len(), 31, "{auto:?}");
    assert_eq!(auto[..3], ["Jan 1", "Jan 6", "Jan 11"]);
    assert_eq!(auto.last().map(String::as_str), Some("May 30"));
}

#[test]
fn reversed_scatter_time_axes_skip_labels_from_the_left() {
    // Chart.js 4.6.2 reverses the ticks before auto-skip: 40 days from Jan 1 keep
    // Feb 9, Jan 26 and Jan 12, left to right.
    let data: Vec<String> = (0..40)
        .map(|day| {
            format!(
                r#"{{"x":{},"y":{}}}"#,
                1_704_067_200_000_i64 + day * 86_400_000,
                day % 5
            )
        })
        .collect();
    let json = format!(
        r#"{{"type":"scatter","width":800,"height":400,
            "data":{{"datasets":[{{"label":"a","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},
                "scales":{{"x":{{"type":"time","reverse":true,"time":{{"unit":"day"}},
                    "ticks":{{"maxTicksLimit":3}}}}}}}}}}"#,
        data.join(",")
    );
    let scene = scene(&json);
    let mut labels: Vec<(f64, String)> = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text { x, content, .. } if content.contains(' ') => Some((*x, content.clone())),
            _ => None,
        })
        .collect();
    labels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let labels: Vec<&str> = labels.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(labels, ["Feb 9", "Jan 26", "Jan 12"]);
}

#[test]
fn reversed_scatter_time_y_axes_skip_labels_from_the_top() {
    // Chart.js 4.6.2: 40 days from Jan 1 on a reversed y axis keep every other day from
    // Feb 9 down, so Jan 2 is the last.
    let data: Vec<String> = (0..40)
        .map(|day| {
            format!(
                r#"{{"y":{},"x":{}}}"#,
                1_704_067_200_000_i64 + day * 86_400_000,
                day % 5
            )
        })
        .collect();
    let json = format!(
        r#"{{"type":"scatter","width":800,"height":400,
            "data":{{"datasets":[{{"label":"a","data":[{}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},
                "scales":{{"y":{{"type":"time","reverse":true,"time":{{"unit":"day"}}}}}}}}}}"#,
        data.join(",")
    );
    let spec = chartjs::parse(&json, true).unwrap();
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let layout = fulgur_chart::layout::scatter::compute_scatter_layout(&spec, &m);
    let labels: Vec<&str> = layout
        .y_temporal_ticks
        .iter()
        .map(|tick| tick.label.as_str())
        .collect();
    assert_eq!(labels.len(), 20, "{labels:?}");
    assert_eq!(labels.first(), Some(&"Jan 2"));
    assert_eq!(labels.last(), Some(&"Feb 9"));
}
