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

fn measures() -> Value {
    json!([
        {"k": "a", "n": 0, "q": 4, "s": "u", "t": "2024-01-05"},
        {"k": "b", "n": 6, "q": 9, "s": "v", "t": "2024-02-05"}
    ])
}

/// Layers of bars of `n` and `q`, each at its own offset.
fn side_by_side(first: Value, second: Value) -> Value {
    let layer = |field: &str, offset: Value| {
        json!({"mark": "bar", "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": field, "type": "quantitative"},
            "xOffset": offset
        }})
    };
    json!({
        "width": 200, "height": 100, "padding": 8, "autosize": {"type": "none"},
        "data": {"values": measures()}, "layer": [layer("n", first), layer("q", second)]
    })
}

fn left_and_width(svg: &str) -> Vec<Vec<String>> {
    drawn(svg, "rect", "#4c78a8", &["x", "width"])
}

#[test]
fn layers_share_the_places_of_their_offsets() {
    // Constants keep the order of the layers.
    let constants = svg(side_by_side(json!({"datum": "z"}), json!({"datum": "b"})));
    assert_eq!(
        left_and_width(&constants),
        [
            ["26.18", "36.36"],
            ["117.09", "36.36"],
            ["62.55", "36.36"],
            ["153.45", "36.36"]
        ]
    );
    // Next to a field they are sorted among its values: q, u, v.
    let mixed = svg(side_by_side(json!({"field": "s"}), json!({"datum": "q"})));
    let left: Vec<_> = left_and_width(&mixed)
        .into_iter()
        .map(|bar| bar[0].clone())
        .collect();
    assert_eq!(
        left,
        ["50.42", "165.58", "26.18", "117.09"].map(String::from)
    );

    let sorted = side_by_side(
        json!({"field": "s", "sort": "descending"}),
        json!({"datum": "q"}),
    );
    assert!(error(sorted).contains("encoding.xOffset.sort is not supported where layers"));
    let number = side_by_side(json!({"datum": 1}), json!({"datum": 2}));
    assert!(error(number).contains("encoding.xOffset.datum is supported only for text"));
}

#[test]
fn constant_colors_come_in_the_order_of_the_layers() {
    let layer = |field: &str, name: &str| {
        json!({"mark": "bar", "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": field, "type": "quantitative"},
            "color": {"datum": name}
        }})
    };
    let spec =
        json!({"data": {"values": measures()}, "layer": [layer("q", "zz"), layer("n", "bb")]});
    let drawn = svg(spec);
    let first = drawn.find("#4c78a8").unwrap();
    assert!(first < drawn.find("#f58518").unwrap());
    assert!(drawn.find(">zz<").unwrap() < drawn.find(">bb<").unwrap());
}

#[test]
fn bins_on_a_reversed_scale_keep_their_gaps() {
    let encoding = json!({
        "x": {"field": "n", "type": "quantitative", "bin": true, "scale": {"reverse": true}},
        "y": {"aggregate": "count"}
    });
    let data = json!([{"n": 3}, {"n": 9}, {"n": 14}]);
    let bars = svg(unit(data.clone(), json!("bar"), encoding.clone()));
    assert_eq!(
        left_and_width(&bars),
        [["175.67", "32.33"], ["75.67", "32.33"], ["9", "32.33"]]
    );
    // Spacing larger than a bin turns it around, as in Vega.
    let mut encoding = encoding;
    encoding["x"].as_object_mut().unwrap().remove("scale");
    let wide = json!({"type": "bar", "binSpacing": 50});
    assert_eq!(
        left_and_width(&svg(unit(data, wide, encoding))),
        [["16.83", "16.67"], ["116.83", "16.67"], ["183.5", "16.67"]]
    );
}

#[test]
fn a_null_paint_draws_nothing() {
    for color in [Value::Null, json!({"value": "red"})] {
        let encoding = json!({
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "q", "type": "quantitative"}
        });
        let mut encoding = encoding;
        if !color.is_null() {
            encoding["color"] = color;
        }
        let mark = json!({"type": "bar", "fill": null, "stroke": "blue"});
        let outlined = svg(unit(measures(), mark, encoding.clone()));
        assert!(outlined.contains("#0000ff"));
        assert!(!outlined.contains("#4c78a8") && !outlined.contains("#ff0000"));
        // `fill` wins over the color channel.
        let mark = json!({"type": "bar", "fill": "green"});
        assert!(svg(unit(measures(), mark, encoding)).contains("#008000"));
    }
}

