//! Where Vega-Lite `text`, `point`, `circle` and `square` marks stand without a scale and on
//! stacks, and the labels of aggregated texts. The expected numbers are those of Vega 6.4 /
//! Vega-Lite 6.5 for the same specs.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec};
use fulgur_chart::layout;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn rows() -> Value {
    json!([
        {"k": "A", "s": "a", "n": 1, "v": 2}, {"k": "A", "s": "b", "n": 2, "v": 3},
        {"k": "A", "s": "c", "n": 12, "v": 5}, {"k": "B", "s": "a", "n": 21, "v": 1},
        {"k": "B", "s": "b", "n": 22, "v": -1}, {"k": "B", "s": "c", "n": 33, "v": 2}
    ])
}

/// The unit below a mark at the top left corner of the view, from which places are measured.
fn over_corner(mark: Value, encoding: Value) -> Value {
    json!({
        "width": 100, "height": 100,
        "data": {"values": rows()},
        "layer": [
            {"mark": mark, "encoding": encoding},
            {
                "data": {"values": [{}]},
                "mark": {"type": "text", "text": "@"},
                "encoding": {"x": {"value": 0}, "y": {"value": 0}}
            }
        ]
    })
}

/// Parse in strict mode, which the typed schema must agree with.
fn parse(spec: Value) -> ChartSpec {
    if let Err(error) = serde_json::from_value::<VegaLiteSpec>(spec.clone()) {
        panic!("typed schema: {error}: {spec}");
    }
    let strict =
        vegalite::parse_value(spec.clone(), true).unwrap_or_else(|error| panic!("{error}: {spec}"));
    let lenient = vegalite::parse_value(spec, false).unwrap();
    assert_eq!(format!("{strict:?}"), format!("{lenient:?}"));
    strict
}

fn error(spec: Value) -> String {
    vegalite::parse_value(spec.clone(), true).expect_err(&spec.to_string());
    vegalite::parse_value(spec.clone(), false).expect_err(&spec.to_string())
}

/// The red marks and the one in the corner, by their labels. Points have none.
fn collect(items: &[Prim], origin: (f64, f64), found: &mut Vec<(String, f64, f64)>) {
    for item in items {
        let (label, color, x, y) = match item {
            Prim::Group {
                translate_x,
                translate_y,
                children,
                ..
            } => {
                let origin = (origin.0 + translate_x, origin.1 + translate_y);
                collect(children, origin, found);
                continue;
            }
            Prim::StyledText(text) => (text.content.as_str(), text.fill, text.x, text.y),
            Prim::Circle { cx, cy, stroke, .. } => ("", *stroke, *cx, *cy),
            _ => continue,
        };
        if label == "@" || (color.r, color.g, color.b) == (255, 0, 0) {
            found.push((label.to_owned(), x + origin.0, y + origin.1));
        }
    }
}

fn assert_places(mark: Value, encoding: Value, expected: &[(&str, f64, f64)]) {
    assert_spec_places(over_corner(mark, encoding), expected);
}

fn assert_spec_places(spec: Value, expected: &[(&str, f64, f64)]) {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec.clone()), &measurer).unwrap();
    let mut found = Vec::new();
    collect(&scene.items, (0.0, 0.0), &mut found);
    let corner = found.iter().position(|(label, ..)| label == "@").unwrap();
    let (_, left, top) = found.remove(corner);
    let close = found.len() == expected.len()
        && found.iter().zip(expected).all(|(found, expected)| {
            found.0 == expected.0
                && (found.1 - left - expected.1).abs() < 0.1
                && (found.2 - top - expected.2).abs() < 0.1
        });
    assert!(
        close,
        "{found:?} from ({left}, {top}) instead of {expected:?}: {spec}"
    );
}

#[test]
fn middle_of_segments() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "k", "type": "nominal"}, "y": {"field": "v", "type": "quantitative", "stack": "zero", "bandPosition": 0.5}, "text": {"field": "v", "type": "quantitative"}, "detail": {"field": "s", "type": "nominal"}}),
        &[
            ("2", 25.0, 9.1),
            ("3", 25.0, 31.8),
            ("5", 25.0, 68.2),
            ("1", 75.0, 68.2),
            ("\u{2212}1", 75.0, 95.5),
            ("2", 75.0, 81.8),
        ],
    );
}

