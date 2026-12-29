//! `stack: "normalize"` and `"center"` on Vega-Lite bars and areas, and heatmaps colored by an
//! aggregate. The expected numbers are those of Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use std::collections::BTreeMap;

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// Stacks of 10, of 4 (with a negative number) and of nothing.
fn rows() -> Value {
    json!([
        {"k": "P", "n": 1, "s": "a", "v": 2}, {"k": "P", "n": 1, "s": "b", "v": 3},
        {"k": "P", "n": 1, "s": "c", "v": 5}, {"k": "Q", "n": 11, "s": "a", "v": 1},
        {"k": "Q", "n": 11, "s": "b", "v": -1}, {"k": "Q", "n": 11, "s": "c", "v": 2},
        {"k": "R", "n": 21, "s": "a", "v": 0}, {"k": "R", "n": 21, "s": "b", "v": 0},
        {"k": "R", "n": 21, "s": "c", "v": 0}
    ])
}

fn stacked(mark: &str, stack: &str, horizontal: bool) -> Value {
    let (category, value) = if horizontal { ("y", "x") } else { ("x", "y") };
    json!({
        "width": 100, "height": 100,
        "data": {"values": rows()},
        "mark": mark,
        "encoding": {
            category: {"field": "k", "type": "nominal"},
            value: {"field": "v", "type": "quantitative", "stack": stack},
            "color": {"field": "s", "type": "nominal", "legend": null}
        }
    })
}

/// Parse in strict mode, which the typed schema must agree with.
fn parse(spec: Value) -> ChartSpec {
    if let Err(error) = serde_json::from_value::<VegaLiteSpec>(spec.clone()) {
        panic!("typed schema: {error}: {spec}");
    }
    let strict =
        vegalite::parse_value(spec.clone(), true).unwrap_or_else(|error| panic!("{error}: {spec}"));
    // Missing values are NaN, which is not equal to itself.
    let lenient = vegalite::parse_value(spec, false).unwrap();
    assert_eq!(format!("{strict:?}"), format!("{lenient:?}"));
    strict
}

fn svg(spec: Value) -> String {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
    render_svg(&scene, "sans-serif")
}

fn error(spec: Value) -> String {
    vegalite::parse_value(spec.clone(), true).expect_err(&spec.to_string());
    vegalite::parse_value(spec.clone(), false).expect_err(&spec.to_string())
}

/// The fill of a mark and its corners.
type Mark = ((u8, u8, u8), Vec<(f64, f64)>);

fn marks(items: &[Prim], found: &mut Vec<Mark>) {
    for item in items {
        match item {
            Prim::Group { children, .. } => marks(children, found),
            Prim::Rect {
                x, y, w, h, fill, ..
            } => found.push(((fill.r, fill.g, fill.b), vec![(*x, *y), (x + w, y + h)])),
            Prim::Path {
                d,
                fill: Some(fill),
                ..
            } => {
                let numbers: Vec<f64> = d
                    .split_whitespace()
                    .filter_map(|token| token.parse().ok())
                    .collect();
                found.push((
                    (fill.r, fill.g, fill.b),
                    numbers.chunks(2).map(|pair| (pair[0], pair[1])).collect(),
                ));
            }
            _ => {}
        }
    }
}

/// For each color and category, in order, the extent of its mark along the value axis, in
/// pixels from the top (or left) of the first stack.
fn extents(spec: Value, horizontal: bool) -> Vec<Vec<(f64, f64)>> {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
    let mut found = Vec::new();
    marks(&scene.items, &mut found);
    let colors = [(76, 120, 168), (245, 133, 24), (228, 87, 86)];
    let mut start = f64::INFINITY;
    let series: Vec<BTreeMap<i64, (f64, f64)>> = colors
        .into_iter()
        .map(|color| {
            let mut spans = BTreeMap::new();
            for (_, points) in found.iter().filter(|(fill, _)| *fill == color) {
                // The corners of a bar share the category of its start.
                let bar = points.len() == 2;
                for point in points {
                    let (at, value) = if horizontal {
                        (if bar { points[0].1 } else { point.1 }, point.0)
                    } else {
                        (if bar { points[0].0 } else { point.0 }, point.1)
                    };
                    start = start.min(value);
                    let span = spans
                        .entry(at.round() as i64)
                        .or_insert((f64::INFINITY, f64::NEG_INFINITY));
                    *span = (span.0.min(value), span.1.max(value));
                }
            }
            spans
        })
        .collect();
    series
        .into_iter()
        .map(|spans| {
            spans
                .into_values()
                .map(|(low, high)| (low - start, high - start))
                .collect()
        })
        .collect()
}

