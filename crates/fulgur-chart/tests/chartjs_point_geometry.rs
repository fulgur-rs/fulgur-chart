//! Chart.js point marker shapes follow `drawPoint`: every style is inscribed in the point
//! circle, and `pointRotation` turns it.

use fulgur_chart::color::parse_color;
use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{Color, DatasetPointStyle};
use fulgur_chart::layout::build_scene;
use fulgur_chart::layout::common::chartjs_point_marker;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

const CX: f64 = 100.0;
const CY: f64 = 50.0;
const R: f64 = 10.0;

fn color(text: &str) -> Color {
    parse_color(text).unwrap()
}

fn marker(style: DatasetPointStyle, width: f64, rotation: f64) -> Vec<Prim> {
    let mut items = Vec::new();
    chartjs_point_marker(
        &mut items,
        CX,
        CY,
        R,
        color("#36a2eb"),
        color("#ff0000"),
        width,
        Some(style),
        rotation,
    );
    items
}

/// The numbers of a path's `d`, in order.
fn path_numbers(prim: &Prim) -> Vec<f64> {
    let Prim::Path { d, .. } = prim else {
        panic!("expected a path, got {prim:?}");
    };
    d.split_whitespace()
        .filter_map(|token| token.parse().ok())
        .collect()
}

/// The end points of every segment of a stroke-only shape, rounded to 0.01px. Chart.js
/// strokes a shape's segments as one path, so they must arrive as one stroke-only path.
fn segments(items: &[Prim]) -> Vec<[f64; 4]> {
    let [prim @ Prim::Path { fill: None, .. }] = items else {
        panic!("expected one stroke-only path, got {items:?}");
    };
    let round = |value: f64| (value * 100.0).round() / 100.0;
    path_numbers(prim)
        .chunks(4)
        .map(|chunk| {
            [
                round(chunk[0]),
                round(chunk[1]),
                round(chunk[2]),
                round(chunk[3]),
            ]
        })
        .collect()
}

fn close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 0.01, "{actual:?} vs {expected:?}");
    }
}

#[test]
fn rect_is_inscribed_in_the_point_circle() {
    let items = marker(DatasetPointStyle::Rect, 1.0, 0.0);
    let half = R * std::f64::consts::FRAC_1_SQRT_2;
    close(
        &path_numbers(&items[0]),
        &[
            CX - half,
            CY - half,
            CX + half,
            CY - half,
            CX + half,
            CY + half,
            CX - half,
            CY + half,
        ],
    );
}

#[test]
fn rotated_rect_turns_into_a_diamond_like_rect_rot() {
    // Chart.js draws a rotated rect as rectRot at rotation + 45°, so 45° is axis-aligned
    // with corners on the circle.
    let items = marker(DatasetPointStyle::Rect, 1.0, 45.0);
    close(
        &path_numbers(&items[0]),
        &[CX, CY - R, CX + R, CY, CX, CY + R, CX - R, CY],
    );
    let diamond = marker(DatasetPointStyle::RectRot, 1.0, 0.0);
    close(
        &path_numbers(&diamond[0]),
        &[CX - R, CY, CX, CY - R, CX + R, CY, CX, CY + R],
    );
}

#[test]
fn triangle_corners_sit_on_the_circle() {
    let items = marker(DatasetPointStyle::Triangle, 1.0, 0.0);
    let (sin, cos) = (2.0 * std::f64::consts::PI / 3.0).sin_cos();
    close(
        &path_numbers(&items[0]),
        &[
            CX,
            CY - R,
            CX + sin * R,
            CY - cos * R,
            CX - sin * R,
            CY - cos * R,
        ],
    );
    // A 180° rotation points it down.
    let flipped = marker(DatasetPointStyle::Triangle, 1.0, 180.0);
    close(&path_numbers(&flipped[0])[..2], &[CX, CY + R]);
}

#[test]
fn rect_rounded_uses_chartjs_corner_arcs() {
    let items = marker(DatasetPointStyle::RectRounded, 1.0, 0.0);
    let Prim::Path { d, .. } = &items[0] else {
        panic!("expected a path");
    };
    assert_eq!(d.matches(" A ").count(), 4, "{d}");
    // Arc radius 0.516r, centred 0.484r·√½ from the point centre on each diagonal; the
    // first arc starts at the left edge of the top-left corner.
    let corner = R * 0.516;
    let offset = (R - corner) * std::f64::consts::FRAC_1_SQRT_2;
    let numbers = path_numbers(&items[0]);
    close(
        &numbers[..4],
        &[CX - offset - corner, CY - offset, corner, corner],
    );
}

