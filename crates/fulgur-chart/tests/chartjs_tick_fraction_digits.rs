//! Chart.js linear tick labels (`Ticks.formatters.numeric`): the digits follow the spacing
//! of the ticks (`calculateDelta`), en-US grouping, and scientific notation past 1e15 or
//! below 1e-4. Expected labels come from Chart.js 4.6.2.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

/// The y tick labels of a two-point line chart with `data`, bottom to top.
fn y_labels(data: &str) -> Vec<String> {
    y_labels_with(data, "{}")
}

/// The y tick labels of a two-point line chart with `data` and y scale options `y`.
fn y_labels_with(data: &str, y: &str) -> Vec<String> {
    let json = format!(
        r#"{{"type":"line","data":{{"labels":["a","b"],"datasets":[{{"data":{data}}}]}},
          "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"y":{y}}}}}}}"#
    );
    let spec = chartjs::parse(&json, true).unwrap();
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Text { content, .. } => Some(content.clone()),
            Prim::StyledText(text) => Some(text.content.clone()),
            _ => None,
        })
        .filter(|label| label != "a" && label != "b")
        .collect()
}

#[test]
fn a_half_step_gives_every_label_one_decimal_but_zero() {
    assert_eq!(
        y_labels("[0,4]"),
        ["0", "0.5", "1.0", "1.5", "2.0", "2.5", "3.0", "3.5", "4.0"]
    );
}

#[test]
fn small_steps_keep_their_decimals() {
    assert_eq!(
        y_labels("[0.001,0.009]"),
        [
            "0.001", "0.002", "0.003", "0.004", "0.005", "0.006", "0.007", "0.008", "0.009"
        ]
    );
}

#[test]
fn thousands_are_grouped() {
    assert_eq!(
        y_labels("[1200,48000]"),
        [
            "0", "5,000", "10,000", "15,000", "20,000", "25,000", "30,000", "35,000", "40,000",
            "45,000", "50,000"
        ]
    );
}

#[test]
fn tiny_ticks_switch_to_scientific_notation() {
    assert_eq!(
        y_labels("[0.00001,0.00009]"),
        [
            "1.00000E-5",
            "2.00000E-5",
            "3.00000E-5",
            "4.00000E-5",
            "5.00000E-5",
            "6.00000E-5",
            "7.00000E-5",
            "8.00000E-5",
            "9.00000E-5",
            "1.00000E-4"
        ]
    );
}

#[test]
fn a_reversed_scale_takes_the_delta_from_its_own_first_pair() {
    // Chart.js labels [1.5, 1, 0] (reversed): delta 0.5, so 1 reads "1.0"; forwards the
    // first pair is 0..1 and 1 reads "1".
    let mut reversed = y_labels_with(
        "[0,1.5]",
        r#"{"reverse":true,"min":0,"max":1.5,"ticks":{"stepSize":1}}"#,
    );
    reversed.sort();
    assert_eq!(reversed, ["0", "1.0", "1.5"]);
    let mut forwards = y_labels_with("[0,1.5]", r#"{"min":0,"max":1.5,"ticks":{"stepSize":1}}"#);
    forwards.sort();
    assert_eq!(forwards, ["0", "1", "1.5"]);
}

#[test]
fn a_zero_tick_still_takes_the_user_format() {
    let labels = y_labels_with(
        "[0,4]",
        r#"{"ticks":{"format":{"minimumFractionDigits":2}}}"#,
    );
    assert_eq!(labels.first().map(String::as_str), Some("0.00"));
    assert_eq!(labels.last().map(String::as_str), Some("4.00"));
}

#[test]
fn a_reversed_scale_with_many_ticks_takes_its_own_float_error() {
    // Reversed, Chart.js takes 0.008 - 0.009, whose float error asks for four digits.
    let mut labels = y_labels_with(
        "[0,0.01]",
        r#"{"reverse":true,"min":0,"max":0.01,"ticks":{"stepSize":0.001,"autoSkip":false}}"#,
    );
    labels.sort();
    assert_eq!(
        labels,
        [
            "0", "0.0010", "0.0020", "0.0030", "0.0040", "0.0050", "0.0060", "0.0070", "0.0080",
            "0.0090", "0.0100"
        ]
    );
}
