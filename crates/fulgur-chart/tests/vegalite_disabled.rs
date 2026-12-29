//! Builds without the `vegalite` feature refuse Vega-Lite input instead of reading it as chart.js.
#![cfg(not(feature = "vegalite"))]

use fulgur_chart::frontend::{ParseError, VEGALITE_DISABLED, detect_dsl, parse_with_error_kind};

#[test]
fn vegalite_input_is_refused_with_the_reason() {
    // Also a valid chart.js spec, so a fallback to the chart.js parser would accept it.
    let json = r#"{"mark":"bar","type":"bar","data":{"labels":["A"],"datasets":[{"data":[1]}]}}"#;
    assert_eq!(detect_dsl(json), Some("vegalite"));
    for strict in [false, true] {
        assert_eq!(
            parse_with_error_kind(json, "vegalite", strict).err(),
            Some(ParseError::Parse(VEGALITE_DISABLED.to_string()))
        );
    }
}

#[test]
fn chartjs_input_still_parses() {
    let json = r#"{"type":"bar","data":{"labels":["A"],"datasets":[{"data":[1]}]}}"#;
    assert!(parse_with_error_kind(json, "chartjs", true).is_ok());
}