#[test]
fn outlines_work_in_every_part_of_a_facet_and_on_flat_bars() {
    let encoding = json!({
        "x": {"field": "k", "type": "nominal"},
        "y": {"field": "n", "type": "quantitative"}
    });
    let mark = json!({"type": "bar", "stroke": "red", "strokeWidth": 4});
    let flat = svg(unit(measures(), mark.clone(), encoding.clone()));
    assert_eq!(drawn(&flat, "path", "#ff0000", &["d"]).len(), 2);

    // Two records of one category, in two parts.
    let data = json!([{"k": "a", "s": "u", "n": 5}, {"k": "a", "s": "v", "n": 9}]);
    let faceted = json!({
        "data": {"values": data},
        "facet": {"column": {"field": "s", "type": "nominal"}},
        "spec": {"mark": mark, "encoding": encoding}
    });
    assert_eq!(drawn(&svg(faceted), "path", "#ff0000", &["d"]).len(), 2);
}

#[test]
fn an_opacity_channel_fades_the_outline_with_the_fill() {
    // Vega fades the whole bar, and the channel wins over the opacity of the mark.
    for (opacity, faded) in [
        (json!({"value": 0}), ["0", "0"]),
        (json!({"value": 0.5}), ["0.5", "0.5"]),
        (
            json!({"condition": {"test": "datum.v > 5", "value": 0.2}, "value": 0.6}),
            ["0.6", "0.2"],
        ),
    ] {
        let svg = svg(unit(
            json!([{"k": "A", "v": 3}, {"k": "B", "v": 7}]),
            json!({"type": "bar", "stroke": "red", "opacity": 0.4}),
            json!({
                "x": {"field": "k", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative"},
                "opacity": opacity
            }),
        ));
        let bars = drawn(&svg, "path", "#4c78a8", &["fill-opacity", "stroke-opacity"]);
        assert_eq!(
            bars,
            faded.map(|share| vec![share.to_string(); 2]),
            "{opacity}"
        );
    }
}

#[test]
fn rounded_outlines_take_no_more_room_than_square_ones() {
    let size = |radius: f64, end: Value| {
        let mut view = json!({
            "width": 70, "height": 70,
            "mark": {"type": "bar", "stroke": "black", "strokeWidth": 8, "cornerRadius": radius},
            "encoding": {
                "x": {"field": "k", "type": "nominal"},
                "y": {"field": "q", "type": "quantitative"}
            }
        });
        if !end.is_null() {
            view["encoding"]["y2"] = end;
        }
        let svg = svg(json!({"data": {"values": measures()}, "hconcat": [view, view]}));
        drawn(&svg, "svg", "", &["width", "height"])
    };
    for end in [Value::Null, json!({"field": "n"})] {
        assert_eq!(size(0.0, end.clone()), size(4.0, end));
    }
}

#[test]
fn a_ranged_bar_stands_across_its_values() {
    let mut small = unit(
        measures(),
        json!("bar"),
        json!({
            "x": {"field": "q", "type": "quantitative"},
            "y": {"field": "n", "type": "quantitative"},
            "y2": {"field": "q"}
        }),
    );
    small["width"] = json!(100);
    small["height"] = json!(100);
    assert_eq!(
        rects(&svg(small.clone()), "#4c78a8"),
        [
            ["13.83", "63.56", "5", "44.44"],
            ["97.17", "8", "5", "33.33"]
        ]
    );
    // An aggregate points the bar along it.
    small["encoding"] = json!({
        "x": {"field": "n", "type": "quantitative"},
        "x2": {"field": "q"},
        "y": {"aggregate": "count"}
    });
    assert_eq!(
        rects(&svg(small), "#4c78a8"),
        [
            ["17.09", "8", "36.36", "100"],
            ["71.64", "8", "27.27", "100"]
        ]
    );
}

#[test]
fn undrawn_options_are_errors_that_name_them() {
    let y = json!({"field": "n", "type": "quantitative"});
    let time = json!({"field": "t", "type": "temporal", "timeUnit": "yearmonth"});
    let spaced = unit(
        measures(),
        json!({"type": "bar", "binSpacing": 6}),
        json!({"x": time, "y": y}),
    );
    assert!(error(spaced).contains("mark.binSpacing is not supported on bars over time units"));
    let wide = unit(
        measures(),
        json!({"type": "rect", "width": 50}),
        json!({"y": y, "y2": {"field": "q"}}),
    );
    assert!(error(wide).contains("mark.width on a rect without encoding.x"));
    // The constant is named, not its internal column.
    let text = unit(
        measures(),
        json!("rule"),
        json!({"y": y, "y2": {"datum": "a"}}),
    );
    let message = error(text);
    assert!(
        message.contains("datum \"a\"") && !message.contains('\u{1}'),
        "{message}"
    );
    let titled = unit(
        measures(),
        json!("rule"),
        json!({"y": y, "y2": {"datum": 5, "title": "t"}}),
    );
    let message = vegalite::parse_value(titled, true).unwrap_err();
    assert!(message.contains("encoding.y2.title"), "{message}");
}

#[test]
fn fill_and_stroke_constants_and_rule_strokes_are_colors() {
    let encoding = |channel: &str, color: Value| {
        let mut encoding = json!({
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "q", "type": "quantitative"}
        });
        encoding[channel] = color;
        encoding
    };
    for (mark, channel) in [
        ("bar", "fill"),
        ("area", "fill"),
        ("line", "stroke"),
        ("rule", "stroke"),
    ] {
        let constant = encoding(channel, json!({"datum": "one"}));
        let svg = svg(unit(measures(), json!(mark), constant));
        assert!(svg.contains("#4c78a8"), "{mark}");
    }
    let field = encoding("stroke", json!({"field": "k", "type": "nominal"}));
    let svg = svg(unit(measures(), json!("rule"), field));
    assert!(svg.contains("#4c78a8") && svg.contains("#f58518"));
}

