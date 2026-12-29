//! Vega-Lite bars and ranged rects with `filled: false`. The expected looks are those of
//! Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

const BLUE: &str = "#4c78a8";
const ORANGE: &str = "#f58518";

fn chart(mark: Value, encoding: Value) -> Value {
    let mut spec = json!({
        "width": 200, "height": 200, "padding": 8, "autosize": {"type": "none"},
        "data": {"values": [
            {"c": "a", "k": "p", "v": 2, "w": 1},
            {"c": "b", "k": "q", "v": 3, "w": 2}
        ]},
        "mark": mark,
        "encoding": {
            "x": {"field": "c", "type": "nominal", "axis": null},
            "y": {"field": "v", "type": "quantitative", "axis": null}
        }
    });
    for (key, value) in [("type", json!("bar")), ("filled", json!(false))] {
        if spec["mark"].get(key).is_none() {
            spec["mark"][key] = value;
        }
    }
    for (channel, definition) in encoding.as_object().unwrap() {
        spec["encoding"][channel] = definition.clone();
    }
    spec
}

fn color() -> Value {
    json!({"field": "k", "type": "nominal", "legend": null})
}

fn svg(spec: &Value) -> Result<String, String> {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let [strict, lenient] = [true, false].map(|strict| {
        let parsed = vegalite::parse_value(spec.clone(), strict)?;
        let scene = layout::build_scene_checked(&parsed, &measurer).unwrap();
        Ok::<_, String>(render_svg(&scene, "sans-serif"))
    });
    let strict = strict?;
    assert_eq!(Ok(&strict), lenient.as_ref());
    if let Err(error) = serde_json::from_value::<VegaLiteSpec>(spec.clone()) {
        panic!("typed schema: {error}: {spec}");
    }
    Ok(strict)
}

/// The fill, the outline and its width of each outlined shape but the frame of the view, each
/// color with its opacity. `none` is what is not painted.
fn looks(spec: &Value) -> Vec<[String; 3]> {
    let svg = svg(spec).unwrap_or_else(|error| panic!("{error}: {spec}"));
    svg.split('<')
        .filter(|element| element.starts_with("path ") && !element.contains("#dddddd"))
        .map(|element| {
            let value = |name: &str| {
                let start = element.split_once(&format!(" {name}=\""));
                start.and_then(|(_, rest)| Some(rest.split_once('"')?.0.to_owned()))
            };
            let paint = |name: &str| {
                let color = value(name).unwrap_or_else(|| "none".into());
                match value(&format!("{name}-opacity")).as_deref() {
                    Some("0") => "none".into(),
                    Some(opacity) => format!("{color}/{opacity}"),
                    None => color,
                }
            };
            [
                paint("fill"),
                paint("stroke"),
                value("stroke-width").unwrap_or_default(),
            ]
        })
        .collect()
}

fn same(look: [&str; 3]) -> Vec<[String; 3]> {
    vec![look.map(str::to_owned); 2]
}

fn by_color() -> Vec<[String; 3]> {
    [BLUE, ORANGE]
        .map(|color| ["none", color, "1"].map(str::to_owned))
        .to_vec()
}

#[test]
fn the_color_goes_to_the_outline() {
    let plain = json!({});
    assert_eq!(
        looks(&chart(plain.clone(), json!({}))),
        same(["none", BLUE, "1"])
    );
    assert_eq!(
        looks(&chart(plain.clone(), json!({"color": color()}))),
        by_color()
    );
    assert_eq!(
        looks(&chart(json!({"color": "red", "strokeWidth": 3}), json!({}))),
        same(["none", "#ff0000", "3"])
    );
    let value = json!({"color": {"value": "red"}});
    assert_eq!(looks(&chart(plain, value)), same(["none", "#ff0000", "1"]));
}

#[test]
fn the_defaults_of_the_config_empty_the_bars_too() {
    for level in ["bar", "mark"] {
        let mut spec = chart(json!({}), json!({"color": color()}));
        spec["mark"] = json!("bar");
        spec["config"] = json!({level: {"filled": false}});
        assert_eq!(looks(&spec), by_color());
    }
}

#[test]
fn fill_and_stroke_win_over_the_color() {
    let plain = json!({});
    let filled = same(["#ff0000", BLUE, "1"]);
    assert_eq!(looks(&chart(json!({"fill": "red"}), json!({}))), filled);
    let fill = json!({"fill": {"value": "red"}});
    assert_eq!(looks(&chart(plain.clone(), fill)), filled);
    let stroked = same(["none", "#ff0000", "1"]);
    let stroke = json!({"color": color(), "stroke": {"value": "red"}});
    assert_eq!(looks(&chart(plain.clone(), stroke)), stroked);
    assert_eq!(looks(&chart(plain, json!({"stroke": color()}))), by_color());
}

