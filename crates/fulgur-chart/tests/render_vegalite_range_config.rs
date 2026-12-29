//! `config.range` holds the colors and symbols of scales that name none of their own.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn svg(spec: &Value) -> String {
    let chart = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    render_svg(&layout::build_scene(&chart, &measurer), "Noto Sans")
}

fn view(mark: &str, channel: &str, definition: &Value) -> Value {
    let y = match mark {
        "rect" => json!({"field": "h", "type": "nominal"}),
        _ => json!({"field": "v", "type": "quantitative"}),
    };
    json!({
        "mark": mark,
        "encoding": {"x": {"field": "g", "type": "nominal"}, "y": y, channel: definition},
    })
}

fn with_data(mut spec: Value, range: Option<Value>) -> Value {
    spec["data"] = json!({"values": [
        {"g": "A", "h": "p", "v": 5, "t": "2020-01-01"},
        {"g": "B", "h": "q", "v": 8, "t": "2020-04-01"},
        {"g": "C", "h": "r", "v": 30, "t": "2020-06-01"},
        {"g": "D", "h": "p", "v": 12, "t": "2020-09-01"},
        {"g": "E", "h": "q", "v": 21, "t": "2020-12-01"},
    ]});
    if let Some(range) = range {
        spec["config"] = json!({"range": range});
    }
    spec
}

/// The colors of Vega, where they stand in a fixed order.
#[test]
fn defaults_reach_the_scales_of_their_kind() {
    let nominal = json!({"field": "h", "type": "nominal"});
    let ordinal = json!({"field": "h", "type": "ordinal"});
    let numbers = json!({"field": "v", "type": "quantitative"});
    let around = json!({"field": "v", "type": "quantitative", "scale": {"domainMid": 12}});
    let listed = json!(["#ff0000", "#00ff00", "#0000ff"]);
    for (name, range, mark, definition, expected) in [
        (
            "category",
            listed.clone(),
            "bar",
            &nominal,
            vec!["#ff0000", "#00ff00", "#0000ff"],
        ),
        (
            "category",
            json!({"scheme": "viridis"}),
            "point",
            &nominal,
            vec!["#3b528b", "#21918d", "#5dc963"],
        ),
        (
            "category",
            json!({"scheme": ["#ff0000", "#00ff00"]}),
            "point",
            &nominal,
            vec!["#bf4000", "#808000", "#40bf00"],
        ),
        (
            "ordinal",
            json!({"scheme": "reds", "extent": [0.5, 1]}),
            "point",
            &ordinal,
            vec!["#e83a2d", "#d22321", "#b81419"],
        ),
        (
            "ordinal",
            json!({"scheme": ["#ff0000", "#0000ff"]}),
            "bar",
            &ordinal,
            vec!["#ff0048", "#f50086", "#bb00c8"],
        ),
        (
            "ramp",
            json!({"scheme": ["#ff0000", "#0000ff"]}),
            "bar",
            &numbers,
            vec!["#ff002a", "#ff004f", "#db00ab"],
        ),
        (
            "ramp",
            json!(["#ffffff", "#ff0000"]),
            "bar",
            &numbers,
            vec!["#ffa16d", "#ff8b5a"],
        ),
        (
            "heatmap",
            json!({"scheme": "magma"}),
            "rect",
            &numbers,
            vec!["#1c1043", "#5d177f"],
        ),
        (
            "diverging",
            json!({"scheme": "redblue"}),
            "bar",
            &around,
            vec!["#f2efee", "#7db6d6"],
        ),
    ] {
        let spec = with_data(view(mark, "color", definition), Some(json!({name: range})));
        let svg = svg(&spec);
        for color in expected {
            assert!(svg.contains(color), "{color}: {spec}");
        }
    }
}

#[test]
fn defaults_look_like_colors_of_the_scale_itself() {
    let cases = [
        ("category", json!({"field": "h", "type": "nominal"})),
        ("ordinal", json!({"field": "h", "type": "ordinal"})),
        ("ramp", json!({"field": "v", "type": "quantitative"})),
        (
            "ramp",
            json!({"field": "v", "type": "quantitative", "bin": true}),
        ),
        (
            "ordinal",
            json!({"field": "v", "type": "ordinal", "bin": true}),
        ),
        ("ramp", json!({"field": "t", "type": "temporal"})),
        (
            "ramp",
            json!({"field": "v", "type": "quantitative", "scale": {"type": "quantize"}}),
        ),
    ];
    let ranges = [
        (
            json!(["#ffeeaa", "#aa0000", "#000044"]),
            json!({"range": ["#ffeeaa", "#aa0000", "#000044"]}),
        ),
        (json!({"scheme": "set2"}), json!({"scheme": "set2"})),
        (
            json!({"scheme": "magma", "extent": [0.2, 0.9]}),
            json!({"scheme": {"name": "magma", "extent": [0.2, 0.9]}}),
        ),
    ];
    for (name, definition) in &cases {
        for (range, scale) in &ranges {
            for (mark, channel) in [("bar", "color"), ("point", "stroke"), ("tick", "color")] {
                let mut named = definition.clone();
                for (key, value) in scale.as_object().unwrap() {
                    named["scale"][key] = value.clone();
                }
                let config = json!({*name: range});
                let by_config = with_data(view(mark, channel, definition), Some(config));
                let by_scale = with_data(view(mark, channel, &named), None);
                assert_eq!(svg(&by_config), svg(&by_scale), "{by_config}");
            }
        }
    }
}