fn assert_extents(spec: Value, horizontal: bool, expected: [[(f64, f64); 3]; 3]) {
    let actual = extents(spec.clone(), horizontal);
    let close = actual.len() == 3
        && actual.iter().zip(&expected).all(|(actual, expected)| {
            actual.len() == 3
                && actual.iter().zip(expected).all(|(actual, expected)| {
                    (actual.0 - expected.0).abs() < 0.01 && (actual.1 - expected.1).abs() < 0.01
                })
        });
    assert!(close, "{actual:?} instead of {expected:?}: {spec}");
}

/// Shares of the absolute numbers; a stack without a sum is at the top (or left).
const NORMALIZED: [[(f64, f64); 3]; 3] = [
    [(0.0, 20.0), (0.0, 25.0), (0.0, 0.0)],
    [(20.0, 50.0), (25.0, 50.0), (0.0, 0.0)],
    [(50.0, 100.0), (50.0, 100.0), (0.0, 0.0)],
];

/// The middles of the stacks line up.
const CENTERED: [[(f64, f64); 3]; 3] = [
    [(0.0, 20.0), (30.0, 40.0), (50.0, 50.0)],
    [(20.0, 50.0), (40.0, 50.0), (50.0, 50.0)],
    [(50.0, 100.0), (50.0, 70.0), (50.0, 50.0)],
];

#[test]
fn bars_and_areas_stack_shares_and_around_the_middle() {
    for mark in ["bar", "area"] {
        assert_extents(stacked(mark, "normalize", false), false, NORMALIZED);
        assert_extents(stacked(mark, "center", false), false, CENTERED);
    }
}

#[test]
fn horizontal_bars_start_from_the_first_color() {
    assert_extents(stacked("bar", "center", true), true, CENTERED);
    assert_extents(stacked("bar", "normalize", true), true, NORMALIZED);
}

#[test]
fn areas_on_continuous_axes_stack_the_same_way() {
    for (stack, expected) in [("normalize", NORMALIZED), ("center", CENTERED)] {
        let mut spec = stacked("area", stack, false);
        spec["encoding"]["x"] = json!({"field": "n", "type": "quantitative"});
        assert_extents(spec.clone(), false, expected);
        spec["encoding"]["x"] = json!({"field": "n", "type": "temporal"});
        assert_extents(spec, false, expected);
    }
}

#[test]
fn histograms_stack_the_same_way() {
    for (stack, expected) in [("normalize", NORMALIZED), ("center", CENTERED)] {
        let mut spec = stacked("bar", stack, false);
        spec["encoding"]["x"] = json!({"field": "n", "bin": {"step": 10}});
        spec["encoding"]["y"]["aggregate"] = json!("sum");
        assert_extents(spec, false, expected);
    }
}

#[test]
fn the_axis_of_shares_has_percent_labels() {
    for mark in ["bar", "area"] {
        let shares = svg(stacked(mark, "normalize", false));
        assert!(
            shares.contains(">100%<") && shares.contains(">0%<"),
            "{mark}"
        );
        let centered = svg(stacked(mark, "center", false));
        assert!(
            !centered.contains('%') && centered.contains(">10<"),
            "{mark}"
        );
    }
}

#[test]
fn facets_center_on_the_largest_stack_of_all_parts() {
    let mut spec = stacked("bar", "center", false);
    spec["encoding"]["row"] = json!({"field": "k", "type": "nominal"});
    // Each part holds one stack, from the corner of its own view.
    assert_extents(spec, false, CENTERED);
}

#[test]
fn centered_bars_side_by_side_are_an_error() {
    let mut spec = stacked("bar", "center", false);
    spec["encoding"]["xOffset"] = json!({"field": "s", "type": "nominal"});
    assert!(
        error(spec)
            .starts_with("encoding.y.stack \"center\" is not supported with bars side by side")
    );
}

