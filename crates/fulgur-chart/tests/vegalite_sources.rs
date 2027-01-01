//! Data that a spec names, counts out or tells how to read is drawn like the same inline
//! records. Rust checks the drawing here; `vegalite_sources.rs` in `src` checks the records.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use serde_json::{Value, json};

fn render(spec: &Value) -> String {
    let lax = vegalite::parse(&spec.to_string(), false).unwrap_or_else(|error| {
        panic!("{error}: {spec}");
    });
    let strict = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| {
        panic!("strict: {error}: {spec}");
    });
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("schema: {error}: {spec}"));
    let svg = render_chart(&lax);
    assert_eq!(svg, render_chart(&strict));
    svg
}

fn with_data(data: Value, rest: &Value) -> Value {
    let mut spec = rest.clone();
    spec["data"] = data;
    spec
}

#[test]
fn a_sequence_is_drawn_like_its_records() {
    let line = json!({
        "transform": [{"calculate": "datum.x * datum.x", "as": "y"}],
        "mark": "line",
        "encoding": {
            "x": {"field": "x", "type": "quantitative"},
            "y": {"field": "y", "type": "quantitative"},
        },
    });
    let records: Vec<Value> = (0..5)
        .map(|index| json!({"x": f64::from(index) * 0.5}))
        .collect();
    assert_eq!(
        render(&with_data(
            json!({"sequence": {"start": 0, "stop": 2.5, "step": 0.5, "as": "x"}}),
            &line
        )),
        render(&with_data(json!({"values": records}), &line)),
    );
}

#[test]
fn layers_share_named_data_of_plain_values() {
    let layers = json!({
        "layer": [
            {"mark": "bar", "encoding": {"y": {"aggregate": "count"}}},
            {"mark": "rule", "encoding": {"y": {"datum": 2}}, "data": {"values": [0]}},
        ],
        "encoding": {"x": {"field": "data", "type": "ordinal"}},
    });
    let mut named = with_data(json!({"name": "all"}), &layers);
    named["datasets"] = json!({"all": [3, 1, 3]});
    named["layer"][1]["encoding"]["x"] = Value::Null;
    let mut inline = with_data(
        json!({"values": [{"data": 3}, {"data": 1}, {"data": 3}]}),
        &layers,
    );
    inline["layer"][1]["encoding"]["x"] = Value::Null;
    assert_eq!(render(&named), render(&inline));
}

#[test]
fn dates_in_a_format_are_drawn_like_iso_dates() {
    let points = json!({
        "mark": "point",
        "encoding": {
            "x": {"field": "d", "type": "temporal"},
            "y": {"field": "v", "type": "quantitative"},
        },
    });
    let iso = json!({"values": [
        {"d": "2020-03-01T00:00:00Z", "v": 1}, {"d": "2021-04-05T00:00:00Z", "v": 2},
    ]});
    let texts = json!([{"d": "1.3.20", "v": 1}, {"d": "05.04.21", "v": 2}]);
    for format in ["date:'%d.%m.%y'", "utc:\"%d.%m.%y\"", "utc:%d.%m.%y"] {
        let data = json!({"values": texts, "format": {"parse": {"d": format}}});
        let expected = render(&with_data(iso.clone(), &points));
        assert_eq!(
            render(&with_data(data.clone(), &points)),
            expected,
            "{format}"
        );
        // As well in layers and with a transform.
        let mut filtered = with_data(data.clone(), &points);
        filtered["transform"] = json!([{"filter": "year(datum.d) > 2000"}]);
        assert_eq!(render(&filtered), expected, "{format}");
        let layer = |data: Value| json!({"data": data, "layer": [points]});
        assert_eq!(
            render(&layer(data)),
            render(&layer(iso.clone())),
            "{format}"
        );
    }
}