#[test]
fn each_side_has_its_own_opacity() {
    let mark = json!({"fill": "red", "opacity": 0.5, "strokeOpacity": 0.5, "fillOpacity": 0.2});
    let expected = same(["#ff0000/0.1", &format!("{BLUE}/0.25"), "1"]);
    assert_eq!(looks(&chart(mark, json!({}))), expected);
}

#[test]
fn each_record_has_an_outline() {
    let mut spec = chart(json!({}), json!({}));
    spec["data"]["values"] = json!([{"c": "a", "v": 2}, {"c": "a", "v": 3}]);
    assert_eq!(looks(&spec), same(["none", BLUE, "1"]));
    spec["encoding"]["y"]["aggregate"] = json!("sum");
    assert_eq!(looks(&spec).len(), 1);
}

#[test]
fn ranged_bars_and_rects_can_be_empty() {
    for mark in ["bar", "rect"] {
        let range = json!({"y2": {"field": "w"}, "color": color()});
        assert_eq!(looks(&chart(json!({"type": mark}), range)), by_color());
        let range = json!({"y2": {"field": "w"}, "stroke": color()});
        assert_eq!(looks(&chart(json!({"type": mark}), range)), by_color());
        let stroke = json!({"value": "red"});
        let range = json!({"y2": {"field": "w"}, "color": color(), "stroke": stroke});
        let stroked = same(["none", "#ff0000", "1"]);
        assert_eq!(looks(&chart(json!({"type": mark}), range)), stroked);
        let range = json!({"y2": {"field": "w"}});
        let filled = json!({"type": mark, "fill": "red"});
        assert_eq!(looks(&chart(filled, range)), same(["#ff0000", BLUE, "1"]));
    }
}

#[test]
fn a_rounded_stack_of_one_color_has_an_outline_around_it() {
    let mut spec = chart(json!({"cornerRadius": 5, "opacity": 0.5}), json!({}));
    spec["encoding"]["detail"] = json!({"field": "k", "type": "nominal"});
    spec["data"]["values"] = json!([{"c": "a", "k": "p", "v": 2}, {"c": "a", "k": "q", "v": 3}]);
    let whole = |spec: &Value| looks(spec).pop().unwrap();
    // As in Vega, the opacity of the bars leaves it alone.
    assert_eq!(whole(&spec), ["none", BLUE, "1"].map(str::to_owned));
    assert_eq!(looks(&spec).len(), 3);
}

#[test]
fn without_a_stroke_only_the_fill_is_painted() {
    let null = json!({"stroke": null});
    let bare = |mut spec: Value, fill: &str| {
        spec["mark"]["fill"] = json!(fill);
        let svg = svg(&spec).unwrap();
        assert!(!svg.contains(BLUE) && !svg.contains("#ff0000"), "{svg}");
        assert!(svg.contains("#008000"), "{svg}");
    };
    bare(chart(null.clone(), json!({})), "green");
    bare(chart(null.clone(), json!({"color": color()})), "green");
    bare(chart(null.clone(), json!({"y2": {"field": "w"}})), "green");
    let mut spec = chart(null.clone(), json!({}));
    spec["config"] = json!({"bar": {"stroke": "red"}});
    bare(spec, "green");
    // The channel still wins, and Vega-Lite does not see a null in the config.
    assert_eq!(looks(&chart(null, json!({"stroke": color()}))), by_color());
    let mut spec = chart(json!({}), json!({"color": color()}));
    spec["config"] = json!({"bar": {"stroke": null}});
    assert_eq!(looks(&spec), by_color());
}

#[test]
fn a_fill_of_a_style_does_not_show() {
    let mut spec = chart(json!({"style": "red"}), json!({}));
    spec["config"] = json!({"style": {"red": {"fill": "red"}}});
    assert_eq!(looks(&spec), same(["none", BLUE, "1"]));
}

#[test]
fn the_opacity_of_the_data_leaves_the_outline_of_a_stack_alone() {
    let opacity = |low: f64| json!({"opacity": {"condition": {"test": "datum.v < 3", "value": low}, "value": 0.8}});
    for low in [0.2, 0.0] {
        for color in [
            json!(null),
            json!({"value": "red"}),
            json!({"datum": "one", "legend": null}),
        ] {
            let mut encoding = opacity(low);
            let expected = if color.get("value").is_some() {
                "#ff0000"
            } else {
                BLUE
            };
            encoding["color"] = color;
            let looks = looks(&chart(json!({"cornerRadius": 5}), encoding));
            assert_eq!(looks[looks.len() - 2..], same(["none", expected, "1"]));
        }
    }
    let looks = looks(&chart(json!({"cornerRadius": 5, "opacity": 0}), json!({})));
    assert_eq!(looks[looks.len() - 2..], same(["none", BLUE, "1"]));
}

