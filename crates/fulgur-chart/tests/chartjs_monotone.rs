//! Chart.js `cubicInterpolationMode: 'monotone'` follows `splineCurveMonotone`: the end
//! tangents are the end segments' slopes, and tangents are scaled back where the curve would
//! overshoot. Expected numbers were measured in Chromium with Chart.js 4.6.2.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::render::render_chart;

/// The numbers of the first curved path.
fn curve(json: &str) -> Vec<f64> {
    let spec = chartjs::parse(json, false).expect("parse error");
    let svg = render_chart(&spec);
    svg.split("<path d=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .find(|d| d.contains('C'))
        .expect("a curved path")
        .split_whitespace()
        .filter_map(|token| token.parse().ok())
        .collect()
}

#[test]
fn the_end_tangents_follow_the_end_segments() {
    let n = curve(
        r#"{"type":"line","width":800,"height":400,"data":{"labels":["a","b","c","d","e"],
            "datasets":[{"label":"s","data":[1,5,2,5,1],"cubicInterpolationMode":"monotone"}]},
            "options":{"scales":{"y":{"max":5}}}}"#,
    );
    // Chromium: the first control point is at (95.52, 258.4), a third of the way along the
    // first segment's slope. d3's monotoneX put it at y 201.8.
    assert!(
        (n[2] - 95.52).abs() < 2.0 && (n[3] - 258.4).abs() < 0.1,
        "{n:?}"
    );
    // The last segment comes in from (730.05, 258.4).
    let len = n.len();
    assert!(
        (n[len - 4] - 730.05).abs() < 2.0 && (n[len - 3] - 258.4).abs() < 0.1,
        "{n:?}"
    );
}

#[test]
fn overshooting_tangents_are_scaled_back() {
    let n = curve(
        r#"{"type":"line","width":800,"height":400,"data":{"labels":["a","b","c","d","e","f"],
            "datasets":[{"label":"s","data":[1,1.2,8,9,3,3.5],"cubicInterpolationMode":"monotone"}]}}"#,
    );
    // Chromium's control points around the rise from b to c: (227.89, 354.63) and
    // (279.43, 116.9).
    assert!(
        (n[8] - 227.89).abs() < 2.0 && (n[9] - 354.63).abs() < 0.1,
        "{n:?}"
    );
    assert!(
        (n[10] - 279.43).abs() < 2.0 && (n[11] - 116.9).abs() < 0.1,
        "{n:?}"
    );
}
