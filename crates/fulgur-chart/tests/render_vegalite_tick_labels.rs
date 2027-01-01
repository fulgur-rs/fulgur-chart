//! Tick labels of continuous Vega-Lite x axes: which ones show (`labelOverlap`), how the
//! outer ones line up (`labelFlush`), and the ticks they belong to. Expected labels are the
//! ones Vega-Lite 6.5 draws.

#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::{chart_size, override_output_size};
use fulgur_chart::model::build_model;
use fulgur_chart::render::render_chart;
use fulgur_chart::text::TextMeasurer;

const MONTHS: &str = r#""data":{"values":[
    {"t":"2024-01-01","v":1},{"t":"2024-02-01","v":2},{"t":"2024-07-01","v":3},
    {"t":"2024-12-01","v":4}]}"#;
const T: &str = r#""x":{"field":"t","type":"temporal"}"#;
const V: &str = r#""y":{"field":"v","type":"quantitative"}"#;

fn svg(json: &str) -> String {
    render_chart(&vegalite::parse(json, true).unwrap_or_else(|error| panic!("{error}: {json}")))
}

/// `(content, text-anchor)` of the labels below the plot, in drawing order.
fn x_labels(svg: &str) -> Vec<(String, String)> {
    let texts: Vec<(f64, String, String)> = svg
        .split("<text ")
        .skip(1)
        .filter(|text| !text.contains(r#"font-weight="bold""#))
        .map(|text| {
            let attribute = |name: &str| {
                let rest = text.split_once(&format!("{name}=\"")).unwrap().1;
                rest.split_once('"').unwrap().0.to_owned()
            };
            let rest = text.split_once('>').unwrap().1;
            let content = rest.split_once('<').unwrap().0.to_owned();
            (
                attribute(" y").parse().unwrap(),
                content,
                attribute("text-anchor"),
            )
        })
        .collect();
    let bottom = texts.iter().fold(f64::MIN, |y, text| y.max(text.0));
    texts
        .into_iter()
        .filter(|(y, _, _)| *y == bottom)
        .map(|(_, content, anchor)| (content, anchor))
        .collect()
}

fn contents(labels: &[(String, String)]) -> Vec<&str> {
    labels.iter().map(|(content, _)| content.as_str()).collect()
}

#[test]
fn months_show_every_other_label() {
    for mark in ["line", "area", "point", "tick", "rule"] {
        let svg = svg(&format!(
            r#"{{{MONTHS},"mark":"{mark}","encoding":{{{T},{V}}}}}"#
        ));
        let labels = x_labels(&svg);
        assert_eq!(
            contents(&labels),
            ["2024", "March", "May", "July", "September", "November"],
            "{mark}"
        );
        // The first tick sits on the start of the axis, the last shown one inside it.
        assert_eq!(labels[0].1, "start", "{mark}");
        assert!(labels[1..].iter().all(|(_, anchor)| anchor == "middle"));
    }
}

#[test]
fn hidden_labels_keep_their_ticks_and_grid_lines() {
    let svg = svg(&format!(
        r#"{{{MONTHS},"mark":"line","encoding":{{{T},{V}}}}}"#
    ));
    let vertical = svg
        .split("<line ")
        .skip(1)
        .filter(|line| {
            let attribute = |name: &str| {
                let rest = line.split_once(&format!("{name}=\"")).unwrap().1;
                rest.split_once('"').unwrap().0
            };
            attribute("x1") == attribute("x2")
        })
        .count();
    // 12 months with a grid line and a tick each, and the y axis line.
    assert_eq!(vertical, 25);
}

#[test]
fn two_day_ticks_count_from_the_first_of_the_month() {
    let svg = svg(&format!(
        r#"{{"width":500,"data":{{"values":[{{"t":"2024-01-01","v":1}},{{"t":"2024-01-28","v":2}}]}},
            "mark":"line","encoding":{{{T},{V}}}}}"#
    ));
    assert_eq!(
        contents(&x_labels(&svg)),
        [
            "2024", "Fri 05", "Tue 09", "Sat 13", "Wed 17", "Jan 21", "Thu 25"
        ]
    );
}

