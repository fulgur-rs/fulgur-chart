//! Vega-Lite text mark `format`, multi-line text (`lineBreak`, arrays, `lineHeight`) and
//! `limit` / `ellipsis`.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec};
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

fn text_spec(value: &str, mark: &str, text: &str) -> String {
    format!(
        r#"{{"data":{{"values":[{{"x":1,"y":1,"t":{value}}}]}},"mark":{mark},
            "encoding":{{"x":{{"field":"x","type":"quantitative"}},
                         "y":{{"field":"y","type":"quantitative"}},"text":{text}}}}}"#
    )
}

fn labels(chart: &ChartSpec) -> Vec<String> {
    let ChartKind::VegaText(data) = &chart.kind else {
        panic!("not a text chart");
    };
    data.marks.iter().map(|mark| mark.text.clone()).collect()
}

/// Contents of the `<text>` elements after the axes, in drawing order.
fn drawn(svg: &str, count: usize) -> Vec<(f64, String)> {
    let mut found: Vec<(f64, String)> = svg
        .match_indices("<text")
        .map(|(start, _)| {
            let tag = &svg[start..];
            let close = tag.find('>').unwrap();
            let y = tag.find(" y=\"").unwrap() + 4;
            let y: f64 = tag[y..y + tag[y..].find('"').unwrap()].parse().unwrap();
            let body = &tag[close + 1..close + 1 + tag[close + 1..].find('<').unwrap()];
            (y, body.to_owned())
        })
        .collect();
    found.split_off(found.len() - count)
}

#[test]
fn quantitative_text_uses_its_d3_format() {
    let chart = parse_both(&text_spec(
        "3.14159",
        r#""text""#,
        r#"{"field":"t","type":"quantitative","format":".1f"}"#,
    ));
    assert_eq!(labels(&chart), ["3.1"]);
}