#[test]
fn cross_styles_and_star_are_strokes_within_the_radius() {
    let diagonal = R * std::f64::consts::FRAC_1_SQRT_2;
    let round = |value: f64| (value * 100.0).round() / 100.0;
    assert_eq!(
        segments(&marker(DatasetPointStyle::Cross, 1.0, 0.0)),
        vec![[CX - R, CY, CX + R, CY], [CX, CY - R, CX, CY + R]]
    );
    let cross_rot = segments(&marker(DatasetPointStyle::CrossRot, 1.0, 0.0));
    assert_eq!(
        cross_rot,
        vec![
            [
                round(CX - diagonal),
                round(CY - diagonal),
                round(CX + diagonal),
                round(CY + diagonal)
            ],
            [
                round(CX + diagonal),
                round(CY - diagonal),
                round(CX - diagonal),
                round(CY + diagonal)
            ],
        ]
    );
    let star = segments(&marker(DatasetPointStyle::Star, 1.0, 0.0));
    assert_eq!(star.len(), 4);
    assert_eq!(&star[2..], &cross_rot[..]);
}

#[test]
fn line_spans_the_diameter_and_dash_runs_from_the_centre() {
    assert_eq!(
        segments(&marker(DatasetPointStyle::Line, 1.0, 0.0)),
        vec![[CX - R, CY, CX + R, CY]]
    );
    assert_eq!(
        segments(&marker(DatasetPointStyle::Dash, 1.0, 0.0)),
        vec![[CX, CY, CX + R, CY]]
    );
    assert_eq!(
        segments(&marker(DatasetPointStyle::Dash, 1.0, 90.0)),
        vec![[CX, CY, CX, CY + R]]
    );
}

#[test]
fn zero_width_points_fill_without_an_outline() {
    let items = marker(DatasetPointStyle::Triangle, 0.0, 0.0);
    let Prim::Path {
        stroke,
        stroke_width,
        ..
    } = &items[0]
    else {
        panic!("expected a path");
    };
    assert!(stroke.is_none());
    assert_eq!(*stroke_width, 0.0);
    assert!(marker(DatasetPointStyle::Star, 0.0, 0.0).is_empty());
    assert!(marker(DatasetPointStyle::Line, 0.0, 0.0).is_empty());
}

#[test]
fn non_positive_radii_draw_nothing() {
    for r in [0.0, -1.0, f64::NAN] {
        let mut items = Vec::new();
        chartjs_point_marker(
            &mut items,
            CX,
            CY,
            r,
            color("#000"),
            color("#000"),
            1.0,
            None,
            0.0,
        );
        assert!(items.is_empty(), "{r}");
    }
}

/// The first point marker path of a chart, as its numbers.
fn first_marker(json: &str) -> Vec<f64> {
    let spec = chartjs::parse(json, true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = build_scene(&spec, &measurer);
    let path = scene
        .items
        .iter()
        .find(
            |item| matches!(item, Prim::Path { fill: Some(fill), .. } if *fill == color("#ff0000")),
        )
        .expect("a marker path");
    path_numbers(path)
}

#[test]
fn point_rotation_reads_one_value_or_an_array() {
    let spec = |rotation: &str| {
        format!(
            r##"{{"type":"line","data":{{"labels":["a","b"],"datasets":[{{"data":[1,2],
            "pointStyle":"triangle","pointBackgroundColor":"#ff0000","pointRadius":10,
            "pointRotation":{rotation}}}]}}}}"##
        )
    };
    let upright = first_marker(&spec("0"));
    let flipped = first_marker(&spec("180"));
    let from_array = first_marker(&spec("[180, 0]"));
    // The apex moves from above the centre to below it.
    assert!(
        (flipped[1] - upright[1] - 20.0).abs() < 0.01,
        "{upright:?} {flipped:?}"
    );
    close(&from_array, &flipped);
}

#[test]
fn invalid_point_rotation_is_an_error_in_strict_mode_only() {
    let json =
        r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1],"pointRotation":"x"}]}}"#;
    let err = chartjs::parse(json, true).unwrap_err().to_string();
    assert!(err.contains("pointRotation must be a number"), "{err}");
    chartjs::parse(json, false).unwrap();
}
