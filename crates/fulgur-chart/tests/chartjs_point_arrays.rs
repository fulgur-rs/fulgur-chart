//! Chart.js indexable `pointRadius` and `pointStyle`: one value per point, repeated like
//! any indexable option (`array[index % len]`).

use fulgur_chart::color::parse_color;
use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::ir::{ChartSpec, Color};
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn parse(json: &str, strict: bool) -> Result<ChartSpec, String> {
    chartjs::parse(json, strict).map_err(|error| error.to_string())
}

fn color(text: &str) -> Color {
    parse_color(text).unwrap()
}

/// Scene primitives in paint order, with clip groups (a dataset cut at its clip
/// rectangle) flattened.
fn scene_items(spec: &ChartSpec) -> Vec<Prim> {
    fn flatten(items: Vec<Prim>, out: &mut Vec<Prim>) {
        for item in items {
            match item {
                Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                    flatten(children, out)
                }
                other => out.push(other),
            }
        }
    }
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let mut out = Vec::new();
    flatten(build_scene(spec, &measurer).items, &mut out);
    out
}

/// Circle markers drawn with `fill`, in paint order: centre x and radius.
fn circles_with_fill(spec: &ChartSpec, fill_color: Color) -> Vec<(f64, f64)> {
    scene_items(spec)
        .iter()
        .filter_map(|item| match item {
            Prim::Circle { cx, r, fill, .. } if *fill == fill_color => Some((*cx, *r)),
            _ => None,
        })
        .collect()
}

/// Polygon markers (`rect`, `triangle`, …) drawn with `fill`.
fn paths_with_fill(spec: &ChartSpec, fill_color: Color) -> usize {
    scene_items(spec)
        .iter()
        .filter(|item| matches!(item, Prim::Path { fill: Some(fill), .. } if *fill == fill_color))
        .count()
}

#[test]
fn line_point_radius_arrays_size_each_point() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
          {"data":[1,2,3],"backgroundColor":"#00ff00","pointRadius":[3,6]}]}}"##,
        true,
    )
    .unwrap();
    let radii: Vec<f64> = circles_with_fill(&spec, color("#00ff00"))
        .into_iter()
        .map(|(_, r)| r)
        .collect();
    assert_eq!(radii, vec![3.0, 6.0, 3.0]);
}

#[test]
fn zero_radius_entries_hide_their_points() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
          {"data":[1,2,3],"backgroundColor":"#00ff00","pointRadius":[4,0,4]}]}}"##,
        true,
    )
    .unwrap();
    assert_eq!(circles_with_fill(&spec, color("#00ff00")).len(), 2);
}

#[test]
fn line_point_style_arrays_shape_each_point() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b","c","d"],"datasets":[
          {"data":[1,2,3,4],"backgroundColor":"#00ff00","pointStyle":["rect",false,"circle"]}]}}"##,
        true,
    )
    .unwrap();
    // a: rect, b: hidden, c: circle, d: rect again (index 3 % 3).
    assert_eq!(paths_with_fill(&spec, color("#00ff00")), 2);
    assert_eq!(circles_with_fill(&spec, color("#00ff00")).len(), 1);
}

#[test]
fn mixed_line_datasets_read_the_arrays() {
    let spec = parse(
        r##"{"type":"bar","data":{"labels":["a","b"],"datasets":[
          {"data":[1,2],"backgroundColor":"#ff0000"},
          {"type":"line","data":[1,2],"backgroundColor":"#00ff00","pointRadius":[2,7],
           "pointStyle":["circle","rect"]}]}}"##,
        true,
    )
    .unwrap();
    let radii: Vec<f64> = circles_with_fill(&spec, color("#00ff00"))
        .into_iter()
        .map(|(_, r)| r)
        .collect();
    assert_eq!(radii, vec![2.0]);
    assert_eq!(paths_with_fill(&spec, color("#00ff00")), 1);
}

#[test]
fn scatter_and_bubble_points_read_the_arrays() {
    let spec = parse(
        r##"{"type":"scatter","data":{"datasets":[
          {"data":[{"x":1,"y":1},{"x":2,"y":2},{"x":3,"y":3}],"backgroundColor":"#00ff00",
           "pointRadius":[4,8]},
          {"type":"bubble","data":[{"x":1,"y":2,"r":6},{"x":2,"y":3}],"backgroundColor":"#0000ff",
           "pointRadius":[2,9]}]}}"##,
        true,
    )
    .unwrap();
    let scatter: Vec<f64> = circles_with_fill(&spec, color("#00ff00"))
        .into_iter()
        .map(|(_, r)| r)
        .collect();
    assert_eq!(scatter, vec![4.0, 8.0, 4.0]);
    // Bubbles use `r`, and fall back to the point's own `pointRadius` without one.
    let bubbles: Vec<f64> = circles_with_fill(&spec, color("#0000ff"))
        .into_iter()
        .map(|(_, r)| r)
        .collect();
    assert_eq!(bubbles, vec![6.0, 9.0]);
}

