//! What some of the official Vega-Lite examples need: filled and moved lines, opacities of
//! ranged marks from the data, missing values at zero, fonts of titles.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::build_scene;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn render(spec: &Value, strict: bool) -> Result<String, String> {
    let chart = vegalite::parse(&spec.to_string(), strict)?;
    let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled font");
    Ok(render_svg(&build_scene(&chart, &measurer), "sans-serif"))
}

/// Draw in strict mode, which the typed schema must agree with.
fn svg(spec: &Value) -> String {
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    render(spec, true).unwrap_or_else(|error| panic!("{error}: {spec}"))
}

fn quantitative(field: &str) -> Value {
    json!({"field": field, "type": "quantitative"})
}

/// Values of `name` in the elements of `svg` that contain `part`.
fn attributes(svg: &str, part: &str, name: &str) -> Vec<String> {
    svg.split('<')
        .filter(|element| element.contains(part))
        .filter_map(|element| {
            let (_, value) = element.split_once(&format!(" {name}=\""))?;
            Some(value.split('"').next()?.to_string())
        })
        .collect()
}

fn line(mark: Value) -> Value {
    json!({
        "data": {"values": [{"a": 1, "b": 3}, {"a": 2, "b": 6}, {"a": 4, "b": 1}]},
        "mark": mark,
        "encoding": {"x": quantitative("a"), "y": quantitative("b")},
        "config": {"view": {"stroke": null}}
    })
}

#[test]
fn a_line_fills_the_shape_it_encloses() {
    let filled = svg(&line(
        json!({"type": "line", "fill": "#ffcccc", "fillOpacity": 0.5}),
    ));
    assert_eq!(
        attributes(&filled, "fill=\"#ffcccc\"", "fill-opacity"),
        ["0.5"]
    );
    let plain = svg(&line(json!("line")));
    assert!(!plain.contains("#ffcccc"));

    // On categories as well, which have a type of their own in the schema.
    let mut named = line(json!({"type": "line", "fill": "#ffcccc", "xOffset": 4}));
    named["encoding"]["x"]["type"] = json!("ordinal");
    assert!(svg(&named).contains("fill=\"#ffcccc\""));

    let mut encoded = line(json!("line"));
    encoded["encoding"]["fill"] = json!({"value": "#ffcccc"});
    assert!(svg(&encoded).contains("fill=\"#ffcccc\""));

    let mut configured = line(json!("line"));
    configured["config"]["line"] = json!({"fill": "#ffcccc", "fillOpacity": 0.5});
    assert_eq!(svg(&configured), filled);
}

#[test]
fn offsets_move_a_line_but_not_its_points() {
    let path = |spec: &Value| {
        let paths = attributes(&svg(spec), "polyline", "points");
        paths.first().cloned().expect("a line")
    };
    let first = |path: &str| -> Vec<f64> {
        path.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter_map(|number| number.parse().ok())
            .take(2)
            .collect()
    };
    let plain = first(&path(&line(json!("line"))));
    let moved = first(&path(&line(
        json!({"type": "line", "xOffset": 5, "yOffset": -3}),
    )));
    assert!(
        (moved[0] - plain[0] - 5.0).abs() < 0.02,
        "{plain:?} {moved:?}"
    );
    assert!(
        (moved[1] - plain[1] + 3.0).abs() < 0.02,
        "{plain:?} {moved:?}"
    );

    let circles = |mark: Value| {
        let svg = svg(&line(mark));
        (
            attributes(&svg, "circle", "cx"),
            attributes(&svg, "circle", "cy"),
        )
    };
    let still = circles(json!({"type": "line", "point": true}));
    assert_eq!(still.0.len(), 3);
    assert_eq!(
        circles(json!({"type": "line", "point": true, "xOffset": 5})),
        still
    );
    let error = render(&line(json!({"type": "line", "xOffset": "5"})), false).unwrap_err();
    assert!(error.contains("mark.xOffset"), "{error}");
}

fn ranged(mark: &str, opacity: Value) -> Value {
    json!({
        "data": {"values": [
            {"a": 1, "b": 2, "c": 1, "d": 3, "o": 0},
            {"a": 2, "b": 4, "c": 2, "d": 5, "o": 5},
            {"a": 5, "b": 6, "c": 0, "d": 1, "o": 10}
        ]},
        "mark": mark,
        "encoding": {
            "x": quantitative("a"), "x2": {"field": "b"},
            "y": quantitative("c"), "y2": {"field": "d"},
            "opacity": opacity
        },
        "config": {"view": {"stroke": null}}
    })
}