#[test]
fn a_scale_names_a_default_range() {
    let of = |range: &str, config: Option<Value>| {
        let definition = json!({"field": "h", "type": "nominal", "scale": {"range": range}});
        svg(&with_data(view("point", "color", &definition), config))
    };
    assert!(of("heatmap", None).contains("#45b4c2"));
    assert!(of("diverging", None).contains("#f2a952"));
    let config = json!({"heatmap": ["#ff0000", "#00ff00"]});
    assert!(of("heatmap", Some(config)).contains("#ff0000"));
}

/// The first view gives a shared scale its default, and colors that a view names win.
#[test]
fn shared_scales_take_one_default() {
    let numbers = json!({"field": "v", "type": "quantitative"});
    let named = json!({"field": "v", "type": "quantitative", "scale": {"scheme": "blues"}});
    let range = json!({"ramp": ["#ffffff", "#ff0000"], "heatmap": ["#ffffff", "#0000ff"]});
    let svg_of =
        |views: [Value; 2]| svg(&with_data(json!({"hconcat": views}), Some(range.clone())));
    let heatmap_first = svg_of([
        view("rect", "color", &numbers),
        view("bar", "color", &numbers),
    ]);
    assert!(heatmap_first.contains("#0000ff") && !heatmap_first.contains("#ff0000"));
    let bars_first = svg_of([
        view("bar", "color", &numbers),
        view("rect", "color", &numbers),
    ]);
    assert!(bars_first.contains("#ff0000") && !bars_first.contains("#0000ff"));
    let other_named = svg_of([
        view("bar", "color", &numbers),
        view("rect", "color", &named),
    ]);
    assert!(other_named.contains("#0a4a90") && !other_named.contains("#ff0000"));
}

#[test]
fn symbols_are_those_of_the_config() {
    let symbols = json!(["triangle-up", "square", "cross"]);
    let shape = json!({"field": "h", "type": "nominal"});
    let listed = json!({"field": "h", "type": "nominal", "scale": {"range": symbols}});
    let by_config = with_data(
        view("point", "shape", &shape),
        Some(json!({"symbol": symbols})),
    );
    let by_scale = with_data(view("point", "shape", &listed), None);
    assert_eq!(svg(&by_config), svg(&by_scale));
    assert_ne!(
        svg(&by_config),
        svg(&with_data(view("point", "shape", &shape), None))
    );
}

