//! Bars on a time axis, and the order in which bars that lie over each other are painted.
//! Positions were compared with Vega 6.4 and Vega-Lite 6.5.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::InputLimits;
use fulgur_chart::layout::build_scene;
use fulgur_chart::scene::Prim;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

const BLUE: [u8; 3] = [0x4c, 0x78, 0xa8];
const ORANGE: [u8; 3] = [0xf5, 0x85, 0x18];

#[derive(Debug, Clone, Copy, PartialEq)]
struct Bar {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: [u8; 3],
}

fn collect(prims: &[Prim], bars: &mut Vec<Bar>, texts: &mut Vec<String>) {
    for prim in prims {
        match prim {
            Prim::Group { children, .. } => collect(children, bars, texts),
            Prim::Text { content, .. } => texts.push(content.clone()),
            Prim::StyledText(text) => texts.push(text.content.clone()),
            Prim::Rect {
                x, y, w, h, fill, ..
            } => bars.push(Bar {
                x: *x,
                y: *y,
                w: *w,
                h: *h,
                fill: [fill.r, fill.g, fill.b],
            }),
            _ => {}
        }
    }
}

/// Draw in strict mode, which the typed schema must agree with.
fn draw(spec: &Value) -> (Vec<Bar>, Vec<String>) {
    let mut spec = spec.clone();
    // Without an outline of the view, only bars are rectangles.
    spec["config"]["view"]["stroke"] = Value::Null;
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    let chart =
        vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}: {spec}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled font");
    let (mut bars, mut texts) = (Vec::new(), Vec::new());
    collect(&build_scene(&chart, &measurer).items, &mut bars, &mut texts);
    bars.retain(|bar| bar.fill != [255; 3]);
    (bars, texts)
}

