//! Chart.js scale `grace`: room added past the data range of a linear scale.
//! Expected ticks come from Chart.js 4.6.2 on the same specs.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::{Anchor, Prim};
use fulgur_chart::text::TextMeasurer;

/// Tick labels of the left (`Anchor::End`) and right (`Anchor::Start`) value axes.
fn value_labels(json: &str, anchor: Anchor) -> Vec<String> {
    let spec = chartjs::parse(json, true).unwrap();
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Text {
                anchor: a, content, ..
            } if *a == anchor => Some(content.clone()),
            _ => None,
        })
        .collect()
}

fn labels(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn percentage_grace_widens_both_ends_of_a_line_scale() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"label":"s","data":[10,20,30]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"grace":"5%"}}}}"#;
    let mut got = value_labels(json, Anchor::End);
    got.sort_by(|a, b| a.parse::<f64>().unwrap().total_cmp(&b.parse().unwrap()));
    assert_eq!(got, labels(&["5", "10", "15", "20", "25", "30", "35"]));
}

#[test]
fn value_grace_keeps_a_bar_scale_at_zero() {
    let json = r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[{"label":"s","data":[10,20,33]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"grace":5}}}}"#;
    let got = value_labels(json, Anchor::End);
    assert_eq!(got.first().map(String::as_str), Some("0"));
    assert!(got.contains(&"40".to_string()), "{got:?}");
    assert!(!got.iter().any(|label| label.starts_with('-')), "{got:?}");
}

#[test]
fn grace_widens_a_bar_scale_with_negative_values_downwards_too() {
    let json = r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[{"label":"s","data":[-10,20,33]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"grace":"10%"}}}}"#;
    let got = value_labels(json, Anchor::End);
    assert!(got.contains(&"-20".to_string()), "{got:?}");
    assert!(got.contains(&"40".to_string()), "{got:?}");
}

#[test]
fn grace_keeps_an_explicit_min() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"label":"s","data":[12,20,33]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"grace":"50%","min":0}}}}"#;
    let got = value_labels(json, Anchor::End);
    assert_eq!(got.first().map(String::as_str), Some("0"));
    assert!(got.contains(&"45".to_string()), "{got:?}");
}

#[test]
fn grace_applies_to_an_extra_value_axis() {
    let json = r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"label":"s","data":[4,7]},
          {"label":"t","type":"line","data":[100,250],"yAxisID":"y1"}]},
        "options":{"plugins":{"legend":{"display":false}},
          "scales":{"y1":{"position":"right","grace":"25%"}}}}"#;
    let got = value_labels(json, Anchor::Start);
    assert!(got.contains(&"300".to_string()), "{got:?}");
}

#[test]
fn grace_does_not_change_a_logarithmic_scale() {
    let base = r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"label":"s","data":[3,700]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"type":"logarithmic"GRACE}}}}"#;
    assert_eq!(
        value_labels(&base.replace("GRACE", ""), Anchor::End),
        value_labels(&base.replace("GRACE", r#","grace":"50%""#), Anchor::End)
    );
}

#[test]
fn strict_mode_rejects_a_grace_that_is_not_a_number_or_percentage() {
    for grace in [r#""wide""#, "true", r#""x%""#] {
        let json = format!(
            r#"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"label":"s","data":[1]}}]}},
                "options":{{"scales":{{"y":{{"grace":{grace}}}}}}}}}"#
        );
        let strict = chartjs::parse(&json, true);
        assert!(strict.is_err(), "{grace} should be rejected");
    }
    // Lenient mode ignores them.
    for grace in [r#""wide""#, "true", "[1]"] {
        let json = format!(
            r#"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"label":"s","data":[1]}}]}},
                "options":{{"scales":{{"y":{{"grace":{grace}}}}}}}}}"#
        );
        assert!(chartjs::parse(&json, false).is_ok(), "{grace}");
    }
}

#[test]
fn negative_grace_builds_ticks_over_the_shrunk_range_but_keeps_the_data_in_view() {
    // Chart.js 4.6.2: ticks 5..25 while the scale still reaches the data maximum 30.
    let json = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"label":"s","data":[10,20,30]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"grace":-5}}}}"#;
    let mut got = value_labels(json, Anchor::End);
    got.sort_by(|a, b| a.parse::<f64>().unwrap().total_cmp(&b.parse().unwrap()));
    assert_eq!(got, labels(&["5", "10", "15", "20", "25"]));
    let spec = chartjs::parse(json, true).unwrap();
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let label_y = |wanted: &str| {
        scene
            .items
            .iter()
            .find_map(|prim| match prim {
                Prim::Text {
                    y, content, anchor, ..
                } if content == wanted && *anchor == Anchor::End => Some(*y),
                _ => None,
            })
            .unwrap()
    };
    // The 30 point sits a step above the 25 tick: the scale still spans the data.
    let step = label_y("20") - label_y("25");
    let top_point = scene
        .items
        .iter()
        .filter_map(|prim| match prim {
            Prim::Circle { cy, .. } => Some(*cy),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        (label_y("25") - step - top_point).abs() < 6.0,
        "30 point at {top_point}, 25 label at {}, step {step}",
        label_y("25")
    );
}

#[test]
fn negative_grace_on_a_horizontal_bar_keeps_the_model_scale_over_the_data() {
    let json = r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[{"label":"s","data":[10,20,30]}]},
        "options":{"indexAxis":"y","plugins":{"legend":{"display":false}},"scales":{"x":{"grace":-5}}}}"#;
    let spec = chartjs::parse(json, true).unwrap();
    let model = fulgur_chart::model::build_model(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    let axes = model.axes.expect("bar chart has axes");
    // The model reports the horizontal value scale as its `y` entry.
    assert_eq!(axes.y.max, Some(30.0));
}