#[test]
fn an_invisible_stack_keeps_the_alpha_of_its_color() {
    let alpha = |mark: Value, encoding: Value| {
        let svg = svg(&chart(mark, encoding)).unwrap();
        let outline = svg.rsplit("<path").next().unwrap();
        let opacity = outline.split("stroke-opacity=\"").nth(1);
        opacity.map(|rest| rest.split('"').next().unwrap().to_owned())
    };
    for opacity in [0.0, 0.5] {
        let mark = |color: &str| json!({"cornerRadius": 5, "opacity": opacity, "color": color});
        let half = alpha(mark("rgba(255, 0, 0, 0.5)"), json!({}));
        assert_eq!(half.as_deref(), Some("0.5"), "{opacity}");
        let value = json!({"color": {"value": "rgba(255, 0, 0, 0.5)"}});
        assert_eq!(alpha(mark("blue"), value).as_deref(), Some("0.5"));
        for datum in [
            json!({"datum": "z", "legend": null, "scale": {"range": ["rgba(255, 0, 0, 0.5)"]}}),
            json!({"datum": "rgba(255, 0, 0, 0.5)", "legend": null, "scale": null}),
        ] {
            let scaled = alpha(mark("blue"), json!({"color": datum}));
            assert_eq!(scaled.as_deref(), Some("0.5"), "{opacity} {datum}");
        }
        assert_eq!(alpha(mark("blue"), json!({})), None);
    }
    // Views with a shared scale take the alpha of their own color.
    let colors = json!(["rgba(255, 0, 0, 0.5)", "#008000"]);
    let view = |datum: &str| {
        let color = json!({"datum": datum, "legend": null, "scale": {"range": colors}});
        let encoding = json!({"color": color, "detail": {"field": "k"}});
        let mut view = chart(json!({"cornerRadius": 5, "opacity": 0}), encoding);
        for key in ["padding", "autosize"] {
            view.as_object_mut().unwrap().remove(key);
        }
        view
    };
    let looks = looks(&json!({"hconcat": [view("a"), view("b")]}));
    assert_eq!(looks.last().unwrap()[1], "#008000");
    let svg = svg(&json!({"hconcat": [view("a"), view("b")]})).unwrap();
    assert!(
        !svg.rsplit("<path")
            .next()
            .unwrap()
            .contains("stroke-opacity")
    );
}

#[test]
fn what_is_not_drawn_yet_is_an_error() {
    let condition = |value: Value, other: Value| json!({"condition": {"test": "datum.v > 2", "value": value}, "value": other});
    let gradient = json!({"gradient": "linear", "stops": [{"offset": 0, "color": "red"}]});
    let faded = json!({"fillOpacity": condition(json!(0.5), json!(1))});
    let painted = json!({"color": condition(json!("red"), json!("blue"))});
    let filled = json!({"fill": condition(json!("red"), json!("blue"))});
    for (mark, encoding, message) in [
        (json!({"type": "area"}), json!({}), "mark.filled"),
        (json!({"type": "tick"}), json!({}), "mark.filled"),
        (
            json!({"filled": "no"}),
            json!({}),
            "mark.filled must be a boolean",
        ),
        (
            json!({"color": gradient}),
            json!({}),
            "a gradient as mark.color",
        ),
        (json!({}), filled, "encoding.fill from data"),
        (
            json!({"fill": "red"}),
            faded,
            "encoding.fillOpacity from data",
        ),
        (
            json!({"filled": null}),
            json!({}),
            "mark.filled must be a boolean",
        ),
        (
            json!({"cornerRadius": 5}),
            painted,
            "encoding.color.condition",
        ),
        (
            json!({"type": "rect", "filled": null}),
            json!({"y2": {"field": "w"}}),
            "mark.filled must be a boolean",
        ),
    ] {
        let error = svg(&chart(mark, encoding)).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn the_json_schema_takes_no_null_for_filled() {
    let schema: Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    let mut found = 0;
    let mut nodes = vec![&schema];
    while let Some(node) = nodes.pop() {
        let filled = node.pointer("/properties/filled");
        if let Some(filled) = filled
            && filled["description"]
                .as_str()
                .is_some_and(|text| text.contains("the outline by the color"))
        {
            assert_eq!(filled["type"], "boolean");
            found += 1;
        }
        match node {
            Value::Object(members) => nodes.extend(members.values()),
            Value::Array(items) => nodes.extend(items),
            _ => {}
        }
    }
    assert_eq!(found, 2);
}
