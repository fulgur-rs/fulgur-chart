//! `transform` draws the same chart as data that was transformed beforehand.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::render::render_chart;
use serde_json::{Value, json};

fn svg(spec: &Value, strict: bool) -> String {
    let chart = vegalite::parse_value(spec.clone(), strict)
        .unwrap_or_else(|error| panic!("strict={strict}: {error}: {spec}"));
    render_chart(&chart)
}

fn error(spec: &Value) -> String {
    let error = vegalite::parse_value(spec.clone(), true).unwrap_err();
    assert_eq!(
        vegalite::parse_value(spec.clone(), false).unwrap_err(),
        error
    );
    error
}

fn assert_same(transformed: Value, prepared: Value) {
    for strict in [false, true] {
        assert_eq!(
            svg(&transformed, strict),
            svg(&prepared, strict),
            "strict={strict}: {transformed}"
        );
    }
}

fn raw() -> Value {
    json!([
        {"d": "2024-01-15", "c": "a", "g": "p", "price": 2, "quantity": 5},
        {"d": "2024-02-10", "c": "b", "g": "q", "price": 3, "quantity": 7},
        {"d": "2023-03-05", "c": "a", "g": "q", "price": 9, "quantity": 9},
        {"d": "2024-03-05", "c": "c", "g": "p", "price": 4, "quantity": 1}
    ])
}

fn steps() -> Value {
    json!([
        {"filter": {"field": "d", "timeUnit": "year", "equal": 2024}},
        {"calculate": "datum.price * datum.quantity", "as": "v"}
    ])
}

fn prepared() -> Value {
    json!([
        {"d": "2024-01-15", "c": "a", "g": "p", "price": 2, "quantity": 5, "v": 10},
        {"d": "2024-02-10", "c": "b", "g": "q", "price": 3, "quantity": 7, "v": 21},
        {"d": "2024-03-05", "c": "c", "g": "p", "price": 4, "quantity": 1, "v": 4}
    ])
}

fn encoding(mark: &str) -> Value {
    let c = json!({"field": "c", "type": "nominal"});
    let g = json!({"field": "g", "type": "nominal"});
    let d = json!({"field": "d", "type": "temporal"});
    let v = json!({"field": "v", "type": "quantitative"});
    match mark {
        "arc" => json!({"theta": v, "color": c}),
        "rect" => json!({"x": c, "y": g, "color": v}),
        "line" | "area" | "trail" => json!({"x": d, "y": v}),
        "point" | "circle" | "square" => {
            json!({"x": {"field": "price", "type": "quantitative"}, "y": v})
        }
        "text" => json!({
            "x": {"field": "price", "type": "quantitative"}, "y": v, "text": {"field": "v", "type": "quantitative"}
        }),
        "tick" => json!({"x": v}),
        "boxplot" => json!({"y": v}),
        _ => json!({"x": c, "y": v}),
    }
}

#[test]
fn every_mark_draws_the_transformed_data() {
    for mark in [
        "bar", "line", "area", "trail", "point", "circle", "square", "rect", "arc", "text", "tick",
        "boxplot",
    ] {
        assert_same(
            json!({"data": {"values": raw()}, "transform": steps(), "mark": mark, "encoding": encoding(mark)}),
            json!({"data": {"values": prepared()}, "mark": mark, "encoding": encoding(mark)}),
        );
    }
}

#[test]
fn views_transform_the_data_they_inherit() {
    let last = json!([prepared()[2]]);
    let step = json!([{"filter": "datum.v < 10"}]);
    for operator in ["layer", "hconcat", "vconcat"] {
        let views = |second: Value| {
            let mut second = second;
            second["mark"] = json!("point");
            second["encoding"] = encoding("bar");
            json!([{"mark": "bar", "encoding": encoding("bar")}, second])
        };
        assert_same(
            json!({"data": {"values": raw()}, "transform": steps(), operator: views(json!({"transform": step}))}),
            json!({"data": {"values": prepared()}, operator: views(json!({"data": {"values": last}}))}),
        );
    }
}

