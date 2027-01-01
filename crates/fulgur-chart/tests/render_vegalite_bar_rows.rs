//! Vega-Lite bars over categories with several records of one category. The expected numbers
//! are those of Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn records() -> Value {
    json!([
        {"c": "a", "k": "p", "d": "m", "v": 2},
        {"c": "a", "k": "q", "d": "n", "v": 1},
        {"c": "a", "k": "p", "d": "n", "v": 3},
        {"c": "b", "k": "p", "d": "m", "v": -1},
        {"c": "b", "k": "p", "d": "n", "v": 2},
        {"c": "b", "k": "q", "d": "m", "v": 2}
    ])
}

/// The plot area starts at (8, 8), without room for the axes. `encoding` is merged with a
/// category on x and a number on y.
fn chart(mark: Value, encoding: Value) -> Value {
    let mut spec = json!({
        "width": 200, "height": 200, "padding": 8, "autosize": {"type": "none"},
        "data": {"values": records()}, "mark": mark,
        "encoding": {
            "x": {"field": "c", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"}
        }
    });
    for (channel, definition) in encoding.as_object().unwrap() {
        spec["encoding"][channel] = definition.clone();
    }
    spec
}

fn color() -> Value {
    json!({"field": "k", "type": "nominal", "legend": null})
}

fn detail() -> Value {
    json!({"field": "d", "type": "nominal"})
}

/// Draw in strict mode, which the typed schema and the lenient mode must agree with.
fn svg(spec: &Value) -> String {
    if let Err(error) = serde_json::from_value::<VegaLiteSpec>(spec.clone()) {
        panic!("typed schema: {error}: {spec}");
    }
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let [strict, lenient] = [true, false].map(|strict| {
        let parsed = vegalite::parse_value(spec.clone(), strict);
        let parsed = parsed.unwrap_or_else(|error| panic!("{error}: {spec}"));
        let scene = layout::build_scene_checked(&parsed, &measurer).unwrap();
        render_svg(&scene, "sans-serif")
    });
    assert_eq!(strict, lenient);
    strict
}

/// Left, top, right and bottom of each bar from the corner of the plot area, and its color.
fn bars(svg: &str) -> Vec<([i64; 4], String)> {
    let elements = svg.split('<').filter(|element| {
        (element.starts_with("rect ") || element.starts_with("path ")) && element.contains("fill=")
    });
    elements
        .filter_map(|element| {
            let value = |name: &str| {
                let start = element.split_once(&format!(" {name}=\""))?.1;
                Some(start.split_once('"')?.0.to_owned())
            };
            let fill = value("fill").filter(|fill| fill != "none" && fill != "#ffffff")?;
            let number = |name| value(name)?.parse::<f64>().ok();
            let [left, top, right, bottom] = match value("d") {
                Some(path) => {
                    let numbers: Vec<f64> = path
                        .split(' ')
                        .filter_map(|part| part.parse().ok())
                        .collect();
                    [numbers[0], numbers[1], numbers[2], numbers[5]]
                }
                None => {
                    let (x, y) = (number("x")?, number("y")?);
                    [x, y, x + number("width")?, y + number("height")?]
                }
            };
            let edges = [left, top, right, bottom].map(|edge| (edge - 8.0).round() as i64);
            Some((edges, fill))
        })
        .collect()
}

fn edges(spec: &Value) -> Vec<[i64; 4]> {
    bars(&svg(spec))
        .into_iter()
        .map(|(edges, _)| edges)
        .collect()
}

fn outlined() -> Value {
    json!({"type": "bar", "stroke": "black"})
}

#[test]
fn overlaid_bars_show_each_record() {
    let y = json!({"field": "v", "type": "quantitative", "stack": null});
    let mark = json!({"type": "bar", "opacity": 0.5});
    assert_eq!(
        edges(&chart(mark, json!({"y": y}))),
        [
            [5, 50, 95, 150],
            [5, 100, 95, 150],
            [5, 0, 95, 150],
            [105, 150, 195, 200],
            [105, 50, 195, 150],
            [105, 50, 195, 150],
        ]
    );
}

#[test]
fn records_of_both_signs_and_outlined_ones_are_piled_up() {
    let piled = [
        [5, 114, 95, 171],
        [5, 86, 95, 114],
        [5, 0, 95, 86],
        [105, 171, 195, 200],
        [105, 114, 195, 171],
        [105, 57, 195, 114],
    ];
    for mark in [json!("bar"), outlined()] {
        assert_eq!(edges(&chart(mark, json!({}))), piled);
    }
}

#[test]
fn bars_that_look_the_same_stay_one() {
    let mut spec = chart(json!("bar"), json!({}));
    spec["data"]["values"][3]["v"] = json!(1);
    assert_eq!(edges(&spec), [[5, 0, 95, 200], [105, 33, 195, 200]]);
    // An outline without a width does not show.
    spec["mark"] = json!({"type": "bar", "stroke": "black", "strokeWidth": 0});
    assert_eq!(edges(&spec).len(), 2);
}

#[test]
fn an_offset_and_a_color_are_independent() {
    let encoding = json!({"color": color(), "xOffset": detail()});
    let (p, q) = ("#4c78a8".to_owned(), "#f58518".to_owned());
    assert_eq!(
        bars(&svg(&chart(outlined(), encoding))),
        [
            ([18, 80, 55, 160], p.clone()),
            ([55, 120, 91, 160], q.clone()),
            ([55, 0, 91, 120], p.clone()),
            ([109, 160, 145, 200], p.clone()),
            ([145, 80, 182, 160], p),
            ([109, 80, 145, 160], q),
        ]
    );
    // The view gets room for the places of the offset: 20 pixels each, and a fifth of a step
    // around them.
    let mut steps = chart(json!("bar"), json!({"color": color(), "xOffset": detail()}));
    steps.as_object_mut().unwrap().remove("width");
    assert_eq!(edges(&steps)[0], [10, 80, 30, 160]);

    let turned = json!({
        "x": {"field": "v", "type": "quantitative"}, "y": {"field": "c", "type": "nominal"},
        "yOffset": detail()
    });
    assert_eq!(
        edges(&chart(outlined(), turned)),
        [
            [40, 18, 120, 55],
            [40, 55, 80, 91],
            [80, 55, 200, 91],
            [0, 109, 40, 145],
            [40, 145, 120, 182],
            [40, 109, 120, 145],
        ]
    );
}

#[test]
fn detail_divides_stacks_and_aggregates() {
    let split = json!({"color": color(), "detail": detail()});
    assert_eq!(
        edges(&chart(outlined(), split)),
        [
            [5, 0, 95, 57],
            [5, 143, 95, 171],
            [5, 57, 95, 143],
            [105, 171, 195, 200],
            [105, 57, 195, 114],
            [105, 114, 195, 171],
        ]
    );
    let sum = json!({"field": "v", "type": "quantitative", "aggregate": "sum"});
    let summed = json!({"y": sum, "detail": [detail()]});
    assert_eq!(
        edges(&chart(outlined(), summed)),
        [
            [5, 0, 95, 67],
            [5, 67, 95, 200],
            [105, 100, 195, 133],
            [105, 133, 195, 200],
        ]
    );
    let counted = json!({
        "x": {"field": "v", "type": "quantitative", "bin": {"step": 2}},
        "y": {"aggregate": "count"}, "detail": detail()
    });
    assert_eq!(edges(&chart(json!("bar"), counted)).len(), 4, "a histogram");
}

#[test]
fn any_field_orders_a_stack() {
    let order = json!({"field": "v", "type": "quantitative", "sort": "descending"});
    let encoding = json!({"color": color(), "order": order});
    assert_eq!(
        edges(&chart(outlined(), encoding)),
        [
            [5, 29, 95, 86],
            [5, 0, 95, 29],
            [5, 86, 95, 171],
            [105, 171, 195, 200],
            [105, 114, 195, 171],
            [105, 57, 195, 114],
        ]
    );
}

#[test]
fn numbers_fade_the_bars_and_order_them() {
    let opacity = json!({"field": "v", "type": "quantitative", "legend": null});
    let faded = svg(&chart(json!("bar"), json!({"opacity": opacity})));
    let tops: Vec<i64> = bars(&faded).iter().map(|(edges, _)| edges[1]).collect();
    assert_eq!(tops, [29, 0, 86, 171, 114, 57]);
    for opacity in ["0.3\"", "0.55\"", "0.8\""] {
        assert!(
            faded.contains(&format!("fill-opacity=\"{opacity}")),
            "{faded}"
        );
    }
    // So do bars over time.
    let month = json!({"field": "t", "type": "temporal", "timeUnit": "yearmonth"});
    let opacity = json!({"field": "w", "type": "quantitative", "legend": null});
    let mut spec = chart(json!("bar"), json!({"x": month, "opacity": opacity}));
    spec["data"]["values"] = json!([
        {"t": "2020-01-10T00:00:00Z", "v": 1, "w": 5}, {"t": "2020-01-12T00:00:00Z", "v": 3, "w": 1}
    ]);
    let tops: Vec<[i64; 2]> = edges(&spec)
        .iter()
        .map(|edges| [edges[1], edges[3]])
        .collect();
    assert_eq!(tops, [[150, 200], [0, 150]]);
    // Bars that are not drawn one by one name it.
    let sum = json!({"field": "v", "type": "quantitative", "aggregate": "sum"});
    let encoding = json!({"y": sum, "opacity": {"field": "v", "type": "quantitative"}});
    let spec = chart(json!("bar"), encoding);
    for strict in [true, false] {
        let error = vegalite::parse_value(spec.clone(), strict).unwrap_err();
        assert!(error.contains("encoding.opacity"), "{error}");
    }
}

#[test]
fn layers_share_the_places_of_an_offset() {
    let mut spec = chart(outlined(), json!({"color": color(), "xOffset": detail()}));
    let encoding = spec["encoding"].take();
    let object = spec.as_object_mut().unwrap();
    let mark = object.remove("mark").unwrap();
    object.remove("encoding");
    let above = json!({"mark": {"type": "bar", "color": "#123456"}, "encoding": {
        "x": encoding["x"], "y": {"field": "v", "type": "quantitative", "aggregate": "max"}
    }});
    object.insert(
        "layer".into(),
        json!([{"mark": mark, "encoding": encoding}, above]),
    );
    let drawn = bars(&svg(&spec));
    assert_eq!(drawn[0].0, [18, 80, 55, 160]);
    let (edges, _) = drawn.iter().find(|(_, fill)| fill == "#123456").unwrap();
    assert_eq!((edges[0], edges[2]), (18, 91));
}

/// Records of one category in three colors, which the scale lists the other way around.
fn listed(mark: Value, encoding: Value) -> Value {
    let mut spec = chart(mark, encoding);
    spec["data"]["values"] = json!([
        {"c": "a", "k": "p", "d": "n", "v": 1, "w": 3},
        {"c": "a", "k": "q", "d": "m", "v": 2, "w": null},
        {"c": "a", "k": "r", "d": "m", "v": 3, "w": 12},
        {"c": "a", "k": "r", "d": "n", "v": 4, "w": 5}
    ]);
    spec["encoding"]["y"]["scale"] = json!({"domain": [0, 10]});
    if spec["encoding"]["color"].is_null() {
        spec["encoding"]["color"] = color();
    }
    spec["encoding"]["color"]["scale"] = json!({"domain": ["r", "q", "p"]});
    spec
}

/// The top and the bottom of each bar.
fn heights(spec: &Value) -> Vec<[i64; 2]> {
    let edges = edges(spec);
    edges
        .into_iter()
        .map(|[_, top, _, low]| [top, low])
        .collect()
}

#[test]
fn listed_colors_order_a_stack_unless_an_order_or_an_offset_does() {
    // By the list from its last color, at the bottom.
    let plain = listed(json!("bar"), json!({"detail": detail()}));
    // An order replaces the list, and starts with its first color. Both give the same here.
    let order = json!({"field": "k", "type": "nominal"});
    let ordered = listed(
        json!("bar"),
        json!({"detail": detail(), "order": order.clone()}),
    );
    assert_eq!(
        heights(&ordered),
        [[180, 200], [140, 180], [80, 140], [0, 80]]
    );
    assert_eq!(heights(&plain), heights(&ordered));
    let outlined = listed(outlined(), json!({"order": order}));
    assert_eq!(heights(&outlined), heights(&ordered));

    // An offset without a sort takes the list, and leaves the stack in the order of the colors.
    let beside = |offset: Value| listed(json!("bar"), json!({"xOffset": offset}));
    let taken = heights(&beside(detail()));
    let mut sorted = detail();
    sorted["sort"] = json!("ascending");
    let kept = heights(&beside(sorted));
    // A null is no order.
    let mut null = beside(detail());
    null["encoding"]["order"] = json!(null);
    assert_eq!(edges(&null), edges(&beside(detail())));
    // A constant has no order to take.
    let constant = heights(&beside(json!({"datum": "u"})));
    assert_eq!(constant, heights(&plain));
    // p and the last r share a place, and so do q and the first r.
    assert_eq!(taken, [[100, 120], [100, 140], [140, 200], [120, 200]]);
    assert_eq!(kept, [[180, 200], [160, 200], [100, 160], [100, 180]]);
}

#[test]
fn colors_out_of_the_list_stack_as_in_the_data() {
    let mut spec = listed(outlined(), json!({}));
    spec["encoding"]["color"]["field"] = json!("d");
    assert_eq!(heights(&spec), [[180, 200], [140, 180], [80, 140], [0, 80]]);
}

#[test]
fn a_share_of_the_band_moves_a_group_by_the_whole_band() {
    let mark = json!({"type": "bar", "stroke": "#ff0000", "width": {"band": 0.5}});
    let encoding = json!({"xOffset": detail()});
    let sides: Vec<_> = edges(&chart(mark, encoding))
        .into_iter()
        .map(|[left, _, right, _]| [left, right])
        .collect();
    assert_eq!(
        sides,
        [
            [36, 55],
            [73, 91],
            [73, 91],
            [127, 145],
            [164, 182],
            [127, 145]
        ]
    );
}

#[test]
fn hidden_places_and_too_many_details_are_errors() {
    let error = |spec: &Value| vegalite::parse_value(spec.clone(), false).unwrap_err();
    let faded = json!({"field": "w", "type": "quantitative", "legend": null});
    let mut spec = listed(json!("bar"), json!({"opacity": faded}));
    let text = "encoding.opacity with missing values in field w is not supported yet";
    assert!(error(&spec).starts_with(text), "{}", error(&spec));
    // The same over time.
    let time = spec.clone();
    spec["encoding"]["x"] = json!({"field": "t", "type": "temporal", "timeUnit": "year"});
    for record in spec["data"]["values"].as_array_mut().unwrap() {
        record["t"] = json!("2024-02-03");
    }
    assert!(error(&spec).starts_with(text), "{}", error(&spec));
    let mut spec = time;
    // At the end of a stack, nothing is missing.
    spec["encoding"].as_object_mut().unwrap().remove("color");
    assert_eq!(heights(&spec).len(), 3);

    let details: Vec<_> = (0..3)
        .map(|index| json!({"field": format!("z{index}")}))
        .collect();
    let spec = chart(json!("bar"), json!({"detail": details}));
    let limits = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 17,
        ..Default::default()
    };
    let error = vegalite::parse_value_with_limits(spec, false, &limits).unwrap_err();
    assert!(error.contains("encoding.detail has 18 values"), "{error}");
}