fn bars(spec: &Value) -> Vec<Bar> {
    draw(spec).0
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

fn data() -> Value {
    json!({"values": [
        {"t": "2024-01-05", "v": 3, "g": "a", "n": 0},
        {"t": "2024-01-20", "v": 5, "g": "b", "n": 10},
        {"t": "2024-02-10", "v": 4, "g": "a", "n": 5},
        {"t": "2024-04-01", "v": 6, "g": "b", "n": 2}
    ]})
}

fn over(unit: &str, channels: Value) -> Value {
    let mut encoding = json!({
        "x": {"field": "t", "type": "temporal", "timeUnit": unit},
        "y": {"field": "v", "aggregate": "sum"}
    });
    for (name, definition) in channels.as_object().expect("channels") {
        encoding[name] = definition.clone();
    }
    json!({"data": data(), "mark": "bar", "encoding": encoding})
}

fn at_dates(channels: Value) -> Value {
    let mut spec = over("yearmonth", channels);
    spec["encoding"]["x"] = json!({"field": "t", "type": "temporal"});
    spec
}

#[test]
fn a_bar_over_a_unit_is_as_wide_as_the_unit() {
    let drawn = bars(&over("yearmonth", json!({})));
    assert_eq!(drawn.len(), 3);
    // January to April have 121 days on 300 px, less the pixel between bins.
    for (bar, days) in drawn.iter().zip([31.0, 29.0, 30.0]) {
        assert!(near(bar.w, 300.0 * days / 121.0 - 1.0), "{bar:?}");
    }
    // March has no bar but keeps its room.
    let gap = drawn[2].x - (drawn[1].x + drawn[1].w);
    assert!(near(gap, 300.0 * 31.0 / 121.0 + 1.0), "{gap}");
}

#[test]
fn a_bar_over_a_unit_can_lie() {
    let mut spec = over("yearmonth", json!({}));
    let encoding = &mut spec["encoding"];
    let (x, y) = (encoding["x"].take(), encoding["y"].take());
    encoding["x"] = y;
    encoding["y"] = x;
    let drawn = bars(&spec);
    let heights: Vec<f64> = drawn.iter().map(|bar| bar.h).collect();
    assert_eq!(drawn.len(), 3);
    for (height, days) in heights.iter().zip([31.0, 29.0, 30.0]) {
        assert!(near(*height, 300.0 * days / 121.0 - 1.0), "{heights:?}");
    }
}

#[test]
fn the_gap_and_the_size_of_unit_bars_can_be_set() {
    let mut spec = over("yearmonth", json!({}));
    spec["mark"] = json!({"type": "bar", "binSpacing": 0});
    assert!(near(bars(&spec)[0].w, 300.0 * 31.0 / 121.0));
    spec["mark"] = json!({"type": "bar", "size": 10});
    assert!(bars(&spec).iter().all(|bar| near(bar.w, 10.0)));
}

#[test]
fn a_bar_at_a_date_is_five_pixels_wide() {
    let drawn = bars(&at_dates(json!({})));
    assert_eq!(drawn.len(), 4);
    assert!(drawn.iter().all(|bar| near(bar.w, 5.0)), "{drawn:?}");
    // The scale leaves the outer bars room for their width: 5 px at each end.
    let span = drawn[3].x - drawn[0].x;
    assert!(near(span, 290.0), "{span}");
}

#[test]
fn a_bar_at_a_date_takes_the_colors_of_its_mark() {
    let mut spec = at_dates(json!({}));
    spec["config"] = json!({"bar": {"color": "red"}});
    assert!(bars(&spec).iter().all(|bar| bar.fill == [255, 0, 0]));
}

#[test]
fn records_of_a_unit_stand_on_each_other() {
    let mut spec = over("yearmonth", json!({}));
    spec["encoding"]["y"] = json!({"field": "v", "type": "quantitative"});
    let drawn = bars(&spec);
    assert_eq!(drawn.len(), 4);
    let january: Vec<&Bar> = drawn.iter().filter(|bar| near(bar.x, drawn[0].x)).collect();
    assert_eq!(january.len(), 2);
    let [first, second] = [january[0], january[1]];
    assert!(
        near(first.y, second.y + second.h) || near(second.y, first.y + first.h),
        "{january:?}"
    );
}

#[test]
fn colors_split_unit_bars_into_stacks() {
    let color = json!({"color": {"field": "g"}});
    let drawn = bars(&over("yearmonth", color));
    let january: Vec<&Bar> = drawn
        .iter()
        .filter(|bar| near(bar.x, drawn[0].x) && bar.w > 20.0)
        .collect();
    let part = |fill: [u8; 3]| {
        let mut parts = january.iter().filter(|bar| bar.fill == fill);
        *parts.next().expect("part")
    };
    let (blue, orange) = (part(BLUE), part(ORANGE));
    // The first color ends on top.
    assert!(near(blue.y + blue.h, orange.y), "{january:?}");
}

#[test]
fn an_order_turns_the_stack_around() {
    let channels = json!({
        "color": {"field": "g"},
        "order": {"field": "g", "sort": "ascending"}
    });
    let drawn = bars(&over("yearmonth", channels));
    let part = |fill: [u8; 3]| {
        let mut parts = drawn.iter().filter(|bar| bar.fill == fill && bar.w > 20.0);
        *parts.next().expect("part")
    };
    let (blue, orange) = (part(BLUE), part(ORANGE));
    assert!(near(orange.y + orange.h, blue.y), "{drawn:?}");
}

#[test]
fn an_offset_puts_unit_bars_side_by_side() {
    let channels = json!({"color": {"field": "g"}, "xOffset": {"field": "g"}});
    let drawn: Vec<Bar> = bars(&over("yearmonth", channels))
        .into_iter()
        .filter(|bar| bar.w > 20.0)
        .collect();
    assert_eq!(drawn.len(), 4);
    let [blue, orange] = [BLUE, ORANGE].map(|fill| {
        let mut parts = drawn.iter().filter(|bar| bar.fill == fill);
        *parts.next().expect("part")
    });
    assert!(blue.x + blue.w <= orange.x + 0.05, "{drawn:?}");
    assert!(near(blue.y + blue.h, orange.y + orange.h));
}

#[test]
fn numbers_color_bars_over_units_and_bins() {
    let channels = json!({"color": {"field": "n", "type": "quantitative"}});
    let (drawn, texts) = draw(&over("yearmonth", channels.clone()));
    let mut fills: Vec<[u8; 3]> = drawn.iter().map(|bar| bar.fill).collect();
    fills.sort_unstable();
    fills.dedup();
    assert!(fills.len() >= 4, "{fills:?}");
    assert!(texts.contains(&"n".to_string()), "{texts:?}");

    let mut spec = over("yearmonth", channels);
    spec["encoding"]["x"] = json!({"field": "v", "bin": true});
    spec["encoding"]["y"] = json!({"aggregate": "count"});
    assert!(bars(&spec).len() >= 4);
}

#[test]
fn a_band_position_moves_unit_bars() {
    let mut spec = over("yearmonth", json!({}));
    let expected = bars(&spec);
    spec["encoding"]["x"]["bandPosition"] = json!(0.5);
    assert_eq!(bars(&spec), expected);

    // From the middle of December to the middle of April: 121.5 days.
    spec["encoding"]["x"]["bandPosition"] = json!(0);
    let (drawn, texts) = draw(&spec);
    for (bar, days) in drawn.iter().zip([31.0, 30.0, 30.5]) {
        assert!(near(bar.w, 300.0 * days / 121.5 - 1.0), "{drawn:?}");
    }
    assert_eq!(drawn.len(), 3);
    assert!(texts.contains(&"t (year-month)".to_string()), "{texts:?}");

    // A layer that keeps the starts of the units shares the title.
    let mut layers = json!({"data": data(), "layer": [spec.clone(), spec.clone()]});
    layers["layer"][1]["mark"] = json!("point");
    layers["layer"][1]["encoding"]["x"]
        .as_object_mut()
        .unwrap()
        .remove("bandPosition");
    assert!(draw(&layers).1.contains(&"t (year-month)".to_string()));

    spec["encoding"]["x"]["bandPosition"] = json!(2);
    let error = vegalite::parse(&spec.to_string(), false).unwrap_err();
    assert!(error.contains("encoding.x.bandPosition"), "{error}");
}

#[test]
fn unit_bars_share_their_time_scale_with_a_line() {
    let mut spec = over("yearmonth", json!({}));
    let alone = bars(&spec);
    let encoding = spec["encoding"].take();
    let layers = json!({
        "data": data(),
        "encoding": encoding,
        "layer": [{"mark": "bar"}, {"mark": "line"}]
    });
    assert_eq!(bars(&layers), alone);
}

#[test]
fn a_field_takes_its_type_from_its_scale() {
    let spec = |kind: Value| {
        let mut x = json!({"field": "n", "scale": {"type": "linear"}});
        if !kind.is_null() {
            x["type"] = kind;
        }
        json!({"data": data(), "mark": "point", "encoding": {
            "x": x, "y": {"field": "v", "type": "quantitative"}
        }})
    };
    let labels = |spec: &Value| draw(spec).1;
    assert_eq!(
        labels(&spec(Value::Null)),
        labels(&spec("quantitative".into()))
    );
}

/// Two bars in one place, the higher one first in the data.
fn overlaid(stack: Value, turned: bool) -> Vec<[u8; 3]> {
    let (c, v) = if turned { ("y", "x") } else { ("x", "y") };
    let spec = json!({
        "data": {"values": [
            {"c": "A", "g": "b", "v": 9}, {"c": "A", "g": "a", "v": 4},
            {"c": "B", "g": "a", "v": 4}, {"c": "B", "g": "b", "v": 9}
        ]},
        "mark": "bar",
        "encoding": {
            c: {"field": "c"},
            v: {"field": "v", "type": "quantitative", "stack": stack},
            "color": {"field": "g"}
        }
    });
    let wide = |bar: &Bar| bar.w > 12.0 && bar.h > 12.0;
    let drawn = bars(&spec).into_iter().filter(wide);
    drawn.map(|bar| bar.fill).collect()
}

#[test]
fn bars_over_each_other_are_painted_in_the_order_of_the_data() {
    for turned in [false, true] {
        for stack in [Value::Null, json!(false)] {
            assert_eq!(
                overlaid(stack, turned),
                [ORANGE, BLUE, BLUE, ORANGE],
                "turned: {turned}"
            );
        }
    }
}

#[test]
fn overlaid_bars_keep_their_order_on_a_shared_axis() {
    let spec = json!({
        "data": {"values": [
            {"c": "B", "g": "b", "v": 9, "f": 1}, {"c": "B", "g": "a", "v": 4, "f": 1},
            {"c": "A", "g": "a", "v": 4, "f": 2}, {"c": "A", "g": "b", "v": 9, "f": 2}
        ]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "c"},
            "y": {"field": "v", "type": "quantitative", "stack": null},
            "color": {"field": "g"},
            "column": {"field": "f"}
        }
    });
    let wide = |bar: &Bar| bar.w > 12.0 && bar.h > 12.0;
    let fills = bars(&spec).into_iter().filter(wide).map(|bar| bar.fill);
    assert_eq!(fills.collect::<Vec<_>>(), [ORANGE, BLUE, BLUE, ORANGE]);
}