#[test]
fn ranged_marks_take_their_opacity_from_a_field() {
    for mark in ["rect", "bar"] {
        let mut opacity = quantitative("o");
        opacity["legend"] = Value::Null;
        let drawn = svg(&ranged(mark, opacity.clone()));
        let found = attributes(&drawn, "fill=\"#4c78a8\"", "fill-opacity");
        assert_eq!(found, ["0.3", "0.55", "0.8"], "{mark}: {drawn}");
        assert!(!drawn.contains(">o<"));

        opacity["scale"] = json!({"range": [0.1, 0.5]});
        let drawn = svg(&ranged(mark, opacity));
        let found = attributes(&drawn, "fill=\"#4c78a8\"", "fill-opacity");
        assert_eq!(found, ["0.1", "0.3", "0.5"], "{mark}");

        // The legend has the opacities of its values, 0, 2, ..., 10.
        let drawn = svg(&ranged(mark, quantitative("o")));
        assert!(drawn.contains(">o<"), "{mark}: {drawn}");
        let found = attributes(&drawn, "fill=\"#4c78a8\"", "fill-opacity");
        assert_eq!(found.len(), 3 + 6, "{mark}: {found:?}");
    }
    let nominal = ranged("rect", json!({"field": "o", "type": "nominal"}));
    let error = render(&nominal, false).unwrap_err();
    assert!(error.contains("encoding.opacity.type"), "{error}");
}

#[test]
fn channels_without_a_look_are_left_out_of_all_marks() {
    let mut spec = ranged("rect", json!({"value": 0.5}));
    let plain = render(&spec, false).unwrap();
    spec["encoding"]["tooltip"] = json!([{"field": "a", "type": "nominal"}]);
    spec["encoding"]["description"] = json!({"value": "text"});
    assert_eq!(render(&spec, false).unwrap(), plain);
    let error = render(&spec, true).unwrap_err();
    assert!(error.contains("unknown key: encoding."), "{error}");
}

#[test]
fn undrawn_channels_that_split_a_composite_mark_are_errors() {
    let spec = |mark: &str, channel: &str, definition: Value| {
        let mut spec = json!({
            "data": {"values": [
                {"k": "x", "v": 1, "g": "u"}, {"k": "x", "v": 3, "g": "v"},
                {"k": "y", "v": 4, "g": "u"}, {"k": "y", "v": 9, "g": "v"}
            ]},
            "mark": mark,
            "encoding": {"x": {"field": "k", "type": "ordinal"}, "y": quantitative("v")}
        });
        spec["encoding"][channel] = definition;
        render(&spec, false)
    };
    for mark in ["errorbar", "errorband", "boxplot"] {
        let plain = spec(mark, "tooltip", Value::Null).unwrap();
        for channel in ["tooltip", "href", "description", "key"] {
            let split = spec(mark, channel, json!({"field": "g", "type": "nominal"}));
            if mark == "boxplot" && channel == "tooltip" {
                assert_eq!(split.unwrap(), plain);
            } else {
                let error = split.unwrap_err();
                assert!(error.contains("splits the groups"), "{error}");
                // The measured field makes a group of each value.
                assert!(spec(mark, channel, quantitative("v")).is_err());
            }
            let grouped = spec(mark, channel, json!({"field": "k", "type": "nominal"}));
            assert_eq!(grouped.unwrap(), plain, "{mark} {channel}");
        }
    }
}

#[test]
fn a_range_area_has_its_zero_on_the_measured_axis() {
    let mut spec = json!({
        "data": {"values": [{"a": 10, "b": 5, "c": 3}, {"a": 11, "b": 6, "c": 4}, {"a": 12, "b": 9, "c": 5}]},
        "mark": "area",
        "encoding": {
            "x": quantitative("a"),
            "y": {"field": "b", "aggregate": "max", "type": "quantitative"},
            "y2": {"field": "c", "aggregate": "min"}
        }
    });
    let aggregated = svg(&spec);
    assert!(aggregated.contains(">10.0<"), "{aggregated}");
    spec["encoding"]["y"] = quantitative("b");
    spec["encoding"]["y"]["title"] = json!("Max of b, Min of c");
    spec["encoding"]["y2"] = json!({"field": "c"});
    assert_eq!(svg(&spec), aggregated);
}

#[test]
fn one_field_on_opacity_and_color_of_a_ranged_mark_is_an_error() {
    let mut spec = ranged("rect", quantitative("o"));
    spec["encoding"]["color"] = quantitative("o");
    let error = render(&spec, false).unwrap_err();
    assert!(error.contains("encoding.opacity"), "{error}");
    spec["encoding"]["color"]["legend"] = Value::Null;
    assert!(render(&spec, false).is_err());
    spec["encoding"]["opacity"]["legend"] = Value::Null;
    svg(&spec);
}