#[test]
fn options_of_an_offset_are_named_and_internal_keys_do_nothing() {
    let mut offset = detail();
    offset["scale"] = json!({"paddingInner": 0.3});
    let spec = chart(json!("bar"), json!({"xOffset": offset, "color": color()}));
    let error = vegalite::parse_value(spec, false).unwrap_err();
    assert!(error.contains("encoding.xOffset.scale"), "{error}");

    let plain = chart(json!("bar"), json!({}));
    let mut foreign = plain.clone();
    foreign["encoding"]["y"]["\u{0}rows"] = json!(true);
    assert!(vegalite::parse_value(foreign.clone(), true).is_err());
    let draw = |spec: &Value| {
        let spec = vegalite::parse_value(spec.clone(), false).unwrap();
        let scene = layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap());
        render_svg(&scene.unwrap(), "sans-serif")
    };
    assert_eq!(draw(&foreign), draw(&plain));
}

#[test]
fn dates_order_a_stack_by_their_time() {
    let mut spec = chart(
        json!("bar"),
        json!({"order": {"field": "t", "type": "temporal"}}),
    );
    // The second is an hour earlier.
    spec["data"]["values"] = json!([
        {"c": "a", "v": 1, "t": "2019-12-31T23:00:00Z"},
        {"c": "a", "v": 3, "t": "2020-01-01T00:00:00+02:00"}
    ]);
    assert_eq!(heights(&spec), [[0, 50], [50, 200]]);
}