#[test]
fn an_order_decides_which_bar_lies_on_top() {
    let spec = |x: Value, sort: &str| {
        json!({
            "data": {"values": [
                {"c": "2024-01-01", "g": "b", "v": 9}, {"c": "2024-01-01", "g": "a", "v": 4},
                {"c": "2024-02-01", "g": "a", "v": 4}, {"c": "2024-02-01", "g": "b", "v": 9}
            ]},
            "mark": "bar",
            "encoding": {
                "x": x,
                "y": {"field": "v", "type": "quantitative", "stack": null},
                "color": {"field": "g"},
                "order": {"field": "g", "sort": sort}
            }
        })
    };
    for x in [
        json!({"field": "c", "type": "nominal"}),
        json!({"field": "c", "type": "temporal", "timeUnit": "yearmonth"}),
    ] {
        for (sort, order) in [
            ("ascending", [BLUE, BLUE, ORANGE, ORANGE]),
            ("descending", [ORANGE, ORANGE, BLUE, BLUE]),
        ] {
            // The symbols of the legend are smaller.
            let drawn = bars(&spec(x.clone(), sort)).into_iter();
            let fills = drawn.filter(|bar| bar.h > 50.0);
            let fills: Vec<_> = fills.map(|bar| bar.fill).collect();
            assert_eq!(fills, order, "{x} {sort}");
        }
    }
}

