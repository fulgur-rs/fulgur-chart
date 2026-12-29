//! Vega-Lite `encoding.detail` on line, area and trail marks.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, Color, LegendPos};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const ROWS: &str = r#"[{"x":"A","y":1,"s":"p","c":"u"},{"x":"B","y":3,"s":"p","c":"u"},
    {"x":"C","y":2,"s":"p","c":"u"},{"x":"A","y":2,"s":"q","c":"v"},
    {"x":"B","y":1,"s":"q","c":"v"},{"x":"C","y":4,"s":"q","c":"v"}]"#;

const BLUE: Color = Color {
    r: 0x4c,
    g: 0x78,
    b: 0xa8,
    a: 1.0,
};

fn spec(mark: &str, x_type: &str, extra: &str) -> String {
    format!(
        r#"{{"data":{{"values":{ROWS}}},"mark":{mark},"encoding":{{
            "x":{{"field":"x","type":"{x_type}"}},"y":{{"field":"y","type":"quantitative"}},
            "detail":{{"field":"s","type":"nominal"}}{extra}}}}}"#
    )
}

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

/// The start of each line, or each trail outline, in the drawing.
fn paths(json: &str, paint: &str) -> Vec<String> {
    let svg = render_chart(&parse_both(json));
    svg.split("<p")
        .skip(1)
        .filter(|path| path[..path.find('>').unwrap_or(0)].contains(paint))
        .map(|path| path.split('"').nth(1).unwrap_or_default().to_owned())
        .collect()
}

/// The groups of the vertices of the only series of `json`, with their values.
fn groups(json: &str) -> Vec<(usize, f64)> {
    let parsed = parse_both(json);
    assert_eq!(parsed.series.len(), 1, "{json}");
    let series = &parsed.series[0];
    let style = series.line_style.as_deref().expect("line style");
    let groups = style.path_groups.iter().copied();
    groups.zip(series.values.iter().copied()).collect()
}

fn rgb(color: Color) -> (u8, u8, u8) {
    (color.r, color.g, color.b)
}