#[test]
fn ends_of_shares() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"y": {"field": "k", "type": "nominal"}, "x": {"field": "v", "type": "quantitative", "stack": "normalize"}, "text": {"field": "s", "type": "nominal"}}),
        &[
            ("a", 20.0, 25.0),
            ("b", 50.0, 25.0),
            ("c", 100.0, 25.0),
            ("a", 25.0, 75.0),
            ("b", 50.0, 75.0),
            ("c", 100.0, 75.0),
        ],
    );
}

#[test]
fn aggregated_stacks() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "k", "type": "nominal"}, "y": {"field": "v", "type": "quantitative", "aggregate": "sum", "stack": true, "bandPosition": 0.25}, "text": {"field": "v", "type": "quantitative", "aggregate": "mean", "format": ".1f"}, "detail": [{"field": "s", "type": "nominal"}]}),
        &[
            ("2.0", 25.0, 13.6),
            ("3.0", 25.0, 38.6),
            ("5.0", 25.0, 79.5),
            ("1.0", 75.0, 70.5),
            ("\u{2212}1.0", 75.0, 93.2),
            ("2.0", 75.0, 86.4),
        ],
    );
}

#[test]
fn largest_label() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "k", "type": "nominal"}, "y": {"field": "v", "type": "quantitative", "aggregate": "max"}, "text": {"field": "s", "type": "nominal", "aggregate": {"argmax": "v"}}}),
        &[("c", 25.0, 0.0), ("c", 75.0, 60.0)],
    );
}

#[test]
fn counts_in_the_middle() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "k", "type": "nominal"}, "text": {"aggregate": "count"}}),
        &[("3", 25.0, 50.0), ("3", 75.0, 50.0)],
    );
}

#[test]
fn mark_places() {
    assert_places(
        json!({"type": "text", "color": "#ff0000", "x": 30, "y": "height"}),
        json!({"text": {"value": "t"}}),
        &[
            ("t", 30.0, 100.0),
            ("t", 30.0, 100.0),
            ("t", 30.0, 100.0),
            ("t", 30.0, 100.0),
            ("t", 30.0, 100.0),
            ("t", 30.0, 100.0),
        ],
    );
}

#[test]
fn channel_places_win() {
    assert_places(
        json!({"type": "text", "color": "#ff0000", "x": 30, "dx": 7, "xOffset": 3, "yOffset": -4}),
        json!({"x": {"value": "width"}, "y": {"value": 13}, "text": {"value": "t"}}),
        &[
            ("t", 110.0, 9.0),
            ("t", 110.0, 9.0),
            ("t", 110.0, 9.0),
            ("t", 110.0, 9.0),
            ("t", 110.0, 9.0),
            ("t", 110.0, 9.0),
        ],
    );
}

#[test]
fn bins() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "n", "type": "quantitative", "bin": {"step": 10}}, "y": {"aggregate": "count"}, "text": {"field": "v", "type": "quantitative", "aggregate": "stdev", "format": ".2f"}}),
        &[
            ("0.71", 12.5, 0.0),
            ("NaN", 37.5, 50.0),
            ("1.41", 62.5, 0.0),
            ("NaN", 87.5, 50.0),
        ],
    );
}

#[test]
fn points_stand_at_the_ends_of_their_parts() {
    assert_places(
        json!({"type": "point", "color": "#ff0000"}),
        json!({
            "x": {"field": "v", "type": "quantitative", "stack": "normalize"},
            "y": {"field": "k", "type": "nominal"},
            "detail": {"field": "s", "type": "nominal"}
        }),
        &[
            ("", 20.0, 25.0),
            ("", 50.0, 25.0),
            ("", 100.0, 25.0),
            ("", 25.0, 75.0),
            ("", 50.0, 75.0),
            ("", 100.0, 75.0),
        ],
    );
}