#[test]
fn unusable_ranges_are_errors() {
    let plain = view("bar", "color", &json!({"field": "h", "type": "nominal"}));
    for (range, expected) in [
        (
            json!({"category": []}),
            "config.range.category must list 1 to",
        ),
        (json!({"ramp": ["red"]}), "config.range.ramp must list 2 to"),
        (
            json!({"category": ["nocolor"]}),
            "config.range.category must list valid CSS colors",
        ),
        (
            json!({"ramp": "viridis"}),
            "config.range.ramp must be an array of colors",
        ),
        (
            json!({"heatmap": {"scheme": "nope"}}),
            "config.range.heatmap.scheme",
        ),
        (
            json!({"heatmap": {"count": 3}}),
            "config.range.heatmap.scheme",
        ),
        (json!({"symbol": []}), "config.range.symbol"),
        (json!({"symbol": [1]}), "config.range.symbol[0]"),
        (json!([]), "config.range must be an object"),
    ] {
        let spec = with_data(plain.clone(), Some(range));
        for strict in [false, true] {
            let error = vegalite::parse(&spec.to_string(), strict).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
    let other = with_data(plain, Some(json!({"other": ["red"]})));
    vegalite::parse(&other.to_string(), false).unwrap();
    let error = vegalite::parse(&other.to_string(), true).unwrap_err();
    assert!(error.contains("config.range.other"), "{error}");
}

#[test]
fn many_views_cannot_multiply_the_colors_without_limit() {
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 1_000,
        ..Default::default()
    };
    let numbers = json!({"field": "v", "type": "quantitative"});
    let views = vec![view("bar", "color", &numbers); 11];
    let colors = vec!["#ff0000"; 100];
    let spec = with_data(json!({"hconcat": views}), Some(json!({"ramp": colors})));
    let error = vegalite::parse_with_limits(&spec.to_string(), false, &limits).unwrap_err();
    assert!(error.contains("config.range"), "{error}");

    // Units get copies of the encoding of their layer.
    let mut layer = view("bar", "color", &numbers);
    layer.as_object_mut().unwrap().remove("mark");
    layer["layer"] = json!(vec![json!({"mark": "point"}); 11]);
    let spec = with_data(layer, Some(json!({"ramp": colors})));
    let error = vegalite::parse_with_limits(&spec.to_string(), false, &limits).unwrap_err();
    assert!(error.contains("config.range"), "{error}");

    // So do the cells of a facet.
    let values: Vec<Value> = (0..11).map(|v| json!({"g": v, "v": v})).collect();
    let mut cells = view("bar", "color", &numbers);
    cells["encoding"]["row"] = json!({"field": "g", "type": "ordinal"});
    let mut spec = with_data(cells, Some(json!({"ramp": colors})));
    spec["data"] = json!({"values": values});
    let error = vegalite::parse_with_limits(&spec.to_string(), false, &limits).unwrap_err();
    assert!(error.contains("config.range"), "{error}");
}

#[test]
fn constant_colors_have_no_default_range() {
    let red = json!({"value": "#ff0000"});
    let conditional = json!({
        "condition": {"test": "datum.v > 10", "value": "#ff0000"},
        "value": "#00ff00",
    });
    let range = json!({"category": ["#111111"], "ramp": ["#111111", "#222222"]});
    let all = ["color", "fill", "stroke"];
    // The channels that take a constant, and those that take a condition.
    for (mark, constant, condition) in [
        ("bar", &all[..], &["color", "fill"][..]),
        ("line", &all, &[]),
        ("area", &["color", "fill"], &[]),
        ("point", &all, &all),
        ("circle", &all, &all),
        ("square", &all, &all),
        ("tick", &["color"], &[]),
        ("rule", &["color", "stroke"], &["color", "stroke"]),
        ("trail", &["color", "fill"], &[]),
        ("text", &["color"], &["color"]),
    ] {
        for (channels, definition) in [(constant, &red), (condition, &conditional)] {
            for channel in channels {
                let mut spec = view(mark, channel, definition);
                if mark == "text" {
                    spec["encoding"]["text"] = json!({"field": "g", "type": "nominal"});
                }
                let plain = svg(&with_data(spec.clone(), None));
                let themed = svg(&with_data(spec.clone(), Some(range.clone())));
                assert_eq!(plain, themed, "{spec}");
            }
        }
    }
    let svg = svg(&with_data(view("bar", "color", &red), Some(range)));
    assert!(svg.contains("#ff0000"), "{svg}");
}

/// Vega leaves out the extent of a palette on numbers.
#[test]
fn palettes_on_numbers_ignore_their_extent() {
    let data = json!({"values": [
        {"g": "x", "v": 2}, {"g": "y", "v": 5}, {"g": "z", "v": 9},
    ]});
    let numbers = json!({"field": "v", "type": "quantitative"});
    let mut named = numbers.clone();
    named["scale"] = json!({"scheme": {"name": "set1", "extent": [0.1, 0.5]}});
    let range = json!({"ramp": {"scheme": "set1", "extent": [0.1, 0.5]}});
    for (definition, range) in [(named, None), (numbers, Some(range))] {
        let mut spec = with_data(view("bar", "color", &definition), range);
        spec["data"] = data.clone();
        let svg = svg(&spec);
        for color in ["#e41a1c", "#e73f81", "#999999"] {
            assert!(svg.contains(color), "{color}: {spec}");
        }
    }
}

#[cfg(feature = "geo")]
#[test]
fn outlines_of_maps_are_no_symbols() {
    let outline = json!({
        "type": "Feature",
        "properties": {},
        "geometry": {
            "type": "Polygon",
            "coordinates": [[[0, 0], [0, 10], [10, 10], [10, 0], [0, 0]]],
        },
    });
    for shape in [
        json!({"field": "f", "type": "geojson"}),
        json!({"field": "f"}),
    ] {
        for mut spec in [
            json!({"mark": "geoshape", "encoding": {"shape": shape}}),
            json!({"layer": [{"mark": "geoshape"}], "encoding": {"shape": shape}}),
        ] {
            spec["data"] = json!({"values": [{"f": outline}]});
            let plain = svg(&spec);
            spec["config"] = json!({"range": {"symbol": ["square"]}});
            assert_eq!(plain, svg(&spec));
        }
    }
    // Points beside a map take them, also where both inherit a `shape`.
    for shape in [
        json!({"field": "g"}),
        json!({"field": "g", "type": "nominal"}),
    ] {
        let mut spec = json!({
            "data": {"values": [{"f": outline, "g": "A"}]},
            "encoding": {"shape": shape},
            "layer": [
                {"mark": "geoshape", "encoding": {"shape": {"field": "f", "type": "geojson"}}},
                {"mark": "point"},
            ],
        });
        let plain = svg(&spec);
        spec["config"] = json!({"range": {"symbol": ["square"]}});
        let squares = svg(&spec);
        assert_ne!(plain, squares);
        spec.as_object_mut().unwrap().remove("config");
        spec["layer"][1]["encoding"] = json!({"shape": {
            "field": "g", "type": "nominal", "scale": {"range": ["square"]},
        }});
        assert_eq!(svg(&spec), squares);
    }
}
