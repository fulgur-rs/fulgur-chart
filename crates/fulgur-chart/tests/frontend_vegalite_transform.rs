//! `transform` draws the same chart as data that was transformed beforehand.
#![cfg(feature = "vegalite")]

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
            json!([{"filter": "true"}, {"extent": "v", "param": "e"}]),
            "hconcat[0].transform[1].extent is not supported yet",
        ),
        (
            json!([{"sample": 2}]),
            "hconcat[0].transform[0]: sample would pick 2 of 4 records at random",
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

#[test]
fn the_table_example_renders_in_strict_mode() {
    let mut spec: Value = serde_json::from_str(include_str!(
        "../../../examples/specs/vegalite-transform-table.json"
    ))
    .unwrap();
    let transformed = spec.clone();
    spec.as_object_mut().unwrap().remove("transform");
    let share = |first: f64, second: f64| (100.0 * first / 141.0 + 100.0 * second / 161.0) / 2.0;
    spec["data"]["values"] = json!([
        {"product": "Tea", "share": share(30.0, 42.0)},
        {"product": "Coffee", "share": share(55.0, 61.0)},
        {"product": "Juice", "share": share(28.0, 31.0)}
    ]);
    assert_same(transformed, spec);
}

/// Vega-Lite looks up in the values as the view with the same ones converts them.
#[test]
fn a_lookup_in_converted_values_of_a_view_is_an_error() {
    let values = json!([
        {"d": "2024-01-01", "p": "2023-12-31", "v": 1},
        {"d": "2024-01-02", "p": "2024-01-01", "v": 3}
    ]);
    let lookup = json!([{
        "lookup": "p", "from": {"data": {"values": values}, "key": "d", "fields": ["v"]}, "as": ["q"]
    }]);
    let plain = json!({
        "data": {"values": values}, "transform": lookup, "mark": "point",
        "encoding": {"x": {"field": "p", "type": "nominal"}, "y": {"field": "q", "type": "quantitative"}}
    });
    vegalite::parse_value(plain.clone(), true).unwrap();

    let mut parsed = plain.clone();
    parsed["data"]["format"] = json!({"parse": {"d": "date"}});
    let mut temporal = plain.clone();
    temporal["encoding"]["x"] = json!({"field": "d", "type": "temporal"});
    let mut unit = plain.clone();
    unit["transform"] = json!([{"timeUnit": "year", "field": "d", "as": "y"}, lookup[0]]);
    let mut sibling = json!({"hconcat": [plain, {
        "data": {"values": values}, "mark": "point",
        "encoding": {"x": {"field": "d", "type": "temporal"}, "y": {"field": "v", "type": "quantitative"}}
    }]});
    for (spec, place) in [
        (
            &parsed,
            "transform[0]: lookup in the values of data finds field \"d\"",
        ),
        (
            &temporal,
            "transform[0]: lookup in the values of data finds field \"d\"",
        ),
        (
            &unit,
            "transform[1]: lookup in the values of data finds field \"d\"",
        ),
        (
            &sibling,
            "hconcat[0].transform[0]: lookup in the values of hconcat[1].data finds",
        ),
    ] {
        let error = vegalite::parse_value(spec.clone(), false).unwrap_err();
        assert!(error.contains(place), "{error}");
    }

    let mut spelled = temporal.clone();
    spelled["transform"][0]["from"]["key"] = json!("['d']");
    let mut unit_only = unit.clone();
    unit_only["data"]["format"] = json!({"parse": null});
    for (spec, step) in [(spelled, 0), (unit_only, 1)] {
        let error = vegalite::parse_value(spec, false).unwrap_err();
        let expected = format!("transform[{step}]: lookup in the values of data finds field");
        assert!(error.contains(&expected), "{error}");
    }

    // Dates in milliseconds stay as they are.
    let values = json!([
        {"d": 1_704_067_200_000_i64, "p": 1_703_980_800_000_i64, "v": 1},
        {"d": 1_704_153_600_000_i64, "p": 1_704_067_200_000_i64, "v": 3}
    ]);
    let mut numeric = temporal.clone();
    numeric["data"]["values"] = values.clone();
    numeric["transform"][0]["from"]["data"]["values"] = values;
    vegalite::parse_value(numeric, true).unwrap();

    // A field the lookup does not use, and other values.
    parsed["data"]["format"] = json!({"parse": {"p": "string", "v": "number", "d": null}});
    vegalite::parse_value(parsed, true).unwrap();
    sibling["hconcat"][1]["data"]["values"][0]["v"] = json!(2);
    vegalite::parse_value(sibling, true).unwrap();
}

/// Only records up to the first difference are compared.
#[test]
fn lookups_in_other_values_of_the_same_length_are_cheap() {
    let values = |shift: usize| -> Value {
        (0..500)
            .map(|k| json!({"k": k, "v": k + shift, "text": "0123456789012345678901234567890"}))
            .collect()
    };
    let views: Vec<Value> = (0..60)
        .map(|view| {
            json!({
                "data": {"values": values(view + 1)},
                "transform": [{
                    "lookup": "k",
                    "from": {"data": {"values": values(view + 100)}, "key": "k", "fields": ["v"]},
                    "as": ["q"]
                }],
                "mark": "point",
                "encoding": {"x": {"field": "v", "type": "quantitative"}, "y": {"field": "q", "type": "quantitative"}}
            })
        })
        .collect();
    vegalite::parse_value(json!({"hconcat": views}), true).unwrap();
}

#[test]
fn the_density_example_renders_in_strict_mode() {
    let spec = serde_json::from_str(include_str!(
        "../../../examples/specs/vegalite-density.json"
    ))
    .unwrap();
    let svg = svg(&spec, true);
    assert!(svg.contains("Pick-up") && svg.contains("Returns"));
}

/// A step of each kind over `c` and `v`.
fn table_steps() -> Vec<Value> {
    vec![
        json!({"aggregate": [{"op": "median", "field": "v", "as": "r"}], "groupby": ["c"]}),
        json!({"aggregate": [{"op": {"exponential": 0.5}, "field": "v", "as": "r"}]}),
        json!({"joinaggregate": [{"op": "distinct", "field": "v", "as": "r"}], "groupby": ["c"]}),
        json!({
            "window": [{"op": "sum", "field": "v", "as": "r"}, {"op": "ntile", "param": 4, "as": "q"}],
            "sort": [{"field": "v", "order": "descending"}], "groupby": ["c"], "frame": [null, 0], "ignorePeers": true
        }),
        json!({"bin": {"maxbins": 5, "anchor": 1}, "field": "v", "as": ["r", "q"]}),
        json!({"timeUnit": {"unit": "yearmonth", "utc": true}, "field": "v", "as": "r"}),
        json!({"stack": "v", "groupby": ["c"], "sort": [{"field": "v"}], "offset": "center", "as": ["r", "q"]}),
        json!({"fold": ["c", "v"], "as": ["r", "q"]}),
        json!({"flatten": ["a", "b"], "as": ["r", "q"]}),
        json!({"pivot": "c", "value": "v", "groupby": ["a"], "op": "mean", "limit": 3}),
        json!({"impute": "v", "key": "k", "keyvals": {"start": 0, "stop": 3}, "groupby": ["c"], "value": null}),
        json!({"impute": "v", "key": "k", "keyvals": [1, 2], "method": "mean", "frame": [-1, 1]}),
        json!({"lookup": "k", "from": {"data": {"values": [{"k": 1, "w": 2}]}, "key": "k", "fields": ["w"]}, "as": ["q"], "default": null}),
        json!({"lookup": "k", "from": {"data": {"values": [{"k": 1, "w": 2}], "format": {"type": "json"}}, "key": "k"}, "as": "q"}),
        json!({
            "density": "v", "groupby": ["c"], "cumulative": false, "counts": true, "bandwidth": 1, "extent": [0, 4],
            "minsteps": 5, "maxsteps": 9, "steps": 3, "resolve": "independent", "as": ["r", "q"]
        }),
        json!({"quantile": "v", "groupby": ["c"], "probs": [0.5], "step": 0.1, "as": ["r", "q"]}),
        json!({
            "regression": "v", "on": "k", "method": "poly", "order": 1, "extent": [0, 4], "params": false, "as": ["r", "q"]
        }),
        json!({"loess": "v", "on": "k", "groupby": ["c"], "bandwidth": 0.5, "as": ["r", "q"]}),
        json!({"sample": 2}),
    ]
}

/// Whether two values are the same but for `1` and `1.0`.
fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_json(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same_json(a, b)))
        }
        _ => a == b,
    }
}

