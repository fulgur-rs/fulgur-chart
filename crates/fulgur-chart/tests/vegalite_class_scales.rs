//! Scales that sort numbers into classes, and legends that colors share with sizes.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

const VALUES: [f64; 9] = [28.0, 55.0, 43.0, 91.0, 81.0, 53.0, 19.0, 87.0, 52.0];

fn parse(spec: &Value) -> Result<fulgur_chart::ir::ChartSpec, String> {
    vegalite::parse(&spec.to_string(), true)
}

fn flat(prims: &[Prim], items: &mut Vec<Prim>) {
    for prim in prims {
        match prim {
            Prim::Group { children, .. } => flat(children, items),
            other => items.push(other.clone()),
        }
    }
}

/// Draw in strict mode, which the typed schema must agree with.
fn draw(spec: &Value) -> Vec<Prim> {
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    let chart = parse(spec).unwrap_or_else(|error| panic!("{error}: {spec}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled font");
    let mut items = Vec::new();
    flat(&build_scene(&chart, &measurer).items, &mut items);
    items
}

fn texts(items: &[Prim]) -> Vec<String> {
    let text = |item: &Prim| match item {
        Prim::Text { content, .. } => Some(content.clone()),
        _ => None,
    };
    items.iter().filter_map(text).collect()
}

/// The labels of the legend, which is drawn after the axis up to 100.
fn legend(spec: &Value) -> Vec<String> {
    let mut found = texts(&draw(spec));
    let axis = found.iter().rposition(|text| text == "100");
    found.drain(..=axis.unwrap_or_else(|| panic!("no axis: {found:?}")));
    found
}

fn rects(items: &[Prim]) -> Vec<[u8; 3]> {
    let fill = |item: &Prim| match item {
        Prim::Rect { fill, .. } => Some([fill.r, fill.g, fill.b]),
        _ => None,
    };
    items.iter().filter_map(fill).collect()
}

fn data(values: &[f64]) -> Value {
    let rows = values.iter().enumerate();
    let rows: Vec<Value> = rows
        .map(|(a, b)| json!({"a": a, "b": b, "g": a % 2, "t": format!("2024-0{}-01", a + 1)}))
        .collect();
    json!({"values": rows})
}

fn channel(scale: Value) -> Value {
    json!({"field": "b", "type": "quantitative", "scale": scale})
}

fn encoding(channels: Value) -> Value {
    let mut encoding = json!({
        "x": {"field": "a", "type": "quantitative"},
        "y": {"field": "b", "type": "quantitative"}
    });
    for (name, definition) in channels.as_object().expect("channels") {
        encoding[name] = definition.clone();
    }
    encoding
}

fn unit(channels: Value) -> Value {
    json!({"data": data(&VALUES), "mark": "circle", "encoding": encoding(channels)})
}

#[test]
fn a_quantized_color_has_a_bar_of_blocks() {
    let spec = unit(json!({"color": channel(json!({"type": "quantize"}))}));
    // As Vega draws them: the first five blues, and the ends of the classes between them.
    let blues = [
        [0xaf, 0xd1, 0xe7],
        [0x86, 0xbc, 0xdc],
        [0x5b, 0xa3, 0xcf],
        [0x38, 0x87, 0xc0],
        [0x1b, 0x69, 0xad],
    ];
    let drawn = rects(&draw(&spec));
    assert!(drawn.ends_with(&blues), "{drawn:x?}");
    assert_eq!(legend(&spec), ["33", "48", "62", "77"]);
}

#[test]
fn quantiles_and_thresholds_have_labels_of_their_own() {
    let color = |scale: Value| legend(&unit(json!({"color": channel(scale)})));
    assert_eq!(
        color(json!({"type": "quantile", "range": ["red", "green", "blue"]})),
        ["49.0", "63.7"]
    );
    assert_eq!(
        color(json!({"type": "threshold", "domain": [30, 70.5]})),
        ["30", "70.5"]
    );
    // The listed numbers are the ones that the classes hold as many of.
    assert_eq!(
        color(json!({"type": "quantile", "domain": [4, 1, 2, 3], "range": ["red", "blue"]})),
        ["2.5"]
    );
}

#[test]
fn the_symbols_of_classes_name_them() {
    let size = |scale: Value| legend(&unit(json!({"size": channel(scale)})));
    assert_eq!(
        size(json!({"type": "quantize"})),
        ["< 37", "37 \u{2013} 55", "55 \u{2013} 73", "\u{2265} 73"]
    );
    assert_eq!(
        size(json!({"type": "threshold", "domain": [50], "range": [20, 200]})),
        ["< 50", "\u{2265} 50"]
    );
}

#[test]
fn a_color_and_a_size_on_one_field_share_a_legend() {
    let plain = json!({"field": "b", "type": "quantitative"});
    let sizes = legend(&unit(json!({"size": plain})));
    let both = unit(json!({"size": plain, "color": plain}));
    assert_eq!(legend(&both), sizes);
    let is_gradient = |item: &Prim| matches!(item, Prim::GradientRect(_));
    assert!(!draw(&both).iter().any(is_gradient));
    // Other fields have legends of their own.
    let apart = unit(json!({"size": plain, "color": {"field": "a", "type": "quantitative"}}));
    assert!(draw(&apart).iter().any(is_gradient));

    // The classes of the sizes name the entries, and those of the colors paint them.
    let mixed = unit(json!({
        "size": channel(json!({"type": "threshold", "domain": [50], "range": [20, 200]})),
        "color": channel(json!({"type": "quantize"}))
    }));
    assert_eq!(legend(&mixed), ["< 50", "\u{2265} 50"]);
}

#[test]
fn views_share_the_quantiles_of_all_their_numbers() {
    let two = json!({"type": "quantile", "range": ["red", "blue"]});
    let view = |values: &[f64], scale: &Value| {
        json!({
            "data": data(values), "mark": "circle",
            "encoding": encoding(json!({"color": channel(scale.clone())}))
        })
    };
    let views = json!([view(&[1.0, 2.0], &two), view(&[8.0, 9.0], &two)]);
    let spec = json!({"hconcat": views});
    assert_eq!(texts(&draw(&spec)).last().map(String::as_str), Some("5.0"));
    let own = json!({"hconcat": views, "resolve": {"scale": {"color": "independent"}}});
    let labels = texts(&draw(&own));
    assert!(labels.iter().any(|label| label == "1.50"), "{labels:?}");
    assert!(labels.iter().any(|label| label == "8.5"), "{labels:?}");

    let sizes = |values: &[f64]| {
        let scale = json!({"type": "quantile", "range": [20, 200]});
        json!({
            "data": data(values), "mark": "circle",
            "encoding": encoding(json!({"size": channel(scale)}))
        })
    };
    let spec = json!({"hconcat": [sizes(&[1.0, 2.0]), sizes(&[8.0, 9.0])]});
    let labels = texts(&draw(&spec));
    assert_eq!(labels[labels.len() - 2..], ["< 5.0", "\u{2265} 5.0"]);
}

#[test]
fn quantiles_read_the_aggregated_records() {
    let spec = json!({
        "data": {"values": [
            {"k": "u", "b": 1}, {"k": "u", "b": 3}, {"k": "v", "b": 10}, {"k": "v", "b": 30}
        ]},
        "mark": "rect",
        "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "k", "type": "nominal"},
            "color": {
                "aggregate": "mean", "field": "b", "type": "quantitative",
                "scale": {"type": "quantile", "range": ["red", "blue"]}
            }
        }
    });
    // Half way between the means 2 and 20.
    let labels = texts(&draw(&spec));
    assert!(labels.iter().any(|label| label == "11.0"), "{labels:?}");
}

