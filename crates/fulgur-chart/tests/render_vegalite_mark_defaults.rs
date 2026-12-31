//! Defaults of marks in `config`, and what Vega-Lite infers of marks and positions: bars with
//! one axis, categories without a type, numbers written as text.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::layout::build_scene;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// Parse in strict mode, which the typed schema must agree with.
fn parse(spec: &Value) -> ChartSpec {
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}: {spec}"))
}

fn svg(spec: &Value) -> String {
    let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled font");
    render_svg(&build_scene(&parse(spec), &measurer), "sans-serif")
}

fn rows() -> Value {
    json!({"values": [{"a": "A", "b": 28}, {"a": "B", "b": 55}, {"a": "C", "b": 43}]})
}

fn positions() -> Value {
    json!({
        "x": {"field": "a", "type": "nominal"},
        "y": {"field": "b", "type": "quantitative"}
    })
}

fn unit(mark: Value, config: Value) -> Value {
    let mut encoding = positions();
    if mark == "text" || mark["type"] == "text" {
        encoding["text"] = json!({"field": "b", "type": "quantitative"});
    }
    let mut spec = json!({"data": rows(), "mark": mark, "encoding": encoding});
    if !config.is_null() {
        spec["config"] = config;
    }
    spec
}

#[test]
fn defaults_draw_as_properties_of_the_marks() {
    for (config, plain, explicit) in [
        (
            json!({"bar": {"color": "red", "cornerRadiusEnd": 4}, "mark": {"opacity": 0.5}}),
            json!("bar"),
            json!({"type": "bar", "color": "red", "cornerRadiusEnd": 4, "opacity": 0.5}),
        ),
        (
            json!({"text": {"color": "#404040", "fontWeight": "bold", "size": 9},
                   "mark": {"color": "red", "fontSize": 30, "font": "serif"}}),
            json!("text"),
            json!({"type": "text", "color": "#404040", "fontWeight": "bold", "fontSize": 9}),
        ),
        (
            json!({"line": {"strokeDash": [4, 2], "point": true, "interpolate": "monotone"}}),
            json!("line"),
            json!({"type": "line", "strokeDash": [4, 2], "point": true,
                   "interpolate": "monotone"}),
        ),
        (
            json!({"tick": {"thickness": 3, "bandSize": 8}, "mark": {"thickness": 9}}),
            json!("tick"),
            json!({"type": "tick", "thickness": 3}),
        ),
        (
            json!({"style": {"thin": {"size": 5}, "red": {"color": "red", "size": 7}}}),
            json!({"type": "bar", "style": ["red", "thin", "none"]}),
            json!({"type": "bar", "color": "red", "size": 5}),
        ),
    ] {
        let view = |mark: &Value| {
            let mut view = unit(mark.clone(), Value::Null);
            view.as_object_mut().unwrap().remove("data");
            view
        };
        let defaults = unit(plain.clone(), config.clone());
        assert_eq!(svg(&defaults), svg(&unit(explicit.clone(), Value::Null)));
        for operator in ["layer", "hconcat"] {
            let composed = json!({"data": rows(), operator: [view(&plain)], "config": config});
            let expected = json!({"data": rows(), operator: [view(&explicit)]});
            assert_eq!(svg(&composed), svg(&expected), "{operator} {plain}");
        }
    }
}

#[test]
fn a_mark_overrides_its_defaults() {
    let config = json!({"bar": {"fill": "red", "size": 3}, "style": {"bar": {"opacity": 0.1}}});
    let mark = json!({"type": "bar", "color": "green", "size": 5, "opacity": 0.9});
    assert_eq!(
        svg(&unit(mark.clone(), config)),
        svg(&unit(mark, Value::Null))
    );
}