#[test]
fn the_typed_spec_knows_every_step() {
    use fulgur_chart::schema::vegalite::VlTransform;
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/vegalite_transforms.json")).unwrap();
    let cases = fixture["cases"].as_array().unwrap().iter();
    let steps = cases
        .filter(|case| case["tables"].is_array())
        .filter_map(|case| case["spec"]["transform"].as_array())
        .flatten()
        .cloned()
        .chain(table_steps());
    for step in steps {
        let typed: VlTransform =
            serde_json::from_value(step.clone()).unwrap_or_else(|error| panic!("{error}: {step}"));
        let typed = serde_json::to_value(typed).unwrap();
        assert!(same_json(&typed, &step), "{typed} is not {step}");
    }
}

#[test]
fn unknown_keys_of_steps_are_reported_in_strict_mode() {
    for mut step in table_steps() {
        let spec = |step: &Value| {
            json!({
                "data": {"values": [
                    {"c": "a", "v": 3, "k": 1, "a": [1, 2], "b": ["x"]}, {"c": "b", "v": 1, "k": 0, "a": [], "b": []}
                ]},
                "transform": [step, {"calculate": "'x'", "as": "r"}], "mark": "point",
                "encoding": {"x": {"field": "r", "type": "nominal"}, "y": {"field": "r", "type": "nominal"}}
            })
        };
        let parse = |step: &Value, strict| vegalite::parse_value(spec(step), strict).map(|_| ());
        assert_eq!(parse(&step, true), Ok(()), "{step}");
        step["surprise"] = json!(1);
        assert_eq!(parse(&step, false), Ok(()), "{step}");
        let error = parse(&step, true).unwrap_err();
        assert!(error.contains("surprise"), "{error}");
        assert!(
            serde_json::from_value::<fulgur_chart::schema::vegalite::VlTransform>(step).is_err()
        );
    }
}

