//! Vega-Lite mark style properties (`color`, `fill`, `stroke`, opacities, `strokeWidth`,
//! `filled`).

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, Color};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const DATA: &str =
    r#"{"values":[{"a":"A","b":28,"c":"x"},{"a":"B","b":55,"c":"y"},{"a":"C","b":43,"c":"x"}]}"#;

const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 1.0,
};
const GREEN: Color = Color {
    r: 0,
    g: 128,
    b: 0,
    a: 1.0,
};

fn spec(mark: &str, props: &str, color_field: bool) -> String {
    let x = if matches!(mark, "point" | "circle" | "square") {
        r#"{"field":"b","type":"quantitative"}"#
    } else {
        r#"{"field":"a","type":"nominal"}"#
    };
    let color = if color_field {
        r#","color":{"field":"c","type":"nominal"}"#
    } else {
        ""
    };
    format!(
        r#"{{"width":300,"height":200,"mark":{{"type":"{mark}"{props}}},"data":{DATA},
            "encoding":{{"x":{x},"y":{{"field":"b","type":"quantitative"}}{color}}}}}"#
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

fn with_alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

#[test]
fn color_and_fill_color_single_color_marks() {
    for mark in ["bar", "area", "trail", "point", "circle", "square"] {
        let parsed = parse_both(&spec(mark, r#","color":"red""#, false));
        for series in &parsed.series {
            assert_eq!(series.fill, vec![RED], "{mark}");
            assert_eq!(series.stroke, vec![RED], "{mark}");
        }
        // `fill` wins over `color` for the fill.
        let parsed = parse_both(&spec(mark, r#","color":"red","fill":"green""#, false));
        assert!(
            parsed
                .series
                .iter()
                .all(|series| series.fill == vec![GREEN]),
            "{mark}"
        );
    }
    let svg = render_chart(&parse_both(&spec("bar", r#","color":"red""#, false)));
    assert!(svg.contains(r##"fill="#ff0000""##));
}

#[test]
fn a_color_field_wins_over_mark_color() {
    let plain = parse_both(&spec("bar", "", true));
    let styled = parse_both(&spec("bar", r#","color":"red","fill":"green""#, true));
    assert_eq!(
        plain
            .series
            .iter()
            .map(|s| s.fill.clone())
            .collect::<Vec<_>>(),
        styled
            .series
            .iter()
            .map(|s| s.fill.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn lines_take_color_stroke_and_width() {
    let parsed = parse_both(&spec(
        "line",
        r#","color":"green","stroke":"red","strokeWidth":4,"strokeOpacity":0.5"#,
        false,
    ));
    let series = &parsed.series[0];
    assert_eq!(series.stroke, vec![with_alpha(RED, 0.5)]);
    assert_eq!(series.fill, vec![with_alpha(RED, 0.5)]);
    assert_eq!(series.stroke_width, 4.0);

    let parsed = parse_both(&spec("line", r#","color":"green""#, false));
    assert_eq!(parsed.series[0].stroke, vec![GREEN]);
}

#[test]
fn opacities_scale_alpha() {
    let parsed = parse_both(&spec(
        "bar",
        r#","color":"red","opacity":0.5,"fillOpacity":0.5"#,
        false,
    ));
    assert_eq!(parsed.series[0].fill, vec![with_alpha(RED, 0.25)]);
    let svg = render_chart(&parsed);
    assert!(svg.contains(r#"fill-opacity="0.25""#));

    // Opacity also applies to palette colors under a color field.
    let parsed = parse_both(&spec("point", r#","opacity":0.5"#, true));
    assert!(
        parsed
            .series
            .iter()
            .all(|series| series.fill.iter().all(|color| color.a == 0.5))
    );
}

#[test]
fn unfilled_symbols_keep_only_their_outline() {
    let parsed = parse_both(&spec(
        "point",
        r#","filled":false,"color":"red","strokeWidth":2"#,
        false,
    ));
    let series = &parsed.series[0];
    assert_eq!(series.fill, vec![with_alpha(RED, 0.0)]);
    assert_eq!(series.stroke, vec![RED]);
    assert_eq!(series.stroke_width, 2.0);
}

#[test]
fn tooltip_is_ignored() {
    let plain = parse_both(&spec("bar", "", false));
    let tooltip = parse_both(&spec("bar", r#","tooltip":true"#, false));
    assert_eq!(plain, tooltip);
}

#[test]
fn layered_views_take_mark_styles() {
    let json = format!(
        r#"{{"data":{DATA},"layer":[{{"mark":{{"type":"bar","color":"red"}},
            "encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}}}}}}]}}"#
    );
    let svg = render_chart(&parse_both(&json));
    assert!(svg.contains(r##"fill="#ff0000""##), "{svg}");
}

#[test]
fn invalid_style_values_are_rejected_in_both_modes() {
    for (props, message) in [
        (r#","color":"nope""#, "mark.color must be a valid color"),
        (r#","fill":3"#, "mark.fill must be a valid color"),
        (
            r#","opacity":1.5"#,
            "mark.opacity must be a number from 0 to 1",
        ),
        (
            r#","fillOpacity":-0.1"#,
            "mark.fillOpacity must be a number from 0 to 1",
        ),
    ] {
        let json = spec("bar", props, false);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert_eq!(error, message, "{json}");
        }
    }
    for (props, message) in [
        (
            r#","strokeWidth":-1"#,
            "mark.strokeWidth must be a number from 0 to 100",
        ),
        (r#","filled":"no""#, "mark.filled must be a boolean"),
    ] {
        let json = spec("point", props, false);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert_eq!(error, message, "{json}");
        }
    }
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    let point = &schema["$defs"]["MarkPointObject"]["properties"];
    for key in ["opacity", "fillOpacity", "strokeOpacity"] {
        assert_eq!(point[key]["minimum"], 0.0, "{key}");
        assert_eq!(point[key]["maximum"], 1.0, "{key}");
    }
    assert_eq!(point["strokeWidth"]["maximum"], 100.0);
}

#[test]
fn strict_mode_rejects_mark_properties_it_does_not_draw() {
    for (mark, props, key) in [
        ("bar", r#","cornerRadius":3"#, "mark.cornerRadius"),
        ("bar", r#","stroke":"red""#, "mark.stroke"),
        ("area", r#","strokeWidth":2"#, "mark.strokeWidth"),
        ("point", r#","shape":"cross""#, "mark.shape"),
        ("circle", r#","size":40"#, "mark.size"),
        ("line", r#","fill":"red""#, "mark.fill"),
    ] {
        let json = spec(mark, props, false);
        let error = vegalite::parse(&json, true).expect_err(&json);
        assert!(error.contains(key), "{json}: {error}");
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "typed schema must also reject {json}"
        );
        // Lenient mode keeps ignoring them.
        vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    }
    for json in [
        format!(
            r#"{{"mark":{{"type":"arc","cornerRadius":2}},"data":{DATA},
                "encoding":{{"theta":{{"field":"b","type":"quantitative"}},"color":{{"field":"a","type":"nominal"}}}}}}"#
        ),
        format!(
            r#"{{"mark":{{"type":"rect","cornerRadius":2}},"data":{DATA},
                "encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"c","type":"nominal"}},"color":{{"field":"b","type":"quantitative"}}}}}}"#
        ),
    ] {
        let error = vegalite::parse(&json, true).expect_err(&json);
        assert!(error.contains("mark.cornerRadius"), "{json}: {error}");
    }
}