#[test]
fn an_order_names_the_source_of_a_color_over_time_units() {
    let color = json!({"field": "t", "type": "ordinal", "timeUnit": "date"});
    let stacks = |sort: &str| {
        let order = json!({"field": "t", "sort": sort});
        bars(&over("yearmonth", json!({"color": color, "order": order})))
    };
    // January holds two dates, the lower one of which is the first in the order.
    let top = |bars: Vec<Bar>, fill: [u8; 3]| {
        let found = bars
            .into_iter()
            .find(|bar| bar.fill == fill && bar.h > 20.0);
        found.expect("a bar of that color").y
    };
    let first = bars(&over("yearmonth", json!({"color": color})))[0].fill;
    assert_ne!(
        top(stacks("ascending"), first),
        top(stacks("descending"), first)
    );
}

#[test]
fn facets_and_layers_share_the_places_in_a_unit() {
    let mut spec = over("yearmonth", json!({"xOffset": {"field": "g"}}));
    let expected = bars(&spec)[0].w;
    // The first part has one group only.
    spec["data"] = json!({"values": [
        {"t": "2024-01-05", "v": 3, "g": "a", "f": 1}, {"t": "2024-04-05", "v": 3, "g": "a", "f": 1},
        {"t": "2024-01-05", "v": 3, "g": "a", "f": 2}, {"t": "2024-04-05", "v": 3, "g": "b", "f": 2}
    ]});
    let whole = bars(&spec);
    assert!(near(whole[0].w, expected), "{whole:?}");
    spec["encoding"]["column"] = json!({"field": "f"});
    let parts = bars(&spec);
    assert_eq!(parts.len(), 4);
    assert!(near(parts[0].w, expected), "{parts:?}");
}

