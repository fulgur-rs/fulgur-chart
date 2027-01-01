//! Vega-Lite point, circle and square marks on nominal, ordinal and temporal positions.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, ScaleKind};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn spec(mark: &str, x: &str, y: &str) -> String {
    format!(
        r#"{{"data":{{"values":[
            {{"c":"b","v":3,"d":"2024-01-01"}},
            {{"c":"a","v":1,"d":"2024-02-01"}},
            {{"c":"c","v":4,"d":"2024-03-01"}},
            {{"c":"a","v":2,"d":"2024-04-01"}}]}},
          "mark":"{mark}","encoding":{{"x":{x},"y":{y}}}}}"#
    )
}

const NOMINAL: &str = r#"{"field":"c","type":"nominal"}"#;
const QUANT: &str = r#"{"field":"v","type":"quantitative"}"#;

#[test]
fn nominal_y_positions_points_on_a_point_scale() {
    for mark in ["point", "circle", "square"] {
        let chart = parse_both(&spec(mark, QUANT, NOMINAL));
        // Index 0 sits at the bottom of the scatter layout, so the first category
        // ("a") takes the top index, as Vega-Lite draws it first from the top.
        assert_eq!(chart.y_axis.ticks.point_labels, ["c", "b", "a"], "{mark}");
        assert!(!chart.y_axis.grid.display, "{mark}");
        assert!(!chart.y_axis.begin_at_zero, "{mark}");
        let ys: Vec<f64> = chart
            .series
            .iter()
            .flat_map(|s| s.points.iter().map(|p| p.y))
            .collect();
        assert_eq!(ys, [1.0, 2.0, 0.0, 2.0], "{mark}");
        assert!(chart.x_axis.ticks.point_labels.is_empty());
    }
}

#[test]
fn nominal_x_labels_are_drawn_and_sort_is_respected() {
    let x = r#"{"field":"c","type":"ordinal","sort":"descending"}"#;
    let chart = parse_both(&spec("point", x, QUANT));
    assert_eq!(chart.x_axis.ticks.point_labels, ["c", "b", "a"]);
    let xs: Vec<f64> = chart.series[0].points.iter().map(|p| p.x).collect();
    assert_eq!(xs, [1.0, 2.0, 0.0, 2.0]);

    let svg = render_chart(&chart);
    for label in [">a<", ">b<", ">c<"] {
        assert!(svg.contains(label), "missing {label} in {svg}");
    }
}

#[test]
fn temporal_x_uses_a_time_scale() {
    let x = r#"{"field":"d","type":"temporal"}"#;
    let chart = parse_both(&spec("circle", x, QUANT));
    assert_eq!(chart.x_axis.scale_kind, ScaleKind::Time);
    assert!(chart.x_axis.time.is_some());
    let first = chart.series[0].points[0].x;
    assert_eq!(first, 1_704_067_200_000.0);
    render_chart(&chart);
}

#[test]
fn the_same_field_on_both_channels_maps_each_channel() {
    let chart = parse_both(&spec("point", NOMINAL, NOMINAL));
    let points: Vec<(f64, f64)> = chart.series[0].points.iter().map(|p| (p.x, p.y)).collect();
    assert_eq!(points, [(1.0, 1.0), (0.0, 2.0), (2.0, 0.0), (0.0, 2.0)]);
}

#[test]
fn a_color_on_the_position_field_keeps_its_categories() {
    let json = r#"{"data":{"values":[{"c":"b","v":3},{"c":"a","v":1}]},"mark":"point",
        "encoding":{"x":{"field":"v","type":"quantitative"},
                    "y":{"field":"c","type":"nominal"},
                    "color":{"field":"c","type":"nominal"}}}"#;
    let chart = parse_both(json);
    let names: Vec<&str> = chart.series.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(chart.y_axis.ticks.point_labels, ["b", "a"]);
}

#[test]
fn quantitative_positions_are_unchanged() {
    let chart = parse_both(&spec("point", QUANT, QUANT));
    assert!(chart.x_axis.ticks.point_labels.is_empty());
    assert!(chart.y_axis.ticks.point_labels.is_empty());
    assert_eq!(chart.x_axis.scale_kind, ScaleKind::Linear);
}