#[test]
fn a_painted_over_color_field_leaves_no_colors_and_no_legend() {
    // Vega-Lite drops `color` where the channel of the drawn side stands next to it.
    let encoding = |y: Value, channel: &str, color: Value| {
        let mut encoding = json!({
            "x": {"field": "k", "type": "nominal"},
            "y": y,
            "color": {"field": "k", "type": "nominal", "title": "legend"}
        });
        encoding[channel] = color;
        encoding
    };
    let y = json!({"field": "q", "type": "quantitative"});
    let test = json!({"condition": {"test": "datum.k == 'a'", "value": "#123456"}});
    let svg = svg(unit(measures(), json!("rule"), encoding(y, "stroke", test)));
    assert!(svg.contains("#123456") && !svg.contains("#4c78a8") && !svg.contains("legend"));
    // Rects of one color are no heatmap, so the field may not color them silently.
    let k = json!({"field": "k", "type": "nominal"});
    error(unit(
        measures(),
        json!("rect"),
        encoding(k, "fill", json!({"value": "red"})),
    ));
}

#[test]
fn data_of_a_layer_takes_the_constants_and_nested_fields_around_it() {
    let own = |rows: Value| json!({"mark": "rule", "data": {"values": rows}});
    let y = json!({"field": "q", "type": "quantitative"});
    for x in [
        json!({"datum": 5}),
        json!({"field": "r.n", "type": "quantitative"}),
    ] {
        let spec = json!({
            "encoding": {"x": x, "y": y},
            "layer": [
                own(json!([{"q": 1, "r": {"n": 2}}])),
                {"layer": [own(json!([{"q": 5, "r": {"n": 4}}]))]}
            ]
        });
        assert_eq!(lines(&svg(spec), "#000000").len(), 2);
    }
}

/// The texts of an SVG, in the order they are drawn.
fn texts(svg: &str) -> Vec<String> {
    svg.split("<text")
        .skip(1)
        .filter_map(|text| Some(text.split_once('>')?.1.split('<').next()?.to_owned()))
        .collect()
}

#[test]
fn a_constant_leaves_the_order_of_its_axis_to_the_fields() {
    let bars = |sort: Value| {
        json!({"mark": "bar", "encoding": {
            "x": {"field": "k", "type": "nominal", "sort": sort},
            "y": {"field": "q", "type": "quantitative", "axis": null}
        }})
    };
    let rule = json!({"mark": "rule", "encoding": {"x": {"datum": "b"}}});
    for (sort, expected) in [
        (json!(["b", "a"]), "ba"),
        (json!("descending"), "ba"),
        (json!({"field": "q", "op": "max"}), "ab"),
        (Value::Null, "ab"),
    ] {
        let order = texts(&svg(json!({
            "data": {"values": [{"k": "a", "q": 1}, {"k": "b", "q": 2}]},
            "layer": [bars(sort.clone()), rule.clone()]
        })));
        let order: String = order
            .into_iter()
            .filter(|text| text.len() == 1 && text != "k")
            .collect();
        assert_eq!(order, expected, "{sort}");
    }
}

