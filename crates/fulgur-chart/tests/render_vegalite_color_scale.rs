//! `encoding.color.scale`: colors, domains and what they do to stacks and legends. The
//! expected colors and orders are those of Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, Color};
use fulgur_chart::layout;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// Parse in strict mode, which the typed schema must agree with.
fn parse(spec: &Value) -> ChartSpec {
    if let Err(error) = serde_json::from_value::<VegaLiteSpec>(spec.clone()) {
        panic!("typed schema: {error}: {spec}");
    }
    let strict =
        vegalite::parse_value(spec.clone(), true).unwrap_or_else(|error| panic!("{error}: {spec}"));
    let lenient = vegalite::parse_value(spec.clone(), false).unwrap();
    assert_eq!(format!("{strict:?}"), format!("{lenient:?}"));
    strict
}

fn error(spec: &Value) -> String {
    vegalite::parse_value(spec.clone(), true).expect_err(&spec.to_string());
    vegalite::parse_value(spec.clone(), false).expect_err(&spec.to_string())
}

/// What is drawn, without its groups, each with the place of its group.
fn prims(spec: &Value) -> Vec<(f64, f64, Prim)> {
    fn flatten(items: Vec<Prim>, left: f64, top: f64, found: &mut Vec<(f64, f64, Prim)>) {
        for item in items {
            match item {
                Prim::Group {
                    children,
                    translate_x,
                    translate_y,
                    ..
                } => flatten(children, left + translate_x, top + translate_y, found),
                item => found.push((left, top, item)),
            }
        }
    }
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene_checked(&parse(spec), &measurer).unwrap();
    let mut found = Vec::new();
    flatten(scene.items, 0.0, 0.0, &mut found);
    found
}

fn texts(spec: &Value) -> Vec<String> {
    let text = |(_, _, prim)| match prim {
        Prim::Text { content, .. } => Some(content),
        _ => None,
    };
    prims(spec).into_iter().filter_map(text).collect()
}

/// The filled rectangles as `(x, y, color)`, without the invisible ones and the background.
fn rects(spec: &Value) -> Vec<(f64, f64, Color)> {
    let rect = |(left, top, prim)| match prim {
        Prim::Rect { x, y, h, fill, .. } if fill.a > 0.0 && h > 0.0 => {
            Some((left + x, top + y, fill))
        }
        _ => None,
    };
    let mut rects: Vec<_> = prims(spec).into_iter().filter_map(rect).collect();
    rects.retain(|(x, y, _)| (*x, *y) != (0.0, 0.0));
    rects
}

const RECORDS: [(i32, &str); 6] = [
    (-6, "a"),
    (-1, "b"),
    (0, "c"),
    (4, "d"),
    (9, "a"),
    (20, "b"),
];

/// One rect for each record, in their order.
fn heatmap(color: Value) -> Value {
    let rows: Vec<Value> = RECORDS
        .iter()
        .enumerate()
        .map(|(index, (v, s))| json!({"i": index, "v": v, "s": s, "one": "1"}))
        .collect();
    json!({
        "data": {"values": rows},
        "mark": "rect",
        "encoding": {"x": {"field": "i", "type": "ordinal"}, "y": {"field": "one", "type": "nominal"}, "color": color}
    })
}

fn assert_near(actual: Color, expected: [u8; 3], message: &str) {
    let parts = [actual.r, actual.g, actual.b];
    let near = parts.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1);
    assert!(near, "{message}: {parts:?} instead of {expected:?}");
}