#[test]
fn bubble_datasets_take_style_arrays_on_their_own() {
    let spec = parse(
        r##"{"type":"bubble","data":{"datasets":[
          {"data":[{"x":1,"y":1,"r":5},{"x":2,"y":2,"r":5}],"backgroundColor":"#00ff00",
           "pointStyle":["circle","rect"]}]}}"##,
        true,
    )
    .unwrap();
    assert_eq!(circles_with_fill(&spec, color("#00ff00")).len(), 1);
    assert_eq!(paths_with_fill(&spec, color("#00ff00")), 1);
}

#[test]
fn object_data_moves_the_arrays_with_each_datum() {
    // The datum for "b" comes first, so its radius (3) belongs to category "b".
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b"],"datasets":[
          {"data":[{"x":"b","y":1},{"x":"a","y":2}],"backgroundColor":"#00ff00",
           "pointRadius":[3,8]}]}}"##,
        true,
    )
    .unwrap();
    let mut points = circles_with_fill(&spec, color("#00ff00"));
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let radii: Vec<f64> = points.into_iter().map(|(_, r)| r).collect();
    assert_eq!(radii, vec![8.0, 3.0]);
}

#[test]
fn category_windows_keep_each_point_on_its_entry() {
    let spec = parse(
        r##"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
          {"data":[1,2,3],"backgroundColor":"#00ff00","pointRadius":[2,5,9]}]},
          "options":{"scales":{"x":{"min":"b"}}}}"##,
        true,
    )
    .unwrap();
    let radii: Vec<f64> = circles_with_fill(&spec, color("#00ff00"))
        .into_iter()
        .map(|(_, r)| r)
        .collect();
    assert_eq!(radii, vec![5.0, 9.0]);
}

#[test]
fn invalid_entries_are_rejected() {
    for (option, value) in [
        ("pointRadius", r#"[1,"big"]"#),
        ("pointRadius", r#""big""#),
        ("pointStyle", r#"["circle","blob"]"#),
    ] {
        let json = format!(
            r#"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"data":[1],"{option}":{value}}}]}}}}"#
        );
        assert!(
            parse(&json, true).is_err(),
            "strict must reject {option}: {value}"
        );
        assert!(
            parse(&json, false).is_err(),
            "lenient must reject {option}: {value}"
        );
    }
}

#[test]
fn bar_datasets_ignore_point_radius_arrays() {
    let spec = parse(
        r##"{"type":"bar","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"pointRadius":[3,6]}]}}"##,
        false,
    );
    assert!(spec.is_ok(), "{spec:?}");
}

#[test]
fn the_guard_checks_every_indexed_radius() {
    let spec = parse(
        r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"pointRadius":[3,1e9]}]}}"#,
        false,
    )
    .unwrap();
    let err = validate_spec(&spec, &InputLimits::default()).unwrap_err();
    assert!(err.contains("pointRadius"), "{err}");
    // A huge radius on a point whose value is missing draws nothing.
    let spec = parse(
        r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,null],"pointRadius":[3,1e9]}]}}"#,
        false,
    )
    .unwrap();
    validate_spec(&spec, &InputLimits::default()).unwrap();
}

#[test]
fn hidden_style_entries_cost_no_marker_area() {
    let labels = vec!["\"a\""; 300].join(",");
    let data = vec!["1"; 300].join(",");
    let json = |styles: &str| {
        format!(
            r#"{{"type":"line","width":8000,"height":8000,"data":{{"labels":[{labels}],
            "datasets":[{{"data":[{data}],"pointRadius":1100,"pointBorderWidth":0,"pointStyle":{styles}}}]}}}}"#
        )
    };
    // 300 × π × 1100² ≈ 1.14e9 is over the 1e9 budget; hiding every other point halves it.
    assert!(
        validate_spec(
            &parse(&json(r#""circle""#), false).unwrap(),
            &InputLimits::default()
        )
        .is_err()
    );
    validate_spec(
        &parse(&json(r#"["circle",false]"#), false).unwrap(),
        &InputLimits::default(),
    )
    .unwrap();
}