#[test]
fn errors_name_the_part_of_a_step() {
    for (step, expected) in [
        (
            json!({"aggregate": [{"op": "sum", "as": "r"}]}),
            "transform[0].aggregate[0].field must be a string",
        ),
        (
            json!({"aggregate": [{"op": "mode", "field": "v"}]}),
            "transform[0].aggregate[0].op \"mode\" is not a known",
        ),
        (
            json!({"joinaggregate": 1}),
            "transform[0].joinaggregate must be an array",
        ),
        (
            json!({"joinaggregate": null}),
            "transform[0].joinaggregate must not be null",
        ),
        (
            json!({"aggregate": [{"op": "count"}]}),
            "transform[0].aggregate[0].as must be a string",
        ),
        (
            json!({"window": [{"op": "rank"}]}),
            "transform[0].window[0].as must be a string",
        ),
        (
            json!({"window": [{"op": "rank", "field": 1, "as": "r"}]}),
            "transform[0].window[0].field must be a string",
        ),
        (
            json!({"window": [], "frame": [null, null], "sort": 1}),
            "transform[0].sort must be an array",
        ),
        (
            json!({"window": [{"op": "rank", "as": "v"}], "sort": [{"field": "v"}]}),
            "transform[0].sort of the field \"v\" that the window writes is not supported yet",
        ),
        (
            json!({"stack": "v", "as": ["r"]}),
            "transform[0].as must be a name or two",
        ),
        (
            json!({"window": [{"op": "ntile", "param": 0}]}),
            "transform[0].window[0].param must be greater",
        ),
        (
            json!({"window": [], "frame": [1]}),
            "transform[0].frame must be two",
        ),
        (
            json!({"window": [], "frame": [2, 1]}),
            "transform[0].frame must not end",
        ),
        (
            json!({"window": [], "sort": [{"field": "v", "order": "up"}]}),
            "transform[0].sort[0].order \"up\"",
        ),
        (
            json!({"bin": false, "field": "v", "as": "r"}),
            "transform[0].bin must be true",
        ),
        (
            json!({"bin": true, "field": "v"}),
            "transform[0].as must be a name",
        ),
        (
            json!({"timeUnit": "decade", "field": "v", "as": "r"}),
            "decade",
        ),
        (
            json!({"timeUnit": {"unit": "year", "step": 5}, "field": "v", "as": "r"}),
            "transform[0].timeUnit.step is not supported",
        ),
        (
            json!({"stack": "v", "offset": "top"}),
            "transform[0].offset \"top\"",
        ),
        (json!({"fold": "v"}), "transform[0].fold must be an array"),
        (
            json!({"flatten": ["v"], "as": [1]}),
            "transform[0].as must be an array of strings",
        ),
        (json!({"pivot": "c"}), "transform[0].value must be a string"),
        (
            json!({"lookup": "c"}),
            "transform[0].from must be an object",
        ),
        (
            json!({"lookup": "c", "from": {"param": "p", "key": "c"}}),
            "transform[0].from.param is not supported",
        ),
        (
            json!({"lookup": "c", "from": {"key": "c", "fields": ["v"]}}),
            "transform[0].from.data must be an object",
        ),
        (
            json!({"lookup": "c", "from": {"data": {"url": "a.csv"}, "key": "c", "fields": ["v"]}}),
            "transform[0].from needs data.values",
        ),
        (
            json!({"lookup": "c", "from": {"data": {"values": []}, "key": "c"}}),
            "transform[0].as must be a name when",
        ),
        (
            json!({"lookup": "c", "from": {"data": {"values": []}, "key": "c", "fields": ["a", "b"]}, "as": "r"}),
            "transform[0].as must have a name for each",
        ),
        (
            json!({"density": "v", "resolve": "both"}),
            "transform[0].resolve \"both\"",
        ),
        (
            json!({"density": "v", "extent": [1]}),
            "transform[0].extent must be two numbers",
        ),
        (
            json!({"quantile": "v", "probs": ["a"]}),
            "transform[0].probs must be an array of numbers",
        ),
        (
            json!({"regression": "v"}),
            "transform[0].on must be a string",
        ),
        (
            json!({"regression": "v", "on": "v", "method": "cubic"}),
            "transform[0].method \"cubic\"",
        ),
        (
            json!({"regression": "v", "on": "v", "order": 1.5}),
            "transform[0].order must be a whole number",
        ),
        (
            json!({"loess": "v", "on": "v", "as": ["a", "b", "c"]}),
            "transform[0].as must be at most two",
        ),
        (
            json!({"impute": "v", "key": "c", "method": "mode"}),
            "transform[0].method \"mode\"",
        ),
        (
            json!({"impute": "v", "key": "c", "keyvals": {"start": 1}}),
            "transform[0].keyvals.stop must be a number",
        ),
    ] {
        let error = error(&bars("v", json!([step])));
        assert!(error.contains(expected), "{error}\nnot {expected}");
    }
}