#[test]
fn detail_draws_a_path_per_group_in_one_color_without_a_legend() {
    let blue = "#4c78a8";
    for x_type in ["nominal", "temporal"] {
        let dated = ROWS
            .replace(r#""x":"A""#, r#""x":"2020-01-01""#)
            .replace(r#""x":"B""#, r#""x":"2020-01-02""#)
            .replace(r#""x":"C""#, r#""x":"2020-01-03""#);
        let rows = if x_type == "temporal" { &dated } else { ROWS };
        for mark in ["line", "trail"] {
            let json = spec(&format!("{mark:?}"), x_type, "").replace(ROWS, rows);
            assert_eq!(parse_both(&json).legend, LegendPos::None, "{mark}");
            assert_eq!(paths(&json, blue).len(), 2, "{mark} {x_type}");
            assert_eq!(
                groups(&json),
                [(0, 1.0), (0, 3.0), (0, 2.0), (1, 2.0), (1, 1.0), (1, 4.0)]
            );
        }
    }
}

#[test]
fn detail_splits_a_stacked_area() {
    let parsed = parse_both(&spec(r#""area""#, "nominal", ""));
    assert_eq!(parsed.series.len(), 2);
    assert_eq!(parsed.legend, LegendPos::None);
    for series in &parsed.series {
        for color in series.fill.iter().chain(&series.stroke) {
            assert_eq!(rgb(*color), rgb(BLUE));
        }
    }
}

#[test]
fn the_mark_color_colors_every_group() {
    let json = spec(r#"{"type":"line","color":"red"}"#, "nominal", "");
    assert_eq!(paths(&json, "#ff0000").len(), 2);
}

#[test]
fn detail_groups_aggregation() {
    let json = spec(r#""line""#, "nominal", "").replace(
        r#""y":{"field":"y","type":"quantitative"}"#,
        r#""y":{"field":"y","type":"quantitative","aggregate":"sum"}"#,
    );
    let twice = json.replace(
        r#""values":["#,
        r#""values":[{"x":"A","y":5,"s":"p","c":"u"},"#,
    );
    assert_eq!(groups(&twice)[..3], [(0, 6.0), (0, 3.0), (0, 2.0)]);
    assert_eq!(groups(&twice).len(), 6);
}

#[test]
fn detail_divides_the_lines_of_a_color() {
    // Both colors have two paths, which begin in the order of the data.
    let rows = r#"[{"x":"A","y":1,"s":"p","c":"u"},{"x":"B","y":3,"s":"q","c":"v"},
        {"x":"B","y":2,"s":"p","c":"u"},{"x":"A","y":2,"s":"q","c":"u"},
        {"x":"A","y":7,"s":"q","c":"v"},{"x":"B","y":4,"s":"q","c":"u"},
        {"x":"A","y":5,"s":"p","c":"v"},{"x":"B","y":6,"s":"p","c":"v"}]"#;
    let color = r#","color":{"field":"c","type":"nominal"}"#;
    let json = spec(r#""line""#, "nominal", color).replace(ROWS, rows);
    let parsed = parse_both(&json);
    let values: Vec<_> = parsed.series.iter().map(|s| s.values.clone()).collect();
    assert_eq!(values, [[1.0, 2.0, 2.0, 4.0], [7.0, 3.0, 5.0, 6.0]]);
    assert_eq!(parsed.legend, LegendPos::Right);
    assert_eq!(paths(&json, r##"stroke="#4c78a8""##).len(), 2);
    assert_eq!(paths(&json, r##"stroke="#f58518""##).len(), 2);
}

#[test]
fn several_details_make_a_path_per_combination() {
    let json = spec(r#""line""#, "nominal", "").replace(
        r#""detail":{"field":"s","type":"nominal"}"#,
        r#""detail":[{"field":"s","type":"nominal"},{"field":"y","type":"quantitative"}]"#,
    );
    let groups: Vec<_> = groups(&json).into_iter().map(|(group, _)| group).collect();
    assert_eq!(groups, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn each_group_follows_the_order_channel() {
    let json = spec(
        r#""line""#,
        "nominal",
        r#","order":{"field":"y","type":"quantitative"}"#,
    );
    assert_eq!(
        groups(&json),
        [(0, 1.0), (0, 2.0), (0, 3.0), (1, 1.0), (1, 2.0), (1, 4.0)]
    );
}

#[test]
fn detail_works_in_layers_on_a_shared_domain() {
    // The second layer puts a category first, which moves the vertices of both groups.
    let json = format!(
        r#"{{"layer":[{{"data":{{"values":{ROWS}}},"mark":"line","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
            "detail":{{"field":"s","type":"nominal"}},"color":{{"value":"red"}}}}}},
            {{"data":{{"values":[{{"x":"0","y":3,"c":"u"}},{{"x":"B","y":1,"c":"v"}}]}},
            "mark":"point","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal"}}}}}}]}}"#
    );
    let lines = paths(&json, "#ff0000");
    assert_eq!(lines.len(), 2, "{lines:?}");
    for line in &lines {
        let mut xs = line
            .split_whitespace()
            .filter_map(|point| point.split(',').next()?.parse::<f64>().ok());
        let first = xs.next().expect("a vertex");
        let rest: Vec<f64> = xs.collect();
        assert_eq!(rest.len(), 2, "{line}");
        assert!(first < rest[0] && rest[0] < rest[1], "{line}");
    }
    let areas = json.replace(r#""mark":"line""#, r#""mark":"area""#);
    for strict in [false, true] {
        let error = vegalite::parse(&areas, strict).expect_err(&areas);
        assert!(
            error.contains("encoding.detail of area marks is not supported in layered"),
            "{error}"
        );
    }
}

#[test]
fn stroke_dashes_and_details_go_together() {
    let json = spec(
        r#""line""#,
        "nominal",
        r#","strokeDash":{"field":"c","type":"nominal"}"#,
    )
    .replace(
        r#""detail":{"field":"s","type":"nominal"}"#,
        r#""detail":{"field":"y","type":"nominal"}"#,
    );
    let parsed = parse_both(&json);
    assert_eq!(parsed.series.len(), 2);
    for series in &parsed.series {
        let style = series.line_style.as_deref().expect("line style");
        assert_eq!(style.path_groups, [0, 1, 2]);
    }
}

#[test]
fn unsupported_detail_combinations_are_rejected() {
    let with_color = spec(
        r#""area""#,
        "nominal",
        r#","color":{"field":"c","type":"nominal"}"#,
    );
    let unknown = spec(r#""line""#, "nominal", "").replace(
        r#""detail":{"field":"s","type":"nominal"}"#,
        r#""detail":{"field":"nope","type":"nominal"}"#,
    );
    for (json, message) in [
        (
            with_color,
            "encoding.detail with a color field is not supported for area marks yet",
        ),
        (unknown, "encoding.detail.field nope is not in the data"),
    ] {
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(message), "{error}");
        }
    }
    let bad_type = spec(r#""line""#, "nominal", "").replace(
        r#""detail":{"field":"s","type":"nominal"}"#,
        r#""detail":{"field":"s","type":"geojson"}"#,
    );
    assert!(serde_json::from_str::<VegaLiteSpec>(&bad_type).is_err());
    for strict in [false, true] {
        assert!(vegalite::parse(&bad_type, strict).is_err());
    }
    let extra_key = spec(r#""line""#, "nominal", "").replace(
        r#""detail":{"field":"s","type":"nominal"}"#,
        r#""detail":{"field":"s","type":"nominal","bin":true}"#,
    );
    assert!(serde_json::from_str::<VegaLiteSpec>(&extra_key).is_err());
    assert!(vegalite::parse(&extra_key, true).is_err());
}