#[test]
fn unknown_keys_are_errors_in_strict_mode_only() {
    let y = json!({"field": "v", "type": "quantitative"});
    let plain = over("yearmonth", json!({"y": y}));
    let expected = bars(&plain);
    let mut spec = plain.clone();
    spec["name"] = json!("n");
    spec["mark"] = json!({"type": "bar", "cursor": "pointer", "aria": false});
    spec["encoding"]["detail"] = json!({"field": "g"});
    spec["encoding"]["x"]["sort"] = json!("-y");
    spec["config"] = json!({"font": "Arial", "view": {"stroke": null}});
    assert!(vegalite::parse(&spec.to_string(), true).is_err());
    let chart = vegalite::parse(&spec.to_string(), false).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let (mut drawn, mut texts) = (Vec::new(), Vec::new());
    collect(
        &build_scene(&chart, &measurer).items,
        &mut drawn,
        &mut texts,
    );
    drawn.retain(|bar| bar.fill == BLUE);
    assert_eq!(drawn, expected);

    let mut spec = plain;
    spec["encoding"]["opacity"] = json!({"field": "v", "type": "quantitative"});
    for strict in [true, false] {
        let error = vegalite::parse(&spec.to_string(), strict).unwrap_err();
        assert!(error.contains("encoding.opacity"), "{error}");
    }
}

#[test]
fn a_time_axis_without_dates_is_empty() {
    for values in [json!([]), json!([{"t": null, "v": 3, "g": "a"}])] {
        let mut spec = over("yearmonth", json!({}));
        spec["data"] = json!({"values": values});
        assert!(bars(&spec).is_empty());
    }
}

#[test]
fn the_configured_padding_replaces_that_of_dates() {
    let mut spec = json!({
        "data": data(), "mark": "bar",
        "encoding": {"x": {"field": "t", "type": "temporal"}, "y": {"field": "v", "type": "quantitative"}}
    });
    let first = bars(&spec)[0];
    spec["config"] = json!({"scale": {"continuousPadding": 20}});
    assert!(near(bars(&spec)[0].x, first.x + 15.0));
}

#[test]
fn offsets_at_plain_dates_do_not_split_aggregates() {
    let spec = |offset: Value| {
        json!({
            "data": {"values": [
                {"t": "2024-01-05", "g": "a", "v": 4}, {"t": "2024-01-05", "g": "b", "v": 8},
                {"t": "2024-03-05", "g": "a", "v": 6}
            ]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "t", "type": "temporal"},
                "y": {"field": "v", "aggregate": "mean"},
                "xOffset": offset
            }
        })
    };
    let drawn = bars(&spec(json!({"field": "g"})));
    assert_eq!(drawn, bars(&spec(Value::Null)));
    assert_eq!(drawn.len(), 2);
    assert!(near(drawn[0].h, drawn[1].h));
    // An offset in pixels would move the bars: it is not left out silently.
    assert!(vegalite::parse(&spec(json!({"value": 8})).to_string(), false).is_err());
}

#[test]
fn an_empty_layer_of_bars_keeps_the_axes_of_the_others() {
    let encoding = json!({
        "x": {"field": "t", "type": "temporal"}, "y": {"field": "v", "type": "quantitative"}
    });
    let spec = json!({"data": data(), "encoding": encoding, "layer": [
        {"mark": "bar", "transform": [{"filter": "datum.v > 100"}]}, {"mark": "line"}
    ]});
    let texts = draw(&spec).1;
    assert!(
        texts.contains(&"t".to_string()) && texts.contains(&"6".to_string()),
        "{texts:?}"
    );
}

#[test]
fn many_shifts_of_one_table_stay_within_the_limits() {
    let rows: Vec<Value> = (0..50)
        .map(|v| json!({"t": "2024-01-05", "v": v}))
        .collect();
    let layer = |index: usize| {
        json!({"mark": "bar", "encoding": {
            "x": {"field": "t", "type": "temporal", "timeUnit": "yearmonth",
                  "bandPosition": index as f64 / 100.0},
            "y": {"field": "v", "type": "quantitative"}
        }})
    };
    let layers: Vec<Value> = (0..20).map(layer).collect();
    let spec = json!({"data": {"values": rows}, "layer": layers});
    assert!(vegalite::parse(&spec.to_string(), false).is_ok());
    let limits = InputLimits {
        max_total_data_points: 900,
        ..InputLimits::default()
    };
    let error = vegalite::parse_with_limits(&spec.to_string(), false, &limits).unwrap_err();
    assert!(error.contains("ends of the time units"), "{error}");
}