#[test]
fn strict_mode_rejects_defaults_no_mark_takes() {
    for config in [
        json!({"bar": {"foo": 1}}),
        json!({"mark": {"foo": 1}}),
        json!({"style": {"guide-label": {"foo": 1}}}),
    ] {
        let spec = unit(json!("bar"), config).to_string();
        let error = vegalite::parse(&spec, true).unwrap_err();
        assert!(error.contains("config"), "{error}");
        assert!(serde_json::from_str::<VegaLiteSpec>(&spec).is_err());
        vegalite::parse(&spec, false).unwrap();
    }
}

/// The drawing in lenient mode.
fn lenient(spec: &Value) -> String {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let spec = vegalite::parse(&spec.to_string(), false).unwrap_or_else(|e| panic!("{e}: {spec}"));
    render_svg(&build_scene(&spec, &measurer), "sans-serif")
}

#[test]
fn strict_mode_rejects_defaults_that_a_drawn_mark_ignores() {
    let part = |mark: Value, config: Value| (mark, config);
    for (mark, config) in [
        part(json!("area"), json!({"mark": {"stroke": "red"}})),
        part(json!("line"), json!({"mark": {"fill": "red"}})),
        part(json!("bar"), json!({"mark": {"filled": false}})),
        part(json!("bar"), json!({"mark": {"align": "left"}})),
        part(json!("boxplot"), json!({"mark": {"color": "red"}})),
        part(json!("boxplot"), json!({"mark": {"align": "left"}})),
        part(json!("boxplot"), json!({"rule": {"color": "red"}})),
        part(
            json!("boxplot"),
            json!({"style": {"boxplot-box": {"color": "red"}}}),
        ),
        part(
            json!({"type": "line", "point": true}),
            json!({"point": {"color": "red"}}),
        ),
        part(
            json!({"type": "area", "line": true}),
            json!({"mark": {"color": "red"}}),
        ),
    ] {
        let spec = unit(mark, config);
        let error = vegalite::parse(&spec.to_string(), true).expect_err(&spec.to_string());
        assert!(error.contains("config."), "{error}");
        lenient(&spec);
    }
    // Vega ignores these as well.
    for (mark, config) in [
        part(
            json!({"type": "boxplot", "outliers": false}),
            json!({"point": {"color": "red"}}),
        ),
        part(
            json!("bar"),
            json!({"mark": {"interpolate": "monotone", "fontSize": 9, "size": 3}}),
        ),
        part(
            json!("line"),
            json!({"mark": {"filled": false, "point": true, "align": "left", "baseline": "top", "smooth": true}}),
        ),
        part(
            json!("bar"),
            json!({"bar": {"xOffset": 9}, "mark": {"tooltip": true}}),
        ),
    ] {
        let plain = unit(mark.clone(), Value::Null);
        assert_eq!(svg(&unit(mark, config)), svg(&plain));
    }
}

#[test]
fn a_shape_legend_keeps_its_shapes() {
    let spec = |config: Value| {
        json!({
            "data": rows(),
            "mark": "point",
            "encoding": {
                "x": {"field": "b", "type": "quantitative"},
                "shape": {"field": "a", "type": "nominal"}
            },
            "config": config
        })
    };
    let square = json!({"point": {"shape": "square"}});
    assert_eq!(svg(&spec(square)), lenient(&spec(json!({}))));
}

#[test]
fn texts_take_the_font_size_of_all_marks() {
    let config = json!({"mark": {"fontSize": 18, "font": "serif", "size": 40}});
    let mark = json!({"type": "text", "fontSize": 18});
    assert_eq!(
        lenient(&unit(json!("text"), config)),
        lenient(&unit(mark, json!({})))
    );
}

#[test]
fn symbols_keep_their_own_defaults() {
    let spec = |config: Value| {
        json!({
            "data": rows(),
            "mark": "circle",
            "encoding": {"x": {"field": "b", "type": "quantitative"}},
            "config": config
        })
    };
    let plain = lenient(&spec(json!({})));
    assert_eq!(
        svg(&spec(json!({"mark": {"size": 200, "strokeWidth": 5}}))),
        plain
    );
    assert_ne!(svg(&spec(json!({"circle": {"size": 200}}))), plain);
}