#[test]
fn steps_that_make_too_many_records_are_errors() {
    let numbers: Vec<u32> = (0..3_000).collect();
    for steps in [
        // Each fold doubles the records.
        json!(vec![json!({"fold": ["c", "v"], "as": ["c", "v"]}); 40]),
        json!(vec![json!({"flatten": ["a"], "as": ["q"]}); 5]),
        json!([{"impute": "v", "key": "c", "keyvals": {"start": 0, "stop": 1e300}}]),
        json!([{"impute": "v", "key": "c", "keyvals": {"start": 0, "stop": 1e9, "step": 1}}]),
        json!([{"flatten": ["a"]}, {"window": [{"op": "distinct", "field": "a", "as": "r"}], "frame": [-3000, 3000]}, {"flatten": ["b"]}, {"flatten": ["b"]}]),
    ] {
        let mut spec = bars("v", steps);
        spec["data"]["values"] = json!([{"c": "a", "v": 1, "a": numbers, "b": numbers}]);
        let error = vegalite::parse_value(spec, false).unwrap_err();
        assert!(error.contains("than allowed"), "{error}");
    }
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
fn a_nested_field_of_a_calculated_object_is_found() {
    let calculated = json!({"calculate": "{x: datum.v}", "as": "n"});
    for filter in [
        json!({"field": "n.x", "gt": 1}),
        json!({"not": {"field": "n.x", "equal": 1}}),
        json!({"and": [{"field": "n.x", "oneOf": [5]}]}),
        json!("datum.n.x > 1"),
    ] {
        let mut prepared = bars("v", json!([]));
        prepared["data"]["values"].as_array_mut().unwrap().pop();
        assert_same(bars("v", json!([calculated, {"filter": filter}])), prepared);
    }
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