#[test]
fn labels_have_twelve_digits_by_default() {
    let mut spec = over_corner(
        json!("text"),
        json!({"text": {"field": "v", "type": "quantitative"}}),
    );
    spec["data"]["values"] = json!([{"v": 0.1234567890123456}, {"v": -4.0}]);
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
    let svg = fulgur_chart::svg::render_svg(&scene, "sans-serif");
    assert!(svg.contains(">0.123456789012<") && svg.contains(">\u{2212}4<"));
}

#[test]
fn a_bar_with_one_aggregate_points_away_from_untyped_numbers() {
    let spec = |x: Value, y: Value| {
        json!({
            "data": {"values": [{"age": 10, "v": 3}, {"age": 5, "v": 4}]},
            "mark": "bar", "encoding": {"x": x, "y": y}
        })
    };
    let sum = json!({"field": "v", "aggregate": "sum"});
    let age = json!({"field": "age"});
    for (spec, is_horizontal) in [
        (spec(sum.clone(), age.clone()), true),
        (spec(age, sum), false),
    ] {
        let spec = parse(spec);
        assert!(
            matches!(spec.kind, ChartKind::Bar { horizontal, .. } if horizontal == is_horizontal)
        );
        assert_eq!(spec.categories, ["5", "10"]);
    }
}

#[test]
fn places_and_stacks_that_mean_nothing_are_errors() {
    let y = |stack: Value, position: Value| {
        json!({
            "x": {"field": "k", "type": "nominal"},
            "y": {
                "field": "v", "type": "quantitative", "stack": stack, "bandPosition": position
            },
            "text": {"field": "s"}
        })
    };
    let place = |value: Value| json!({"y": {"value": value}, "text": {"field": "s"}});
    for (mark, encoding, message) in [
        (
            json!("text"),
            y(json!("center"), Value::Null),
            "stack \"center\" is not supported",
        ),
        (
            json!("text"),
            y(json!("zero"), json!(2)),
            "bandPosition must be a number from 0 to 1",
        ),
        (
            json!("text"),
            place(json!("width")),
            "encoding.y.value must be a number or \"height\"",
        ),
        (
            json!("text"),
            place(Value::Null),
            "encoding.y.value must be a number or \"height\"",
        ),
        (
            json!({"type": "text", "x": "height"}),
            y(Value::Null, Value::Null),
            "mark.x must be a number or \"width\"",
        ),
        (
            json!("text"),
            json!({"x": {"field": "k", "type": "nominal", "bandPosition": 0}, "text": {"field": "s"}}),
            "encoding.x.bandPosition is only supported on numbers",
        ),
        (
            json!("circle"),
            json!({
                "longitude": {"field": "n", "type": "quantitative"},
                "latitude": {"field": "v", "type": "quantitative"}
            }),
            "encoding.longitude is not supported on circle marks",
        ),
        (
            json!("point"),
            json!({"y": {"field": "v", "stack": "zero"}}),
            "encoding.y.stack needs \"type\": \"quantitative\"",
        ),
        (
            json!("point"),
            json!({"y": {"field": "s", "type": "quantitative", "stack": "zero"}}),
            "フィールド s は数値である必要があります",
        ),
        (
            json!("point"),
            json!({
                "y": {"field": "v", "type": "quantitative", "stack": "zero"},
                "color": {"field": "s", "type": "nominal"},
                "order": {"field": "s"}
            }),
            "encoding.order is not supported on stacks",
        ),
        (
            json!("point"),
            json!({
                "y": {"field": "v", "type": "quantitative", "stack": "zero"},
                "color": {"field": "s", "type": "nominal"},
                "order": [{"field": "s", "sort": "descending"}]
            }),
            "encoding.order is not supported on stacks",
        ),
        (
            json!("text"),
            json!({"text": {"value": "a"}, "detail": {"field": "s", "type": "other"}}),
            "encoding.detail.type must be one of",
        ),
        (
            json!("text"),
            json!({
                "x": {"field": "n", "type": "quantitative", "bin": "binned"},
                "x2": {"field": "v"},
                "text": {"field": "s"}
            }),
            "text mark does not support encoding.x2",
        ),
        (
            json!("text"),
            json!({"text": {"field": "s"}, "color": {"field": "v", "aggregate": "sum"}}),
            "encoding.color.aggregate \"sum\" is not supported on text marks",
        ),
    ] {
        let error = error(over_corner(mark, encoding));
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn stacked_labels_beyond_the_largest_number_are_an_error() {
    let mut spec = over_corner(
        json!("text"),
        json!({
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative", "stack": "zero"},
            "text": {"field": "s"}
        }),
    );
    spec["data"]["values"] =
        json!([{"k": "A", "s": "a", "v": 1e308}, {"k": "A", "s": "b", "v": 1e308}]);
    assert!(error(spec).contains("too large to stack"));
}

#[test]
fn stacks_along_their_own_field() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "v", "type": "quantitative", "stack": "zero"}, "y": {"field": "v", "type": "quantitative"}, "text": {"field": "v", "type": "quantitative"}}),
        &[
            ("2", 28.6, 50.0),
            ("3", 64.3, 33.3),
            ("5", 100.0, 0.0),
            ("1", 14.3, 66.7),
            ("\u{2212}1", 0.0, 100.0),
            ("2", 42.9, 50.0),
        ],
    );
}

