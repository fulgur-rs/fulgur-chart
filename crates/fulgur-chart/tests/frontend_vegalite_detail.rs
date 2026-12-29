//! Vega-Lite `encoding.detail` on line, area and trail marks.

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

fn rgb(color: Color) -> (u8, u8, u8) {
    (color.r, color.g, color.b)
}

#[test]
fn detail_splits_series_in_one_color_without_a_legend() {
    for mark in [r#""line""#, r#""area""#, r#""trail""#] {
        let parsed = parse_both(&spec(mark, "nominal", ""));
        assert_eq!(parsed.series.len(), 2, "{mark}");
        assert_eq!(parsed.legend, LegendPos::None, "{mark}");
        for series in &parsed.series {
            for color in series.fill.iter().chain(&series.stroke) {
                assert_eq!(rgb(*color), rgb(BLUE), "{mark}");
            }
        }
    }
}

#[test]
fn detail_splits_temporal_lines() {
    let rows = ROWS
        .replace(r#""x":"A""#, r#""x":"2020-01-01""#)
        .replace(r#""x":"B""#, r#""x":"2020-01-02""#)
        .replace(r#""x":"C""#, r#""x":"2020-01-03""#);
    let json = spec(r#""line""#, "temporal", "").replace(ROWS, &rows);
    let parsed = parse_both(&json);
    assert_eq!(parsed.series.len(), 2);
    assert_eq!(parsed.legend, LegendPos::None);
    assert!(
        parsed
            .series
            .iter()
            .all(|series| series.stroke.iter().all(|c| rgb(*c) == rgb(BLUE)))
    );
}

#[test]
fn the_mark_color_colors_every_detail_series() {
    let parsed = parse_both(&spec(r#"{"type":"line","color":"red"}"#, "nominal", ""));
    assert_eq!(parsed.series.len(), 2);
    for series in &parsed.series {
        assert_eq!(
            series.stroke,
            vec![Color {
                r: 255,
                g: 0,
                b: 0,
                a: 1.0
            }]
        );
    }
    let svg = render_chart(&parsed);
    assert!(!svg.contains(">p<") && !svg.contains(">q<"), "{svg}");
}

#[test]
fn detail_groups_aggregation() {
    let json = spec(r#""line""#, "nominal", "").replace(
        r#""y":{"field":"y","type":"quantitative"}"#,
        r#""y":{"field":"y","type":"quantitative","aggregate":"sum"}"#,
    );
    let parsed = parse_both(&json);
    assert_eq!(parsed.series.len(), 2);
    assert_eq!(parsed.series[0].values, vec![1.0, 3.0, 2.0]);
}

#[test]
fn unsupported_detail_combinations_are_rejected() {
    let with_color = spec(
        r#""line""#,
        "nominal",
        r#","color":{"field":"c","type":"nominal"}"#,
    );
    let layered = format!(
        r#"{{"data":{{"values":{ROWS}}},"layer":[{{"mark":"line","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
            "detail":{{"field":"s","type":"nominal"}}}}}}]}}"#
    );
    for (json, message) in [
        (
            with_color,
            "encoding.detail with a color field is not supported yet",
        ),
        (
            layered,
            "encoding.detail is not supported in layered or concatenated views yet",
        ),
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
    let null_type = parse_both(
        &spec(r#""line""#, "nominal", "").replace(r#""type":"nominal"}"#, r#""type":null}"#),
    );
    assert_eq!(null_type.series.len(), 2);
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
    for mark in [r#""line""#, r#""area""#, r#""trail""#] {
        let json = spec(mark, "nominal", "").replace(ROWS, sparse);
        for strict in [false, true] {
            let spec = vegalite::parse(&json, strict).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(spec.series.len(), 2);
            let values = |name: &str| {
                let series = spec.series.iter().find(|series| series.name == name);
                series.expect(name).values.clone()
            };
            let (p, q) = (values("p"), values("q"));
            assert_eq!((&p[..2], &q[2..]), (&[1.0, 2.0][..], &[3.0, 4.0][..]));
            // A stacked area counts a missing record as zero, the others pass over it.
            let zero = mark.contains("area");
            assert!(
                p[2..]
                    .iter()
                    .chain(&q[..2])
                    .all(|value| { if zero { *value == 0.0 } else { value.is_nan() } })
            );
        }
    }
}

#[test]
fn numerically_equal_detail_values_share_a_series() {
    // JSON `1` and `1.0` are the same number in Vega-Lite (JavaScript).
    let rows = r#"[{"x":"A","y":1,"s":1},{"x":"B","y":3,"s":1.0},
        {"x":"A","y":2,"s":2},{"x":"B","y":1,"s":2.0}]"#;
    let json = spec(r#""line""#, "nominal", "").replace(ROWS, rows);
    let parsed = parse_both(&json);
    let names: Vec<&str> = parsed.series.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["1", "2"]);
}
