//! Bars and rules whose looks and ends are aggregates. The numbers are those of Vega.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn svg(spec: &Value) -> String {
    let chart = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_value(spec.clone()).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    render_svg(&layout::build_scene(&chart, &measurer), "Noto Sans")
}

fn bars(encoding: Value) -> Value {
    json!({
        "data": {"values": [
            {"c": "A", "g": "x", "a": 2, "b": 8, "v": 10},
            {"c": "A", "g": "y", "a": 4, "b": 9, "v": 30},
            {"c": "B", "g": "x", "a": 5, "b": 6, "v": 50},
            {"c": "B", "g": "y", "a": 3, "b": 7, "v": 90},
            {"c": "C", "g": "x", "a": 1, "b": 4, "v": null}
        ]},
        "mark": "bar",
        "encoding": encoding,
    })
}

fn category() -> Value {
    json!({"field": "c", "type": "nominal"})
}

fn number(op: &str, field: &str) -> Value {
    json!({"aggregate": op, "field": field, "type": "quantitative"})
}

fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let start = format!(" {name}=\"");
    element.split(&start).nth(1)?.split('"').next()
}

/// The length and the paint of each bar.
fn lengths(svg: &str, side: &str) -> Vec<(f64, String)> {
    svg.split("<rect")
        .skip(2)
        .map(|rect| rect.split('>').next().unwrap())
        .filter(|rect| !attribute(rect, "fill").unwrap().starts_with("url"))
        .map(|rect| {
            let length: f64 = attribute(rect, side).unwrap().parse().unwrap();
            let paint = attribute(rect, "fill").unwrap();
            (length, paint.to_owned())
        })
        .collect()
}

fn assert_bars(actual: &[(f64, String)], expected: &[(f64, &str)]) {
    assert!(
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| (actual.0 - expected.0).abs() < 0.011
                    && actual.1 == expected.1),
        "{actual:?} {expected:?}"
    );
}

#[test]
fn an_aggregate_colors_whole_bars() {
    for channel in ["color", "fill"] {
        let mut encoding = json!({"x": category(), "y": number("sum", "a")});
        encoding[channel] = number("mean", "v");
        let drawn = svg(&bars(encoding));
        // No number colors the last bar.
        let expected = [(225.0, "#cfe1f2"), (300.0, "#0a4a90")];
        assert_bars(&lengths(&drawn, "height"), &expected);
        assert!(drawn.contains(">Mean of v<"));
    }
}

#[test]
fn an_aggregate_fades_bars() {
    let count = json!({"aggregate": "count"});
    let encoding = json!({"x": category(), "y": number("sum", "a"), "opacity": count});
    let drawn = svg(&bars(encoding));
    let opacities: Vec<&str> = drawn
        .split("<rect")
        .skip(2)
        .filter_map(|rect| attribute(rect.split('>').next().unwrap(), "fill-opacity"))
        .collect();
    assert_eq!(opacities, ["0.8", "0.8", "0.3"]);
}

#[test]
fn bars_without_an_aggregate_of_their_own_stand_over_each_other() {
    let expected = [
        (120.0, "#cfe1f2"),
        (240.0, "#9cc8e2"),
        (300.0, "#5ba3cf"),
        (180.0, "#0a4a90"),
    ];
    let value = json!({"field": "a", "type": "quantitative"});
    for (across, along, side) in [("x", "y", "height"), ("y", "x", "width")] {
        // There is nothing to stack by, whatever `stack` says.
        for stack in [None, Some("zero"), Some("normalize")] {
            let mut encoding = json!({"fill": number("max", "v")});
            encoding[across] = category();
            encoding[along] = value.clone();
            if let Some(stack) = stack {
                encoding[along]["stack"] = json!(stack);
            }
            let drawn = svg(&bars(encoding));
            assert_bars(&lengths(&drawn, side), &expected);
            assert_eq!(drawn.contains(">500%<"), stack == Some("normalize"));
        }
    }
}

#[test]
fn the_color_takes_no_part_in_the_stack() {
    let name = json!({"field": "g", "type": "nominal"});
    let encoding = |channel: &str| {
        let mut encoding =
            json!({"x": category(), "y": number("sum", "a"), "color": number("max", "b")});
        encoding[channel] = name.clone();
        encoding
    };
    let colors = ["#206fb2", "#0a4a90", "#74b2d7", "#4592c6", "#cfe1f2"];
    let heights =
        |numbers: [f64; 5]| -> Vec<(f64, &str)> { numbers.into_iter().zip(colors).collect() };
    let stacked = svg(&bars(encoding("detail")));
    let expected = heights([75.0, 150.0, 187.5, 112.5, 37.5]);
    assert_bars(&lengths(&stacked, "height"), &expected);
    let beside = svg(&bars(encoding("xOffset")));
    let expected = heights([120.0, 240.0, 300.0, 180.0, 60.0]);
    assert_bars(&lengths(&beside, "height"), &expected);
}