#[test]
fn shares_with_an_aggregate_of_the_same_field() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "v", "type": "quantitative", "aggregate": "sum", "stack": "normalize", "bandPosition": 0}, "y": {"field": "k", "type": "nominal"}, "text": {"field": "v", "type": "quantitative", "aggregate": "mean"}, "detail": {"field": "s", "type": "nominal"}}),
        &[
            ("2", 0.0, 25.0),
            ("3", 20.0, 25.0),
            ("5", 50.0, 25.0),
            ("1", 0.0, 75.0),
            ("\u{2212}1", 25.0, 75.0),
            ("2", 50.0, 75.0),
        ],
    );
}

#[test]
fn only_numbers_stack() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "k", "type": "nominal", "stack": "zero"}, "y": {"field": "v", "type": "quantitative", "stack": "zero"}, "text": {"field": "s", "type": "nominal"}}),
        &[
            ("a", 25.0, 0.0),
            ("b", 25.0, 18.2),
            ("c", 25.0, 45.5),
            ("a", 75.0, 63.6),
            ("b", 75.0, 100.0),
            ("c", 75.0, 72.7),
        ],
    );
}

#[test]
fn sorts_by_the_sum_of_a_stack() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "k", "type": "nominal", "sort": "y"}, "y": {"field": "v", "type": "quantitative", "stack": "zero"}, "text": {"field": "s", "type": "nominal"}}),
        &[
            ("a", 75.0, 0.0),
            ("b", 75.0, 18.2),
            ("c", 75.0, 45.5),
            ("a", 25.0, 63.6),
            ("b", 25.0, 100.0),
            ("c", 25.0, 72.7),
        ],
    );
}

#[test]
fn sorts_by_the_aggregate_of_all_records() {
    assert_places(
        json!({"type": "text", "color": "#ff0000"}),
        json!({"x": {"field": "k", "type": "nominal", "sort": "y"}, "y": {"field": "v", "type": "quantitative", "aggregate": "min"}, "text": {"aggregate": "count"}, "detail": {"field": "s", "type": "nominal"}}),
        &[
            ("1", 75.0, 50.0),
            ("1", 75.0, 33.3),
            ("1", 75.0, 0.0),
            ("1", 25.0, 66.7),
            ("1", 25.0, 100.0),
            ("1", 25.0, 50.0),
        ],
    );
}

#[test]
fn labels_keep_the_order_of_their_bars() {
    let place = json!({
        "x": {"field": "k", "type": "nominal", "sort": "y"},
        "y": {"field": "v", "type": "quantitative", "stack": "zero"}
    });
    let mut labels = place.clone();
    labels["text"] = json!({"field": "s", "type": "nominal"});
    let mut bars = place;
    bars["color"] = json!({"field": "s", "type": "nominal", "legend": null});
    let mut spec = over_corner(json!({"type": "text", "color": "#ff0000"}), labels);
    let layers = spec["layer"].as_array_mut().unwrap();
    layers.insert(0, json!({"mark": "bar", "encoding": bars}));
    assert_spec_places(
        spec,
        &[
            ("a", 75.0, 0.0),
            ("b", 75.0, 18.2),
            ("c", 75.0, 45.5),
            ("a", 25.0, 63.6),
            ("b", 25.0, 100.0),
            ("c", 25.0, 72.7),
        ],
    );
}