#[test]
fn a_calculated_date_is_temporal() {
    let mut transformed = json!({
        "data": {"values": [{"y": 2020, "v": 1}, {"y": 2021, "v": 3}, {"y": 2022, "v": 2}]},
        "transform": [{"calculate": "datetime(datum.y, 0, 1)", "as": "t"}],
        "mark": "line",
        "encoding": {
            "x": {"field": "t", "type": "temporal"},
            "y": {"field": "v", "type": "quantitative"}
        }
    });
    let mut prepared = transformed.clone();
    prepared.as_object_mut().unwrap().remove("transform");
    prepared["data"]["values"] = json!([
        {"t": "2020-01-01", "v": 1}, {"t": "2021-01-01", "v": 3}, {"t": "2022-01-01", "v": 2}
    ]);
    assert_same(transformed.clone(), prepared.clone());
    // utc() is a number of milliseconds.
    transformed["transform"][0]["calculate"] = json!("utc(datum.y, 0, 1)");
    assert_same(transformed, prepared);
}

#[test]
fn a_calculated_date_is_a_number_where_numbers_are_read() {
    let day = json!({"field": "t", "type": "quantitative"});
    let name = json!({"field": "c", "type": "nominal"});
    let n = json!({"field": "n", "type": "quantitative"});
    let mean = json!({"field": "t", "type": "quantitative", "aggregate": "mean"});
    let sorted = json!({"field": "c", "type": "nominal", "sort": {"field": "t", "op": "mean"}});
    let time = json!({"field": "t", "type": "temporal"});
    for (mark, encoding) in [
        ("bar", json!({"x": name, "y": day})),
        ("bar", json!({"x": name, "y": mean})),
        ("point", json!({"x": sorted, "y": n})),
        ("point", json!({"x": n, "y": n, "color": day})),
        ("point", json!({"x": n, "y": n, "size": day})),
        ("point", json!({"x": time, "y": day})),
    ] {
        let spec = |calculate: &str| {
            json!({
                "data": {"values": [
                    {"c": "a", "n": 4}, {"c": "b", "n": 2}, {"c": "d", "n": 9}, {"c": "a", "n": 1}
                ]},
                "transform": [{"calculate": calculate, "as": "t"}],
                "mark": mark,
                "encoding": encoding,
            })
        };
        let expected = spec("utc(1970, 0, datum.n)");
        assert_same(spec("datetime(1970, 0, datum.n)"), expected.clone());
        let mut parsed = spec("0");
        parsed["transform"] = json!([{"filter": "true"}]);
        parsed["data"]["format"] = json!({"parse": {"t": "date"}});
        for record in parsed["data"]["values"].as_array_mut().unwrap() {
            record["t"] = json!(format!("1970-01-0{}", record["n"]));
        }
        assert_same(parsed, expected);
    }
}

#[test]
fn an_empty_result_is_like_empty_data() {
    let mut spec = json!({
        "data": {"values": raw()}, "transform": [{"filter": "false"}],
        "mark": "bar", "encoding": {
            "x": {"field": "c", "type": "nominal"}, "y": {"field": "price", "type": "quantitative"}
        }
    });
    let filtered = vegalite::parse_value(spec.clone(), false).map(|_| ());
    spec.as_object_mut().unwrap().remove("transform");
    spec["data"]["values"] = json!([]);
    assert_eq!(filtered, vegalite::parse_value(spec, false).map(|_| ()));
}