#[test]
fn a_rule_leaves_out_an_empty_position() {
    let rule = |y: Value| {
        json!({
            "data": {"values": [{"a": 1}, {"a": 2}]}, "mark": "rule",
            "encoding": {"x": quantitative("a"), "y": y}
        })
    };
    let mut plain = rule(Value::Null);
    plain["encoding"].as_object_mut().unwrap().remove("y");
    assert_eq!(svg(&rule(json!({"type": "quantitative"}))), svg(&plain));
    let error = render(&rule(json!({"feild": "b"})), false).unwrap_err();
    assert!(error.contains("encoding.y.feild"), "{error}");
}

#[test]
fn shown_missing_values_of_points_are_at_zero() {
    let points = |rows: Value, invalid: Value| {
        json!({
            "data": {"values": rows},
            "mark": {"type": "circle", "invalid": invalid},
            "encoding": {"x": quantitative("a"), "y": quantitative("b")},
        })
    };
    let missing = json!([{"a": 1, "b": 3}, {"a": null, "b": 6}, {"a": 4}, {"a": 5, "b": 5}]);
    let zero = json!([{"a": 1, "b": 3}, {"a": 0, "b": 6}, {"a": 4, "b": 0}, {"a": 5, "b": 5}]);
    let expected = svg(&points(zero, json!("filter")));
    for invalid in [Value::Null, json!("show")] {
        assert_eq!(svg(&points(missing.clone(), invalid)), expected);
    }
    assert_ne!(svg(&points(missing.clone(), json!("filter"))), expected);

    // No value stands for them where the axis has no zero.
    let mut narrow = points(missing.clone(), Value::Null);
    narrow["config"] = json!({"scale": {"zero": false}});
    let error = render(&narrow, false).unwrap_err();
    assert!(error.contains("invalid mode"), "{error}");
    let mut narrow = points(missing, Value::Null);
    narrow["encoding"]["x"]["scale"] = json!({"zero": false});
    let error = render(&narrow, false).unwrap_err();
    assert!(error.contains("invalid mode"), "{error}");
}

#[test]
fn titles_take_fonts() {
    let mut spec = line(json!("line"));
    spec["title"] = json!({
        "text": "Main", "subtitle": "Below", "font": "serif", "fontStyle": "italic",
        "subtitleFont": "monospace", "subtitleFontStyle": "oblique"
    });
    let drawn = svg(&spec);
    let texts: Vec<&str> = drawn.split("<text").collect();
    let main = texts.iter().find(|text| text.contains(">Main<")).unwrap();
    assert!(main.contains("serif") && main.contains("italic"), "{main}");
    let below = texts.iter().find(|text| text.contains(">Below<")).unwrap();
    assert!(
        below.contains("monospace") && below.contains("oblique"),
        "{below}"
    );
    spec["title"]["font"] = json!(1);
    let error = render(&spec, false).unwrap_err();
    assert!(error.contains("title.font"), "{error}");
}

#[test]
fn a_part_drawn_by_true_takes_its_defaults() {
    let boxes = |median: Value| {
        json!({
            "data": {"values": [{"a": 1}, {"a": 3}, {"a": 4}, {"a": 6}, {"a": 9}]},
            "mark": {"type": "boxplot", "median": median},
            "encoding": {"y": quantitative("a")},
            "config": {"boxplot": {"median": {"color": "red"}}}
        })
    };
    let red = svg(&boxes(json!({})));
    assert!(red.contains("#ff0000"));
    assert_eq!(svg(&boxes(json!(true))), red);
    assert!(!svg(&boxes(json!(false))).contains("#ff0000"));
}

#[test]
fn second_axes_and_quantiles_draw() {
    // `aggregate` on both ends of an area beside the axis of a line.
    let rows: Vec<Value> = (0..12)
        .map(|i| json!({"d": format!("2020-{:02}-01", i % 3 + 1), "l": i, "h": i + 5, "r": 2 * i}))
        .collect();
    let average =
        |field: &str| json!({"aggregate": "average", "field": field, "type": "quantitative"});
    let dual = svg(&json!({
        "data": {"values": rows},
        "encoding": {"x": {"timeUnit": "month", "field": "d"}},
        "layer": [
            {"mark": {"type": "area", "opacity": 0.3, "color": "#85C5A6"},
             "encoding": {"y": average("h"), "y2": {"aggregate": "average", "field": "l"}}},
            {"mark": {"type": "line", "stroke": "#85A9C5"}, "encoding": {"y": average("r")}}
        ],
        "resolve": {"scale": {"y": "independent"}}
    }));
    assert!(dual.contains("#85c5a6") && dual.contains("#85a9c5"));

    let normal = svg(&json!({
        "data": {"values": [{"u": 3}, {"u": 1}, {"u": 2}, {"u": 9}]},
        "transform": [
            {"quantile": "u", "step": 0.1, "as": ["p", "v"]},
            {"calculate": "quantileNormal(datum.p)", "as": "norm"}
        ],
        "mark": "point",
        "encoding": {"x": quantitative("norm"), "y": quantitative("v")}
    }));
    assert!(attributes(&normal, "circle", "cx").len() + normal.matches("<path").count() >= 10);
}

