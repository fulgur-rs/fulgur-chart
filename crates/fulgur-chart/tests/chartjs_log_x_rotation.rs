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

/// The turned x labels. Chart.js turns them by at most `maxRotation` (50°), less when the
/// widest label is short: reversed, the one-decimal labels ("0.0", 16.7px wide in Noto Sans)
/// fit at 49.2° (`asin(1) - asin(lineHeight / diagonal)`).
fn turned_labels(svg: &str) -> Vec<&str> {
    svg.split("<text ")
        .skip(1)
        .filter(|tag| tag.contains("rotate(-50,") || tag.contains("rotate(-49."))
        .filter_map(|tag| tag.split('>').nth(1)?.split('<').next())
        .collect()
}

#[test]
fn without_majors_the_log_ticks_are_spaced_alike() {
    // `ticks.major.enabled: false`: autoSkip keeps every third tick from 0.0001.
    let svg = render(&SCATTER.replace(
        r#""type":"logarithmic"}"#,
        r#""type":"logarithmic","ticks":{"major":{"enabled":false}}}"#,
    ));
    assert_eq!(
        turned_labels(&svg),
        [
            "0.0001", "0.0003", "0.0005", "0.0015", "0.0030", "0.0050", "0.0150", "0.0300",
            "0.0500", "0.1500", "0.3000", "0.5000", "0.7000", "0.9000"
        ]
    );
}

#[test]
fn a_reversed_log_x_scale_skips_from_its_left_end() {
    // Reversed, Chart.js auto-skips from 1 down; the labels keep the reversed ticks' one
    // decimal (the formatter reads the first gap, 1 − 0.8).
    let svg = render(&SCATTER.replace(
        r#""type":"logarithmic"}"#,
        r#""type":"logarithmic","reverse":true}"#,
    ));
    let mut labels = turned_labels(&svg);
    labels.sort_unstable();
    assert_eq!(
        labels,
        [
            "0.0", "0.0", "0.0", "0.0", "0.0", "0.0", "0.0", "0.1", "0.2", "1.0"
        ]
    );
}