#[test]
fn errors_name_the_step() {
    let spec = |transform: Value| {
        json!({
            "hconcat": [{
                "data": {"values": raw()},
                "transform": transform,
                "mark": "bar",
                "encoding": encoding("bar")
            }]
        })
    };
    for (transform, expected) in [
        (
            json!([{"filter": "true"}, {"fold": ["a"]}]),
            "hconcat[0].transform[1].fold is not supported yet",
        ),
        (
            json!([{"aggregate": [], "groupby": []}]),
            "hconcat[0].transform[0].aggregate is not supported yet",
        ),
        (
            json!({"filter": "true"}),
            "hconcat[0].transform must be an array",
        ),
        (
            json!([{"filter": "datum."}]),
            "hconcat[0].transform[0].filter: unexpected end of the expression",
        ),
        (
            json!([{"filter": {"and": [{"field": "c"}]}}]),
            "hconcat[0].transform[0].filter.and[0] needs one of",
        ),
        (
            json!([{"filter": {"param": "brush"}}]),
            "parameters are not supported",
        ),
        (
            json!([{"calculate": "random()", "as": "v"}]),
            "random() is not supported",
        ),
        (
            json!([{"calculate": "brush.x", "as": "v"}]),
            "unknown name \"brush\"",
        ),
        (
            json!([{"calculate": "1"}]),
            "hconcat[0].transform[0].as must be a string",
        ),
        (
            json!([{"calculate": "year(datum.c)", "as": "v"}]),
            "hconcat[0].transform[0]: year(): cannot read \"a\" as a date",
        ),
    ] {
        let error = error(&spec(transform));
        assert!(error.contains(expected), "{error}\nnot {expected}");
    }
}

#[test]
fn hostile_nesting_is_an_error() {
    for source in [
        "(".repeat(50_000),
        "-".repeat(50_000),
        format!("1{}", "+1".repeat(20_000)),
        format!("{}1", "1?1:".repeat(10_000)),
        format!("datum{}", "[0]".repeat(20_000)),
        "1||1&&1|1^1&1==1<1<<1+1*(".repeat(1_000),
    ] {
        let spec = json!({
            "data": {"values": raw()}, "transform": [{"filter": source}],
            "mark": "bar", "encoding": encoding("bar")
        });
        assert!(error(&spec).contains("nested too deeply"));
    }
    let mut filter = json!("true");
    for _ in 0..100 {
        filter = json!({"not": filter});
    }
    let spec = json!({
        "data": {"values": raw()}, "transform": [{"filter": filter}],
        "mark": "bar", "encoding": encoding("bar")
    });
    assert!(error(&spec).contains("nested too deeply"));
}

#[test]
fn the_example_renders_in_strict_mode() {
    let spec = serde_json::from_str(include_str!(
        "../../../examples/specs/vegalite-transform.json"
    ))
    .unwrap();
    let svg = svg(&spec, true);
    // West sold less than 100, and 2023 is left out.
    assert!(svg.contains("South") && !svg.contains("West"));
}

fn bars(field: &str, transform: Value) -> Value {
    json!({
        "data": {"values": [{"c": "a", field: 5}, {"c": "b", field: 1}]},
        "transform": transform,
        "mark": "bar",
        "encoding": {
            "x": {"field": "c", "type": "nominal"},
            "y": {"field": field, "type": "quantitative"}
        }
    })
}

#[test]
fn names_need_not_be_ascii() {
    for field in ["売上", "é", "naïve"] {
        let mut prepared = bars(field, json!([]));
        prepared["data"]["values"].as_array_mut().unwrap().pop();
        for filter in [
            format!("datum.{field} > 1"),
            format!("datum['{field}'] > 1"),
        ] {
            assert_same(bars(field, json!([{"filter": filter}])), prepared.clone());
        }
    }
    for source in ["datum.v == 売", "datum.v > 1 — 2", "“x”", "datum.v ×", "€"] {
        assert!(error(&bars("v", json!([{"filter": source}]))).contains(".filter: un"));
    }
}

#[test]
fn memory_is_bounded() {
    // 0.1 MB of input that asks for 5 GB.
    let zeros = vec!["0"; 30_000].join(",");
    let mut spec = bars("v", json!([{"calculate": format!("[{zeros}]"), "as": "q"}]));
    spec["data"]["values"] = vec![json!({"c": "a", "v": 1}); 2_500].into();
    let error = vegalite::parse_value(spec, false).unwrap_err();
    assert!(error.contains("need more memory than allowed"), "{error}");
}

