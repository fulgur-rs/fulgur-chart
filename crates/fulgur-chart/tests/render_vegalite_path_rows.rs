//! Vega-Lite lines, areas and trails with several records at one x: one vertex per record.
//! The expected coordinates are those of Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartKind;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

const RECORDS: &str = r#"[
    {"x":"B","d":"2024-01-02","y":3,"c":"p","s":1},
    {"x":"A","d":"2024-01-01","y":10,"c":"p","s":2},
    {"x":"A","d":"2024-01-01","y":4,"c":"q","s":5},
    {"x":"B","d":"2024-01-02","y":7,"c":"q","s":3},
    {"x":"A","d":"2024-01-01","y":6,"c":"p","s":4},
    {"x":"B","d":"2024-01-02","y":-2,"c":"p","s":9},
    {"x":"C","d":"2024-01-03","y":5,"c":"q","s":2},
    {"x":"C","d":"2024-01-03","y":1,"c":"p","s":3}
]"#;
const X: &str = r#""x":{"field":"x","type":"nominal"}"#;
const Y: &str = r#""y":{"field":"y","type":"quantitative"}"#;

fn json(mark: &str, encoding: &str, records: &str) -> String {
    format!(
        r#"{{"mark":"{mark}","width":300,"height":200,"data":{{"values":{records}}},"encoding":{{{encoding}}}}}"#
    )
}

/// The drawn primitives in order, without the groups around them.
fn flatten(items: &[Prim]) -> Vec<&Prim> {
    items
        .iter()
        .flat_map(|item| match item {
            Prim::Group { children, .. } => flatten(children),
            other => vec![other],
        })
        .collect()
}

/// The points of every polyline and filled path in the scene, relative to the first one.
fn paths(json: &str) -> Vec<Vec<(f64, f64)>> {
    let spec = vegalite::parse(json, false).unwrap();
    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&spec, &measurer);
    let mut found: Vec<Vec<(f64, f64)>> = flatten(&scene.items)
        .into_iter()
        .filter_map(|item| match item {
            Prim::Polyline { points, .. } => Some(points.clone()),
            Prim::Path {
                d, fill: Some(_), ..
            } => {
                let numbers: Vec<f64> = d
                    .split_whitespace()
                    .filter_map(|token| token.parse().ok())
                    .collect();
                Some(numbers.chunks(2).map(|pair| (pair[0], pair[1])).collect())
            }
            _ => None,
        })
        .collect();
    let (x0, y0) = found[0][0];
    for point in found.iter_mut().flatten() {
        *point = (
            ((point.0 - x0) * 10.0).round() / 10.0,
            ((point.1 - y0) * 10.0).round() / 10.0,
        );
    }
    found
}