#[test]
fn quantitative_labels_stay_inside_the_axis() {
    let y = r#""y":{"field":"c","type":"nominal"}"#;
    for mark in ["bar", "point", "boxplot"] {
        let svg = svg(&format!(
            r#"{{"data":{{"values":[{{"v":0,"c":"a"}},{{"v":100,"c":"b"}}]}},"mark":"{mark}",
                "encoding":{{"x":{{"field":"v","type":"quantitative"}},{y}}}}}"#
        ));
        let labels = x_labels(&svg);
        let expected: Vec<String> = (0..=10).map(|tick| (tick * 10).to_string()).collect();
        assert_eq!(contents(&labels), expected, "{mark}");
        assert_eq!(labels[0], ("0".to_owned(), "start".to_owned()), "{mark}");
        assert_eq!(
            labels[labels.len() - 1],
            ("100".to_owned(), "end".to_owned()),
            "{mark}"
        );
    }
}

#[test]
fn discrete_time_units_hide_labels_but_no_ticks() {
    let values: Vec<String> = (1..=28)
        .map(|day| format!(r#"{{"t":"2024-01-{day:02}","v":1}}"#))
        .collect();
    let svg = svg(&format!(
        r#"{{"width":200,"data":{{"values":[{}]}},"mark":"bar","encoding":{{
            "x":{{"timeUnit":"yearmonthdate","field":"t","type":"ordinal"}},{V}}}}}"#,
        values.join(",")
    ));
    assert_eq!(contents(&x_labels(&svg)), ["Jan 01, 2024", "Jan 28, 2024"]);
}