#[test]
fn data_that_is_no_list_of_records_is_an_error() {
    let feature = json!({"type": "Feature", "properties": {"n": 1}, "geometry": {
        "type": "Polygon", "coordinates": [[[0, 0], [0, 10], [10, 10], [10, 0], [0, 0]]]
    }});
    let collection = json!({"type": "FeatureCollection", "features": [feature]});
    let step = json!([{"filter": "false"}]);
    let own = json!({"data": {"values": collection}, "transform": step, "mark": "geoshape"});
    assert_eq!(
        error(&own),
        "transform needs data.values to be an array of records"
    );
    let inherited = json!({
        "data": {"values": collection}, "hconcat": [{"transform": step, "mark": "geoshape"}]
    });
    assert_eq!(
        error(&inherited),
        "hconcat[0].transform needs data.values to be an array of records"
    );
}

#[test]
fn a_transform_without_steps_changes_nothing() {
    for parse in [
        json!("auto"),
        json!({"e": "date:'%Y'"}),
        json!({"c": "date"}),
    ] {
        for transform in [json!([]), Value::Null] {
            let mut spec = bars("v", transform);
            spec["data"]["format"] = json!({"parse": parse});
            let with = vegalite::parse_value(spec.clone(), false).map(|_| ());
            spec.as_object_mut().unwrap().remove("transform");
            assert_eq!(with, vegalite::parse_value(spec, false).map(|_| ()));
        }
    }
}

#[test]
fn strict_mode_reports_unknown_keys_of_predicates() {
    for (filter, key) in [
        (
            json!({"field": "v", "gt": 1, "timeunit": "year"}),
            "timeunit",
        ),
        (json!({"field": "v", "gt": 1, "lt": 9}), "gt"),
        (json!({"and": ["true"], "field": "v"}), "field"),
        (json!({"not": {"field": "v", "gt": 1, "x": 1}}), "x"),
    ] {
        let spec = bars("v", json!([{"filter": filter}]));
        let error = vegalite::parse_value(spec.clone(), true).unwrap_err();
        assert!(
            error.contains(&format!(".{key} is not supported")),
            "{error}"
        );
        assert!(vegalite::parse_value(spec, false).is_ok());
    }
}

#[test]
fn a_nested_field_of_a_calculated_object_is_an_error() {
    let mut spec = bars("n.x", json!([{"calculate": "{x: datum.v}", "as": "n"}]));
    assert!(error(&spec).contains("field \"n.x\" of a calculated object is not supported yet"));
    for filter in [
        json!({"field": "n.x", "gt": 1}),
        json!({"not": {"field": "n.x", "equal": 1}}),
        json!({"and": [{"field": "n.x", "valid": true}]}),
        json!({"field": "n.x", "timeUnit": "binnedyear", "gte": 2020}),
        json!({"field": "n.x", "timeUnit": {"unit": "year", "binned": true}, "gte": 2020}),
    ] {
        let calculated = json!({"calculate": "{x: datum.v}", "as": "n"});
        assert!(
            error(&bars("v", json!([calculated, {"filter": filter}])))
                .contains("of a calculated object is not supported yet")
        );
        // Before the object is calculated, or as an expression, it is fine.
        let expression = json!({"filter": "datum.n.x > 1"});
        let spec = bars("v", json!([{"filter": filter}, calculated, expression]));
        assert!(vegalite::parse_value(spec, true).is_ok());
    }
    spec["transform"] = json!([{"calculate": "1", "as": "other"}]);
    spec["data"]["values"] = json!([{"c": "a", "n": {"x": 3}}]);
    assert!(vegalite::parse_value(spec, false).is_ok());
}