#[test]
fn a_line_visits_every_record_in_x_then_data_order() {
    let nominal = paths(&json("line", &format!("{X},{Y}"), RECORDS));
    assert_eq!(
        nominal,
        [vec![
            (0.0, 0.0),
            (0.0, 100.0),
            (0.0, 66.7),
            (100.0, 116.7),
            (100.0, 50.0),
            (100.0, 200.0),
            (200.0, 83.3),
            (200.0, 150.0),
        ]]
    );
    let temporal = paths(&json(
        "line",
        &format!(r#""x":{{"field":"d","type":"temporal"}},{Y}"#),
        RECORDS,
    ));
    assert_eq!(temporal[0].len(), 8);
    assert_eq!(
        temporal[0][3..6],
        [(150.0, 116.7), (150.0, 50.0), (150.0, 200.0)]
    );
}

#[test]
fn a_colored_line_keeps_the_records_of_each_group() {
    let encoding = format!(r#"{X},{Y},"color":{{"field":"c","type":"nominal"}}"#);
    let mut lines = paths(&json("line", &encoding, RECORDS));
    lines.sort_by_key(Vec::len);
    assert_eq!(lines[0], [(0.0, 100.0), (100.0, 50.0), (200.0, 83.3)]);
    assert_eq!(
        lines[1],
        [
            (0.0, 0.0),
            (0.0, 66.7),
            (100.0, 116.7),
            (100.0, 200.0),
            (200.0, 150.0)
        ]
    );
}

#[test]
fn an_area_stacks_the_records_of_one_x() {
    let area = paths(&json("area", &format!("{X},{Y}"), RECORDS));
    let first = 90.9;
    let expected = [
        (0.0, 90.9),
        (0.0, 54.5),
        (0.0, 0.0),
        (100.0, 154.5),
        (100.0, 90.9),
        (100.0, 200.0),
        (200.0, 136.4),
        (200.0, 127.3),
        // Back along the start of each record.
        (200.0, 136.4),
        (200.0, 181.8),
        (100.0, 181.8),
        (100.0, 154.5),
        (100.0, 181.8),
        (0.0, 54.5),
        (0.0, 90.9),
        (0.0, 181.8),
    ];
    assert_eq!(area[0].len(), expected.len());
    for (&(x, y), (ex, ey)) in area[0].iter().zip(expected) {
        assert!(
            x == ex && (y + first - ey).abs() < 0.11,
            "({x}, {y}) vs ({ex}, {ey})"
        );
    }
}

#[test]
fn an_unstacked_area_overlaps_the_records() {
    // Strict mode only takes "zero" and null here.
    for stack in ["null", "false"] {
        for color in ["", r#","color":{"field":"c","type":"nominal"}"#] {
            let encoding =
                format!(r#"{X},"y":{{"field":"y","type":"quantitative","stack":{stack}}}{color}"#);
            let json = json("area", &encoding, RECORDS);
            let spec = vegalite::parse(&json, false).unwrap();
            assert!(matches!(spec.kind, ChartKind::Line { stacked: false, .. }));
            if color.is_empty() {
                // Every record starts at zero, so the 6 of A sits below its 10.
                assert_eq!(paths(&json)[0][2], (0.0, 66.7));
            }
        }
    }
}

#[test]
fn point_and_line_overlays_follow_the_stacked_records() {
    let json = json("area", &format!("{X},{Y}"), RECORDS)
        .replace(r#""area""#, r#"{"type":"area","line":true,"point":true}"#);
    let spec = vegalite::parse(&json, true).unwrap();
    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&spec, &measurer);
    let items = flatten(&scene.items);
    let line = items
        .iter()
        .find_map(|item| match item {
            Prim::Polyline { points, .. } => Some(points.clone()),
            _ => None,
        })
        .expect("the outline is drawn");
    let points: Vec<(f64, f64)> = items
        .iter()
        .filter_map(|item| match item {
            Prim::Circle { cx, cy, .. } => Some((*cx, *cy)),
            _ => None,
        })
        .collect();
    assert_eq!(line.len(), 8);
    assert_eq!(points, line);
}

#[test]
fn stacked_rows_without_categories_do_not_panic() {
    let mut spec = vegalite::parse(&json("area", &format!("{X},{Y}"), RECORDS), true).unwrap();
    spec.categories.clear();
    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let _ = fulgur_chart::layout::build_scene_checked(&spec, &measurer);
}

#[test]
fn an_explicit_aggregate_still_merges_the_records() {
    let encoding = format!(r#"{X},"y":{{"aggregate":"sum","field":"y","type":"quantitative"}}"#);
    for mark in ["line", "area"] {
        let spec = vegalite::parse(&json(mark, &encoding, RECORDS), true).unwrap();
        assert_eq!(spec.series[0].values, [20.0, 8.0, 6.0]);
        assert_eq!(spec.series[0].row_categories(), None);
    }
}

#[test]
fn one_record_per_x_keeps_one_value_per_category() {
    let records = r#"[{"x":"B","y":3},{"x":"A","y":1}]"#;
    let spec = vegalite::parse(&json("area", &format!("{X},{Y}"), records), true).unwrap();
    assert!(matches!(spec.kind, ChartKind::Line { stacked: false, .. }));
    assert_eq!(spec.series[0].values, [1.0, 3.0]);
    assert_eq!(spec.series[0].row_categories(), None);
}

#[test]
fn a_line_breaks_at_a_null_record_after_the_values_of_that_x() {
    let records =
        r#"[{"x":"A","y":4},{"x":"B","y":2},{"x":"B","y":null},{"x":"C","y":1},{"x":"D","y":0}]"#;
    let lines = paths(&json("line", &format!("{X},{Y}"), records));
    assert_eq!(
        lines,
        [
            vec![(0.0, 0.0), (75.0, 100.0)],
            vec![(150.0, 150.0), (225.0, 200.0)],
        ]
    );
}

#[test]
fn a_shared_domain_moves_every_record_of_a_layered_line() {
    let layered = format!(
        r#"{{"width":300,"height":200,"layer":[
            {{"mark":"line","data":{{"values":[{{"x":"C","y":5}},{{"x":"C","y":1}},{{"x":"B","y":3}}]}},"encoding":{{{X},{Y}}}}},
            {{"mark":"point","data":{{"values":[{{"x":"A","y":2}}]}},"encoding":{{{X},{Y}}}}}
        ]}}"#
    );
    let spec = vegalite::parse(&layered, true).unwrap();
    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&spec, &measurer);
    let line = flatten(&scene.items)
        .into_iter()
        .find_map(|item| match item {
            Prim::Polyline { points, .. } => Some(points.clone()),
            _ => None,
        })
        .expect("the line is drawn");
    assert_eq!(line.len(), 3);
    assert!((line[1].0 - line[0].0 - 100.0).abs() < 0.01, "{line:?}");
    assert_eq!(line[1].0, line[2].0);
    assert!(line[1].1 < line[2].1, "the 5 comes before the 1: {line:?}");
}

