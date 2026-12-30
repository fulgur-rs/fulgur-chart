//! Sizes, corners, outlines and offsets of Vega-Lite bars, ranged marks and rules, rules at
//! aggregates, constants (`datum`) and nested fields. The expected numbers are those of Vega
//! 6.4 / Vega-Lite 6.5 for the same specs.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// The plot area starts at (8, 8) with `padding` 8 and without room for the axes.
fn unit(data: Value, mark: Value, encoding: Value) -> Value {
    json!({
        "width": 200, "height": 200, "padding": 8, "autosize": {"type": "none"},
        "data": {"values": data}, "mark": mark, "encoding": encoding
    })
}

fn stacked() -> Value {
    json!([{"a": "x", "b": 4, "c": "p"}, {"a": "y", "b": 8, "c": "p"}, {"a": "x", "b": 4, "c": "q"}])
}

fn ranges() -> Value {
    json!([{"s": 2, "e": 6, "b": 3}, {"s": 4, "e": 8, "b": 5}])
}

fn vertical() -> Value {
    json!({
        "x": {"field": "a", "type": "nominal"},
        "y": {"field": "b", "type": "quantitative"},
        "color": {"field": "c", "type": "nominal", "legend": null}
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

fn svg(spec: Value) -> String {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
    render_svg(&scene, "sans-serif")
}

/// The elements of `name` that hold `paint`, as the text of the wanted attributes.
fn drawn(svg: &str, name: &str, paint: &str, attributes: &[&str]) -> Vec<Vec<String>> {
    svg.split('<')
        .filter(|element| element.starts_with(&format!("{name} ")) && element.contains(paint))
        .map(|element| {
            let value = |attribute: &&str| {
                let start = element.split_once(&format!(" {attribute}=\"")).unwrap().1;
                start.split_once('"').unwrap().0.to_owned()
            };
            attributes.iter().map(value).collect()
        })
        .collect()
}

fn rects(svg: &str, paint: &str) -> Vec<Vec<String>> {
    drawn(svg, "rect", paint, &["x", "y", "width", "height"])
}

fn lines(svg: &str, paint: &str) -> Vec<Vec<String>> {
    drawn(svg, "line", paint, &["x1", "y1", "x2", "y2"])
}

#[test]
fn bars_take_their_thickness_and_offset() {
    let sized = svg(unit(
        stacked(),
        json!({"type": "bar", "size": 10}),
        vertical(),
    ));
    assert_eq!(
        rects(&sized, "#4c78a8"),
        [["53", "8", "10", "100"], ["153", "8", "10", "200"]]
    );
    assert_eq!(rects(&sized, "#f58518"), [["53", "108", "10", "100"]]);

    let mark = json!({"type": "bar", "width": {"band": 0.5}, "xOffset": 4});
    let moved = svg(unit(stacked(), mark, vertical()));
    assert_eq!(rects(&moved, "#f58518"), [["39.5", "108", "45", "100"]]);

    // The constant of the encoding wins over the mark.
    let mut encoding = vertical();
    encoding["size"] = json!({"value": 20});
    let encoded = svg(unit(
        stacked(),
        json!({"type": "bar", "size": 10}),
        encoding,
    ));
    assert_eq!(rects(&encoded, "#f58518"), [["48", "108", "20", "100"]]);
}

#[test]
fn a_stack_is_rounded_as_a_whole() {
    let mark = json!({"type": "bar", "cornerRadiusEnd": 5});
    let svg = svg(unit(stacked(), mark, vertical()));
    let paths = |paint| drawn(&svg, "path", paint, &["d"]);
    // The lower part of the stack stays square, and the upper one is round at its top.
    assert_eq!(
        paths("#f58518"),
        [["M 13 108 L 103 108 L 103 208 L 13 208 L 13 108 Z"]]
    );
    assert!(paths("#4c78a8")[0][0].starts_with("M 18 8 L 98 8 A 5 5 0 0 1 103 13 L 103 108"));
    assert!(paths("#4c78a8")[1][0].contains("L 203 208 L 113 208"));
}

#[test]
fn ranged_marks_take_offsets_corners_and_outlines() {
    let ends = || json!({"x": {"field": "s", "type": "quantitative"}, "x2": {"field": "e"}});
    let mark = json!({"type": "bar", "xOffset": 2, "x2Offset": -2, "cornerRadius": 3});
    let bars = svg(unit(ranges(), mark, ends()));
    let paths = drawn(&bars, "path", "#4c78a8", &["d"]);
    assert!(paths[0][0].starts_with("M 63 18 L 153 18 C"), "{paths:?}");

    let mark = json!({"type": "rect", "stroke": "red", "fill": "blue"});
    let outlined = svg(unit(ranges(), mark, ends()));
    assert_eq!(
        drawn(
            &outlined,
            "path",
            "#0000ff",
            &["d", "stroke", "stroke-width"]
        ),
        [
            ["M 58 8 L 158 8 L 158 208 L 58 208 Z", "#ff0000", "1"],
            ["M 108 8 L 208 8 L 208 208 L 108 208 Z", "#ff0000", "1"],
        ]
    );
}

#[test]
fn outlines_of_added_records_are_errors() {
    let mut data = stacked();
    data[2]["c"] = json!("p");
    let mark = json!({"type": "bar", "stroke": "red"});
    let message = error(unit(data.clone(), mark.clone(), vertical()));
    assert!(message.contains("add up several records"), "{message}");
    // An aggregate is one bar.
    let mut encoding = vertical();
    encoding["y"]["aggregate"] = json!("sum");
    parse(unit(data, mark, encoding));
}

#[test]
fn a_rule_is_black_and_takes_offsets_and_widths() {
    let y = || json!({"y": {"field": "b", "type": "quantitative"}});
    let plain = svg(unit(ranges(), json!("rule"), y()));
    assert_eq!(
        lines(&plain, "stroke=\"#000000\" stroke-width=\"1\""),
        [["208", "88", "8", "88"], ["208", "8", "8", "8"]]
    );
    let mark = json!({"type": "rule", "yOffset": 5, "stroke": "red", "size": 3});
    let moved = svg(unit(ranges(), mark, y()));
    assert_eq!(
        lines(&moved, "stroke=\"#ff0000\" stroke-width=\"3\""),
        [["208", "93", "8", "93"], ["208", "13", "8", "13"]]
    );
}

#[test]
fn a_rule_stands_at_an_aggregate_of_each_group() {
    let data = json!([
        {"a": "x", "b": 3, "c": 4}, {"a": "y", "b": 7, "c": 9}, {"a": "y", "b": null, "c": 1}
    ]);
    let red = || json!({"type": "rule", "color": "red"});
    let mean = json!({"y": {"aggregate": "mean", "field": "b"}});
    let whole = svg(unit(data.clone(), red(), mean));
    assert_eq!(lines(&whole, "#ff0000"), [["208", "8", "8", "8"]]);

    let ends = json!({
        "x": {"field": "a", "type": "nominal"},
        "y": {"aggregate": "min", "field": "b"},
        "y2": {"aggregate": "max", "field": "c"}
    });
    let grouped = svg(unit(data.clone(), red(), ends));
    assert_eq!(
        lines(&grouped, "#ff0000"),
        [
            ["58", "141.33", "58", "119.11"],
            ["158", "52.44", "158", "8"]
        ]
    );

    // `detail` splits the groups of a rule.
    let detail = json!({
        "y": {"aggregate": "max", "field": "c"},
        "detail": {"field": "a", "type": "nominal"}
    });
    let split = svg(unit(data, red(), detail));
    assert_eq!(lines(&split, "#ff0000").len(), 2);
}

#[test]
fn constants_place_marks_and_name_no_title() {
    let spec = json!({
        "width": 200, "height": 200,
        "data": {"values": [{"a": "x", "b": 10}]},
        "layer": [
            {"mark": "bar", "encoding": {
                "x": {"field": "a", "type": "nominal"},
                "y": {"field": "b", "type": "quantitative"}
            }},
            {"mark": "rule", "encoding": {"y": {"datum": 5}, "color": {"value": "red"}}}
        ]
    });
    let parsed = parse(spec.clone());
    let title = parsed.y_axis.title.as_ref().map(|title| title.text.clone());
    assert_eq!(title.as_deref(), Some("b"));
    let svg = svg(spec);
    let rule = &lines(&svg, "#ff0000")[0];
    let bar = &rects(&svg, "#4c78a8")[0];
    let number = |text: &String| text.parse::<f64>().unwrap();
    assert_eq!(number(&rule[1]) - number(&bar[1]), 100.0);

    // The color of a constant is a series without a legend title.
    let mut encoding = vertical();
    encoding["color"] = json!({"datum": "all"});
    let named = parse(unit(stacked(), json!("line"), encoding.clone()));
    assert_eq!(named.series.len(), 1);
    assert_eq!(named.series[0].name, "all");
    assert_eq!(named.legend_title, None);
    encoding["color"]["title"] = json!("Mean");
    let titled = parse(unit(stacked(), json!("line"), encoding));
    assert_eq!(titled.legend_title.as_deref(), Some("Mean"));
}

#[test]
fn constants_a_mark_would_add_up_are_errors() {
    for mark in ["bar", "line", "area"] {
        let mut encoding = vertical();
        encoding["y"] = json!({"datum": 5});
        let message = error(unit(stacked(), json!(mark), encoding));
        assert!(!message.contains('\u{1}'), "{message}");
    }
}

#[test]
fn nested_fields_read_into_the_records() {
    let x = || json!({"field": "a", "type": "nominal"});
    let nested = json!([{"a": "x", "t": {"low": 1, "high": [2, 4]}}, {"a": "y"}]);
    let encoding = json!({
        "x": x(),
        "y": {"field": "t.low", "type": "quantitative"},
        "y2": {"field": "t.high[1]"}
    });
    let from_nested = svg(unit(nested, json!("bar"), encoding));
    assert_eq!(rects(&from_nested, "#4c78a8"), [["18", "8", "180", "150"]]);

    // A column of that very name is read as it is.
    let flat = json!([{"a": "x", "t.low": 1, "t": {"low": 3}}]);
    let encoding = json!({"x": x(), "y": {"field": "t.low", "type": "quantitative"}});
    assert_eq!(
        parse(unit(flat, json!("bar"), encoding)).series[0].values,
        [1.0]
    );
}

#[test]
fn mark_numbers_out_of_range_are_errors() {
    for (key, value) in [
        ("size", json!(0)),
        ("cornerRadius", json!(-1)),
        ("strokeOpacity", json!(2)),
        ("width", json!({"band": -1})),
        ("xOffset", json!(1e9)),
        ("stroke", json!("nope")),
    ] {
        let mut mark = json!({"type": "bar"});
        mark[key] = value;
        let message = error(unit(stacked(), mark, vertical()));
        assert!(message.contains(key), "{key}: {message}");
    }
}

#[test]
fn every_mark_takes_the_color_of_a_constant() {
    let x = || json!({"field": "a", "type": "nominal"});
    let y = || json!({"field": "b", "type": "quantitative"});
    for (mark, mut encoding) in [
        ("bar", json!({"x": x(), "y": y()})),
        ("line", json!({"x": x(), "y": y()})),
        ("area", json!({"x": x(), "y": y()})),
        ("trail", json!({"x": x(), "y": y()})),
        ("point", json!({"x": x(), "y": y()})),
        ("circle", json!({"x": x(), "y": y()})),
        ("square", json!({"x": x(), "y": y()})),
        ("tick", json!({"x": y()})),
        ("rule", json!({"x": y()})),
        ("text", json!({"x": y(), "text": x()})),
        ("arc", json!({"theta": y()})),
        (
            "rect",
            json!({"x": x(), "y": {"field": "c", "type": "nominal"}}),
        ),
        ("boxplot", json!({"y": y()})),
        ("errorbar", json!({"y": y()})),
    ] {
        encoding["color"] = json!({"datum": "all"});
        let svg = svg(unit(stacked(), json!(mark), encoding));
        assert!(svg.contains("#4c78a8"), "{mark}");
        assert!(!svg.contains("datum"), "{mark}");
    }
}