#[test]
fn an_area_cannot_stack_along_x() {
    for stack in ["normalize", "center", "zero"] {
        let mut spec = stacked("area", "normalize", false);
        spec["encoding"]["y"]["stack"] = Value::Null;
        spec["encoding"]["x"] = json!({"field": "n", "type": "quantitative", "stack": stack});
        assert!(error(spec).contains("encoding.x.stack"), "{stack}");
    }
}

#[test]
fn a_stack_on_the_binned_x_of_an_area_changes_nothing() {
    let mut spec = stacked("area", "zero", false);
    spec["encoding"]["x"] = json!({"field": "n", "type": "quantitative", "bin": true});
    let plain = vegalite::parse_value(spec.clone(), false).unwrap();
    spec["encoding"]["x"]["stack"] = json!("zero");
    let same = vegalite::parse_value(spec, false).unwrap();
    assert_eq!(format!("{plain:?}"), format!("{same:?}"));
}

#[test]
fn centered_stacks_beyond_the_largest_number_are_an_error() {
    let huge = json!([
        {"k": "P", "n": 1, "s": "a", "v": 1e308}, {"k": "P", "n": 1, "s": "b", "v": 1e308},
        {"k": "Q", "n": 11, "s": "a", "v": 1}
    ]);
    let mut specs = vec![
        stacked("bar", "center", false),
        stacked("area", "center", false),
    ];
    let mut histogram = stacked("bar", "center", false);
    histogram["encoding"]["x"] = json!({"field": "n", "type": "quantitative", "bin": true});
    specs.push(histogram);
    for mut spec in specs {
        spec["data"]["values"] = huge.clone();
        assert!(error(spec).contains("too large to stack"));
    }
}

#[test]
fn records_of_one_bar_beyond_the_largest_number_are_an_error() {
    for stack in ["center", "normalize"] {
        let mut spec = stacked("bar", stack, false);
        spec["data"]["values"] = json!([
            {"k": "P", "s": "a", "v": 1e308}, {"k": "P", "s": "a", "v": 1e308},
            {"k": "Q", "s": "a", "v": 4}
        ]);
        assert!(error(spec).contains("too large to stack"), "{stack}");
    }
}

fn heatmap(color: Value) -> Value {
    json!({
        "data": {"values": [
            {"x": "A", "y": "p", "v": 1}, {"x": "A", "y": "p", "v": 5}, {"x": "A", "y": "p", "v": 6},
            {"x": "B", "y": "p", "v": 2}, {"x": "B", "y": "q", "v": 9}, {"x": "B", "y": "q", "v": 7}
        ]},
        "mark": "rect",
        "encoding": {
            "x": {"field": "x", "type": "nominal"},
            "y": {"field": "y", "type": "nominal"},
            "color": color
        }
    })
}

/// The colors of the cells, in the order of (x, y).
fn cells(spec: Value) -> Vec<(u8, u8, u8)> {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
    let mut found = Vec::new();
    marks(&scene.items, &mut found);
    let mut cells: Vec<_> = found
        .into_iter()
        .filter(|(color, points)| *color != (255, 255, 255) && points.len() == 2)
        .map(|(color, points)| ((points[0].0 as i64, points[0].1 as i64), color))
        .collect();
    cells.sort();
    cells.into_iter().map(|(_, color)| color).collect()
}

/// The colors of one, two and three records where three is the most.
const ONE: (u8, u8, u8) = (239, 249, 189);
const TWO: (u8, u8, u8) = (69, 180, 194);
const THREE: (u8, u8, u8) = (28, 49, 133);

#[test]
fn heatmaps_count_and_take_every_aggregate() {
    let count = json!({"aggregate": "count"});
    assert_eq!(cells(heatmap(count.clone())), [THREE, ONE, TWO]);
    for operation in ["mean", "median", "distinct", "stdevp"] {
        let color = json!({"aggregate": operation, "field": "v"});
        assert_eq!(cells(heatmap(color)).len(), 3, "{operation}");
    }
    let unknown = json!({"aggregate": "middle", "field": "v"});
    assert!(error(heatmap(unknown)).starts_with("encoding.color.aggregate"));
    let drawn = svg(heatmap(count));
    assert!(drawn.contains(">Count of Records<"), "{drawn}");
}