#[test]
fn text_marks_take_discrete_positions_and_keep_their_text() {
    let json = r#"{"data":{"values":[{"c":"b","v":3},{"c":"a","v":1}]},"mark":"text",
        "encoding":{"x":{"field":"c","type":"nominal"},
                    "y":{"field":"v","type":"quantitative"},
                    "text":{"field":"c"}}}"#;
    let chart = parse_both(json);
    assert_eq!(chart.x_axis.ticks.point_labels, ["a", "b"]);
    let svg = render_chart(&chart);
    // Axis labels plus the text marks: each category is drawn twice.
    for label in [">a<", ">b<"] {
        assert_eq!(svg.matches(label).count(), 2, "{label} in {svg}");
    }
}

/// The `x` attribute of the last `<text>` element drawing `content` (marks follow the axes).
fn text_x(svg: &str, content: &str) -> f64 {
    let end = svg
        .rfind(&format!(">{content}</text>"))
        .unwrap_or_else(|| panic!("no {content} in {svg}"));
    let start = svg[..end].rfind("<text").unwrap();
    let tag = &svg[start..end];
    let x = tag.find(" x=\"").unwrap() + 4;
    tag[x..x + tag[x..].find('"').unwrap()].parse().unwrap()
}

#[test]
fn bar_text_layers_put_labels_on_the_category_centers() {
    // The middle of a vertical axis label lies 0.3 em left of its baseline. The axis is drawn
    // half a pixel to the right.
    let half_line = 10.0 * 0.3 - 0.5;
    let json = r#"{"data":{"values":[{"c":"a","v":28},{"c":"b","v":55},{"c":"z","v":43}]},
        "encoding":{"x":{"field":"c","type":"nominal"},"y":{"field":"v","type":"quantitative"}},
        "layer":[{"mark":"bar"},
                 {"mark":{"type":"text","baseline":"bottom","dy":-3},
                  "encoding":{"text":{"field":"v","type":"quantitative"}}}]}"#;
    serde_json::from_str::<VegaLiteSpec>(json).unwrap();
    let chart = vegalite::parse(json, true).unwrap();
    let svg = render_chart(&chart);
    for (label, tick) in [("28", "a"), ("55", "b"), ("43", "z")] {
        let (label_x, tick_x) = (text_x(&svg, label), text_x(&svg, tick) - half_line);
        assert!(
            (label_x - tick_x).abs() < 0.01,
            "{label} at {label_x}, {tick} at {tick_x}"
        );
    }
}

