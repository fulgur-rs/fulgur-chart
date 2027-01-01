//! Chart.js `tension` on radar lines (a closed `_fullLoop` curve) and on scatter datasets
//! with `showLine`. Expected numbers were measured in Chromium with Chart.js 4.6.2.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

fn render(json: &str) -> String {
    let spec = chartjs::parse(json, false).expect("parse error");
    render_chart(&spec)
}

/// The numbers of the first path whose data has a curve.
fn first_curve(svg: &str) -> Vec<f64> {
    let d = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .find(|d| d.contains('C'))
        .expect("a curved path");
    d.split_whitespace()
        .filter_map(|token| token.parse().ok())
        .collect()
}

#[test]
fn a_scatter_line_with_tension_curves_like_chartjs() {
    let svg = render(
        r#"{"type":"scatter","width":800,"height":400,"data":{"datasets":[{"label":"s",
            "showLine":true,"tension":0.4,"data":[{"x":1,"y":1},{"x":2,"y":5},{"x":3,"y":2},
            {"x":4,"y":4}]}]}}"#,
    );
    let n = first_curve(&svg);
    // M, then 3 segments of 3 points.
    assert_eq!(n.len(), 2 + 3 * 6, "{n:?}");
    // Chromium: the second point's incoming control point is (174.92, 50.38) and its
    // outgoing one is capped to the chart top (376.49, 32). fulgur's y labels are narrower,
    // so x can differ by a pixel or two.
    let close = |a: f64, b: f64| (a - b).abs() < 2.5;
    assert!(close(n[4], 174.92) && close(n[5], 50.38), "{n:?}");
    assert!(close(n[8], 376.49) && n[9] == 32.0, "{n:?}");
}

#[test]
fn a_radar_line_with_tension_is_a_closed_curve() {
    let svg = render(
        r#"{"type":"radar","data":{"labels":["a","b","c","d","e"],
            "datasets":[{"label":"s","data":[1,5,2,4,3],"tension":0.4}]}}"#,
    );
    let d = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .find(|d| d.contains('C'))
        .expect("a curved path");
    // One segment per point, the last back to the first, then closed.
    assert_eq!(d.matches('C').count(), 5, "{d}");
    assert!(d.trim_end().ends_with('Z'), "{d}");
    let n = first_curve(&svg);
    let (x0, y0) = (n[0], n[1]);
    assert_eq!((n[n.len() - 2], n[n.len() - 1]), (x0, y0));
    // Chromium: the first point (the centre, value 1) leaves towards b with a control point
    // at (60.49, -6.55) from it, and is entered from (-30.24, 3.28). Their ratio holds at
    // any radius.
    let (out_x, out_y) = (n[2] - x0, n[3] - y0);
    let (in_x, in_y) = (n[n.len() - 4] - x0, n[n.len() - 3] - y0);
    assert!((out_y / out_x - -6.55 / 60.49).abs() < 0.01, "{n:?}");
    assert!((in_x / out_x - -30.24 / 60.49).abs() < 0.01, "{n:?}");
    assert!((in_y / out_y - 3.28 / -6.55).abs() < 0.02, "{n:?}");
}

#[test]
fn a_scatter_curve_past_the_axis_range_is_clipped_to_the_plot() {
    let svg = render(
        r#"{"type":"scatter","width":800,"height":400,"data":{"datasets":[{"label":"s",
            "showLine":true,"tension":0.4,"data":[{"x":1,"y":1},{"x":2,"y":5},{"x":3,"y":2},
            {"x":4,"y":4}]}]},"options":{"scales":{"x":{"max":3},"y":{"max":4}}}}"#,
    );
    // The curve runs on to the points past the range, inside a clip group.
    let curve = svg
        .match_indices("<path d=\"")
        .map(|(at, _)| at)
        .find(|&at| svg[at..].split('"').nth(1).is_some_and(|d| d.contains('C')))
        .expect("a curve");
    let group = svg[..curve].rfind("<g").expect("a group around the curve");
    assert!(
        svg[group..curve].contains("clip-path="),
        "{}",
        &svg[group..curve]
    );
    assert!(!svg[group..curve].contains("</g>"), "{svg}");
}

#[test]
fn a_tension_above_one_or_below_zero_is_kept() {
    let line = |tension: &str| {
        first_curve(&render(&format!(
            r#"{{"type":"line","width":800,"height":400,"data":{{"labels":["a","b","c","d","e"],
                "datasets":[{{"label":"s","data":[1,5,2,4,1],"tension":{tension}}}]}}}}"#
        )))
    };
    let close = |a: f64, b: f64| (a - b).abs() < 2.0;
    // Chromium, tension 1.5: the first segment leaves towards (317.61, 32) (capped), and the
    // second point is entered from (32.07, 102.1).
    let n = line("1.5");
    assert!(close(n[2], 317.61) && n[3] == 32.0, "{n:?}");
    assert!(close(n[4], 32.07) && (n[5] - 102.1).abs() < 0.1, "{n:?}");
    // Chromium, tension -0.5: the second point is entered from (327.21, 32).
    let n = line("-0.5");
    assert!(close(n[4], 327.21) && n[5] == 32.0, "{n:?}");
}