#[test]
fn either_end_of_a_bar_may_be_an_aggregate() {
    let end = json!({"field": "b", "aggregate": "max"});
    for (across, along, until, side) in [("x", "y", "y2", "height"), ("y", "x", "x2", "width")] {
        let view = |start: Value, end: Value| {
            let mut encoding = json!({});
            encoding[across] = category();
            encoding[along] = start;
            encoding[until] = end;
            encoding
        };
        let scaled = |units: &[f64], colors: &[&'static str]| -> Vec<(f64, &'static str)> {
            let units = units.iter().map(|unit| unit * 300.0 / 9.0);
            units.zip(colors.iter().copied()).collect()
        };
        let mut both = view(number("min", "a"), end.clone());
        both["color"] = number("max", "v");
        let expected = scaled(&[7.0, 4.0], &["#cfe1f2", "#0a4a90"]);
        assert_bars(&lengths(&svg(&bars(both)), side), &expected);
        // An end without an aggregate tells the bars apart.
        let one = view(number("min", "a"), json!({"field": "b"}));
        let expected = scaled(&[6.0, 5.0, 1.0, 4.0, 3.0], &["#4c78a8"; 5]);
        assert_bars(&lengths(&svg(&bars(one)), side), &expected);
        let other = view(json!({"field": "a", "type": "quantitative"}), end.clone());
        assert_bars(&lengths(&svg(&bars(other)), side), &expected);
    }
}

#[test]
fn an_aggregate_colors_rules() {
    let mut spec = bars(json!({
        "x": category(),
        "y": number("min", "a"),
        "y2": {"field": "b", "aggregate": "max"},
        "color": number("max", "b"),
    }));
    spec["mark"] = json!("rule");
    let drawn = svg(&spec);
    let strokes: Vec<&str> = ["#0a4a90", "#4592c6", "#cfe1f2"]
        .into_iter()
        .filter(|color| drawn.contains(&format!("stroke=\"{color}\"")))
        .collect();
    assert_eq!(strokes.len(), 3, "{drawn}");
}

#[test]
fn a_missing_look_inside_a_stack_is_an_error() {
    let mut spec = bars(json!({
        "x": category(),
        "y": number("sum", "a"),
        "color": number("max", "v"),
        "detail": {"field": "g", "type": "nominal"},
    }));
    let error = vegalite::parse(&spec.to_string(), true).unwrap_err();
    assert!(
        error.starts_with("encoding.color with missing values in field max_v is not supported"),
        "{error}"
    );
    spec["encoding"]["y"]["stack"] = Value::Null;
    svg(&spec);
}

#[test]
fn the_only_number_of_a_scale_has_six_digits() {
    let mut spec =
        bars(json!({"x": category(), "opacity": {"field": "n", "type": "quantitative"}}));
    spec["mark"] = json!("point");
    for row in spec["data"]["values"].as_array_mut().unwrap() {
        row["n"] = json!(7);
    }
    assert!(svg(&spec).contains(">7.000000<"));
    spec["encoding"]["opacity"]["legend"] = json!({"format": ".1f"});
    assert!(svg(&spec).contains(">7.0<"));
}

/// Bars over the months of some dates.
fn months(mut encoding: Value) -> Value {
    encoding["x"] = json!({"field": "t", "type": "temporal", "timeUnit": "month"});
    json!({
        "data": {"values": [
            {"t": "2024-01-01", "a": 2, "v": 1},
            {"t": "2024-01-15", "a": 4, "v": 3},
            {"t": "2024-02-10", "a": 3, "v": 5}
        ]},
        "mark": "bar",
        "encoding": encoding,
    })
}

#[test]
fn the_values_of_a_month_stand_over_each_other() {
    for channel in ["color", "opacity", "fillOpacity"] {
        for stack in [None, Some("zero")] {
            let mut encoding = json!({"y": {"field": "a", "type": "quantitative"}});
            encoding[channel] = number("mean", "v");
            if let Some(stack) = stack {
                encoding["y"]["stack"] = json!(stack);
            }
            let heights: Vec<f64> = lengths(&svg(&months(encoding)), "height")
                .into_iter()
                .map(|(height, _)| height)
                .collect();
            assert_eq!(heights, [150.0, 300.0, 225.0], "{channel} {stack:?}");
        }
    }
}

#[test]
fn types_are_those_of_aggregates_by_default() {
    let untyped = |op: &str, field: &str| json!({"aggregate": op, "field": field});
    // The last bar has no color, and no part in the scales.
    let encoding = json!({"x": category(), "y": untyped("sum", "b"), "color": untyped("max", "v")});
    let expected = [(283.33, "#cfe1f2"), (216.67, "#0a4a90")];
    assert_bars(&lengths(&svg(&bars(encoding.clone())), "height"), &expected);
    let mut spec = bars(encoding);
    spec["encoding"]["detail"] = json!({"field": "g", "type": "nominal"});
    let error = vegalite::parse(&spec.to_string(), true).unwrap_err();
    assert!(error.contains("missing values in field max_v"), "{error}");
    spec["encoding"].as_object_mut().unwrap().remove("detail");
    // Categories in an order of their own keep the place of a bar without a color.
    spec["encoding"]["x"]["sort"] = json!("descending");
    let error = vegalite::parse(&spec.to_string(), true).unwrap_err();
    assert!(error.contains("missing values in field max_v"), "{error}");
}

