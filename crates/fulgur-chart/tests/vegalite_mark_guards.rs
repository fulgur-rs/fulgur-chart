//! Resource guards for Vega-Lite image and errorband marks.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::{InputLimits, validate_spec};

fn errorband(ranges: usize, mark: &str) -> String {
    let rows: Vec<String> = (0..ranges)
        .map(|i| format!(r#"{{"x":{i},"low":{},"high":{}}}"#, i % 7, i % 7 + 3))
        .collect();
    format!(
        r#"{{"mark":{mark},"data":{{"values":[{}]}},
        "encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"low","type":"quantitative"}},"y2":{{"field":"high"}}}}}}"#,
        rows.join(",")
    )
}

fn small_limits() -> InputLimits {
    InputLimits {
        max_categorical_primitives: 1_000,
        ..InputLimits::default()
    }
}

fn check(json: &str, limits: &InputLimits) -> Result<(), String> {
    let spec = vegalite::parse(json, false).expect("parse");
    validate_spec(&spec, limits)
}

// FCHART-17
#[test]
fn errorband_curve_vertices_are_bounded() {
    let limits = small_limits();
    let err = check(
        &errorband(
            300,
            r#"{"type":"errorband","interpolate":"cardinal","borders":true}"#,
        ),
        &limits,
    )
    .unwrap_err();
    assert!(err.contains("path vertices"), "{err}");
    check(
        &errorband(
            300,
            r#"{"type":"errorband","interpolate":"linear","borders":true}"#,
        ),
        &limits,
    )
    .unwrap();
    // Nothing visible means nothing to interpolate.
    check(
        &errorband(
            300,
            r#"{"type":"errorband","interpolate":"cardinal","band":false,"borders":false}"#,
        ),
        &limits,
    )
    .unwrap();
}

// FCHART-45
#[test]
fn errorband_outline_and_borders_count_four_primitives_per_range() {
    let limits = small_limits();
    let mark = r#"{"type":"errorband","band":{"stroke":"red"},"borders":true}"#;
    check(&errorband(250, mark), &limits).unwrap();
    let err = check(&errorband(251, mark), &limits).unwrap_err();
    assert!(err.contains("primitives"), "{err}");
}

// FCHART-6
#[test]
fn constant_image_url_output_is_bounded() {
    let rows = vec![r#"{"x":0,"y":0}"#; 1_000].join(",");
    let url = format!("https://example.test/{}", "a".repeat(4_000));
    let json = format!(
        r#"{{"mark":{{"type":"image","width":4,"height":4}},"data":{{"values":[{rows}]}},
        "encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}},"url":{{"value":"{url}"}}}}}}"#
    );
    let limits = InputLimits {
        max_total_text_bytes: 1_000_000,
        ..InputLimits::default()
    };
    let err = check(&json, &limits).unwrap_err();
    assert!(err.contains("href bytes"), "{err}");
    check(&json, &InputLimits::default()).unwrap();
}
