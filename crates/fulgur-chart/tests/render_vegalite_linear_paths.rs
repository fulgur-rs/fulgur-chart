//! Vega-Lite lines, areas and trails along a quantitative x, and the order in which
//! `encoding.order` connects their records. The expected numbers are those of Vega 6.4 /
//! Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::ir::{ChartSpec, XPositions};
use fulgur_chart::layout;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

const QUANTITATIVE: &str = "quantitative";

fn rows() -> Value {
    json!([
        {"a": 3, "b": 3, "c": "u", "o": 2, "t": "z", "d": "2020-01-09"},
        {"a": 1.5, "b": 3.25, "c": "v", "o": 5, "t": "x", "d": "2020-01-08"},
        {"a": 7, "b": 1, "c": "u", "o": 1, "t": "y", "d": "2020-01-07"},
        {"a": -2, "b": 5, "c": "v", "o": 4, "t": "z", "d": "2020-01-06"},
        {"a": 10, "b": 3, "c": "u", "o": 3, "t": "w", "d": "2020-01-05"}
    ])
}

fn unit(mark: Value, encoding: Value) -> Value {
    let mut spec = json!({
        "data": {"values": rows()},
        "mark": mark,
        "encoding": {
            "x": {"field": "a", "type": QUANTITATIVE},
            "y": {"field": "b", "type": QUANTITATIVE}
        }
    });
    for (channel, definition) in encoding.as_object().unwrap() {
        spec["encoding"][channel] = definition.clone();
    }
    spec
}

/// Parse in strict mode, which the typed schema must agree with.
fn parse(spec: Value) -> ChartSpec {
    if let Err(error) = serde_json::from_value::<VegaLiteSpec>(spec.clone()) {
        panic!("typed schema: {error}: {spec}");
    }
    vegalite::parse_value(spec.clone(), true).unwrap_or_else(|error| panic!("{error}: {spec}"))
}

/// The error of lenient mode; strict mode, which the bindings can use alone, has one too.
fn error(spec: Value) -> String {
    vegalite::parse_value(spec.clone(), true).expect_err(&format!("strict: {spec}"));
    vegalite::parse_value(spec.clone(), false).expect_err(&spec.to_string())
}

fn flatten(items: &[Prim]) -> Vec<&Prim> {
    items
        .iter()
        .flat_map(|item| match item {
            Prim::Group { children, .. } => flatten(children),
            other => vec![other],
        })
        .collect()
}

/// The points of the lines and filled shapes, from the corner of the view.
fn paths(spec: &ChartSpec) -> Vec<Vec<(f64, f64)>> {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(spec, &measurer).unwrap();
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
    // The record at (-2, 5) is in the top left corner of the view.
    let left = found.iter().flatten().map(|point| point.0);
    let left = left.fold(f64::INFINITY, f64::min);
    let top = found.iter().flatten().map(|point| point.1);
    let top = top.fold(f64::INFINITY, f64::min);
    for point in found.iter_mut().flatten() {
        *point = (
            ((point.0 - left) * 100.0).round() / 100.0,
            ((point.1 - top) * 100.0).round() / 100.0,
        );
    }
    found
}

