//! Chart.js `getMinMax` on a stacking value scale: each point counts with its stacked
//! value (`applyStack`), so the range spans the stacked points, not the raw values.
//! Expected ranges come from Chart.js 4.6.2.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

/// Every numeric tick label of the chart, in drawing order.
fn numeric_labels(json: &str) -> Vec<f64> {
    let spec = chartjs::parse(json, true).unwrap();
    let scene = build_scene(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
    scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Text { content, .. } => Some(content.clone()),
            Prim::StyledText(text) => Some(text.content.clone()),
            _ => None,
        })
        .filter_map(|label| label.replace(',', "").parse().ok())
        .collect()
}

fn bounds(json: &str) -> (f64, f64) {
    let labels = numeric_labels(json);
    let min = labels.iter().copied().fold(f64::INFINITY, f64::min);
    let max = labels.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (min, max)
}

#[test]
fn stacked_lines_start_at_the_lowest_stacked_point() {
    // The second line sits on the first, so its smallest stacked value is 5, not 1.
    let json = r#"{"type":"line","data":{"labels":["a","b","c","d"],
        "datasets":[{"data":[4,2,6,3]},{"data":[1,3,2,2]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"stacked":true}}}}"#;
    assert_eq!(bounds(json), (2.0, 8.0));
}

#[test]
fn horizontal_stacked_lines_use_the_stacked_x_range() {
    let json = r#"{"type":"line","data":{"labels":["a","b","c","d"],
        "datasets":[{"data":[4,2,6,3]},{"data":[1,3,2,2]}]},
        "options":{"indexAxis":"y","plugins":{"legend":{"display":false}},
          "scales":{"x":{"stacked":true}}}}"#;
    assert_eq!(bounds(json), (2.0, 8.0));
}

#[test]
fn stacked_bars_without_begin_at_zero_fit_the_stacked_values() {
    // The second bar sits on the first: Chart.js fits 5..10, not 3..10.
    let json = r#"{"type":"bar","data":{"labels":["a","b"],"datasets":[
        {"data":[5,6],"stack":"s1"},{"data":[3,4],"stack":"s1"}]},
        "options":{"plugins":{"legend":{"display":false}},
          "scales":{"y":{"stacked":true,"beginAtZero":false}}}}"#;
    assert_eq!(bounds(json), (5.0, 10.0));
}

#[test]
fn negative_values_stack_apart_from_positive_ones() {
    // One shared stack: -3 lands on -2 (-5) while 1 lands on 4 (5); Chart.js ticks -6..6.
    let json = r#"{"type":"bar","data":{"labels":["a","b","c","d"],"datasets":[
        {"data":[4,-2,6,3],"stack":"s"},{"type":"line","data":[1,-3,-2,2],"stack":"s"}]},
        "options":{"plugins":{"legend":{"display":false}},
          "scales":{"y":{"stacked":true,"beginAtZero":false}}}}"#;
    assert_eq!(bounds(json), (-6.0, 6.0));
}

#[test]
fn a_hidden_dataset_adds_nothing_to_the_stack() {
    let json = r#"{"type":"line","data":{"labels":["a","b"],"datasets":[
        {"data":[5,6],"hidden":true},{"data":[3,4]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"stacked":true}}}}"#;
    assert_eq!(bounds(json), (3.0, 4.0));
}

/// The `points` of the `<polyline>` stroked in `stroke`.
fn polyline_points(svg: &str, stroke: &str) -> String {
    let stroke = format!(r#"stroke="{stroke}""#);
    let line = svg
        .split("<polyline ")
        .skip(1)
        .find(|element| element[..element.find('>').unwrap()].contains(&stroke))
        .expect("polyline");
    let start = line.find(r#"points=""#).expect("points") + r#"points=""#.len();
    line[start..start + line[start..].find('"').unwrap()].to_string()
}

#[test]
fn a_zero_line_stacks_on_the_negative_line_below_it() {
    // Chart.js `applyStack` adds every earlier value to a zero, whatever its sign: the
    // zero line lies on the negative one (-5, -6), inside the -6..-5 range.
    let json = r##"{"type":"line","data":{"labels":["a","b"],"datasets":[
        {"data":[-5,-6],"borderColor":"#ff0000"},{"data":[0,0],"borderColor":"#0000ff"}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"stacked":true}}}}"##;
    assert_eq!(bounds(json), (-6.0, -5.0));
    let svg = fulgur_chart::render::render_chart(&chartjs::parse(json, false).unwrap());
    assert_eq!(
        polyline_points(&svg, "#0000ff"),
        polyline_points(&svg, "#ff0000")
    );
}

#[test]
fn values_past_the_labels_stack_together_in_the_range() {
    // Chart.js parses a value past the labels with `x: null`, so every such value stacks
    // under the one key "null": 100 + 50 sets the range although neither is drawn.
    let json = r#"{"type":"bar","data":{"labels":["a"],
        "datasets":[{"data":[1,100]},{"data":[1,50]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"stacked":true}}}}"#;
    assert_eq!(bounds(json), (0.0, 160.0));
    // Positive and negative values stack apart there too, and a dataset's last value
    // past the labels is the one the later datasets see.
    let json = r#"{"type":"bar","data":{"labels":["a"],
        "datasets":[{"data":[1,-100]},{"data":[1,50,-20]},{"data":[1,30,7]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"stacked":true}}}}"#;
    assert_eq!(bounds(json), (-120.0, 60.0));
}

#[test]
fn values_hidden_by_a_label_appended_later_still_count() {
    // The scatter dataset appends "b" after the line was parsed, so the line's 100 has no
    // category: it is not drawn, yet Chart.js still fits the value scale to it.
    let json = r#"{"type":"bar","data":{"labels":["a"],
        "datasets":[{"type":"line","data":[1,100]},{"type":"scatter","data":[{"x":"b","y":2}]}]},
        "options":{"plugins":{"legend":{"display":false}}}}"#;
    assert_eq!(bounds(json), (0.0, 100.0));
    // Stacked, they join the "null" stack of the values past the labels.
    let json = r#"{"type":"bar","data":{"labels":["a"],
        "datasets":[{"data":[1,-100]},{"data":[1,50,-20]},{"type":"scatter","data":[{"x":"b","y":2}]},{"data":[1,30,7]}]},
        "options":{"plugins":{"legend":{"display":false}},"scales":{"y":{"stacked":true}}}}"#;
    assert_eq!(bounds(json), (-120.0, 60.0));
}

#[test]
fn an_index_min_past_the_first_label_drops_values_past_the_labels() {
    // `getMinMax` skips a value whose index is below the index scale's user `min`, and a
    // value past the labels has index `null` (0): only a `min` on the first label keeps it.
    let json = |min: &str| {
        format!(
            r#"{{"type":"bar","data":{{"labels":["a","b"],
            "datasets":[{{"type":"line","data":[1,2,100]}},{{"type":"scatter","data":[{{"x":"c","y":3}}]}}]}},
            "options":{{"plugins":{{"legend":{{"display":false}}}},"scales":{{"x":{{"min":"{min}"}}}}}}}}"#
        )
    };
    assert_eq!(bounds(&json("a")), (0.0, 100.0));
    assert_eq!(bounds(&json("b")), (2.0, 3.0));
}