#[test]
fn unknown_sources_are_errors() {
    let bar = json!({
        "mark": "bar",
        "encoding": {"x": {"field": "a", "type": "nominal"}, "y": {"aggregate": "count"}},
    });
    for (data, expected) in [
        (
            json!({"name": "b"}),
            "data.name: there is no \"b\" in datasets",
        ),
        (
            json!({"values": [{"a": "1"}], "format": {"parse": {"a": "date:'%U'"}}}),
            "data.format.parse.a: reading dates with %U is not supported",
        ),
        (
            json!({"values": [{"a": "1"}], "format": {"parse": {"a": "integer"}}}),
            "data.format.parse.a must be",
        ),
        (
            json!({
                "values": [{"type": "Feature", "geometry": null, "properties": {"a": "1"}}],
                "format": {"parse": {"properties.a": "number"}},
            }),
            "data.format.parse is not supported for GeoJSON features yet",
        ),
        (
            json!({"sequence": {"start": 0}}),
            "data.sequence.stop must be a number",
        ),
    ] {
        for strict in [false, true] {
            let spec = with_data(data.clone(), &bar).to_string();
            let error = vegalite::parse(&spec, strict).unwrap_err();
            assert!(error.starts_with(expected), "{error}");
        }
    }
}

#[test]
fn numbers_read_as_texts_or_booleans_are_drawn_as_numbers() {
    let chart = |values: [i32; 2], parse: Value| {
        render(&json!({
            "data": {
                "values": [{"g": "a", "v": values[0]}, {"g": "b", "v": values[1]}],
                "format": {"parse": parse},
            },
            "mark": "point",
            "encoding": {
                "x": {"field": "g", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative"},
            },
        }))
    };
    for (kind, drawn) in [("string", [3, 5]), ("boolean", [1, 1])] {
        assert_eq!(chart([3, 5], json!({"v": kind})), chart(drawn, json!({})));
    }
    let sum = |values: Value, parse: Value| {
        json!({
            "data": {"values": values, "format": {"parse": parse}},
            "mark": "bar",
            "encoding": {
                "x": {"field": "geometry", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative", "aggregate": "sum"},
            },
        })
    };
    // `geometry` is a field like another.
    let values = json!([{"v": 3, "geometry": "round"}, {"v": 5, "geometry": "flat"}]);
    let texts = sum(values.clone(), json!({"v": "string"}));
    assert_eq!(render(&texts), render(&sum(values, json!({"v": "number"}))));

    // Bars are sorted by the sum of what they stack, but by the text of other fields.
    let bars = |text: &str, color: &str, sort: Value| {
        json!({
            "data": {"values": [
                {"v": 10, "w": 1, "g": "a"},
                {"v": 9, "w": 2, "g": "b"},
                {"v": 100, "w": 3, "g": "c"},
            ]},
            "transform": [{"calculate": text, "as": "t"}],
            "mark": "bar",
            "encoding": {
                "x": {"field": if color == "t" { "w" } else { "t" }, "type": "quantitative"},
                "y": {"field": "g", "type": "nominal", "sort": sort},
                "color": {"field": color, "type": "quantitative"},
            },
        })
    };
    let (text, number) = ("toString(datum.v)", "datum.v");
    assert_eq!(
        render(&bars(text, "w", json!("x"))),
        render(&bars(number, "w", json!("x"))),
    );
    let categories = |spec: &Value| -> Vec<String> {
        let svg = render(spec);
        let texts = svg
            .split("</text>")
            .filter_map(|text| text.rsplit('>').next());
        let is_category = |text: &&str| ["a", "b", "c"].contains(text);
        texts.filter(is_category).map(str::to_owned).collect()
    };
    // Nothing stacks where each category has one sum.
    let mut sums = bars(text, "w", json!({"field": "t"}));
    sums["encoding"]["x"]["aggregate"] = json!("sum");
    sums["encoding"].as_object_mut().unwrap().remove("color");
    assert!(vegalite::parse(&sums.to_string(), false).is_err());
    let sorted = bars(text, "t", json!("color"));
    assert_eq!(categories(&sorted), ["a", "c", "b"]);

    // The order of a line and of the categories is that of the texts.
    let ordered = |parse: &str| {
        json!({
            "data": {
                "values": [{"w": 1, "t": 10}, {"w": 2, "t": 9}, {"w": 3, "t": 100}],
                "format": {"parse": {"t": parse}},
            },
            "mark": "line",
            "encoding": {
                "x": {"field": "w", "type": "quantitative"},
                "y": {"field": "w", "type": "quantitative"},
                "order": {"field": "t", "type": "quantitative"},
            },
        })
    };
    assert_ne!(render(&ordered("string")), render(&ordered("number")));
    for sort in [json!("x"), json!({"encoding": "-x"}), json!({"field": "t"})] {
        let spec = json!({
            "data": {"values": [{"v": 10, "g": "a"}, {"v": 9, "g": "b"}]},
            "transform": [{"calculate": "toString(datum.v)", "as": "t"}],
            "mark": "point",
            "encoding": {
                "x": {"field": "t", "type": "quantitative"},
                "y": {"field": "g", "type": "nominal", "sort": sort},
            },
        });
        assert!(vegalite::parse(&spec.to_string(), false).is_err());
        let mut rows = spec.clone();
        rows["encoding"]["row"] = rows["encoding"]["y"].take();
        rows["encoding"]["row"]["sort"] = json!({"field": "t"});
        rows["encoding"].as_object_mut().unwrap().remove("y");
        assert!(vegalite::parse(&rows.to_string(), false).is_err());
    }

    // A test tells the text from the number.
    for test in [
        json!("datum.t === '9'"),
        json!({"field": "t", "equal": "9"}),
    ] {
        let spec = json!({
            "data": {"values": [{"v": 9}, {"v": 2}]},
            "transform": [{"calculate": "toString(datum.v)", "as": "t"}],
            "mark": "point",
            "encoding": {
                "x": {"field": "t", "type": "quantitative"},
                "color": {"condition": {"test": test, "value": "red"}, "value": "blue"},
            },
        });
        assert!(vegalite::parse(&spec.to_string(), false).is_err());
    }
}

#[test]
fn a_lookup_in_equal_data_of_another_name_reads_it_apart() {
    let rows = json!([{"d": "2020-01-01", "v": 1}, {"d": "2020-01-02", "v": 2}]);
    let spec = |other: &str| {
        json!({
            "datasets": {"a": rows, "b": rows},
            "data": {"name": "a"},
            "transform": [{
                "lookup": "v",
                "from": {"data": {"name": other}, "key": "v", "fields": ["d"]},
                "as": ["e"],
            }],
            "mark": "point",
            "encoding": {"x": {"field": "d", "type": "temporal"}},
        })
    };
    render(&spec("b"));
    let years = json!([{"d": 2020, "v": 1}]);
    let years = json!({
        "data": {"values": years, "format": {"parse": {"d": "date:'%Y'"}}},
        "transform": [{
            "lookup": "v",
            "from": {"data": {"values": years}, "key": "v", "fields": ["d"]},
            "as": ["e"],
        }],
        "mark": "point",
        "encoding": {"x": {"field": "d", "type": "temporal"}},
    });
    let error = vegalite::parse(&years.to_string(), false).unwrap_err();
    assert!(error.contains("converted in Vega-Lite"), "{error}");
    let error = vegalite::parse(&spec("a").to_string(), false).unwrap_err();
    assert!(error.contains("converted in Vega-Lite"), "{error}");
}

#[test]
fn the_size_of_a_line_is_its_width() {
    let line = |mark: Value, size: Value| {
        json!({
            "data": {"values": [{"a": 1, "b": 2}, {"a": 2, "b": 4}]},
            "mark": mark,
            "encoding": {
                "x": {"field": "a", "type": "quantitative"},
                "y": {"field": "b", "type": "quantitative"},
                "size": size,
            },
        })
    };
    let five = json!({"value": 5});
    let svg = render(&line(json!("line"), five.clone()));
    assert!(
        svg.contains("stroke=\"#4c78a8\" stroke-width=\"5\""),
        "{svg}"
    );
    let svg = render(&line(
        json!({"type": "line", "strokeWidth": 3}),
        five.clone(),
    ));
    assert!(
        svg.contains("stroke=\"#4c78a8\" stroke-width=\"5\""),
        "{svg}"
    );
    assert_eq!(
        render(&line(json!("line"), Value::Null)),
        render(&line(json!("line"), json!({"value": 2}))),
    );
    for (mark, size) in [
        (json!({"type": "line", "point": true}), five.clone()),
        (json!("line"), json!({"value": -3})),
    ] {
        let error = vegalite::parse(&line(mark, size).to_string(), false).unwrap_err();
        assert!(error.starts_with("encoding.size"), "{error}");
    }
    let mut grouped = line(json!("line"), five.clone());
    grouped["encoding"]["strokeWidth"] = json!({"field": "g", "type": "nominal"});
    let error = vegalite::parse(&grouped.to_string(), false).unwrap_err();
    assert!(error.starts_with("encoding.size beside data"), "{error}");
    let layered = json!({"layer": [line(json!("line"), five)]});
    assert!(render(&layered).contains("stroke=\"#4c78a8\" stroke-width=\"5\""));
}