#[test]
fn a_constant_fill_leaves_no_color_to_share_the_legend_of_an_opacity() {
    let mut spec = ranged("bar", quantitative("o"));
    spec["encoding"]["fill"] = json!({"value": "#ff0000"});
    let expected = svg(&spec);
    spec["encoding"]["color"] = quantitative("o");
    assert_eq!(render(&spec, false).unwrap(), expected);
}

#[test]
fn a_hidden_part_takes_no_copy_of_its_defaults() {
    let layer = |median: Value| json!({"mark": {"type": "boxplot", "median": median}, "encoding": {"y": quantitative("a")}});
    let spec = |median: Value| {
        json!({
            "data": {"values": [{"a": 1}, {"a": 2}, {"a": 4}]},
            "layer": vec![layer(median); 40],
            "config": {"boxplot": {"median": {"color": "x".repeat(500_000)}}}
        })
    };
    let error = render(&spec(json!({})), false).unwrap_err();
    assert!(error.contains("too large"), "{error}");
    let hidden = render(&spec(json!(false)), false);
    assert!(hidden.is_ok(), "{hidden:?}");
}

#[test]
fn what_other_channels_read_of_a_missing_value_stays_missing() {
    let points = |rows: Value, y: Value| {
        json!({
            "data": {"values": rows},
            "mark": {"type": "point", "invalid": null},
            "encoding": {"x": quantitative("a"), "y": y},
        })
    };
    let rows = json!([{"a": null, "b": 1}, {"a": 0, "b": 2}, {"a": 1, "b": 3}]);
    // The names of the categories still need the missing value.
    let names = points(rows.clone(), json!({"field": "a", "type": "nominal"}));
    assert!(render(&names, false).unwrap_err().contains("invalid"));
    // A description draws nothing, so it changes nothing.
    let mut described = points(rows, quantitative("b"));
    let expected = svg(&described);
    described["encoding"]["description"] = json!({"field": "a"});
    assert_eq!(render(&described, false).unwrap(), expected);
}

#[test]
fn distributions_treat_missing_arguments_as_vega_does() {
    for (expression, expected) in [
        // A missing lower end is no number, `null` is zero, and a single end is the upper one.
        ("isNaN(quantileUniform(0.5, datum.none, 10)) ? 1 : 0", 1.0),
        ("isNaN(cumulativeUniform(3, datum.none, 10)) ? 1 : 0", 1.0),
        ("cumulativeUniform(13, datum.none, 10)", 1.0),
        ("densityUniform(3, datum.none, 10)", 0.0),
        ("quantileUniform(0.5, null, 10)", 5.0),
        ("quantileUniform(0.5, datum.none)", 0.5),
        ("quantileUniform(0.5, 4, datum.none)", 2.0),
        ("cumulativeNormal(0, datum.none, 2)", 0.5),
        ("cumulativeLogNormal(-1)", 0.0),
        // The density at 10 before it is divided by 10 is infinite.
        (
            "densityLogNormal(10, log(10), 1e-309) / 3.989422804014317e307",
            1.0,
        ),
    ] {
        let bar = |transform: Value| {
            svg(&json!({
                "data": {"values": [{"k": "a", "v": expected}]},
                "transform": transform,
                "mark": "bar",
                "encoding": {
                    "x": {"field": "k", "type": "nominal"},
                    "y": {"field": "v", "type": "quantitative", "scale": {"domain": [0, 5]}}
                }
            }))
        };
        assert_eq!(
            bar(json!([{"calculate": expression, "as": "v"}])),
            bar(json!([])),
            "{expression}"
        );
    }
}

#[test]
fn a_tooltip_with_a_grouping_position_splits_nothing() {
    let rows = json!([
        {"k": 1, "v": 1}, {"k": 1, "v": 3}, {"k": 2, "v": 2}, {"k": 2, "v": 5}
    ]);
    let bars = |orient: &str, position: Value, tooltip: &str| {
        let (across, along) = if orient == "vertical" {
            ("x", "y")
        } else {
            ("y", "x")
        };
        let mut spec = json!({
            "data": {"values": rows},
            "mark": {"type": "errorbar", "orient": orient},
            "encoding": {"tooltip": {"field": tooltip}}
        });
        spec["encoding"][across] = position;
        spec["encoding"][along] = quantitative("v");
        render(&spec, false)
    };
    for orient in ["vertical", "horizontal"] {
        for position in [json!({"field": "k"}), quantitative("k")] {
            assert!(
                bars(orient, position.clone(), "k").is_ok(),
                "{orient} {position}"
            );
            assert!(bars(orient, position, "v").is_err());
        }
    }
}