#[test]
fn a_constant_color_does_not_stack_an_aggregate() {
    let spec = |color: Value| {
        unit(
            measures(),
            json!("bar"),
            json!({
                "x": {"field": "k", "type": "nominal"},
                "y": {"aggregate": "mean", "field": "q", "type": "quantitative",
                      "scale": {"domain": [1, 40]}},
                "color": color
            }),
        )
    };
    let constant = svg(spec(json!({"datum": "one", "legend": null})));
    assert_eq!(
        rects(&constant, "#4c78a8"),
        rects(&svg(spec(Value::Null)), "#4c78a8")
    );
}

#[test]
fn the_title_of_a_constant_gives_way_to_the_ones_of_fields() {
    let spec = |channel: &str| {
        let mut rule = json!({"y": {"datum": 12}});
        let datum = if channel == "y" {
            json!(12)
        } else {
            json!("one")
        };
        rule[channel] = json!({"datum": datum, "title": "goal"});
        json!({
            "data": {"values": measures()},
            "layer": [
                {"mark": "bar", "encoding": {
                    "x": {"field": "k", "type": "nominal", "title": null},
                    "y": {"field": "q", "type": "quantitative"}}},
                {"mark": "rule", "encoding": rule}
            ]
        })
    };
    assert!(!svg(spec("y")).contains("goal"));
    assert!(svg(spec("color")).contains("goal"));
}

#[test]
fn color_fill_and_stroke_have_scales_of_their_own() {
    let y = json!({"field": "q", "type": "quantitative"});
    let k = json!({"field": "k", "type": "nominal"});
    let bars = json!({"mark": "bar", "encoding": {"x": k, "y": y, "color": k}});
    let rule = |stroke: &Value| json!({"mark": "rule", "encoding": {"y": y, "stroke": stroke}});
    let layers = |layers: Value| json!({"data": {"values": measures()}, "layer": layers});
    let goal = json!({"datum": "goal"});
    let own = svg(layers(json!([bars, rule(&goal)])));
    assert!(!lines(&own, "#4c78a8").is_empty());
    // One legend for equal definitions.
    let equal = svg(layers(json!([bars, rule(&k)])));
    assert_eq!(texts(&equal).iter().filter(|text| *text == "k").count(), 2);
    let mixed = error(layers(json!([bars, bars, rule(&goal)])));
    assert!(mixed.contains("same channel"), "{mixed}");
    // `resolve` for `color` leaves the scale of `stroke` alone.
    let resolved = |mode: &str, views: Value| {
        let mut spec = layers(views);
        spec["resolve"] = json!({"scale": {"color": mode}});
        svg(spec)
    };
    let shared = resolved("shared", json!([bars, rule(&goal)]));
    assert!(!lines(&shared, "#4c78a8").is_empty());
    let independent = resolved(
        "independent",
        json!([rule(&goal), rule(&json!({"datum": "low"}))]),
    );
    assert!(!lines(&independent, "#f58518").is_empty());
    // The parts of a facet would each get a scale of their own.
    let facet = error(json!({
        "data": {"values": measures()},
        "facet": {"column": {"field": "s", "type": "nominal"}},
        "spec": {"layer": [bars, rule(&goal)]}
    }));
    assert!(facet.contains("layers of a facet"), "{facet}");
}

#[test]
fn a_constant_color_leaves_binned_bars_on_their_own_scale() {
    let spec = |color: Value| {
        unit(
            json!([{"n": 1}, {"n": 2}, {"n": 12}, {"n": 13}, {"n": 14}]),
            json!("bar"),
            json!({
                "x": {"field": "n", "type": "quantitative", "bin": true},
                "y": {"aggregate": "count", "scale": {"domain": [0.5, 3]}},
                "color": color
            }),
        )
    };
    let constant = svg(spec(json!({"datum": "one", "legend": null})));
    let plain = svg(spec(Value::Null));
    assert_eq!(rects(&constant, "#4c78a8"), rects(&plain, "#4c78a8"));
}