#[test]
fn a_two_dimensional_histogram_colors_its_bins() {
    let spec = json!({
        "data": {"values": [
            {"a": 1, "b": 1}, {"a": 2, "b": 2}, {"a": 3, "b": 1}, {"a": 11, "b": 1}, {"a": 11, "b": 12},
            {"a": 12, "b": 13}
        ]},
        "mark": "rect",
        "encoding": {
            "x": {"field": "a", "type": "quantitative", "bin": {"step": 10}},
            "y": {"field": "b", "type": "quantitative", "bin": {"step": 10}},
            "color": {"aggregate": "count", "type": "quantitative"}
        }
    });
    let bins = [THREE, TWO, ONE];
    assert_eq!(cells(spec.clone()), bins);
    assert!(svg(spec.clone()).contains(">Count of Records<"));
    // Views that share the color scale share its domain.
    let mut fewer = spec.clone();
    let data = fewer.as_object_mut().unwrap().remove("data").unwrap();
    let mut filtered = fewer.clone();
    filtered["transform"] = json!([{"filter": "datum.a > 10"}]);
    let both = json!({"data": data, "hconcat": [fewer, filtered]});
    let mut expected = [THREE, TWO, ONE, TWO, ONE];
    let mut drawn = cells(both);
    expected.sort();
    drawn.sort();
    assert_eq!(drawn, expected);
}

#[test]
fn a_view_outline_can_be_hidden() {
    let mut spec = stacked("area", "zero", false);
    spec["encoding"]["x"] = json!({"field": "n", "type": "temporal"});
    spec["config"] = json!({"view": {"stroke": "transparent"}});
    parse(spec);
}

/// Whether strict mode and the typed schema both reject the spec.
fn both_reject(spec: Value) {
    assert!(
        serde_json::from_value::<VegaLiteSpec>(spec.clone()).is_err(),
        "typed schema: {spec}"
    );
    error(spec);
}

#[test]
fn ranged_marks_reject_config_that_they_ignore() {
    let histogram = |config: Value| {
        json!({
            "data": {"values": [{"n": 1}, {"n": 2}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "n", "type": "quantitative", "bin": true},
                "y": {"aggregate": "count"}
            },
            "config": config
        })
    };
    for config in [
        json!({"range": {"category": "red"}}),
        json!({"view": {"foo": 1}}),
    ] {
        both_reject(histogram(config));
    }
    // The default mode draws the marks without a default that none of them takes.
    let unknown = histogram(json!({"bar": {"foo": 1}}));
    assert!(serde_json::from_value::<VegaLiteSpec>(unknown.clone()).is_err());
    vegalite::parse_value(unknown, true).unwrap_err();
    for stroke in [json!("transparent"), Value::Null] {
        parse(histogram(json!({"view": {"stroke": stroke}})));
    }
}

#[test]
fn ticks_take_a_hidden_outline_too() {
    parse(json!({
        "data": {"values": [{"v": 1}]},
        "mark": "tick",
        "encoding": {"x": {"field": "v", "type": "quantitative"}},
        "config": {"view": {"stroke": "transparent"}}
    }));
}

#[test]
fn colors_that_only_heatmaps_take_are_rejected_by_both_schemas() {
    both_reject(json!({
        "data": {"values": [{"m": 1, "v": 2}]},
        "mark": "area",
        "encoding": {
            "x": {"field": "m", "type": "quantitative"},
            "y": {"aggregate": "count"},
            "color": {"aggregate": "count"}
        }
    }));
    both_reject(heatmap(
        json!({"aggregate": "max", "field": "v", "type": "nominal"}),
    ));
}

#[test]
fn the_field_of_an_extreme_record_is_a_category() {
    // The largest numbers of the cells are 6, 2 and 9.
    let color = json!({"aggregate": {"argmax": "v"}, "field": "v"});
    let (blue, orange, red) = ((76, 120, 168), (245, 133, 24), (228, 87, 86));
    assert_eq!(cells(heatmap(color.clone())), [orange, blue, red]);
    assert!(svg(heatmap(color.clone())).contains(">v for max v<"));
    let mut points = heatmap(color);
    points["mark"] = json!("circle");
    points["encoding"]["x"] = json!({"field": "v", "type": "quantitative", "aggregate": "max"});
    let drawn = svg(points);
    assert!(drawn.contains("#f58518") && drawn.contains(">v for max v<"));
}