#[test]
fn point_scale_categories_respect_the_input_limits() {
    let json = spec("point", NOMINAL, QUANT);
    let few = fulgur_chart::guard::InputLimits {
        max_categories: 2,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(&json, true, &few).unwrap_err();
    assert!(error.contains("max_categories"), "{error}");

    let short = fulgur_chart::guard::InputLimits {
        max_label_bytes: 0,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(&json, true, &short).unwrap_err();
    assert!(error.contains("max_label_bytes"), "{error}");

    // The IR guard checks the axis labels too, for specs built without the parser.
    let chart = parse_both(&json);
    let error = fulgur_chart::guard::validate_spec(&chart, &few).unwrap_err();
    assert!(error.contains("max_categories"), "{error}");
    let error = fulgur_chart::guard::validate_spec(&chart, &short).unwrap_err();
    assert!(error.contains("max_label_bytes"), "{error}");
}

#[test]
fn many_unique_categories_index_quickly() {
    let rows: Vec<String> = (0..20_000)
        .map(|index| format!(r#"{{"c":"k{index}","v":{index}}}"#))
        .collect();
    let json = format!(
        r#"{{"data":{{"values":[{}]}},"mark":"point","encoding":{{"x":{NOMINAL},"y":{QUANT}}}}}"#,
        rows.join(",")
    );
    let chart = vegalite::parse(&json, true).unwrap();
    assert_eq!(chart.x_axis.ticks.point_labels.len(), 20_000);
}

#[test]
fn temporal_points_and_text_share_a_lines_time_scale() {
    let x = r#"{"field":"d","type":"temporal"}"#;
    let json = format!(
        r#"{{"data":{{"values":[{{"d":"2024-01-01","v":3}},{{"d":"2024-02-01","v":1}},{{"d":"2024-03-01","v":4}}]}},
          "layer":[
            {{"mark":"line","encoding":{{"x":{x},"y":{QUANT}}}}},
            {{"mark":"point","encoding":{{"x":{x},"y":{QUANT}}}}},
            {{"mark":"text","encoding":{{"x":{x},"y":{QUANT},"text":{{"field":"v"}}}}}}]}}"#
    );
    let chart = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
    let svg = render_chart(&chart);
    let line = svg
        .split("<polyline points=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("line");
    for point in line.split(' ') {
        let (cx, cy) = point.split_once(',').unwrap();
        assert!(
            svg.contains(&format!(r#"<circle cx="{cx}" cy="{cy}""#)),
            "no point at {point}: {svg}"
        );
        assert!(
            svg.contains(&format!(r#"<text x="{cx}" y="{cy}""#)),
            "no label at {point}"
        );
    }
}

#[test]
fn shared_point_domains_respect_max_categories() {
    let leaf = |values: &str| {
        format!(
            r#"{{"data":{{"values":{values}}},"mark":"point","encoding":{{"x":{NOMINAL},"y":{QUANT}}}}}"#
        )
    };
    let json = format!(
        r#"{{"layer":[{},{}]}}"#,
        leaf(r#"[{"c":"a","v":1},{"c":"b","v":2}]"#),
        leaf(r#"[{"c":"b","v":1},{"c":"c","v":2}]"#)
    );
    let chart = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
    let two = fulgur_chart::guard::InputLimits {
        max_categories: 2,
        ..Default::default()
    };
    let error = fulgur_chart::guard::validate_spec(&chart, &two).unwrap_err();
    assert!(error.contains("max_categories"), "{error}");
    fulgur_chart::guard::validate_spec(&chart, &Default::default()).unwrap();
}

#[test]
fn the_parser_bounds_a_shared_domain_before_copying_it() {
    let leaf = |values: &str| {
        format!(
            r#"{{"data":{{"values":{values}}},"mark":"point","encoding":{{"x":{NOMINAL},"y":{QUANT}}}}}"#
        )
    };
    let json = format!(
        r#"{{"layer":[{},{}]}}"#,
        leaf(r#"[{"c":"a","v":1},{"c":"b","v":2}]"#),
        leaf(r#"[{"c":"c","v":1},{"c":"d","v":2}]"#)
    );
    let two = fulgur_chart::guard::InputLimits {
        max_categories: 3,
        ..Default::default()
    };
    // Each leaf has 2 categories; their shared union has 4.
    let error = vegalite::parse_with_limits(&json, true, &two).unwrap_err();
    assert!(error.contains("max_categories"), "{error}");
}

#[test]
fn shared_colors_are_capped_by_max_series_not_max_categories() {
    let leaf = |color: &str| {
        format!(
            r#"{{"data":{{"values":[{{"x":1,"y":1,"c":"{color}"}}]}},"mark":"text",
                "encoding":{{"x":{{"field":"x","type":"quantitative"}},
                             "y":{{"field":"y","type":"quantitative"}},"text":{{"field":"c"}},
                             "color":{{"field":"c","type":"nominal"}}}}}}"#
        )
    };
    let json = format!(r#"{{"layer":[{},{}]}}"#, leaf("A"), leaf("B"));
    let limits = fulgur_chart::guard::InputLimits {
        max_categories: 1,
        max_series: 2,
        ..Default::default()
    };
    vegalite::parse_with_limits(&json, true, &limits).unwrap();
    let one_series = fulgur_chart::guard::InputLimits {
        max_series: 1,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(&json, true, &one_series).unwrap_err();
    assert!(error.contains("max_series"), "{error}");
}