#[test]
fn numbers_take_the_colors_of_vega() {
    let cases = [
        (
            json!({"scheme": "viridis"}),
            [
                [68, 1, 84],
                [66, 66, 134],
                [61, 77, 138],
                [43, 116, 142],
                [32, 162, 135],
                [253, 231, 37],
            ],
        ),
        (
            json!({"scheme": "BlueOrange", "reverse": true}),
            [
                [153, 74, 7],
                [229, 144, 44],
                [238, 161, 68],
                [252, 219, 175],
                [217, 232, 238],
                [19, 75, 133],
            ],
        ),
        (
            json!({"scheme": {"name": "plasma", "extent": [0.2, 0.7]}}),
            [
                [106, 0, 168],
                [143, 12, 164],
                [150, 18, 161],
                [175, 40, 146],
                [200, 68, 123],
                [242, 131, 76],
            ],
        ),
        (
            json!({"scheme": "set2"}),
            [
                [102, 194, 165],
                [244, 132, 171],
                [203, 145, 206],
                [201, 147, 210],
                [169, 216, 82],
                [179, 179, 179],
            ],
        ),
        (
            json!({"range": ["steelblue", "#fff", "orange"]}),
            [
                [70, 130, 180],
                [122, 179, 232],
                [132, 189, 242],
                [174, 230, 255],
                [255, 222, 82],
                [255, 165, 0],
            ],
        ),
        (
            json!({"range": ["red", "blue"], "interpolate": "rgb"}),
            [
                [255, 0, 0],
                [206, 0, 49],
                [196, 0, 59],
                [157, 0, 98],
                [108, 0, 147],
                [0, 0, 255],
            ],
        ),
        (
            json!({"domainMid": 0}),
            [
                [153, 74, 7],
                [250, 227, 194],
                [242, 240, 235],
                [210, 229, 239],
                [141, 192, 220],
                [19, 75, 133],
            ],
        ),
        (
            json!({"domain": [-10, 0, 5]}),
            [
                [189, 229, 181],
                [87, 189, 192],
                [69, 180, 194],
                [35, 71, 156],
                [0, 0, 41],
                [0, 0, 0],
            ],
        ),
        (
            json!({"domain": [5, 0]}),
            [
                [0, 0, 0],
                [14, 5, 87],
                [28, 49, 133],
                [189, 229, 181],
                [255, 255, 255],
                [255, 255, 255],
            ],
        ),
        (
            json!({"domain": [0, 5], "clamp": true, "range": ["red", "blue"]}),
            [
                [255, 0, 0],
                [255, 0, 0],
                [255, 0, 0],
                [169, 0, 213],
                [0, 0, 255],
                [0, 0, 255],
            ],
        ),
        (
            json!({"domainMin": -2, "domainMax": 8}),
            [
                [255, 255, 225],
                [219, 241, 180],
                [189, 229, 181],
                [44, 158, 192],
                [21, 27, 110],
                [0, 0, 0],
            ],
        ),
        (
            json!({"zero": true, "domain": [3, 9]}),
            [
                [255, 255, 249],
                [255, 255, 199],
                [239, 249, 189],
                [89, 189, 192],
                [28, 49, 133],
                [0, 0, 0],
            ],
        ),
    ];
    for (scale, expected) in cases {
        let color = json!({"field": "v", "type": "quantitative", "scale": scale, "legend": null});
        let drawn = rects(&heatmap(color.clone()));
        assert_eq!(drawn.len(), expected.len(), "{scale}");
        for ((_, _, actual), expected) in drawn.iter().zip(expected) {
            assert_near(*actual, expected, &scale.to_string());
        }
        // Texts take the same scale, but another default scheme.
        if scale.get("scheme").is_none() && scale.get("range").is_none() {
            continue;
        }
        let mut spec = heatmap(color);
        spec["mark"] = json!("text");
        spec["encoding"]["text"] = json!({"value": "@"});
        let labels: Vec<Color> = prims(&spec)
            .into_iter()
            .filter_map(|(_, _, prim)| match prim {
                Prim::StyledText(text) if text.content == "@" => Some(text.fill),
                _ => None,
            })
            .collect();
        assert_eq!(labels.len(), expected.len(), "{scale}");
        for (actual, expected) in labels.iter().zip(expected) {
            assert_near(*actual, expected, &format!("text {scale}"));
        }
    }
}

#[test]
fn categories_take_the_colors_of_vega_and_others_none() {
    let (a, b) = ([57, 239, 156], [235, 210, 46]);
    let cases: [(Value, Vec<Option<[u8; 3]>>); 5] = [
        (
            json!({"scheme": "category20b"}),
            [
                [57, 59, 121],
                [82, 84, 163],
                [107, 110, 207],
                [156, 158, 222],
                [57, 59, 121],
                [82, 84, 163],
            ]
            .map(Some)
            .to_vec(),
        ),
        (
            json!({"scheme": "greens"}),
            [
                [171, 221, 165],
                [123, 199, 125],
                [70, 171, 94],
                [32, 137, 67],
                [171, 221, 165],
                [123, 199, 125],
            ]
            .map(Some)
            .to_vec(),
        ),
        (
            json!({"scheme": {"name": "turbo", "count": 2, "extent": [0.1, 0.9]}}),
            [a, b, a, b, a, b].map(Some).to_vec(),
        ),
        (
            json!({"domain": ["c", "q", "a"]}),
            vec![
                Some([228, 87, 86]),
                None,
                Some([76, 120, 168]),
                None,
                Some([228, 87, 86]),
                None,
            ],
        ),
        (
            json!({"domain": ["d", "c", "b", "a"], "range": ["red", "orange", "blue"], "reverse": true}),
            [
                [0, 0, 255],
                [255, 0, 0],
                [255, 165, 0],
                [0, 0, 255],
                [0, 0, 255],
                [255, 0, 0],
            ]
            .map(Some)
            .to_vec(),
        ),
    ];
    for (scale, expected) in cases {
        let color = json!({"field": "s", "type": "nominal", "scale": scale, "legend": null});
        let drawn = rects(&heatmap(color));
        let expected: Vec<[u8; 3]> = expected.into_iter().flatten().collect();
        assert_eq!(drawn.len(), expected.len(), "{scale}");
        for ((_, _, actual), expected) in drawn.iter().zip(expected) {
            assert_near(*actual, expected, &scale.to_string());
        }
    }
}