#[test]
fn vertices_count_toward_the_primitive_limit() {
    let limits = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 7,
        ..Default::default()
    };
    let spec = vegalite::parse(&json("line", &format!("{X},{Y}"), RECORDS), true).unwrap();
    let error = fulgur_chart::guard::validate_spec(&spec, &limits).unwrap_err();
    assert!(error.contains("path vertex count 8"), "{error}");
}

#[test]
fn row_categories_must_match_the_values() {
    let mut spec = vegalite::parse(&json("line", &format!("{X},{Y}"), RECORDS), true).unwrap();
    spec.series[0].values.pop();
    let error = fulgur_chart::guard::validate_spec(&spec, &Default::default()).unwrap_err();
    assert!(error.contains("row categories"), "{error}");
}

#[test]
fn a_stacked_group_with_repeated_x_passes_zero_where_it_has_no_record() {
    let records = r#"[
        {"x":"A","y":4,"c":"p"},{"x":"A","y":2,"c":"p"},{"x":"C","y":3,"c":"p"},
        {"x":"A","y":1,"c":"q"},{"x":"B","y":5,"c":"q"},{"x":"C","y":1,"c":"q"}
    ]"#;
    let encoding = format!(r#"{X},{Y},"color":{{"field":"c","type":"nominal"}}"#);
    let spec = vegalite::parse(&json("area", &encoding, records), true).unwrap();
    let group = spec.series.iter().find(|s| s.name == "p").unwrap();
    assert_eq!(group.values, [4.0, 2.0, 0.0, 3.0]);
    assert_eq!(group.row_categories(), Some(&[0, 0, 1, 2][..]));
    let style = group.line_style.as_deref().unwrap();
    assert_eq!(style.absent_categories, [false, false, true, false]);
}

#[test]
fn a_shared_domain_moves_trail_widths_with_their_records() {
    let size = r#""size":{"field":"s","type":"quantitative"}"#;
    let layered = format!(
        r#"{{"width":300,"height":200,"layer":[
            {{"mark":"point","data":{{"values":[{{"x":"A","y":2}}]}},"encoding":{{{X},{Y}}}}},
            {{"mark":"trail","data":{{"values":[{{"x":"C","y":5,"s":1}},{{"x":"C","y":1,"s":9}},{{"x":"B","y":3,"s":9}}]}},"encoding":{{{X},{Y},{size}}}}}
        ]}}"#
    );
    let spec = vegalite::parse(&layered, true).unwrap();
    let measurer = TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&spec, &measurer);
    let outline: Vec<(f64, f64)> = flatten(&scene.items)
        .into_iter()
        .find_map(|item| match item {
            Prim::Path {
                d, fill: Some(_), ..
            } if d.ends_with('Z') => Some(
                d.split_whitespace()
                    .filter_map(|token| token.parse().ok())
                    .collect::<Vec<f64>>()
                    .chunks(2)
                    .map(|pair| (pair[0], pair[1]))
                    .collect(),
            ),
            _ => None,
        })
        .expect("the trail is drawn");
    // C is vertical: narrow at its first record (the top), wide at its second (the bottom).
    let right = outline.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let top = outline.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let narrow = outline
        .iter()
        .filter(|p| p.1 < top + 1.0)
        .map(|p| p.0)
        .fold(f64::MIN, f64::max);
    assert!(right - narrow > 1.0, "{outline:?}");
}