#[test]
fn temporal_text_defaults_to_vega_lites_time_format() {
    let field = r#"{"field":"t","type":"temporal"}"#;
    let chart = parse_both(&text_spec(r#""2024-03-05""#, r#""text""#, field));
    assert_eq!(labels(&chart), ["Mar 05, 2024"]);
    let custom = r#"{"field":"t","type":"temporal","format":"%Y/%m"}"#;
    let chart = parse_both(&text_spec(r#""2024-03-05""#, r#""text""#, custom));
    assert_eq!(labels(&chart), ["2024/03"]);
}

#[test]
fn nominal_text_ignores_format() {
    let field = r#"{"field":"t","type":"nominal","format":".1f"}"#;
    let chart = parse_both(&text_spec("3.14159", r#""text""#, field));
    assert_eq!(labels(&chart), ["3.14159"]);
}

#[test]
fn line_break_and_arrays_draw_one_line_each() {
    let mark = r#"{"type":"text","lineBreak":"|"}"#;
    let chart = parse_both(&text_spec(r#""one | two""#, mark, r#"{"field":"t"}"#));
    assert_eq!(labels(&chart), ["one\ntwo"]);
    let chart = parse_both(&text_spec(
        r#"["a", "b", "c"]"#,
        r#""text""#,
        r#"{"field":"t"}"#,
    ));
    assert_eq!(labels(&chart), ["a\nb\nc"]);

    let lines = drawn(&render_chart(&chart), 3);
    assert_eq!(
        lines
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
    // Vega's default line height is the font size (11) plus 2.
    assert!((lines[1].0 - lines[0].0 - 13.0).abs() < 0.01, "{lines:?}");
    assert!((lines[2].0 - lines[1].0 - 13.0).abs() < 0.01, "{lines:?}");
}

#[test]
fn newlines_without_line_break_stay_on_one_line() {
    let chart = parse_both(&text_spec(r#""one\ntwo""#, r#""text""#, r#"{"field":"t"}"#));
    assert_eq!(labels(&chart), ["one two"]);
}

#[test]
fn line_height_spaces_the_lines() {
    let mark = r#"{"type":"text","lineHeight":30}"#;
    let chart = parse_both(&text_spec(r#"["a", "b"]"#, mark, r#"{"field":"t"}"#));
    let lines = drawn(&render_chart(&chart), 2);
    assert!((lines[1].0 - lines[0].0 - 30.0).abs() < 0.01, "{lines:?}");
}

#[test]
fn limit_truncates_long_lines_with_an_ellipsis() {
    let value = r#""a very long label that cannot fit""#;
    let chart = parse_both(&text_spec(
        value,
        r#"{"type":"text","limit":60}"#,
        r#"{"field":"t"}"#,
    ));
    let (_, text) = drawn(&render_chart(&chart), 1).remove(0);
    assert!(text.ends_with('…') && text.len() < 20, "{text}");

    let mark = r#"{"type":"text","limit":60,"ellipsis":"~"}"#;
    let chart = parse_both(&text_spec(value, mark, r#"{"field":"t"}"#));
    let (_, text) = drawn(&render_chart(&chart), 1).remove(0);
    assert!(text.ends_with('~'), "{text}");

    let chart = parse_both(&text_spec(
        r#""short""#,
        r#"{"type":"text","limit":60}"#,
        r#"{"field":"t"}"#,
    ));
    assert_eq!(drawn(&render_chart(&chart), 1)[0].1, "short");
}

fn limits(primitives: usize, total_text: usize) -> fulgur_chart::guard::InputLimits {
    fulgur_chart::guard::InputLimits {
        max_categorical_primitives: primitives,
        max_total_text_bytes: total_text,
        ..Default::default()
    }
}

#[test]
fn every_label_line_counts_as_a_primitive() {
    let json = text_spec(r#"["a","b","c"]"#, r#""text""#, r#"{"field":"t"}"#);
    let error = vegalite::parse_with_limits(&json, true, &limits(2, 1 << 20)).unwrap_err();
    assert!(error.contains("line count 3"), "{error}");

    // The IR guard counts lines too, for specs built without the parser.
    let spec = parse_both(&json);
    let error = fulgur_chart::guard::validate_spec(&spec, &limits(2, 1 << 20)).unwrap_err();
    assert!(error.contains("primitive count 3"), "{error}");
}

#[test]
fn the_ellipsis_and_repeated_fonts_are_budgeted() {
    let long = "x".repeat(1000);
    let json = text_spec(
        r#""label""#,
        &format!(r#"{{"type":"text","limit":10,"ellipsis":"{long}"}}"#),
        r#"{"field":"t"}"#,
    );
    let error = vegalite::parse_with_limits(&json, true, &limits(100, 128)).unwrap_err();
    assert!(error.contains("max_total_text_bytes"), "{error}");
    let spec = parse_both(&json);
    let error = fulgur_chart::guard::validate_spec(&spec, &limits(100, 128)).unwrap_err();
    assert!(error.contains("max_total_text_bytes"), "{error}");

    // A long font repeats on every line.
    let font = "f".repeat(40);
    let json = text_spec(
        r#"["a","b","c"]"#,
        &format!(r#"{{"type":"text","font":"{font}"}}"#),
        r#"{"field":"t"}"#,
    );
    let error = vegalite::parse_with_limits(&json, true, &limits(100, 100)).unwrap_err();
    assert!(error.contains("max_total_text_bytes"), "{error}");
    let spec = parse_both(&json);
    let error = fulgur_chart::guard::validate_spec(&spec, &limits(100, 100)).unwrap_err();
    assert!(error.contains("max_total_text_bytes"), "{error}");
}

#[test]
fn line_break_splits_only_scalar_strings() {
    let mark = r#"{"type":"text","lineBreak":"|"}"#;
    // A one-element array stays one line, as Vega's textLines never splits arrays.
    for (value, text) in [
        (r#"["a|b"]"#, r#"{"field":"t"}"#),
        (r#""x""#, r#"{"value":["a|b"]}"#),
    ] {
        let chart = parse_both(&text_spec(value, mark, text));
        assert_eq!(labels(&chart), vec!["a|b".to_string()]);
    }
    let chart = parse_both(&text_spec(r#""a|b""#, mark, r#"{"field":"t"}"#));
    assert_eq!(labels(&chart), vec!["a\nb".to_string()]);
}

#[test]
fn an_ellipsis_without_limit_is_not_kept() {
    let json = text_spec(
        r#""label""#,
        r#"{"type":"text","ellipsis":"..."}"#,
        r#"{"field":"t"}"#,
    );
    let ChartKind::VegaText(data) = &parse_both(&json).kind else {
        panic!("not a text chart");
    };
    assert_eq!(data.marks[0].ellipsis, None);
}

#[test]
fn line_offsets_must_stay_finite() {
    let json = text_spec(
        r#"["a","b","c"]"#,
        r#"{"type":"text","lineHeight":1e308}"#,
        r#"{"field":"t"}"#,
    );
    let spec = parse_both(&json);
    let error = fulgur_chart::guard::validate_spec(&spec, &Default::default()).unwrap_err();
    assert!(error.contains("line height"), "{error}");
    let json = text_spec(
        r#"["a","b","c"]"#,
        r#"{"type":"text","lineHeight":30}"#,
        r#"{"field":"t"}"#,
    );
    fulgur_chart::guard::validate_spec(&parse_both(&json), &Default::default()).unwrap();
}

fn text_layer(font: &str) -> String {
    let leaf = format!(
        r#"{{"mark":{{"type":"text","font":"{font}"}},"encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},"text":{{"field":"t"}}}}}}"#
    );
    format!(
        r#"{{"data":{{"values":[{{"x":1,"y":1,"t":["a","b","c","d","e","f"]}}]}},"layer":[{leaf},{leaf}]}}"#
    )
}

#[test]
fn compositions_budget_every_text_line() {
    let spec = vegalite::parse(&text_layer("f"), true).unwrap();
    // Each leaf draws 6 lines; the two together exceed 10.
    let error = fulgur_chart::guard::validate_spec(&spec, &limits(10, 1 << 20)).unwrap_err();
    assert!(error.contains("10"), "{error}");
    fulgur_chart::guard::validate_spec(&spec, &limits(12, 1 << 20)).unwrap();

    // A 10-byte font repeats on all 12 lines: 120 bytes of attributes alone.
    let spec = vegalite::parse(&text_layer("ffffffffff"), true).unwrap();
    let error = fulgur_chart::guard::validate_spec(&spec, &limits(100, 100)).unwrap_err();
    assert!(error.contains("max_total_text_bytes"), "{error}");
}

#[test]
fn line_offsets_plus_dy_must_stay_finite() {
    let json = text_spec(
        r#"["a","b"]"#,
        r#"{"type":"text","lineHeight":1e308,"dy":1e308}"#,
        r#"{"field":"t"}"#,
    );
    let spec = parse_both(&json);
    let error = fulgur_chart::guard::validate_spec(&spec, &Default::default()).unwrap_err();
    assert!(error.contains("line height"), "{error}");
}

#[test]
fn formatted_text_shares_one_budget_across_layers() {
    let format = "%B".repeat(20);
    let leaf = format!(
        r#"{{"mark":{{"type":"text","font":"f"}},"encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},"text":{{"field":"t","type":"temporal","format":"{format}"}}}}}}"#
    );
    let json = format!(
        r#"{{"data":{{"values":[{{"x":1,"y":1,"t":0}}]}},"layer":[{leaf},{leaf},{leaf}]}}"#
    );
    // Each leaf's label alone fits; the three together do not.
    let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
    let ChartKind::VegaComposition(_) = &spec.kind else {
        panic!("not a composition");
    };
    let error = vegalite::parse_with_limits(&json, true, &limits(100, 400)).unwrap_err();
    assert!(error.contains("max_total_text_bytes"), "{error}");
}

#[test]
fn array_lines_are_budgeted_before_the_next_one_is_formatted() {
    // The raw values fit both budgets; the formatted dates ("Jan 01, 1970") overflow them on
    // the second line, before the invalid third element would fail to parse.
    let json = text_spec(
        r#"[0, 0, "invalid"]"#,
        r#"{"type":"text","font":"a"}"#,
        r#"{"field":"t","type":"temporal"}"#,
    );
    let invalid = vegalite::parse_with_limits(&json, true, &Default::default()).unwrap_err();
    assert!(!invalid.contains("max_"), "{invalid}");
    let label = fulgur_chart::guard::InputLimits {
        max_label_bytes: 20,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(&json, true, &label).unwrap_err();
    assert!(error.contains("max_label_bytes"), "{error}");
    let error = vegalite::parse_with_limits(&json, true, &limits(100, 21)).unwrap_err();
    assert!(error.contains("max_total_text_bytes"), "{error}");
}

#[test]
fn time_unit_text_positions_keep_chronological_order() {
    let json = r#"{"data":{"values":[{"d":"2020-03-05","v":3},{"d":"2020-01-05","v":1},
        {"d":"2020-02-05","v":2}]},"mark":"text",
        "encoding":{"x":{"field":"d","timeUnit":"month","type":"ordinal"},
                    "y":{"field":"v","type":"quantitative"},
                    "text":{"field":"v","type":"quantitative"}}}"#;
    let svg = render_chart(&parse_both(json));
    let at = |label: &str| svg.find(&format!(">{label}<")).unwrap();
    assert!(at("Jan") < at("Feb") && at("Feb") < at("Mar"), "{svg}");
    // The marks (drawn last, after the axes) follow the same order: value 1 is January's.
    let x_of = |label: &str| -> f64 {
        let end = svg.rfind(&format!(">{label}</text>")).unwrap();
        let tag = &svg[svg[..end].rfind("<text").unwrap()..end];
        let x = tag.find(" x=\"").unwrap() + 4;
        tag[x..x + tag[x..].find('"').unwrap()].parse().unwrap()
    };
    assert!(x_of("1") < x_of("2") && x_of("2") < x_of("3"), "{svg}");
}