#[test]
fn without_a_scale_the_values_are_the_colors() {
    let spec = json!({
        "data": {"values": [{"c": "red", "v": 1}, {"c": "teal", "v": 2}]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "c", "type": "nominal", "title": null},
            "y": {"field": "v", "type": "quantitative"},
            "color": {"field": "c", "type": "nominal", "scale": null}
        }
    });
    let colors: Vec<_> = rects(&spec)
        .into_iter()
        .map(|(_, _, color)| color)
        .collect();
    assert_eq!(colors.len(), 2);
    assert_near(colors[0], [255, 0, 0], "red");
    assert_near(colors[1], [0, 128, 128], "teal");
    // No legend: each name labels the axis only.
    assert_eq!(texts(&spec).iter().filter(|text| *text == "red").count(), 1);
}

/// Bars of `a`, `b` and `c` in one place.
fn stacked(mark: &str, scale: Value) -> Value {
    json!({
        "data": {"values": [{"k": "k", "s": "a", "v": 1}, {"k": "k", "s": "b", "v": 2}, {"k": "k", "s": "c", "v": 3}]},
        "mark": mark,
        "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"},
            "color": {"field": "s", "type": "nominal", "scale": scale}
        }
    })
}

#[test]
fn a_listed_domain_orders_stacks_and_the_legend() {
    let scale =
        json!({"domain": ["b", "none", "c", "a"], "range": ["red", "green", "blue", "black"]});
    let spec = stacked("bar", scale.clone());
    let mut bars = rects(&spec);
    bars.sort_by(|(_, a, _), (_, b, _)| a.total_cmp(b));
    let names: Vec<[u8; 3]> = bars.iter().map(|bar| [bar.2.r, bar.2.g, bar.2.b]).collect();
    // From the top: b, c, a.
    assert_eq!(names, [[255, 0, 0], [0, 0, 255], [0, 0, 0]]);
    let labels = texts(&spec);
    let place = |label: &str| labels.iter().position(|text| text == label).unwrap();
    assert!(place("b") < place("none") && place("none") < place("c") && place("c") < place("a"));

    // An order wins, and so does the default for ordinal fields.
    for (key, value) in [
        ("order", json!({"field": "s"})),
        (
            "color",
            json!({"field": "s", "type": "ordinal", "scale": scale}),
        ),
    ] {
        let mut spec = spec.clone();
        spec["encoding"][key] = value;
        let mut bars = rects(&spec);
        bars.sort_by(|(_, a, _), (_, b, _)| a.total_cmp(b));
        let blue = bars.iter().position(|bar| bar.2.b == 255);
        assert_eq!(blue, Some(if key == "order" { 0 } else { 2 }), "{key}");
    }
}

#[test]
fn views_share_the_listed_domain_and_the_colors() {
    let spec = json!({
        "data": {"values": [{"s": "a", "v": 1}, {"s": "b", "v": 2}]},
        "hconcat": [
            {"mark": "bar", "encoding": {
                "x": {"field": "v", "type": "nominal"}, "y": {"field": "v", "type": "quantitative"},
                "color": {"field": "s", "type": "nominal"}
            }},
            {"mark": "bar", "encoding": {
                "x": {"field": "v", "type": "nominal"}, "y": {"field": "v", "type": "quantitative"},
                "color": {"field": "s", "type": "nominal", "scale": {"domain": ["b", "a"], "range": ["red", "blue"]}}
            }}
        ]
    });
    let bars = rects(&spec);
    let red = bars.iter().filter(|bar| bar.2.r == 255 && bar.2.b == 0);
    // One bar in each view.
    assert_eq!(red.count(), 2);
    let labels = texts(&spec);
    let place = |label: &str| labels.iter().position(|text| text == label).unwrap();
    assert!(place("b") < place("a"));
}