#[test]
fn an_applied_parse_does_not_reach_the_mark() {
    for mark in ["rule", "bar", "rect", "point"] {
        let mut spec = json!({
            "data": {"values": [{"v": "1", "w": 3}], "format": {"parse": {"v": "number"}}},
            "transform": [{"filter": "datum.v === 1"}],
            "mark": mark,
            "encoding": {
                "x": {"field": "v", "type": "quantitative"},
                "x2": {"field": "w"},
            },
        });
        if mark == "point" {
            spec["encoding"].as_object_mut().unwrap().remove("x2");
            spec["encoding"]["y"] = json!({"field": "w", "type": "quantitative"});
        }
        svg(&spec, true);
    }
}

#[test]
fn a_child_may_have_no_steps() {
    let spec = |transform: Value| {
        json!({
            "data": {"values": [{"a": 1, "b": 2}]},
            "transform": [{"filter": "datum.a > 0"}],
            "layer": [{
                "transform": transform,
                "mark": "point",
                "encoding": {
                    "x": {"field": "a", "type": "quantitative"},
                    "y": {"field": "b", "type": "quantitative"},
                },
            }],
        })
    };
    assert_same(spec(json!([])), spec(Value::Null));
}

#[test]
fn the_typed_spec_keeps_comparisons_with_null() {
    for key in ["equal", "lt", "lte", "gt", "gte"] {
        let mut filter = json!({"field": "v"});
        filter[key] = Value::Null;
        let spec = bars("v", json!([{"filter": filter}]));
        let typed: fulgur_chart::schema::vegalite::VegaLiteSpec =
            serde_json::from_value(spec.clone()).unwrap();
        let round_trip = serde_json::to_value(typed).unwrap();
        assert_eq!(round_trip["transform"], spec["transform"]);
    }
}

#[test]
fn nested_fields_are_found_however_they_are_written() {
    let spec = |values: Value, x: Value, transform: Value| {
        json!({
            "data": {"values": values}, "transform": transform, "mark": "point",
            "encoding": {"x": x, "y": {"field": "v", "type": "quantitative"}}
        })
    };
    let nested = json!([
        {"n": {"x": 3, "d": "2024-01-15"}, "v": 1}, {"n": {"x": 5, "d": "2024-02-15"}, "v": 2}
    ]);
    let flat = |key: &str, first: Value, last: Value| {
        let mut values = json!([{"v": 1}, {"v": 2}]);
        values[0][key] = first;
        values[1][key] = last;
        values
    };
    let steps = json!([{"filter": "true"}]);
    for field in ["n.x", "n['x']", "n[\"x\"]"] {
        let x = json!({"field": field, "type": "quantitative"});
        assert_same(
            spec(nested.clone(), x.clone(), steps.clone()),
            spec(flat(field, json!(3), json!(5)), x, Value::Null),
        );
    }
    for field in ["n.d", "n['d']"] {
        let x = json!({"field": field, "type": "temporal"});
        assert_same(
            spec(nested.clone(), x.clone(), steps.clone()),
            spec(
                flat(field, json!("2024-01-15"), json!("2024-02-15")),
                x,
                Value::Null,
            ),
        );
    }
}

#[test]
fn a_parsed_date_is_a_number_as_a_category() {
    let spec = |values: Value, parse: Value, transform: Value| {
        json!({
            "data": {"values": values, "format": {"parse": parse}},
            "transform": transform,
            "mark": "bar",
            "encoding": {
                "x": {"field": "d", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative"}
            }
        })
    };
    let mut prepared = spec(
        json!([{"d": 1705276800000_i64, "v": 1}, {"d": 1707955200000_i64, "v": 2}]),
        Value::Null,
        Value::Null,
    );
    prepared["data"].as_object_mut().unwrap().remove("format");
    let values = json!([{"d": "2024-01-15", "v": 1}, {"d": "2024-02-15", "v": 2}]);
    let parsed = spec(values, json!({"d": "date"}), json!([{"filter": "true"}]));
    assert_same(parsed, prepared);
}