fn texts(spec: &ChartSpec) -> Vec<String> {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(spec, &measurer).unwrap();
    flatten(&scene.items)
        .into_iter()
        .filter_map(|item| match item {
            Prim::Text { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

// Where the records are, by the letters of `t` with the first `z` as `Z`.
const Z: (f64, f64) = (125.0, 120.0);
const X: (f64, f64) = (87.5, 105.0);
const Y: (f64, f64) = (225.0, 240.0);
const CORNER: (f64, f64) = (0.0, 0.0);
const W: (f64, f64) = (300.0, 120.0);

#[test]
fn a_line_runs_along_the_numbers_of_x() {
    let spec = parse(unit(json!("line"), json!({})));
    assert_eq!(
        spec.x_positions,
        XPositions::Linear {
            values: vec![-2.0, 1.5, 3.0, 7.0, 10.0]
        }
    );
    assert_eq!(paths(&spec), [vec![CORNER, X, Z, Y, W]]);
    let texts = texts(&spec);
    assert_eq!(texts[..7], ["−2", "0", "2", "4", "6", "8", "10"]);
    assert!(spec.x_axis.grid.display);
}

#[test]
fn x_leaves_out_zero_unless_asked_and_is_nice() {
    let labels = |scale: Value| {
        let mut spec = unit(json!("line"), json!({}));
        spec["data"]["values"] = json!([{"a": 103, "b": 1}, {"a": 197, "b": 2}]);
        if !scale.is_null() {
            spec["encoding"]["x"]["scale"] = scale;
        }
        let texts = texts(&parse(spec));
        // The labels of y start with this one.
        let end = texts.iter().position(|text| text == "0.0").unwrap();
        (texts[0].clone(), texts[end - 1].clone())
    };
    assert_eq!(labels(Value::Null), ("100".into(), "200".into()));
    assert_eq!(labels(json!({"zero": true})), ("0".into(), "200".into()));
    assert_eq!(labels(json!({"domain": [100, 300]})).1, "300");
}

#[test]
fn a_color_splits_the_line_and_stacks_the_area() {
    let color = json!({"color": {"field": "c", "type": "nominal"}});
    assert_eq!(
        paths(&parse(unit(json!("line"), color.clone()))),
        [vec![Z, Y, W], vec![CORNER, X]]
    );
    // Each series is zero where only the other one has a record.
    let areas = paths(&parse(unit(json!("area"), color)));
    let zero = |x: f64| (x, 300.0);
    let v = vec![
        CORNER,
        X,
        zero(125.0),
        zero(225.0),
        zero(300.0),
        zero(300.0),
        zero(225.0),
        zero(125.0),
        zero(87.5),
        zero(0.0),
    ];
    let u = vec![
        CORNER,
        X,
        Z,
        Y,
        W,
        zero(300.0),
        zero(225.0),
        zero(125.0),
        X,
        CORNER,
    ];
    assert_eq!(areas, [v, u]);
}

#[test]
fn a_trail_widens_with_its_size() {
    let size = json!({"size": {"field": "b", "type": QUANTITATIVE}});
    let spec = parse(unit(json!("trail"), size));
    assert!(matches!(spec.x_positions, XPositions::Linear { .. }));
    let widths = spec.series[0].trail_widths.as_deref().unwrap();
    for (width, expected) in widths.iter().zip([4.0, 2.95, 2.8, 1.6, 2.8]) {
        assert!((width - expected).abs() < 1e-9, "{width} != {expected}");
    }
}

#[test]
fn records_with_one_x_keep_their_own_vertices() {
    let mut spec = unit(json!("line"), json!({}));
    spec["data"]["values"] = json!([
        {"a": 1, "b": 1}, {"a": 1.0, "b": 3}, {"a": 2, "b": 2}, {"a": -0.0, "b": 2}, {"a": 0, "b": 3}
    ]);
    assert_eq!(
        paths(&parse(spec)),
        [vec![
            (0.0, 100.0),
            (0.0, 0.0),
            (150.0, 200.0),
            (150.0, 0.0),
            (300.0, 100.0)
        ]]
    );
}

#[test]
fn an_aggregate_groups_by_the_number() {
    let mut spec = unit(
        json!("line"),
        json!({"y": {"field": "b", "aggregate": "mean"}}),
    );
    spec["data"]["values"] = json!([{"a": 1, "b": 1}, {"a": 1.0, "b": 3}, {"a": 2, "b": 4}]);
    assert_eq!(parse(spec).series[0].values, [2.0, 4.0]);
}

#[test]
fn a_binned_x_stands_in_the_middle_of_its_bins() {
    // Bins of 2 from -2 to 10: the records of 1.5, 3, 7, -2 and 10.
    let bin = json!({"field": "a", "bin": true, "type": QUANTITATIVE});
    let binned = parse(unit(json!("line"), json!({"x": bin})));
    let XPositions::Linear { values } = &binned.x_positions else {
        panic!("{:?}", binned.x_positions);
    };
    assert_eq!(values, &[-1.0, 1.0, 3.0, 7.0, 9.0]);
    assert_eq!(
        (binned.x_axis.min, binned.x_axis.max),
        (Some(-2.0), Some(10.0))
    );
    assert!(!binned.x_axis.grid.display);
    for mark in ["line", "area", "trail"] {
        let counts = parse(unit(
            json!(mark),
            json!({"x": bin, "y": {"aggregate": "count"}}),
        ));
        assert_eq!(counts.series[0].values, [1.0; 5], "{mark}");
    }
}

#[test]
fn order_connects_the_records_by_another_field() {
    let line = |order: Value| paths(&parse(unit(json!("line"), json!({"order": order}))));
    assert_eq!(line(json!({"field": "o"})), [vec![Y, Z, W, CORNER, X]]);
    assert_eq!(
        line(json!({"field": "o", "sort": "descending"})),
        [vec![X, CORNER, W, Z, Y]]
    );
    // Equal values stay in data order.
    assert_eq!(line(json!({"field": "t"})), [vec![W, X, Y, Z, CORNER]]);
    assert_eq!(
        line(json!({"field": "d", "type": "temporal"})),
        [vec![W, CORNER, Y, X, Z]]
    );
    assert_eq!(line(json!({"value": null})), [vec![Z, X, Y, CORNER, W]]);
    assert_eq!(line(json!({"value": true})), [vec![CORNER, X, Z, Y, W]]);
}

#[test]
fn order_applies_to_every_line_and_kind_of_x() {
    let order = json!({"field": "o"});
    let color = json!({"order": order, "color": {"field": "c", "type": "nominal"}});
    assert_eq!(
        paths(&parse(unit(json!("line"), color))),
        [vec![Y, Z, W], vec![CORNER, X]]
    );
    for kind in ["ordinal", "temporal"] {
        for mark in ["line", "trail"] {
            let x = json!({"field": if kind == "ordinal" { "a" } else { "d" }, "type": kind});
            let spec = parse(unit(json!(mark), json!({"x": x, "order": order})));
            assert_eq!(
                spec.series[0].values,
                [1.0, 3.0, 3.0, 5.0, 3.25],
                "{mark} {kind}"
            );
        }
    }
    // Missing values come first.
    let mut spec = unit(json!("line"), json!({"order": order}));
    spec["data"]["values"][4]["o"] = Value::Null;
    assert_eq!(paths(&parse(spec)), [vec![W, Y, Z, CORNER, X]]);
}

#[test]
fn a_shared_domain_keeps_the_order_of_the_path() {
    let line = unit(
        json!("line"),
        json!({"x": {"field": "t", "type": "nominal"}, "order": {"field": "o"}}),
    );
    let more = json!({
        "data": {"values": [{"t": "a", "b": 1}]},
        "mark": "point",
        "encoding": {
            "x": {"field": "t", "type": "nominal"},
            "y": {"field": "b", "type": QUANTITATIVE}
        }
    });
    let spec = vegalite::parse_value(json!({"layer": [line, more]}), true).unwrap();
    // a w x y z
    let xs: Vec<f64> = paths(&spec)[0].iter().map(|point| point.0).collect();
    let steps: Vec<f64> = xs.iter().map(|x| x - xs[0]).collect();
    assert_eq!(steps, [0.0, 20.0, -40.0, 20.0, -20.0]);
}

#[test]
fn an_order_along_the_own_domain_survives_another_shared_one() {
    let line = json!({
        "data": {"values": [
            {"t": "c", "b": 2, "o": 1}, {"t": "b", "b": 1, "o": 2}, {"t": "d", "b": 3, "o": 3}
        ]},
        "mark": "line",
        "encoding": {
            "x": {"field": "t", "type": "nominal", "sort": null},
            "y": {"field": "b", "type": QUANTITATIVE},
            "order": {"field": "o"}
        }
    });
    let points = json!({
        "data": {"values": [
            {"t": "a", "b": 1}, {"t": "b", "b": 1}, {"t": "c", "b": 1}, {"t": "d", "b": 1}
        ]},
        "mark": "point",
        "encoding": {
            "x": {"field": "t", "type": "nominal"},
            "y": {"field": "b", "type": QUANTITATIVE}
        }
    });
    let spec = vegalite::parse_value(json!({"layer": [line, points]}), false).unwrap();
    let ys: Vec<f64> = paths(&spec)[0].iter().map(|point| point.1).collect();
    assert_eq!(ys, [100.0, 200.0, 0.0]);
}

#[test]
fn composed_views_show_all_the_bins() {
    let view = json!({
        "mark": "line",
        "encoding": {
            "x": {"field": "a", "bin": true, "type": QUANTITATIVE},
            "y": {"field": "b", "aggregate": "mean", "type": QUANTITATIVE}
        }
    });
    for key in ["hconcat", "layer"] {
        let mut spec = json!({"data": {"values": rows()}});
        spec[key] = json!([view]);
        let texts = texts(&vegalite::parse_value(spec, true).unwrap());
        assert_eq!((&*texts[0], &*texts[6]), ("−2.0", "10.0"), "{key}");
    }
}

#[test]
fn a_record_without_a_bin_is_left_out() {
    for mark in ["line", "area", "trail"] {
        let bin = json!({"field": "a", "bin": true, "type": QUANTITATIVE});
        let mut spec = unit(json!(mark), json!({"x": bin}));
        spec["data"]["values"][1]["a"] = Value::Null;
        assert_eq!(parse(spec).series[0].values, [5.0, 3.0, 1.0, 3.0], "{mark}");
    }
    // Bins cut beforehand.
    let mut spec = unit(
        json!("line"),
        json!({"x": {"field": "a", "bin": "binned", "type": QUANTITATIVE}, "x2": {"field": "e"}}),
    );
    spec["data"]["values"] = json!([{"a": 0, "e": 2, "b": 1}, {"a": 2, "e": 4, "b": 3}]);
    let XPositions::Linear { values } = parse(spec).x_positions else {
        panic!("not linear");
    };
    assert_eq!(values, [1.0, 3.0]);
}

#[test]
fn layers_share_the_numbers_of_x() {
    let encoding = |field: &str| {
        json!({
            "x": {"field": field, "type": QUANTITATIVE},
            "y": {"field": "b", "type": QUANTITATIVE}
        })
    };
    let spec = json!({
        "data": {"values": rows()},
        "layer": [
            {"mark": "line", "encoding": encoding("a")},
            {"mark": "line", "encoding": encoding("o")}
        ]
    });
    let spec = vegalite::parse_value(spec, true).unwrap();
    let drawn = paths(&spec);
    assert_eq!(drawn[0], [CORNER, X, Z, Y, W]);
    assert_eq!(
        drawn[1].iter().map(|point| point.0).collect::<Vec<_>>(),
        [75.0, 100.0, 125.0, 150.0, 175.0]
    );
}

#[test]
fn what_cannot_be_drawn_is_an_error() {
    let text = json!({"field": "t", "type": QUANTITATIVE});
    assert_eq!(
        error(unit(json!("line"), json!({"x": text}))),
        "field t must be a finite number"
    );
    let horizontal = json!({"type": "line", "orient": "horizontal"});
    let mean = json!({"y": {"field": "b", "aggregate": "mean"}});
    for encoding in [json!({}), mean] {
        assert!(error(unit(horizontal.clone(), encoding)).starts_with("mark.orient "));
    }
    let x = |key: &str, value: Value| {
        let mut spec = unit(json!("line"), json!({}));
        spec["encoding"]["x"][key] = value;
        error(spec)
    };
    assert!(x("timeUnit", json!("month")).starts_with("encoding.x.timeUnit "));
    assert!(x("sort", json!("y")).starts_with("encoding.x.sort "));

    for (order, expected) in [
        (json!([{"field": "o"}]), "encoding.order must be an object"),
        (
            json!({"field": "o", "sort": "down"}),
            "encoding.order.sort must be",
        ),
        (json!({"sort": "ascending"}), "encoding.order.field must be"),
        (json!({"field": "o.q"}), "encoding.order.field o.q is not"),
        (json!({"field": "o", "type": "foo"}), "encoding.order.type "),
        (json!({"value": 3}), "encoding.order.value must be"),
    ] {
        let error = error(unit(json!("line"), json!({"order": order})));
        assert!(error.starts_with(expected), "{error}");
    }
    // Known keys that strict mode has to look at together.
    let month = json!({"field": "o", "type": "temporal", "timeUnit": "month"});
    let ordered = unit(json!("line"), json!({"order": month}));
    let mut unit_of_x = unit(json!("line"), json!({}));
    unit_of_x["encoding"]["x"]["timeUnit"] = json!("month");
    for (spec, expected) in [
        (ordered, "encoding.order "),
        (unit_of_x, "encoding.x.timeUnit "),
    ] {
        let layered = json!({"layer": [spec.clone()]});
        for (spec, expected) in [
            (spec, expected.to_string()),
            (layered, format!("layer[0].{expected}")),
        ] {
            let error = vegalite::parse_value(spec, true).unwrap_err();
            assert!(error.starts_with(&expected), "{error}");
        }
    }
    let mut mixed = unit(json!("line"), json!({"order": {"field": "o"}}));
    mixed["data"]["values"][1]["o"] = json!("five");
    assert!(error(mixed).contains("only numbers or only strings"));
}

#[test]
fn the_guard_checks_linear_positions() {
    let spec = parse(unit(json!("line"), json!({})));
    for values in [
        vec![1.0, 2.0],
        vec![1.0, 2.0, 2.0, 3.0, 4.0],
        vec![1.0, 2.0, 3.0, 4.0, f64::INFINITY],
    ] {
        let mut broken = spec.clone();
        broken.x_positions = XPositions::Linear { values };
        assert!(validate_spec(&broken, &InputLimits::default()).is_err());
    }
}

#[test]
fn the_published_schema_takes_the_order_of_the_data() {
    let schema: Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    assert_eq!(
        schema["$defs"]["VlPathOrderValue"]["properties"]["value"]["type"],
        json!(["boolean", "null"])
    );
    assert_eq!(
        schema["$defs"]["VlPathOrderValue"]["required"],
        json!(["value"])
    );
}

#[test]
fn an_order_along_x_groups_like_x() {
    let spec = |order: Value| {
        let mut spec = json!({
            "width": 100, "height": 100,
            "data": {"values": [
                {"x": "2020-01-01", "y": 1}, {"x": "2020-01-01T00:00:00Z", "y": 3},
                {"x": "2020-01-03", "y": 4}
            ]},
            "mark": "line",
            "encoding": {
                "x": {"field": "x", "type": "temporal"},
                "y": {"field": "y", "type": QUANTITATIVE, "aggregate": "mean"}
            }
        });
        if !order.is_null() {
            spec["encoding"]["order"] = order;
        }
        paths(&parse(spec))
    };
    let plain = spec(Value::Null);
    assert_eq!(plain[0].len(), 2);
    assert_eq!(spec(json!({"field": "x", "type": "temporal"})), plain);
}

#[test]
fn an_order_along_the_time_unit_of_x_changes_nothing() {
    let order = json!({"field": "d", "type": "ordinal", "timeUnit": "month"});
    let x = order.clone();
    let spec = |mark: &str, aggregate: bool| {
        let mut spec = json!({
            "width": 100, "height": 100,
            "data": {"values": [
                {"d": "2020-01-01", "b": 1}, {"d": "2020-02-05", "b": 2},
                {"d": "2020-03-05", "b": 5}
            ]},
            "mark": mark,
            "encoding": {"x": x, "y": {"field": "b", "type": QUANTITATIVE}}
        });
        if aggregate {
            spec["encoding"]["y"]["aggregate"] = json!("mean");
        }
        spec
    };
    let scene = |spec: &Value, strict: bool| {
        let spec = vegalite::parse_value(spec.clone(), strict).unwrap();
        format!("{:?}", paths(&spec))
    };
    for aggregate in [false, true] {
        for (mark, strict) in [("line", false), ("line", true), ("trail", false)] {
            let plain = spec(mark, aggregate);
            let expected = scene(&plain, strict);
            let mut ordered = plain.clone();
            ordered["encoding"]["order"] = order.clone();
            assert_eq!(scene(&ordered, strict), expected);
        }
        // Shared by the layers.
        let plain = spec("line", aggregate);
        let mut shared = plain.clone();
        shared.as_object_mut().unwrap().remove("mark");
        shared["layer"] = json!([{"mark": "line"}]);
        let expected = scene(&shared, false);
        shared["encoding"]["order"] = order.clone();
        assert_eq!(scene(&shared, false), expected);
    }
}

#[test]
fn an_order_by_a_date_of_the_view_is_in_time() {
    // As text these sort Dec, Feb, Jan.
    let spec = |x: Value, order: Value| {
        json!({
            "width": 100, "height": 100,
            "data": {"values": [
                {"d": "Feb 1 2020", "b": 2}, {"d": "Dec 1 2019", "b": 1},
                {"d": "Jan 1 2020", "b": 5}
            ]},
            "mark": "line",
            "encoding": {"x": x, "y": {"field": "b", "type": QUANTITATIVE}, "order": order}
        })
    };
    let heights = |spec: Value, strict: bool| -> Vec<f64> {
        let drawn = paths(&vegalite::parse_value(spec, strict).unwrap());
        drawn[0].iter().map(|point| point.1).collect()
    };
    // The axis goes to 5.
    let in_time = [80.0, 0.0, 60.0];
    let temporal = json!({"field": "d", "type": "temporal"});
    let month = json!({"field": "d", "type": "ordinal", "timeUnit": "month"});
    for x in [&temporal, &month] {
        for strict in [false, true] {
            for order in [
                json!({"field": "d"}),
                json!({"field": "d", "type": "ordinal"}),
                temporal.clone(),
            ] {
                assert_eq!(heights(spec(x.clone(), order), strict), in_time, "{x}");
            }
            let down = json!({"field": "d", "sort": "descending"});
            let mut drawn = heights(spec(x.clone(), down), strict);
            drawn.reverse();
            assert_eq!(drawn, in_time, "{x}");
        }
    }

    // The order comes from the layers around, or x does.
    let whole = spec(temporal.clone(), json!({"field": "d"}));
    for shared in ["x", "order"] {
        let mut outer = whole.clone();
        outer.as_object_mut().unwrap().remove("mark");
        let own = if shared == "x" { "order" } else { "x" };
        let moved = outer["encoding"].as_object_mut().unwrap().remove(own);
        outer["layer"] = json!([{"mark": "line", "encoding": {own: moved}}]);
        assert_eq!(heights(outer, false), in_time, "{shared}");
    }
    // Without a channel of dates it is text.
    let text = json!({"field": "d", "type": "nominal"});
    let drawn = heights(spec(text, json!({"field": "d"})), false);
    assert_eq!(drawn, [80.0, 60.0, 0.0]);
}

#[test]
fn an_order_along_categories_starts_with_the_missing_one() {
    let heights = |values: Value, order: Value, strict: bool| -> Vec<f64> {
        let records: Vec<Value> = values
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, value)| match value.as_str() {
                Some("absent") => json!({"b": index + 1}),
                _ => json!({"d": value, "b": index + 1}),
            })
            .collect();
        let spec = json!({
            "width": 100, "height": 100,
            "data": {"values": records}, "mark": "line",
            "encoding": {
                "x": {"field": "d", "type": "nominal"},
                "y": {"field": "b", "type": QUANTITATIVE},
                "order": order
            }
        });
        let drawn = paths(&vegalite::parse_value(spec, strict).unwrap());
        // The axis goes from 0 to 4.
        drawn[0].iter().map(|point| 4.0 - point.1 / 25.0).collect()
    };
    for strict in [false, true] {
        for values in [
            json!(["b", null, "a", "z"]),
            json!(["b", "absent", "a", "z"]),
            json!([9, null, 2, 10]),
        ] {
            let up = heights(values.clone(), json!({"field": "d"}), strict);
            assert_eq!(up, [2.0, 3.0, 1.0, 4.0], "{values}");
            let order = json!({"field": "d", "sort": "descending"});
            let down = heights(values.clone(), order, strict);
            assert_eq!(down, [4.0, 1.0, 3.0, 2.0], "{values}");
        }
    }
}

#[test]
fn a_binned_path_takes_the_scales_of_its_axes() {
    let bin = json!({"field": "a", "type": QUANTITATIVE, "bin": true});
    let plain =
        paths(&vegalite::parse_value(unit(json!("line"), json!({"x": bin})), false).unwrap());
    let mut scaled = bin.clone();
    scaled["scale"] = json!({"domain": [-100, 100]});
    let narrow = paths(&parse(unit(json!("line"), json!({"x": scaled}))));
    let width = |path: &[(f64, f64)]| path.last().unwrap().0 - path[0].0;
    assert!(width(&narrow[0]) < width(&plain[0]) / 2.0);

    // An area stands on zero even if its scale would do without.
    let mut area = unit(json!("area"), json!({"x": bin}));
    let expected = paths(&parse(area.clone()));
    area["encoding"]["y"]["scale"] = json!({"zero": false});
    assert_eq!(paths(&parse(area)), expected);

    let y = json!({"field": "a", "type": QUANTITATIVE, "bin": true});
    let error = error(unit(json!("line"), json!({"y": y})));
    assert!(error.starts_with("encoding.y.bin "), "{error}");
}

#[test]
fn a_reversed_axis_turns_the_path_around() {
    let spec = |mark: Value, scale: Value| {
        json!({
            "width": 100, "height": 100,
            "data": {"values": [
                {"a": 0, "b": 4}, {"a": 5, "b": 1}, {"a": 5, "b": 3}, {"a": 10, "b": 2}
            ]},
            "mark": mark,
            "encoding": {
                "x": {"field": "a", "type": QUANTITATIVE, "scale": scale},
                "y": {"field": "b", "type": QUANTITATIVE}
            }
        })
    };
    // From left to right; the records at 5 keep the order of the data.
    let turned = [(0.0, 50.0), (50.0, 75.0), (50.0, 25.0), (100.0, 0.0)];
    for scale in [json!({"reverse": true}), json!({"domain": [10, 0]})] {
        let line = spec(json!("line"), scale.clone());
        assert_eq!(paths(&parse(line.clone()))[0], turned);

        let mut ordered = line.clone();
        ordered["encoding"]["order"] = json!({"value": null});
        assert_eq!(
            paths(&parse(ordered))[0],
            [(100.0, 0.0), (50.0, 75.0), (50.0, 25.0), (0.0, 50.0)]
        );

        // Each value holds up to the next one on the right.
        let step = json!({"type": "line", "interpolate": "step-after"});
        let mut step = spec(step, scale.clone());
        step["config"] = json!({"view": {"stroke": null}});
        let step = parse(step);
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = layout::build_scene_checked(&step, &measurer).unwrap();
        let step: Vec<f64> = flatten(&scene.items)
            .into_iter()
            .find_map(|item| match item {
                Prim::Path { d, .. } | Prim::StyledPath { d, .. } | Prim::ClippedPath { d, .. } => {
                    Some(d)
                }
                _ => None,
            })
            .expect("a stepped line")
            .split_whitespace()
            .filter_map(|token| token.parse().ok())
            .collect();
        // Right along the first value, then down to the second.
        assert_eq!(step[3], step[1], "{step:?}");
        assert_eq!(step[2] - step[0], 50.0, "{step:?}");

        // Only one of the layers says so.
        let mut layers = json!({"layer": [spec(json!("line"), json!({})), line]});
        layers["width"] = json!(100);
        layers["height"] = json!(100);
        let layers = paths(&vegalite::parse_value(layers, true).unwrap());
        assert_eq!(layers[0], turned);
        assert_eq!(layers[1], turned);

        let views = json!({"hconcat": [line, spec(json!("line"), json!({}))]});
        let views = paths(&vegalite::parse_value(views, true).unwrap());
        assert_eq!(views[0], turned);
        assert_ne!(views[1], turned);
    }
}

#[test]
fn the_ends_of_bins_do_not_stack_an_aggregated_area() {
    let mut spec = unit(
        json!("area"),
        json!({
            "x": {"field": "a", "type": QUANTITATIVE, "bin": true},
            "y": {"field": "b", "type": QUANTITATIVE, "aggregate": "mean"}
        }),
    );
    let with_zero = paths(&parse(spec.clone()));
    spec["encoding"]["y"]["scale"] = json!({"zero": false});
    assert_ne!(paths(&parse(spec)), with_zero);
}

#[test]
fn stacked_areas_of_a_facet_drop_to_zero_at_the_bins_of_the_other_parts() {
    let spec = |x: Value| {
        json!({
            "data": {"values": [
                {"a": 1, "b": 2, "f": "p"}, {"a": 5, "b": 2, "f": "p"},
                {"a": 3, "b": 4, "f": "q"}, {"a": 9, "b": 4, "f": "q"}
            ]},
            "mark": "area",
            "encoding": {
                "x": x,
                "y": {"field": "b", "type": QUANTITATIVE},
                "column": {"field": "f", "type": "nominal"}
            }
        })
    };
    for bin in [Value::Null, json!(true)] {
        let mut x = json!({"field": "a", "type": QUANTITATIVE});
        if !bin.is_null() {
            x["bin"] = bin;
        }
        let drawn = paths(&vegalite::parse_value(spec(x), false).unwrap());
        let mut xs: Vec<Vec<i64>> = drawn
            .iter()
            .map(|path| path.iter().map(|point| point.0.round() as i64).collect())
            .collect();
        for xs in &mut xs {
            xs.sort_unstable();
            xs.dedup();
        }
        assert_eq!(xs.len(), 2, "{xs:?}");
        assert_eq!(xs[0].len(), 4, "{xs:?}");
        assert_eq!(xs[1].len(), 4, "{xs:?}");
    }
}