#[test]
fn a_descending_domain_turns_the_legend_around() {
    let color = |domain: Value| json!({"field": "v", "type": "quantitative", "scale": {"domain": domain, "range": ["red", "blue"]}});
    let label = |domain: Value, label: &str| {
        let found =
            prims(&heatmap(color(domain)))
                .into_iter()
                .find_map(|(_, top, prim)| match prim {
                    Prim::Text { content, y, .. } if content == label => Some(top + y),
                    _ => None,
                });
        found.unwrap()
    };
    assert!(label(json!([0, 10]), "10") < label(json!([0, 10]), "0"));
    assert!(label(json!([10, 0]), "10") > label(json!([10, 0]), "0"));
}

#[test]
fn what_is_not_supported_is_an_error() {
    let numbers = |scale: Value| json!({"field": "v", "type": "quantitative", "scale": scale});
    let names = |scale: Value| json!({"field": "s", "type": "nominal", "scale": scale});
    for (color, message) in [
        (
            numbers(json!({"scheme": "blue"})),
            "scale.scheme blue is not a color scheme",
        ),
        (
            numbers(json!({"scheme": {"name": "blues", "extent": [0, 2]}})),
            "scheme.extent",
        ),
        (
            names(json!({"scheme": {"name": "blues", "count": 0}})),
            "scheme.count",
        ),
        (numbers(json!({"type": "bin-ordinal"})), "scale.type"),
        (names(json!({"type": "linear"})), "scale.type"),
        (
            numbers(json!({"range": ["red"]})),
            "scale.range must list 2",
        ),
        (names(json!({"range": []})), "scale.range must list 1"),
        (names(json!({"range": ["nocolor"]})), "valid CSS colors"),
        (
            names(json!({"range": "symbol"})),
            "scale.range must be an array",
        ),
        (numbers(json!({"domain": [0, 1, 2, 3]})), "scale.domain"),
        (numbers(json!({"domain": ["a", "b"]})), "scale.domain"),
        (names(json!({"domain": []})), "scale.domain"),
        (
            names(json!({"domain": {"unionWith": ["q"]}})),
            "scale.domain",
        ),
        (
            names(json!({"domainMid": 1})),
            "domainMid needs a field of numbers",
        ),
        (numbers(json!({"interpolate": "lab"})), "scale.interpolate"),
        (
            numbers(json!({"nice": true})),
            "scale.nice is not supported",
        ),
        (numbers(Value::Null), "scale null needs"),
        (names(json!("blues")), "scale must be an object"),
        (
            numbers(json!({"scheme": 5, "range": ["red", "blue"]})),
            "scheme must be a name",
        ),
        (
            json!({"field": "v", "scale": {"domain": [4]}}),
            "domain needs a type",
        ),
    ] {
        let found = error(&heatmap(color.clone()));
        assert!(found.contains(message), "{color}: {found}");
    }
}

/// Bars of `records`, `[place, color, height]`, with a color.
fn bars(records: Value, color: Value) -> Value {
    let row = |record: &Value| json!({"k": record[0], "s": record[1], "v": record[2]});
    let rows: Vec<Value> = records.as_array().unwrap().iter().map(row).collect();
    json!({
        "data": {"values": rows},
        "mark": "bar",
        "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"},
            "color": color
        }
    })
}

#[test]
fn a_view_without_a_scale_leaves_the_shared_one_alone() {
    let records = json!([["A", "red", 1], ["B", "blue", 2]]);
    let own = bars(
        records.clone(),
        json!({"field": "s", "type": "nominal", "scale": null}),
    );
    let names = bars(records.clone(), json!({"field": "k", "type": "nominal"}));
    let numbers = bars(records, json!({"field": "v", "type": "quantitative"}));
    for views in [
        [&own, &names],
        [&names, &own],
        [&own, &numbers],
        [&numbers, &own],
    ] {
        let spec = json!({"hconcat": views});
        let colors: Vec<_> = rects(&spec)
            .into_iter()
            .map(|(_, _, color)| color)
            .collect();
        for (r, b) in [(255, 0), (0, 255)] {
            let is_own = |color: &&Color| (color.r, color.g, color.b) == (r, 0, b);
            assert_eq!(colors.iter().filter(is_own).count(), 1, "{spec}");
        }
        let has_bar = prims(&spec)
            .iter()
            .any(|(_, _, prim)| matches!(prim, Prim::GradientRect(_)));
        assert_eq!(has_bar, views.contains(&&numbers), "{spec}");
        let labels = texts(&spec);
        // In the axes of both views, and in the legend.
        let count = labels.iter().filter(|label| *label == "A").count();
        assert_eq!(count, if has_bar { 2 } else { 3 }, "{spec}");
    }
}

