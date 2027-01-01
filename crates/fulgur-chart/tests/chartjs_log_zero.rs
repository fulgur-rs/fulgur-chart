//! Chart.js `LogarithmicScale._zero`: a 0 in the data, or a user `min` / `max` of 0, floors
//! the axis to the decade below its smallest value. Expected numbers were measured in
//! Chromium with Chart.js 4.6.2.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

fn lowest_label(data: &str, y: &str) -> String {
    let json = format!(
        r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[{{"data":{data}}}]}},
            "options":{{"scales":{{"y":{{"type":"logarithmic"{y}}}}}}}}}"#
    );
    let spec = chartjs::parse(&json, false).expect("parse error");
    let svg = render_chart(&spec);
    // The y labels run from the bottom: the first is the lowest tick.
    svg.split("<text ")
        .skip(1)
        .filter(|tag| tag.contains("text-anchor=\"end\""))
        .filter_map(|tag| tag.split('>').nth(1)?.split('<').next())
        .next()
        .expect("a y label")
        .to_string()
}

#[test]
fn a_zero_bound_or_datum_floors_the_log_axis_to_the_decade() {
    // Chromium: y.min is 1 in every case.
    assert_eq!(lowest_label("[5,50,500]", r#","min":0"#), "1");
    assert_eq!(lowest_label("[5,50,500]", r#","max":0"#), "1");
    assert_eq!(lowest_label("[0,5,500]", ""), "1");
    // A decade already goes one more down: changeExponent(10, -1).
    assert_eq!(lowest_label("[10,50,500]", r#","min":0"#), "1");
    assert_eq!(lowest_label("[0,10,500]", ""), "1");
    // `Scale.init` parses the suggested bounds too, so a 0 there counts.
    assert_eq!(lowest_label("[5,50,500]", r#","suggestedMin":0"#), "1");
    assert_eq!(lowest_label("[5,50,500]", r#","suggestedMax":0"#), "1");
    // A floor below 1: changeExponent(0.3, 0) is 0.1.
    assert_eq!(lowest_label("[0.3,5,50]", r#","min":0"#), "0.1");
}

#[test]
fn a_suggested_min_below_the_data_is_kept_as_the_floor() {
    // The min is the suggested one, so `_zero` does not floor it: Chromium starts at 2.
    assert_eq!(
        lowest_label("[5,50,500]", r#","min":0,"suggestedMin":2"#),
        "2"
    );
    assert_eq!(
        lowest_label("[5,50,500]", r#","beginAtZero":true,"suggestedMin":2"#),
        "2"
    );
}

#[test]
fn without_a_zero_the_log_axis_starts_at_its_data() {
    assert_eq!(lowest_label("[5,50,500]", ""), "5");
}