#[test]
fn unusable_classes_are_errors() {
    let error = |scale: Value| {
        parse(&unit(json!({"color": channel(scale)}))).expect_err("an unusable scale")
    };
    let falling = error(json!({"type": "threshold", "domain": [50, 20]}));
    assert!(falling.contains("ascending"), "{falling}");
    let text = error(json!({"type": "threshold", "domain": ["a"]}));
    assert!(text.contains("encoding.color.scale.domain"), "{text}");
    let empty = error(json!({"type": "quantile", "domain": []}));
    assert!(empty.contains("encoding.color.scale.domain"), "{empty}");

    let view = |scale: Value| json!({"mark": "circle", "encoding": encoding(json!({"color": channel(scale)}))});
    let mixed = json!({"data": data(&VALUES), "layer": [
        view(json!({"type": "quantize"})), view(json!({"type": "quantile"}))
    ]});
    let mixed = parse(&mixed).expect_err("two kinds of classes");
    assert!(mixed.contains("differs between views"), "{mixed}");
}

#[test]
fn views_of_one_table_count_its_numbers_once() {
    let color = channel(json!({"type": "quantile"}));
    let view = |mark: &str| json!({"mark": mark, "encoding": encoding(json!({"color": color}))});
    let one = unit(json!({"color": color}));
    let bounds = ["37.0", "52.2", "83.4"];
    assert_eq!(legend(&one), bounds);
    let layered = json!({"data": data(&VALUES), "layer": [view("circle"), view("square")]});
    assert_eq!(legend(&layered), bounds);
}

#[test]
fn classes_do_not_reach_views_without_them() {
    let plain = json!({"field": "b", "type": "quantitative"});
    for name in ["color", "size"] {
        let view = |definition: Value| {
            let mut channels = json!({});
            channels[name] = definition;
            json!({"mark": "circle", "encoding": encoding(channels)})
        };
        let views = json!([
            view(channel(json!({"type": "quantize"}))),
            view(plain.clone())
        ]);
        let shared = json!({"data": data(&VALUES), "layer": views});
        let error = parse(&shared).expect_err("different scales");
        assert!(error.contains("differs between views"), "{error}");
        let mut own = shared.clone();
        own["resolve"] = json!({"scale": {name: "independent"}});
        draw(&own);
    }
}