#[test]
fn legends_follow_the_configuration_and_opacity_the_mark() {
    let spec = |mark: Value, config: Value| {
        let mut spec = unit(mark, config);
        spec["encoding"]["color"] = json!({"field": "a", "type": "nominal"});
        svg(&spec)
    };
    let last_line = |drawn: &str| {
        let start = drawn.rfind("<line ").expect("legend");
        drawn[start..start + drawn[start..].find("/>").unwrap()].to_string()
    };
    let config = json!({"line": {"strokeWidth": 5, "strokeDash": [4, 2], "opacity": 0.5}});
    let symbol = last_line(&spec(json!("line"), config));
    assert!(symbol.contains(r#"stroke-width="5""#), "{symbol}");
    assert!(symbol.contains(r#"stroke-dasharray="4 2""#), "{symbol}");
    assert!(!symbol.contains("opacity"), "{symbol}");
    let mark = json!({"type": "line", "strokeWidth": 5, "strokeDash": [4, 2], "opacity": 0.5});
    let symbol = last_line(&spec(mark, Value::Null));
    assert!(symbol.contains(r#"stroke-width="1.5""#), "{symbol}");
    assert!(!symbol.contains("dasharray"), "{symbol}");
    assert!(symbol.contains(r#"opacity="0.5""#), "{symbol}");
}

#[test]
fn parts_of_composite_marks_merge_their_defaults() {
    let config = json!({"boxplot": {"median": {"strokeWidth": 4, "color": "blue"}}});
    assert_eq!(
        svg(&unit(
            json!({"type": "boxplot", "median": {"color": "red"}}),
            config
        )),
        svg(&unit(
            json!({"type": "boxplot", "median": {"color": "red", "strokeWidth": 4}}),
            Value::Null
        ))
    );
}

#[test]
fn large_defaults_are_not_copied_without_a_bound() {
    let spec = json!({
        "data": rows(),
        "encoding": positions(),
        "layer": vec![json!({"mark": "line"}); 200],
        "config": {"line": {"strokeDash": vec![1; 20_000]}}
    });
    let error = vegalite::parse(&spec.to_string(), false).unwrap_err();
    assert!(error.contains("too large"), "{error}");
}

#[test]
fn layers_inherit_the_categories_of_a_position_without_a_type() {
    let spec = |x: Value| {
        json!({
            "data": rows(),
            "encoding": {"x": x, "y": {"field": "b", "type": "quantitative"}},
            "layer": [
                {"mark": "point"},
                {"mark": "text", "encoding": {"text": {"field": "a", "type": "nominal"}}},
                {"mark": "point", "encoding": {"x": {"value": 5}}},
                {"encoding": {"x": {"value": 30}}, "layer": [{"mark": "point"}]},
                {"encoding": {"x": null}, "layer": [{"mark": "point"}]}
            ]
        })
    };
    assert_eq!(
        svg(&spec(json!({"field": "a"}))),
        svg(&spec(json!({"field": "a", "type": "nominal"})))
    );
}

#[test]
fn a_constant_position_takes_no_type_from_the_field_around_it() {
    let spec = |x: Value| {
        json!({
            "data": rows(),
            "encoding": {"x": {"field": "a"}, "y": {"field": "b", "type": "quantitative"}},
            "layer": [{"mark": "point", "encoding": {"x": x}}]
        })
    };
    lenient(&spec(json!({"value": 20})));
}

#[test]
fn a_bar_with_one_axis_has_a_band_without_an_axis() {
    let one = json!({
        "data": {"values": [{"b": 28}]},
        "mark": "bar",
        "encoding": {"x": {"field": "b", "type": "quantitative"}}
    });
    let drawn = svg(&one);
    // A band of 20 px, with a bar of 18.
    assert!(drawn.contains(r#"height="18""#), "{drawn}");
    // Only the numbers of x and its title.
    assert!(
        !drawn.contains("null") && !drawn.contains("undefined"),
        "{drawn}"
    );
}

#[test]
fn text_without_a_type_names_categories() {
    let spec = |y: Value| {
        json!({
            "data": {"values": [{"n": 1, "g": "Drama"}, {"n": 4, "g": "Comedy"}]},
            "mark": "circle",
            "encoding": {"x": {"field": "n", "type": "quantitative"}, "y": y}
        })
    };
    let plain = vegalite::parse(&spec(json!({"field": "g"})).to_string(), false).unwrap();
    let typed = parse(&spec(json!({"field": "g", "type": "nominal"})));
    assert_eq!(plain.categories, typed.categories);
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    assert_eq!(
        render_svg(&build_scene(&plain, &measurer), "sans-serif"),
        render_svg(&build_scene(&typed, &measurer), "sans-serif")
    );
}

#[test]
fn numbers_written_as_text_are_numbers_on_quantitative_scales() {
    let spec = |b: [Value; 2]| {
        json!({
            "data": {"values": [{"a": "A", "b": b[0]}, {"a": "B", "b": b[1]}]},
            "mark": "bar",
            "encoding": positions()
        })
    };
    assert_eq!(
        svg(&spec([json!("0.14"), json!("2")])),
        svg(&spec([json!(0.14), json!(2)]))
    );
    // Not when something else is among them.
    assert!(vegalite::parse(&spec([json!("1"), json!("n/a")]).to_string(), false).is_err());
}

#[test]
fn text_looks_follow_expressions() {
    let mark = json!({
        "type": "text",
        "align": {"expr": "datum.b > 40 ? 'right' : 'left'"},
        "dx": {"expr": "datum.b > 40 ? -5 : 5"},
        "fontSize": {"expr": "datum.b > 50 ? 20 : 10"}
    });
    let drawn = svg(&unit(mark, Value::Null));
    let label = |text: &str| {
        let end = drawn.rfind(&format!(">{text}</text>")).expect("label");
        let start = drawn[..end].rfind("<text").unwrap();
        drawn[start..end].to_string()
    };
    assert!(
        label("28").contains(r#"text-anchor="start""#),
        "{}",
        label("28")
    );
    assert!(label("28").contains(r#"font-size="10""#));
    assert!(label("55").contains(r#"text-anchor="end""#));
    assert!(label("55").contains(r#"font-size="20""#));
    assert!(label("43").contains(r#"text-anchor="end""#));
    let error = vegalite::parse(
        &unit(
            json!({"type": "text", "dx": {"expr": "datum."}}),
            Value::Null,
        )
        .to_string(),
        false,
    )
    .unwrap_err();
    assert!(error.contains("mark.dx"), "{error}");
}

#[test]
fn a_title_takes_the_frame_it_names() {
    let x = |title: Value| {
        let mut spec = unit(json!("bar"), Value::Null);
        spec["title"] = title;
        let drawn = svg(&spec);
        let end = drawn.find(">Title</text>").expect("title");
        let start = drawn[..end].rfind("<text x=\"").unwrap() + "<text x=\"".len();
        drawn[start..]
            .split('"')
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    let at =
        |anchor: &str, frame: &str| x(json!({"text": "Title", "anchor": anchor, "frame": frame}));
    // The bounds reach over the labels of the y axis on the left.
    assert!(at("start", "bounds") < at("start", "group"));
    assert!(at("middle", "bounds") < at("middle", "group"));
    assert_eq!(x(json!("Title")), at("middle", "group"));
    assert_eq!(
        x(json!({"text": "Title", "anchor": "start"})),
        at("start", "bounds")
    );
}

#[test]
fn ranged_bars_stand_on_the_points_of_a_scale() {
    let spec = json!({
        "data": {"values": [{"a": "A", "b": "B", "n": 3}, {"a": "B", "b": "D", "n": 5},
                            {"a": "D", "b": "D", "n": 1}]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "a", "type": "ordinal", "scale": {"type": "point"}},
            "x2": {"field": "b"},
            "y": {"field": "n", "type": "quantitative"}
        }
    });
    parse(&spec);
}