#[test]
fn no_record_with_a_value_leaves_an_empty_chart() {
    let mut spec = chart(json!("bar"), json!({}));
    spec["encoding"]["y"]["stack"] = json!(null);
    spec["data"]["values"] = json!([{"c": "a", "v": null}, {"c": "a", "v": null}]);
    // The axes stay, whatever would divide the bars.
    spec["encoding"]["x"]["axis"] = json!({"title": "categories"});
    let plain = svg(&spec);
    assert_eq!(bars(&plain), []);
    assert!(plain.contains(">categories</text>"));
    spec["encoding"]["detail"] = detail();
    spec["encoding"]["xOffset"] = detail();
    spec["encoding"]["order"] = json!({"field": "d"});
    assert_eq!(svg(&spec), plain);
    spec["data"]["values"] = json!([]);
    assert_eq!(svg(&spec), plain);
}

#[test]
fn colors_that_are_null_or_not_there_stack_as_in_the_data() {
    let mut spec = chart(outlined(), json!({"color": color()}));
    spec["data"]["values"] = json!([
        {"c": "a", "k": null, "v": 3},
        {"c": "a", "k": "r", "v": 4},
        {"c": "a", "v": 2},
        {"c": "a", "k": null, "v": 1}
    ]);
    assert_eq!(heights(&spec), [[60, 120], [120, 200], [20, 60], [0, 20]]);
}

#[test]
fn colors_that_are_dates_stack_by_their_time() {
    let color = json!({"field": "t", "type": "temporal", "legend": null});
    let mut spec = chart(outlined(), json!({"color": color}));
    // 2030 as a number stacks above 2020 as a text.
    spec["data"]["values"] = json!([
        {"c": "a", "v": 1, "t": 1_893_456_000_000_i64},
        {"c": "a", "v": 2, "t": "2020-01-01"},
        {"c": "a", "v": 1, "t": 1_893_456_000_000_i64}
    ]);
    assert_eq!(heights(&spec), [[150, 200], [0, 100], [100, 150]]);
}