/// Like the points they label, which have always read such fields as numbers.
#[test]
fn labels_without_types_share_the_scales_of_points() {
    parse(json!({
        "data": {"values": rows()},
        "encoding": {"x": {"field": "n"}, "y": {"field": "v"}},
        "layer": [
            {"mark": "circle"},
            {"mark": "text", "encoding": {"text": {"field": "s"}}}
        ]
    }));
}

#[test]
fn a_text_alone_takes_bins() {
    parse(json!({
        "data": {"values": rows()},
        "mark": "text",
        "encoding": {
            "x": {"field": "n", "type": "quantitative", "bin": true},
            "y": {"field": "v", "type": "quantitative"},
            "text": {"field": "s"}
        }
    }));
}

#[test]
fn a_number_and_its_text_are_one_category() {
    let mut spec = over_corner(
        json!({"type": "text", "color": "#ff0000"}),
        json!({
            "x": {"field": "c", "type": "nominal"},
            "y": {"value": 10},
            "text": {"aggregate": "count"}
        }),
    );
    spec["data"]["values"] = json!([{"c": 1}, {"c": "1"}]);
    assert_spec_places(spec, &[("2", 50.0, 10.0)]);
}

/// January before February, although the labels sort the other way.
#[test]
fn time_units_stack_by_their_dates() {
    fn labels(items: &[Prim], found: &mut Vec<(String, f64)>) {
        for item in items {
            match item {
                Prim::Group { children, .. } => labels(children, found),
                Prim::StyledText(text) => found.push((text.content.clone(), text.x)),
                _ => {}
            }
        }
    }
    let spec = json!({
        "width": 90, "height": 100,
        "data": {"values": [
            {"d": "2020-01-05", "v": 2}, {"d": "2020-02-05", "v": 3}, {"d": "2020-04-05", "v": 4}
        ]},
        "mark": "text",
        "encoding": {
            "x": {"field": "v", "type": "quantitative", "stack": "zero", "axis": null},
            "text": {"field": "v", "type": "quantitative"},
            "color": {"field": "d", "type": "ordinal", "timeUnit": "month", "legend": null}
        }
    });
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
    let mut found = Vec::new();
    labels(&scene.items, &mut found);
    let names: Vec<&str> = found.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(names, ["2", "3", "4"]);
    assert!((found[1].1 - found[0].1 - 30.0).abs() < 0.1, "{found:?}");
    assert!((found[2].1 - found[1].1 - 40.0).abs() < 0.1, "{found:?}");
}

#[test]
fn sorts_by_the_labels_rank_by_all_records() {
    let mut spec = over_corner(
        json!({"type": "text", "color": "#ff0000"}),
        json!({
            "x": {"field": "k", "type": "nominal", "sort": "text"},
            "y": {"field": "s", "type": "nominal"},
            "text": {"aggregate": "count"},
            "detail": {"field": "s", "type": "nominal"}
        }),
    );
    spec["data"]["values"] = json!([
        {"k": "A", "s": "a"}, {"k": "A", "s": "a"}, {"k": "A", "s": "b"},
        {"k": "B", "s": "a"}, {"k": "B", "s": "b"}
    ]);
    assert_spec_places(
        spec,
        &[
            ("2", 75.0, 25.0),
            ("1", 75.0, 75.0),
            ("1", 25.0, 25.0),
            ("1", 25.0, 75.0),
        ],
    );
}

#[test]
fn counts_take_a_descending_sort() {
    for mark in [json!("point"), json!({"type": "text", "text": "a"})] {
        parse(over_corner(
            mark,
            json!({
                "x": {"aggregate": "count", "sort": "descending"},
                "y": {"field": "k", "type": "nominal"}
            }),
        ));
    }
}