/// The label at the end of the axis is centred on its band, half of it past the plot.
#[test]
fn composed_views_leave_room_for_the_last_time_unit_label() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let values: Vec<String> = (1..=30)
        .map(|day| format!(r#"{{"t":"2024-01-{day:02}","v":{day}}}"#))
        .collect();
    let x = r#""x":{"timeUnit":"yearmonthdate","field":"t","type":"ordinal"}"#;
    for mark in ["bar", "line", "area"] {
        let view = format!(r#"{{"width":200,"mark":"{mark}","encoding":{{{x},{V}}}}}"#);
        let layer = view.replace(r#""width":200,"#, "");
        for views in [
            format!(r#""width":200,"layer":[{layer},{layer}]"#),
            format!(r#""hconcat":[{view}]"#),
            format!(r#""vconcat":[{view},{view}]"#),
        ] {
            let spec = format!(r#"{{"data":{{"values":[{}]}},{views}}}"#, values.join(","));
            let svg = svg(&spec);
            let attribute = |text: &str, name: &str| -> f64 {
                let rest = text.split_once(&format!("{name}=\"")).unwrap().1;
                rest.split_once('"').unwrap().0.parse().unwrap()
            };
            let width = attribute(&svg, "width");
            let last = svg
                .split("<text ")
                .find(|text| text.contains(">Jan 30, 2024<"))
                .unwrap_or_else(|| panic!("{mark}: {views}"));
            let half = f64::from(measurer.width("Jan 30, 2024", 10.0)) / 2.0;
            let end = attribute(last, "x") + half;
            assert!(end <= width, "{mark}: {end} > {width} in {views}");
        }
    }
}

#[test]
fn bars_over_time_do_not_write_labels_over_each_other() {
    let svg = svg(
        r#"{"width":100,"data":{"values":[{"t":"2024-01-05","v":1},{"t":"2024-02-05","v":2},
            {"t":"2024-03-05","v":1},{"t":"2024-04-05","v":2},{"t":"2024-05-05","v":1}]},
            "mark":"bar","encoding":{
            "x":{"timeUnit":"yearmonth","field":"t","type":"temporal"},
            "y":{"field":"v","type":"quantitative"}}}"#,
    );
    let labels = x_labels(&svg);
    // The first and the last: Vega never leaves fewer than two.
    assert_eq!(labels.len(), 2, "{labels:?}");
}

/// `days` bars in two colors, as the members of a unit spec.
fn colored_days(days: usize) -> (String, String) {
    let values: Vec<String> = (1..=days)
        .map(|day| {
            let color = if day % 2 == 0 { "a" } else { "b" };
            format!(r#"{{"t":"2024-01-{day:02}","v":{day},"c":"{color}"}}"#)
        })
        .collect();
    (
        format!(r#""data":{{"values":[{}]}}"#, values.join(",")),
        format!(
            r#""mark":"bar","encoding":{{
            "x":{{"timeUnit":"yearmonthdate","field":"t","type":"ordinal"}},{V},
            "color":{{"field":"c","type":"nominal"}}}}"#
        ),
    )
}

#[test]
fn hidden_labels_leave_the_view_beside_a_legend_its_size() {
    for (days, width) in [(30, 200.0), (2, 60.0), (12, 300.0)] {
        let (data, unit) = colored_days(days);
        let spec = vegalite::parse(&format!(r#"{{{data},"width":{width},{unit}}}"#), true).unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let area = build_model(&spec, &measurer).geometry.unwrap().plot_area;
        let drawn = area.w * chart_size(&spec, &measurer).width;
        assert!((drawn - width).abs() < 1e-3, "{days} days: {drawn}");
    }
}

/// Labels that show or hide with the width must not push the legend off a given canvas.
#[test]
fn a_layer_of_a_given_width_keeps_its_legend_on_the_canvas() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for days in [12, 20, 30] {
        let (data, unit) = colored_days(days);
        let spec = vegalite::parse(&format!(r#"{{{data},"layer":[{{{unit}}}]}}"#), true).unwrap();
        for width in (200..420).step_by(4).map(f64::from) {
            let mut spec = spec.clone();
            override_output_size(&mut spec, Some(width), Some(220.0));
            let svg = render_chart(&spec);
            let label = svg
                .split("<text ")
                .find(|text| text.contains(">a<"))
                .unwrap();
            let x = label
                .split_once("x=\"")
                .unwrap()
                .1
                .split_once('"')
                .unwrap()
                .0;
            let end = x.parse::<f64>().unwrap() + f64::from(measurer.width("a", 10.0));
            assert!(end <= width, "{days} days, {width} wide: {end}");
        }
    }
}

/// The labels of the y axis, bottom to top.
fn y_labels(svg: &str) -> Vec<String> {
    svg.split("<text ")
        .skip(1)
        .filter(|text| text.contains(r#"text-anchor="end""#))
        .map(|text| {
            let rest = text.split_once('>').unwrap().1;
            rest.split_once('<').unwrap().0.to_owned()
        })
        .collect()
}

/// The y labels of a 100 px high view spanning `low` to `high`.
fn number_labels(low: f64, high: f64, axis: &str) -> Vec<String> {
    let mut labels = y_labels(&svg(&format!(
        r#"{{"width":100,"height":100,"data":{{"values":[{{"t":"2024-01-01","v":{low}}},{{"t":"2024-01-02","v":{high}}}]}},
            "mark":"point","encoding":{{{T},"y":{{"field":"v","type":"quantitative"{axis}}}}}}}"#
    )));
    // The last label of the time axis ends at its tick.
    labels.retain(|label| label != "Tue 02");
    labels
}

#[test]
fn numbers_have_separators_and_the_decimals_of_their_step() {
    assert_eq!(number_labels(0.0, 2500.0, ""), ["0", "1,000", "2,000"]);
    assert_eq!(number_labels(0.0, 2.6, ""), ["0", "1", "2"]);
    assert_eq!(number_labels(0.0, 1.0, ""), ["0.0", "0.5", "1.0"]);
    assert_eq!(
        number_labels(-1500.0, 2500.0, ""),
        ["\u{2212}1,000", "0", "1,000", "2,000"]
    );
}

#[test]
fn formats_without_a_precision_take_it_from_the_step() {
    let labels = |high: f64, format: &str| {
        number_labels(0.0, high, &format!(r#","axis":{{"format":"{format}"}}"#))
    };
    assert_eq!(labels(1.0, "%"), ["0%", "50%", "100%"]);
    assert_eq!(labels(10_000.0, "s"), ["0k", "5k", "10k"]);
    assert_eq!(labels(10_000.0, "$,f"), ["$0", "$5,000", "$10,000"]);
    assert_eq!(labels(10_000.0, "e"), ["0e+0", "5e+3", "1e+4"]);
    assert_eq!(labels(1.0, ".2f"), ["0.00", "0.50", "1.00"]);
}

#[test]
fn normalized_stacks_are_labelled_in_percent() {
    let chart = |stack: &str| {
        y_labels(&svg(&format!(
            r#"{{"height":100,"data":{{"values":[{{"c":"a","k":"p","v":1}},{{"c":"a","k":"q","v":3}}]}},
                "mark":"bar","encoding":{{"x":{{"field":"c","type":"nominal"}},
                "y":{{"field":"v","type":"quantitative","stack":"normalize"{stack}}},
                "color":{{"field":"k","type":"nominal"}}}}}}"#
        )))
    };
    // The x label is turned around its end, too.
    let percents = |labels: Vec<String>| -> Vec<String> {
        labels.into_iter().filter(|label| label != "a").collect()
    };
    assert_eq!(percents(chart("")), ["0%", "50%", "100%"]);
    assert_eq!(
        percents(chart(r#","axis":{"format":".1f"}"#)),
        ["0.0", "0.5", "1.0"]
    );
}

#[test]
fn layers_share_the_percent_labels_of_a_normalized_stack() {
    let bar = r#"{"mark":"bar","encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"v","type":"quantitative","stack":"normalize"},
        "color":{"field":"k","type":"nominal"}}}"#;
    let line = r#"{"mark":"line","encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"s","type":"quantitative","aggregate":"mean"}}}"#;
    for layers in [format!("{bar},{line}"), format!("{line},{bar}")] {
        let labels = y_labels(&svg(&format!(
            r#"{{"height":100,"layer":[{layers}],"data":{{"values":[
                {{"c":"a","k":"p","v":1,"s":0.2}},{{"c":"a","k":"q","v":3,"s":0.2}},
                {{"c":"b","k":"p","v":1,"s":0.4}},{{"c":"b","k":"q","v":1,"s":0.4}}]}}}}"#
        )));
        for label in ["0%", "50%", "100%"] {
            assert!(labels.iter().any(|text| text == label), "{labels:?}");
        }
        assert!(!labels.iter().any(|text| text == "0.5"), "{labels:?}");
    }
}

#[test]
fn layers_with_their_own_axes_keep_plain_numbers() {
    let encoding = |y: &str| {
        format!(
            r#""encoding":{{"x":{{"field":"c","type":"nominal"}},"y":{{{y}}},"color":{{"field":"k","type":"nominal"}}}}"#
        )
    };
    let bar = format!(
        r#"{{"mark":"bar",{}}}"#,
        encoding(r#""field":"v","type":"quantitative","stack":"normalize""#)
    );
    let point = format!(
        r#"{{"mark":"point",{}}}"#,
        encoding(r#""field":"s","type":"quantitative""#)
    );
    let split = r#""resolve":{"axis":{"y":"independent"}}"#;
    for (views, own_axes) in [
        (format!(r#""layer":[{point},{bar}],{split}"#), true),
        (
            format!(r#""layer":[{point},{{"layer":[{point},{bar}],{split}}}]"#),
            true,
        ),
        (
            format!(r#""layer":[{point},{{"layer":[{point},{bar}]}}]"#),
            false,
        ),
    ] {
        let svg = svg(&format!(
            r#"{{"height":100,{views},"data":{{"values":[
                {{"c":"a","k":"p","v":1,"s":0.2}},{{"c":"a","k":"q","v":3,"s":0.4}}]}}}}"#
        ));
        assert!(svg.contains(">50%<"), "{views}");
        assert_eq!(svg.contains(">0.5<"), own_axes, "{views}");
    }
}