#[test]
fn channels_of_different_layers_join_their_legends_in_any_order() {
    let plain = json!({"field": "b", "type": "quantitative"});
    let sizes = legend(&unit(json!({"size": plain})));
    let opacities = legend(&unit(json!({"opacity": plain})));
    let layers = |first: &[&str], second: &[&str]| {
        let view = |mark: &str, names: &[&str]| {
            let mut channels = json!({});
            for name in names {
                channels[*name] = plain.clone();
            }
            json!({"mark": mark, "encoding": encoding(channels)})
        };
        json!({
            "data": data(&VALUES),
            "layer": [view("circle", first), view("square", second)]
        })
    };
    for (first, second, expected) in [
        (&["size"][..], &["color"][..], &sizes),
        (&["color"], &["size"], &sizes),
        (&["opacity"], &["color"], &opacities),
        (&["opacity"], &["size"], &sizes),
        (&["color", "opacity"], &["color", "size"], &sizes),
        (&["color", "size"], &["color", "opacity"], &sizes),
    ] {
        let found = legend(&layers(first, second));
        assert_eq!(&found, expected, "{first:?} {second:?}");
    }
}

#[test]
fn a_domain_without_length_has_one_label() {
    let mut spec = unit(json!({"color": channel(json!({"type": "quantize"}))}));
    spec["data"] = data(&[5.0, 5.0]);
    let labels = texts(&draw(&spec));
    let count = labels.iter().filter(|label| *label == "5.000000").count();
    assert_eq!(count, 1, "{labels:?}");
    // At the start of a bar that lies.
    spec["encoding"]["color"]["legend"] = json!({"orient": "bottom"});
    let label = draw(&spec).into_iter().find_map(|item| match item {
        Prim::Text { x, content, .. } if content == "5.000000" => Some(x),
        _ => None,
    });
    assert!(label.is_some_and(|x| x < 50.0), "{label:?}");
}

#[test]
fn classes_ignore_the_ends_of_a_range() {
    let plain = unit(json!({"size": channel(json!({"type": "quantize"}))}));
    let ends = json!({"type": "quantize", "rangeMin": 100, "rangeMax": 300});
    let ends = unit(json!({"size": channel(ends)}));
    assert_eq!(draw(&ends), draw(&plain));
}

#[test]
fn views_with_different_steps_count_one_table_twice() {
    let color = channel(json!({"type": "quantile"}));
    let view = |mark: &str, more: Value| {
        let mut encoding = encoding(json!({"color": color}));
        for (name, definition) in more.as_object().expect("channels") {
            encoding[name] = definition.clone();
        }
        json!({"mark": mark, "encoding": encoding})
    };
    let bounds = |views: [Value; 2]| {
        let labels = texts(&draw(&json!({"data": data(&VALUES), "hconcat": views})));
        let bounds = labels.into_iter().filter(|label| label.contains('.'));
        bounds.collect::<Vec<_>>()
    };
    let once = ["37.0", "52.2", "83.4"];
    let twice = ["34.0", "52.0", "84.6"];
    let nominal = json!({"x": {"field": "a", "type": "nominal"}});
    let circle = view("circle", json!({}));
    assert_eq!(bounds([circle.clone(), view("square", json!({}))]), once);
    assert_eq!(
        bounds([circle.clone(), view("circle", nominal.clone())]),
        twice
    );
    // The bars are stacked.
    let bars = [view("circle", nominal.clone()), view("bar", nominal)];
    assert_eq!(bounds(bars), twice);
    // The order of the channels in the text does not matter.
    let square = json!({
        "mark": "square",
        "encoding": {"color": color, "y": circle["encoding"]["y"], "x": circle["encoding"]["x"]}
    });
    assert_eq!(bounds([circle.clone(), square]), once);
    let facet = json!({"facet": {"column": {"field": "g", "type": "nominal"}}, "spec": circle});
    assert_eq!(bounds([circle.clone(), facet]), once);
    // A time unit writes a column, whatever the unit is.
    let dated = |unit: &str| {
        let month = json!({"field": "t", "type": "ordinal", "timeUnit": unit});
        view("circle", json!({"x": month}))
    };
    let named = view("circle", json!({"x": {"field": "g", "type": "nominal"}}));
    assert_eq!(bounds([named, dated("month")]), twice);
    assert_eq!(bounds([dated("month"), dated("quarter")]), once);
    let mut filtered = circle.clone();
    filtered["transform"] = json!([{"filter": "datum.b > 0"}]);
    assert_eq!(bounds([circle, filtered.clone()]), twice);
    assert_eq!(bounds([filtered.clone(), filtered]), once);
}
