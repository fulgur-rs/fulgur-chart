//! Chart.js rotates and auto-skips the labels of a logarithmic x scale like a category
//! scale's. Expected numbers were measured in Chromium with Chart.js 4.6.2 on the same
//! 800x400 canvas.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

fn render(json: &str) -> String {
    let spec = chartjs::parse(json, false).expect("parse error");
    render_chart(&spec)
}

const SCATTER: &str = r#"{"type":"scatter","width":800,"height":400,
    "data":{"datasets":[{"label":"A","data":[
      {"x":0.0001,"y":1},{"x":0.003,"y":2},{"x":0.2,"y":3},{"x":1,"y":4}]}]},
    "options":{"plugins":{"legend":{"display":false}},"scales":{"x":{"type":"logarithmic"}}}}"#;

#[test]
fn a_scatter_log_x_scale_turns_its_labels_and_keeps_the_ticks_chartjs_keeps() {
    let svg = render(SCATTER);
    // Chromium: labelRotation 50, and autoSkip (powers of ten as majors) keeps these
    // labelled ticks, 0.0001 first.
    let labels: Vec<&str> = svg
        .split("<text ")
        .skip(1)
        .filter(|tag| tag.contains("rotate(-50,"))
        .filter_map(|tag| tag.split('>').nth(1)?.split('<').next())
        .collect();
    assert_eq!(
        labels,
        [
            "0.0001", "0.0003", "0.0010", "0.0020", "0.0100", "0.0200", "0.1000", "0.2000",
            "0.4000", "0.6000", "0.8000", "1.0000"
        ]
    );
    // It keeps 20 ticks, the blank-label ones included: one grid line each.
    let grid = svg
        .split("<line ")
        .skip(1)
        .filter(|tag| tag.contains("y1=\"10.2\""))
        .filter(|tag| {
            let x = |name: &str| tag.split(&format!("{name}=\"")).nth(1)?.split('"').next();
            x("x1") == x("x2")
        })
        .count();
    // Plus the y axis line.
    assert_eq!(grid, 21);
}