#[test]
fn opacities_reach_bars_over_fields_without_a_type() {
    let count = json!({"aggregate": "count"});
    let mut spec = bars(json!({"x": {"field": "c"}, "y": number("sum", "a"), "opacity": count}));
    assert!(svg(&spec).contains(">Count of Records<"));
    spec["encoding"]["x"] = json!({"field": "b", "type": "quantitative"});
    for strict in [false, true] {
        let error = vegalite::parse(&spec.to_string(), strict).unwrap_err();
        assert!(error.starts_with("encoding.opacity from data"), "{error}");
    }
    spec["encoding"]["color"] = number("mean", "v");
    spec["encoding"].as_object_mut().unwrap().remove("opacity");
    for strict in [false, true] {
        let error = vegalite::parse(&spec.to_string(), strict).unwrap_err();
        assert!(error.starts_with("encoding.color.aggregate"), "{error}");
    }
}

#[test]
fn an_end_from_the_data_does_not_rank_the_categories() {
    let mut spec = bars(json!({
        "x": {"field": "c", "type": "nominal", "sort": "-y"},
        "y": number("sum", "a"),
        "y2": {"field": "b"},
    }));
    // Sums of 6, 8 and 1, in two parts for the first two.
    for mark in ["bar", "rule"] {
        spec["mark"] = json!(mark);
        let drawn = svg(&spec);
        let place = |name: &str| drawn.find(&format!(">{name}<")).unwrap();
        assert!(place("B") < place("A") && place("A") < place("C"), "{mark}");
    }
}

#[test]
fn the_orientation_of_a_lone_bar_fits_its_ends() {
    let mut spec = bars(json!({
        "y": number("min", "a"),
        "y2": {"aggregate": "max", "field": "b"},
    }));
    spec["mark"] = json!({"type": "bar", "orient": "vertical"});
    svg(&spec);
    spec["mark"]["orient"] = json!("horizontal");
    let error = vegalite::parse(&spec.to_string(), true).unwrap_err();
    assert!(error.contains("mark.orient"), "{error}");
}

#[test]
fn the_values_tell_where_bars_without_types_lie() {
    let spec = bars(json!({
        "x": {"field": "a"},
        "y": {"field": "c"},
        "color": number("mean", "v"),
    }));
    let widths = lengths(&svg(&spec), "width");
    let colors: Vec<&str> = widths.iter().map(|(_, color)| color.as_str()).collect();
    assert_eq!(colors, ["#cfe1f2", "#9cc8e2", "#5ba3cf", "#0a4a90"]);
    assert!((widths[0].0 * 2.5 - widths[2].0).abs() < 0.03, "{widths:?}");
}

#[test]
fn grouped_bars_without_types_may_lie() {
    for (category, number, offset) in [("x", "y", "xOffset"), ("y", "x", "yOffset")] {
        let drawn = |category_type: Option<&str>, number_type: Option<&str>| {
            let mut encoding = json!({"color": self::number("mean", "v")});
            encoding[category] = json!({"field": "c"});
            encoding[number] = json!({"field": "a"});
            encoding[offset] = json!({"field": "g"});
            for (channel, kind) in [(category, category_type), (number, number_type)] {
                if let Some(kind) = kind {
                    encoding[channel]["type"] = json!(kind);
                }
            }
            lengths(
                &svg(&bars(encoding)),
                if number == "x" { "width" } else { "height" },
            )
        };
        let typed = drawn(Some("nominal"), Some("quantitative"));
        assert_eq!(typed.len(), 4, "{typed:?}");
        assert_eq!(typed, drawn(None, Some("quantitative")));
        // The plot has another default size when the numbers have no type.
        let paints = |bars: Vec<(f64, String)>| bars.into_iter().map(|bar| bar.1);
        for category_type in [Some("nominal"), None] {
            let untyped = drawn(category_type, None);
            assert!(paints(typed.clone()).eq(paints(untyped)));
        }
    }
}

#[test]
fn whole_categories_rank_grouped_bars() {
    for (category, number, offset) in [("x", "y", "xOffset"), ("y", "x", "yOffset")] {
        let mut encoding = json!({});
        encoding[category] = json!({"field": "c", "type": "nominal", "sort": format!("-{number}")});
        encoding[number] = self::number("mean", "a");
        encoding[offset] = json!({"field": "g", "type": "nominal"});
        let spec = json!({
            "data": {"values": [
                {"c": "First", "g": "x", "a": 14}, {"c": "First", "g": "y", "a": 11},
                {"c": "Second", "g": "x", "a": 20}
            ]},
            "mark": "bar",
            "encoding": encoding,
        });
        let drawn = svg(&spec);
        // 20 against (14 + 11) / 2, not against their sum.
        assert!(
            drawn.find(">Second<").unwrap() < drawn.find(">First<").unwrap(),
            "{drawn}"
        );
    }
}