#[test]
fn painted_values_outside_of_the_domain_need_one_order() {
    let color = json!({
        "field": "s", "type": "nominal", "scale": {"domain": ["r"]},
        "condition": {"test": "datum.v > 1", "value": "red"}
    });
    let same = json!([["A", "p", 1], ["A", "q", 2], ["B", "p", 1], ["B", "q", 2]]);
    parse(&bars(same, color.clone()));
    // Two stacks may hold the same number.
    let equal = json!([["A", "p", 1], ["A", "q", 2], ["B", "p", 2]]);
    parse(&bars(equal, color.clone()));
    let mixed = json!([["A", "p", 1], ["A", "q", 2], ["B", "q", 2], ["B", "p", 1]]);
    let mut grouped = bars(mixed.clone(), color.clone());
    grouped["encoding"]["xOffset"] = json!({"field": "s"});
    parse(&grouped);
    // Numbers need no type to be the length of the bars.
    let swapped = json!([["A", "p", 1], ["A", "q", 2], ["B", "p", 2], ["B", "q", 1]]);
    let mut untyped = bars(swapped, color.clone());
    untyped["encoding"]["y"] = json!({"field": "v"});
    vegalite::parse_value(untyped, false).unwrap();
    // Numbers across from an aggregate are categories.
    let across = |records: Value| {
        let mut spec = bars(records, color.clone());
        spec["encoding"]["y"] = json!({"field": "k"});
        spec["encoding"]["x"] = json!({"aggregate": "sum", "field": "v"});
        spec
    };
    let same = json!([[1, "p", 1], [1, "q", 2], [2, "p", 2], [2, "q", 4]]);
    vegalite::parse_value(across(same), false).unwrap();
    error(&across(json!([
        [1, "p", 1],
        [1, "q", 2],
        [2, "q", 4],
        [2, "p", 2]
    ])));
    let mut unset = bars(mixed.clone(), color.clone());
    unset["encoding"]["xOffset"] = json!(null);
    error(&unset);
    let single = bars(mixed, color);
    let composed = json!({"hconcat": [single]});
    for spec in [single, composed] {
        let found = error(&spec);
        assert!(found.contains("encoding.color.condition"), "{found}");
    }
}

#[test]
fn a_view_without_a_scale_adds_nothing_to_the_legend() {
    let one = json!([["A", "x", 1], ["B", "x", 2]]);
    let named = bars(
        one,
        json!({"field": "s", "type": "nominal", "legend": {"orient": "bottom"}}),
    );
    for legend in [json!(null), json!({"title": "T"})] {
        let own = bars(
            json!([["A", "red", 1], ["B", "blue", 2]]),
            json!({"field": "s", "type": "nominal", "scale": null, "legend": legend}),
        );
        let both = texts(&json!({"hconcat": [named, own]}));
        assert!(both.iter().any(|text| text == "x"));
        let own = texts(&json!({"hconcat": [own, own]}));
        for text in ["red", "blue", "T"] {
            assert!(!own.iter().any(|label| label == text), "{text}");
        }
        assert!(!both.iter().any(|label| label == "red" || label == "blue"));
    }
}

#[test]
fn a_shared_scale_has_one_middle() {
    let records = json!([["A", "", 1], ["B", "", 9]]);
    let view = |scale: Value| {
        let color = json!({"field": "v", "type": "quantitative", "scale": scale});
        bars(records.clone(), color)
    };
    let views = [
        view(json!({"domainMid": 3})),
        view(json!({"domain": [0, 2, 9]})),
    ];
    let found = error(&json!({"hconcat": views}));
    assert!(found.contains("domainMid"), "{found}");
    let independent = json!({"color": "independent"});
    parse(&json!({"hconcat": views, "resolve": {"scale": independent}}));
}