#[test]
fn a_lone_aggregate_keeps_the_percent_labels_of_its_stack() {
    let spec = |stack: &str| {
        json!({
            "data": {"values": [{"k": "P", "v": 3}, {"k": "Q", "v": 5}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "k", "type": "nominal"},
                "y": {"field": "v", "aggregate": "sum", "type": "quantitative", "stack": stack}
            }
        })
    };
    assert!(svg(spec("normalize")).contains(">400%<"));
    let mut facets = spec("normalize");
    facets["encoding"]["row"] = json!({"field": "k", "type": "nominal"});
    assert!(svg(facets).contains(">400%<"));
    assert!(!svg(spec("center")).contains('%'));
}

#[test]
fn records_of_one_bar_stack_by_their_magnitudes() {
    let mut spec = stacked("bar", "center", false);
    spec["data"]["values"] = json!([
        {"k": "P", "s": "a", "v": 4}, {"k": "P", "s": "a", "v": -3}, {"k": "P", "s": "b", "v": 3},
        {"k": "Q", "s": "b", "v": 2}
    ]);
    assert_eq!(
        extents(spec, false)[..2],
        [vec![(0.0, 70.0)], vec![(70.0, 100.0), (40.0, 60.0)]]
    );
}

#[test]
fn picked_colors_share_an_ordered_domain_between_facets() {
    // Vega-Lite orders 4, 7, 9 over both parts.
    let spec = json!({
        "data": {"values": [
            {"k": "P", "v": 9, "g": 1}, {"k": "Q", "v": 4, "g": 1}, {"k": "R", "v": 7, "g": 2}
        ]},
        "mark": "rect",
        "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "g", "type": "nominal"},
            "column": {"field": "g", "type": "nominal"},
            "color": {"aggregate": {"argmax": "g"}, "field": "v"}
        }
    });
    let (blue, orange, red) = ((76, 120, 168), (245, 133, 24), (228, 87, 86));
    let mut drawn = cells(spec);
    drawn.truncate(3);
    assert_eq!(drawn, [red, blue, orange]);
}

#[test]
fn time_unit_colors_of_a_histogram_stack_by_their_dates() {
    // Alphabetically, Feb would come before Jan.
    for horizontal in [true, false] {
        let (bin, value) = if horizontal { ("y", "x") } else { ("x", "y") };
        let spec = json!({
            "width": 100, "height": 100,
            "data": {"values": [
                {"n": 1, "d": "2020-01-05", "v": 2}, {"n": 2, "d": "2020-02-05", "v": 3}
            ]},
            "mark": "bar",
            "encoding": {
                bin: {"field": "n", "bin": {"step": 10}},
                value: {"field": "v", "type": "quantitative", "aggregate": "sum"},
                "color": {"field": "d", "timeUnit": "month", "type": "ordinal", "legend": null}
            }
        });
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
        let mut found = Vec::new();
        marks(&scene.items, &mut found);
        let mut bars: Vec<(f64, f64)> = found
            .into_iter()
            .filter(|(color, _)| *color != (255, 255, 255))
            .map(|(_, corners)| {
                let [start, end] = [corners[0], corners[1]];
                if horizontal {
                    (start.0, end.0 - start.0)
                } else {
                    (start.1, end.1 - start.1)
                }
            })
            .collect();
        bars.sort_by(|a, b| a.0.total_cmp(&b.0));
        // January (2 of 5) is on the left, or on the top.
        let lengths: Vec<f64> = bars.iter().map(|bar| bar.1.round()).collect();
        assert_eq!(lengths, [40.0, 60.0], "horizontal: {horizontal}");
    }
}

#[test]
fn facets_center_on_stacks_of_equal_dates() {
    // The first stack ends at one time in two spellings: the largest total is 10, not 5.
    let spec = |second: &str| {
        json!({
            "data": {"values": [
                {"g": "a", "c": "x", "s": "2020-01-01", "e": "2020-01-02", "v": 5},
                {"g": "a", "c": "y", "s": "2020-01-01", "e": second, "v": 5},
                {"g": "b", "c": "x", "s": "2020-01-01", "e": "2020-01-02", "v": 4}
            ]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "s", "type": "temporal"},
                "x2": {"field": "e"},
                "y": {"field": "v", "type": "quantitative", "stack": "center"},
                "color": {"field": "c", "type": "nominal"},
                "row": {"field": "g", "type": "nominal"}
            }
        })
    };
    assert_eq!(svg(spec("2020-01-02T00:00:00Z")), svg(spec("2020-01-02")));
}