#[test]
fn a_null_detail_or_type_is_the_same_as_none() {
    let null_detail = parse_both(&spec(r#""line""#, "nominal", "").replace(
        r#""detail":{"field":"s","type":"nominal"}"#,
        r#""detail":null"#,
    ));
    assert_eq!(null_detail.series.len(), 1);
    let null_type =
        spec(r#""line""#, "nominal", "").replace(r#""type":"nominal"}"#, r#""type":null}"#);
    assert_eq!(groups(&null_type).len(), 6);
    let layered = format!(
        r#"{{"data":{{"values":{ROWS}}},"layer":[{{"mark":"line","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
            "detail":null}}}}]}}"#
    );
    for strict in [false, true] {
        vegalite::parse(&layered, strict).unwrap_or_else(|error| panic!("{error}"));
    }
}

#[test]
fn sparse_detail_groups_draw_their_own_records() {
    let sparse = r#"[{"x":"A","y":1,"s":"p"},{"x":"B","y":2,"s":"p"},
        {"x":"C","y":3,"s":"q"},{"x":"D","y":4,"s":"q"}]"#;
    for mark in [r#""line""#, r#""trail""#] {
        let json = spec(mark, "nominal", "").replace(ROWS, sparse);
        assert_eq!(groups(&json), [(0, 1.0), (0, 2.0), (1, 3.0), (1, 4.0)]);
    }
    let parsed = parse_both(&spec(r#""area""#, "nominal", "").replace(ROWS, sparse));
    // A stacked area counts a missing record as zero. The first group is on top.
    let values: Vec<_> = parsed.series.iter().map(|s| s.values.clone()).collect();
    assert_eq!(values, [[0.0, 0.0, 3.0, 4.0], [1.0, 2.0, 0.0, 0.0]]);
}

#[test]
fn numerically_equal_detail_values_share_a_path() {
    // JSON `1` and `1.0` are the same number in Vega-Lite (JavaScript).
    let rows = r#"[{"x":"A","y":1,"s":1},{"x":"B","y":3,"s":1.0},
        {"x":"A","y":2,"s":2},{"x":"B","y":1,"s":2.0}]"#;
    let json = spec(r#""line""#, "nominal", "").replace(ROWS, rows);
    assert_eq!(groups(&json), [(0, 1.0), (0, 3.0), (1, 2.0), (1, 1.0)]);
}

#[test]
fn keys_that_do_not_group_are_strict_errors_only() {
    let json = spec(r#""line""#, "nominal", "");
    let with = |key: &str| {
        json.replace(
            r#""detail":{"field":"s","type":"nominal"}"#,
            &format!(r#""detail":{{"field":"s","type":"nominal",{key}}}"#),
        )
    };
    for key in [r#""title":"Site""#, r#""sort":null"#] {
        let error = vegalite::parse(&with(key), true).expect_err(key);
        assert!(error.contains("encoding.detail"), "{error}");
        assert_eq!(
            vegalite::parse(&with(key), false),
            vegalite::parse(&json, false)
        );
    }
}

#[test]
fn a_long_list_of_details_is_refused_before_it_is_read() {
    let limits = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 20,
        ..Default::default()
    };
    let list = |fields: &[&str]| {
        let fields: Vec<_> = fields
            .iter()
            .map(|field| format!(r#"{{"field":"{field}"}}"#))
            .collect();
        spec(r#""line""#, "nominal", "").replace(
            r#""detail":{"field":"s","type":"nominal"}"#,
            &format!(r#""detail":[{}]"#, fields.join(",")),
        )
    };
    let parse = |fields: &[&str]| vegalite::parse_with_limits(&list(fields), false, &limits);
    let error = parse(&["s", "c", "x", "y"]).expect_err("24 values");
    assert!(error.contains("encoding.detail has 24 values"), "{error}");
    // A repeated field divides nothing.
    parse(&["s", "s", "s", "s", "c"]).expect("12 values");
}

#[test]
fn aggregates_join_the_records_that_share_a_path() {
    for x in ["ordinal", "quantitative", "temporal"] {
        let json = format!(
            r#"{{"data":{{"values":[{{"x":1,"y":1,"d":1}},{{"x":1,"y":2,"d":"1"}},
            {{"x":2,"y":3,"d":1}},{{"x":2,"y":5,"d":"1"}}]}},"mark":"line","encoding":{{
            "x":{{"field":"x","type":"{x}"}},
            "y":{{"field":"y","type":"quantitative","aggregate":"sum"}},
            "detail":{{"field":"d","type":"nominal"}}}}}}"#
        );
        let chart = vegalite::parse(&json, true).expect(x);
        assert_eq!(chart.series.len(), 1, "{x}");
        assert_eq!(chart.series[0].values, [3.0, 8.0], "{x}");
    }
}