/// A heatmap and another mark color by one scale over the numbers of both, with the colors of
/// the first view.
#[test]
fn heatmaps_share_their_numbers_with_other_marks() {
    let heatmap = heatmap(json!({"field": "v", "type": "quantitative"}));
    let bars = |color: Value| {
        json!({
            "data": {"values": [{"i": 1, "v": 4}, {"i": 2, "v": 50}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "i", "type": "ordinal"},
                "y": {"field": "i", "type": "quantitative"},
                "color": color,
            }
        })
    };
    let numbers = json!({"field": "v", "type": "quantitative"});
    let colors = |spec: &Value| -> Vec<Color> {
        let mut rects = rects(spec);
        rects.sort_by(|one, other| one.0.total_cmp(&other.0));
        rects.into_iter().map(|(_, _, color)| color).collect()
    };
    let near = |spec: Value, expected: &[[u8; 3]]| {
        let colors = colors(&spec);
        assert_eq!(colors.len(), expected.len(), "{spec}");
        for (color, expected) in colors.into_iter().zip(expected) {
            assert_near(color, *expected, &spec.to_string());
        }
        // One legend, from the numbers of both.
        let texts = texts(&spec);
        let ends = texts.iter().filter(|text| *text == "40");
        assert_eq!(ends.count(), 1, "{texts:?}");
    };
    near(
        json!({"hconcat": [&heatmap, bars(numbers.clone())]}),
        &[
            [239, 249, 189],
            [221, 242, 181],
            [217, 240, 180],
            [195, 232, 181],
            [161, 218, 184],
            [82, 186, 193],
            [195, 232, 181],
            [28, 49, 133],
        ],
    );
    near(
        json!({"hconcat": [bars(numbers.clone()), &heatmap]}),
        &[
            [173, 208, 231],
            [10, 74, 144],
            [207, 225, 242],
            [192, 217, 237],
            [188, 215, 236],
            [173, 208, 231],
            [151, 197, 224],
            [100, 168, 210],
        ],
    );
    // The first view counts also where all of its numbers are missing.
    let mut missing = bars(numbers);
    for record in missing["data"]["values"].as_array_mut().unwrap() {
        record["v"] = Value::Null;
    }
    let first = json!({"hconcat": [missing, heatmap]});
    assert_near(*colors(&first).last().unwrap(), [10, 74, 144], "blues");
}

#[test]
fn a_fill_beside_the_color_of_a_heatmap_has_its_own_colors() {
    let place = json!({"field": "g", "type": "nominal"});
    let numbers = json!({"field": "v", "type": "quantitative"});
    let spec = json!({
        "data": {"values": [{"g": "A", "v": 5}, {"g": "B", "v": 30}]},
        "layer": [
            {"mark": "rect", "encoding": {"x": place, "y": place, "color": numbers}},
            {"mark": "circle", "encoding": {"x": place, "y": place, "fill": numbers}},
        ]
    });
    let chart = vegalite::parse(&spec.to_string(), true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let svg = fulgur_chart::svg::render_svg(&layout::build_scene(&chart, &measurer), "Noto Sans");
    // The largest number in the colors of heatmaps, and in those of other marks.
    for color in ["#1c3185", "#0a4a90"] {
        assert!(svg.contains(color), "{color}: {svg}");
    }
}

#[test]
fn independent_colors_stand_beside_a_fill() {
    let place = json!({"field": "g", "type": "nominal"});
    let numbers = json!({"field": "v", "type": "quantitative"});
    let heatmap = json!({"mark": "rect", "encoding": {"x": place, "y": place, "color": numbers}});
    let mut spec = json!({
        "data": {"values": [{"g": "A", "v": 5}, {"g": "B", "v": 30}]},
        "hconcat": [
            heatmap,
            heatmap,
            {"mark": "circle", "encoding": {"x": place, "y": place, "fill": numbers}},
        ]
    });
    let error = vegalite::parse(&spec.to_string(), true).unwrap_err();
    assert!(error.contains("the same channel"), "{error}");
    spec["resolve"] = json!({"scale": {"color": "independent"}});
    vegalite::parse(&spec.to_string(), true).unwrap();
    // The legend of a `fill` within a layer would be missing.
    let circle = spec["hconcat"][2].clone();
    spec["hconcat"] = json!([{"layer": [heatmap, circle]}, heatmap]);
    let error = vegalite::parse(&spec.to_string(), true).unwrap_err();
    assert!(error.contains("the same channel"), "{error}");
}
