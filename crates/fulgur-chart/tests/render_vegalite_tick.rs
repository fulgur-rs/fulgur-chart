#![cfg(feature = "vegalite")]

use crate::support;

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::Color;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

fn red_ticks(scene: &Scene) -> Vec<(f64, f64, f64, f64)> {
    scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Rect { x, y, w, h, fill }
                if *fill
                    == (Color {
                        r: 255,
                        g: 0,
                        b: 0,
                        a: 1.0,
                    }) =>
            {
                Some((*x, *y, *w, *h))
            }
            _ => None,
        })
        .collect()
}

fn rects(scene: &Scene) -> Vec<(f64, f64, f64, f64, Color)> {
    scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Rect { x, y, w, h, fill }
                if (*w - scene.width).abs() > f64::EPSILON
                    || (*h - scene.height).abs() > f64::EPSILON =>
            {
                Some((*x, *y, *w, *h, *fill))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn horizontal_tick_strip_plot_renders_one_sized_mark_per_record() {
    let spec = vegalite::parse(
        r##"{
          "width":240,"height":180,
          "mark":{"type":"tick","orient":"horizontal","size":12,"color":"red","opacity":1},
          "data":{"values":[{"value":2,"group":"A"},{"value":8,"group":"B"}]},
          "encoding":{
            "x":{"field":"value","type":"quantitative"},
            "y":{"field":"group","type":"nominal"}
          }
        }"##,
        true,
    )
    .expect("tick strip plot should parse");
    let scene = support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("tick strip plot should render");
    let ticks = red_ticks(&scene);

    assert_eq!(ticks.len(), 2);
    assert!(ticks.iter().all(|tick| tick.2 == 12.0 && tick.3 == 1.0));
    assert_ne!(
        ticks[0].0, ticks[1].0,
        "quantitative positions should map to x"
    );
    assert_ne!(ticks[0].1, ticks[1].1, "categorical groups should map to y");
}

#[test]
fn vertical_ticks_use_y_for_length_and_x_for_thickness() {
    let spec = vegalite::parse(
        r##"{
          "width":240,"height":180,
          "config":{"tick":{"thickness":2}},
          "mark":{"type":"tick","orient":"vertical","size":10,"color":"red","opacity":1},
          "data":{"values":[{"value":2,"group":"A"},{"value":8,"group":"B"}]},
          "encoding":{
            "x":{"field":"group","type":"nominal"},
            "y":{"field":"value","type":"quantitative"}
          }
        }"##,
        true,
    )
    .expect("vertical tick strip plot should parse");
    let scene = support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("vertical tick strip plot should render");
    let ticks = red_ticks(&scene);

    assert_eq!(ticks.len(), 2);
    assert!(ticks.iter().all(|tick| tick.2 == 2.0 && tick.3 == 10.0));
    assert_ne!(
        ticks[0].0, ticks[1].0,
        "categorical positions should map to x"
    );
    assert_ne!(
        ticks[0].1, ticks[1].1,
        "quantitative positions should map to y"
    );
}

#[test]
fn omitted_orthogonal_position_centers_x_only_and_y_only_ticks() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for (json, use_x_axis) in [
        (
            r##"{"width":240,"height":180,"mark":{"type":"tick","size":6,"color":"red","opacity":1},"data":{"values":[{"x":2},{"x":8}]},"encoding":{"x":{"field":"x","type":"quantitative"}}}"##,
            true,
        ),
        (
            r##"{"width":240,"height":180,"mark":{"type":"tick","orient":"vertical","size":6,"color":"red","opacity":1},"data":{"values":[{"y":2},{"y":8}]},"encoding":{"y":{"field":"y","type":"quantitative"}}}"##,
            false,
        ),
    ] {
        let spec = vegalite::parse(json, true).expect("one-axis tick should parse");
        let scene = support::build_chart(&spec, &measurer).expect("one-axis tick renders");
        let ticks = red_ticks(&scene);
        assert_eq!(ticks.len(), 2);
        if use_x_axis {
            let plot_mid_y = scene
                .items
                .iter()
                .find_map(|item| match item {
                    Prim::Line { x1, x2, y1, y2, .. }
                        if (x1 - x2).abs() < f64::EPSILON && (y2 - y1).abs() > 1.0 =>
                    {
                        Some((y1 + y2) / 2.0)
                    }
                    _ => None,
                })
                .expect("x axis grid line defines the plot's vertical midpoint");
            assert!(
                ticks
                    .iter()
                    .all(|tick| (tick.1 + tick.3 / 2.0 - plot_mid_y).abs() < 1e-6)
            );
        } else {
            let plot_mid_x = scene
                .items
                .iter()
                .find_map(|item| match item {
                    Prim::Line { x1, x2, y1, y2, .. }
                        if (y1 - y2).abs() < f64::EPSILON && (x2 - x1).abs() > 1.0 =>
                    {
                        Some((x1 + x2) / 2.0)
                    }
                    _ => None,
                })
                .expect("y axis grid line defines the plot's horizontal midpoint");
            assert!(
                ticks
                    .iter()
                    .all(|tick| (tick.0 + tick.2 / 2.0 - plot_mid_x).abs() < 1e-6)
            );
        }
    }
}

/// Sizes of the red ticks of `mark` over `encoding` in a 240x180 view.
fn default_tick_sizes(mark: &str, encoding: &str) -> Vec<(f64, f64)> {
    let json = format!(
        r##"{{"width":240,"height":180,"config":{{"tick":{{"bandSize":8,"thickness":2}}}},
            "mark":{{"type":"tick","color":"red","opacity":1{mark}}},
            "data":{{"values":[
                {{"q":2,"n":"A","t":"2024-01-01"}},{{"q":8,"n":"B","t":"2024-01-05"}}]}},
            "encoding":{{{encoding}}}}}"##
    );
    let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    let scene = support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .unwrap_or_else(|error| panic!("{json}: {error}"));
    red_ticks(&scene)
        .into_iter()
        .map(|(_, _, w, h)| (w, h))
        .collect()
}

#[test]
fn default_orientation_and_length_follow_the_channels() {
    let (qx, qy) = (
        r#""x":{"field":"q","type":"quantitative"}"#,
        r#""y":{"field":"q","type":"quantitative"}"#,
    );
    let (nx, ny) = (
        r#""x":{"field":"n","type":"nominal"}"#,
        r#""y":{"field":"n","type":"nominal"}"#,
    );
    let (tx, ty) = (
        r#""x":{"field":"t","type":"temporal"}"#,
        r#""y":{"field":"t","type":"temporal"}"#,
    );
    let (w, h) = (240.0, 180.0);
    // Vega-Lite ignores `config.tick.bandSize`; the thickness (2 here) crosses the length.
    for (mark, encoding, expected) in [
        // 3/4 of the band step across the measure or time axis.
        ("", format!("{qx},{ny}"), (2.0, 0.75 * h / 2.0)),
        ("", format!("{nx},{qy}"), (0.75 * w / 2.0, 2.0)),
        ("", format!("{tx},{ny}"), (2.0, 0.75 * h / 2.0)),
        ("", format!("{nx},{ty}"), (0.75 * w / 2.0, 2.0)),
        ("", format!("{nx},{ny}"), (2.0, 0.75 * h / 2.0)),
        // 5px on a continuous axis.
        ("", format!("{qx},{qy}"), (2.0, 5.0)),
        ("", format!("{tx},{qy}"), (5.0, 2.0)),
        (
            r#","orient":"horizontal""#,
            format!("{qx},{ny}"),
            (5.0, 2.0),
        ),
        // 3/4 of the view without a channel on the length axis.
        ("", qx.to_string(), (2.0, 0.75 * h)),
        ("", qy.to_string(), (0.75 * w, 2.0)),
        // A lone discrete x has no orientation: the ticks span the view.
        ("", nx.to_string(), (2.0, h)),
    ] {
        let sizes = default_tick_sizes(mark, &encoding);
        assert_eq!(sizes.len(), 2, "{mark}{encoding}");
        for size in sizes {
            assert!(
                (size.0 - expected.0).abs() < 1e-6 && (size.1 - expected.1).abs() < 1e-6,
                "{mark}{encoding}: {size:?} != {expected:?}"
            );
        }
    }
}

#[test]
fn ticks_fade_unless_an_opacity_is_given() {
    let alpha = |mark: &str| {
        let json = format!(
            r#"{{"mark":{mark},"data":{{"values":[{{"x":1}}]}},
                "encoding":{{"x":{{"field":"x","type":"quantitative"}}}}}}"#
        );
        let spec = vegalite::parse(&json, true).unwrap();
        let fulgur_chart::ir::ChartKind::VegaTick(data) = &spec.kind else {
            panic!("tick kind")
        };
        data.marks[0].fill.a
    };
    assert_eq!(alpha(r#""tick""#), 0.7);
    assert_eq!(alpha(r#"{"type":"tick","opacity":1}"#), 1.0);
}

#[test]
fn default_band_size_uses_three_quarters_of_a_multi_category_step() {
    let spec = vegalite::parse(
        r##"{
          "width":240,"height":180,
          "mark":{"type":"tick","orient":"horizontal","color":"red","opacity":1},
          "data":{"values":[{"group":"A","value":2},{"group":"B","value":8}]},
          "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
        }"##,
        true,
    )
    .expect("categorical tick positions should parse");
    let scene = support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("categorical tick positions should render");
    let ticks = red_ticks(&scene);
    let plot_width = scene
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Line { x1, x2, y1, y2, .. }
                if (y1 - y2).abs() < f64::EPSILON && (x2 - x1).abs() > 1.0 =>
            {
                Some((x2 - x1).abs())
            }
            _ => None,
        })
        .fold(0.0, f64::max);

    assert_eq!(ticks.len(), 2);
    let expected_width = 0.75 * plot_width / 2.0;
    assert!(
        ticks
            .iter()
            .all(|tick| (tick.2 - expected_width).abs() < 1e-6)
    );
    assert!(ticks.iter().all(|tick| tick.3 == 1.0));
}

#[test]
fn field_size_color_and_opacity_are_resolved_per_tick() {
    let spec = vegalite::parse(
        r##"{
          "width":240,"height":180,
          "mark":{"type":"tick","orient":"horizontal"},
          "data":{"values":[
            {"x":1,"group":"A","kind":"small","amount":2,"opacity":0},
            {"x":2,"group":"A","kind":"large","amount":10,"opacity":1}
          ]},
          "encoding":{
            "x":{"field":"x","type":"quantitative"},
            "y":{"field":"group","type":"nominal"},
            "color":{"field":"kind","type":"nominal"},
            "size":{"field":"amount","type":"quantitative"},
            "opacity":{"field":"opacity","type":"quantitative"}
          }
        }"##,
        true,
    )
    .expect("field-driven tick styles should parse");
    let scene = support::build_chart(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("field-driven tick styles should render");
    let ticks = rects(&scene)
        .into_iter()
        .filter(|tick| tick.3 == 1.0)
        .collect::<Vec<_>>();

    assert_eq!(ticks.len(), 2);
    assert!(
        ticks[0].2 < ticks[1].2,
        "size encoding should affect tick length"
    );
    assert!((ticks[0].2 - 5.4).abs() < 1e-6);
    assert_eq!(ticks[1].2, 19.0);
    assert_ne!(
        ticks[0].4, ticks[1].4,
        "color field should select separate colors"
    );
    assert_ne!(
        ticks[0].4.a, ticks[1].4.a,
        "opacity field should affect alpha"
    );
    assert!((ticks[0].4.a - 0.3).abs() < f32::EPSILON);
    assert!((ticks[1].4.a - 0.8).abs() < f32::EPSILON);
}

#[test]
fn ticks_stand_at_constant_places() {
    let render = |mark: &str, encoding: &str| {
        let json = format!(
            r##"{{"width":100,"height":80,"data":{{"values":[{{"v":2,"g":"A"}}]}},
            "mark":{{"type":"tick","color":"red","opacity":1{mark}}},"encoding":{{{encoding}}}}}"##
        );
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json)
            .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
        let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
        let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled font must load");
        let scene = support::build_chart(&spec, &measurer).expect("a tick renders");
        red_ticks(&scene)[0]
    };
    let horizontal = r#","orient":"horizontal","size":8"#;
    let at = |y: &str| {
        render(
            horizontal,
            &format!(r#""x":{{"value":50}},"y":{{"value":{y}}}"#),
        )
    };
    let (top, bottom) = (at("0"), at("\"height\""));
    assert_eq!((top.2, top.3), (8.0, 1.0));
    assert_eq!(bottom.1 - top.1, 80.0);
    assert_eq!(at("30").1 - top.1, 30.0);
    // Without a size, a scale or an orientation to go by, as in Vega-Lite.
    let unsized_tick = render(
        r#","orient":"vertical""#,
        r#""x":{"field":"g","type":"nominal"},"y":{"value":40}"#,
    );
    assert_eq!(unsized_tick.3, 18.0);
    let spanning = render("", r#""x":{"value":50},"y":{"value":30}"#);
    assert_eq!((spanning.2, spanning.3), (1.0, 50.0));

    for (encoding, message) in [
        (r#""x":{"value":"height"}"#, "encoding.x.value must be"),
        (r#""x":{"value":3,"type":"nominal"}"#, "encoding.x.type"),
    ] {
        let json = format!(
            r#"{{"data":{{"values":[{{"v":2}}]}},"mark":"tick","encoding":{{{encoding}}}}}"#
        );
        assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_err());
        let error = vegalite::parse(&json, true).expect_err(&json);
        assert!(error.contains(message), "{error}");
    }
}

/// The opaque red ticks of a chart of four records.
fn drawn(mark: serde_json::Value, encoding: serde_json::Value) -> Vec<(f64, f64, f64, f64)> {
    let spec = serde_json::json!({
        "width": 300, "height": 300,
        "data": {"values": [
            {"c": "A", "g": "x", "t": "2020-01-15", "v": 2, "w": 1},
            {"c": "A", "g": "y", "t": "2020-01-20", "v": 4, "w": 9},
            {"c": "B", "g": "x", "t": "2020-02-10", "v": 9, "w": 12},
            {"c": "B", "g": "x", "t": "2020-02-11", "v": 7, "w": 19}
        ]},
        "mark": mark,
        "encoding": encoding,
    });
    red_places(spec)
}

/// The same for a whole `spec`.
fn red_places(spec: serde_json::Value) -> Vec<(f64, f64, f64, f64)> {
    let chart =
        vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{spec}: {error}"));
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_value(spec).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&chart, &measurer);
    let svg = fulgur_chart::svg::render_svg(&scene, "Noto Sans");
    let number = |rect: &str, name: &str| -> f64 {
        let value = rect.split(&format!(" {name}=\"")).nth(1).unwrap();
        value.split('"').next().unwrap().parse().unwrap()
    };
    svg.split("<rect")
        .skip(1)
        .map(|rect| rect.split('>').next().unwrap())
        .filter(|rect| rect.contains("fill=\"#ff0000\"") && !rect.contains("opacity"))
        .map(|rect| {
            ["x", "y", "width", "height"]
                .map(|name| number(rect, name))
                .into()
        })
        .collect()
}

fn lengths(ticks: &[(f64, f64, f64, f64)]) -> Vec<(f64, f64)> {
    let round = |value: f64| (value * 100.0).round() / 100.0;
    ticks
        .iter()
        .map(|tick| (round(tick.2), round(tick.3)))
        .collect()
}

#[test]
fn aggregates_give_one_opaque_tick_for_each_group() {
    let red = serde_json::json!({"type": "tick", "color": "red"});
    let mut encoding = serde_json::json!({
        "x": {"field": "v", "aggregate": "mean", "type": "quantitative"},
        "y": {"field": "c", "type": "nominal"}
    });
    // Opaque: `drawn` finds no others.
    let ticks = drawn(red.clone(), encoding.clone());
    assert_eq!(ticks.len(), 2);
    // Means of 3 and 8 on a scale from 0 to 8.
    assert!(
        (ticks[1].0 - ticks[0].0 - 300.0 * 5.0 / 8.0).abs() < 0.01,
        "{ticks:?}"
    );
    encoding["detail"] = serde_json::json!({"field": "g", "type": "nominal"});
    assert_eq!(drawn(red, encoding).len(), 3);
}

#[test]
fn ticks_along_units_and_bins_fill_them() {
    let red = serde_json::json!({"type": "tick", "color": "red", "opacity": 1});
    let months = serde_json::json!({"field": "t", "type": "temporal", "timeUnit": "yearmonth"});
    let bins = serde_json::json!({"field": "w", "type": "quantitative", "bin": {"step": 10}});
    let number = serde_json::json!({"field": "v", "type": "quantitative"});
    // January and February of 60 days.
    let ticks = drawn(red.clone(), serde_json::json!({"x": months, "y": number}));
    assert_eq!(
        lengths(&ticks),
        [(155.0, 1.0), (155.0, 1.0), (145.0, 1.0), (145.0, 1.0)]
    );
    assert!((ticks[2].0 - ticks[0].0 - 155.0).abs() < 0.01, "{ticks:?}");
    let ticks = drawn(red.clone(), serde_json::json!({"x": number, "y": bins}));
    assert_eq!(lengths(&ticks), [(1.0, 150.0); 4]);
    // A tick of its own size stands in the middle, half a pixel away from one that fills.
    let sized = serde_json::json!({"type": "tick", "color": "red", "opacity": 1, "size": 9});
    let small = drawn(sized, serde_json::json!({"x": number, "y": bins}));
    assert_eq!(lengths(&small), [(1.0, 9.0); 4]);
    let middle = |tick: &(f64, f64, f64, f64)| tick.1 + tick.3 / 2.0;
    assert!((middle(&ticks[0]) - middle(&small[0]) - 0.5).abs() < 0.01);
    // Across the bins a tick has the length of any other.
    let across = drawn(red, serde_json::json!({"x": months}));
    assert_eq!(across.len(), 4);
    assert!(across.iter().all(|tick| tick.2 == 1.0));
}

#[test]
fn ticks_without_an_orientation_reach_the_bottom() {
    let red = serde_json::json!({"type": "tick", "color": "red", "opacity": 1});
    let date = serde_json::json!({"field": "t", "type": "temporal"});
    let ticks = drawn(red, serde_json::json!({"x": date, "y": date}));
    let bottom = ticks[0].1 + ticks[0].3;
    assert!(
        ticks
            .iter()
            .all(|tick| (tick.1 + tick.3 - bottom).abs() < 0.01),
        "{ticks:?}"
    );
    assert!(ticks[0].3 > ticks[3].3 || ticks[3].3 > ticks[0].3);
}

#[test]
fn faded_ticks_have_a_legend() {
    let spec = r#"{
        "data": {"values": [{"v": 1, "w": 10}, {"v": 2, "w": 30}]},
        "mark": "tick",
        "encoding": {
            "x": {"field": "v", "type": "quantitative"},
            "opacity": {"field": "w", "type": "quantitative"}
        }
    }"#;
    let chart = vegalite::parse(spec, true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&chart, &measurer);
    let svg = fulgur_chart::svg::render_svg(&scene, "Noto Sans");
    for label in [">w<", ">10<", ">30<"] {
        assert!(svg.contains(label), "{label}: {svg}");
    }
}

#[test]
fn ticks_without_an_orientation_end_at_zero() {
    let red = serde_json::json!({"type": "tick", "color": "red", "opacity": 1, "size": 9});
    let bins = |scale: serde_json::Value| {
        serde_json::json!({
            "field": "w", "type": "quantitative", "bin": {"step": 10}, "scale": scale
        })
    };
    let draw = |scale| lengths(&drawn(red.clone(), serde_json::json!({"y": bins(scale)})));
    // From the middle of the bins, 5 and 15, to zero, on a scale up to 20.
    let expected = [(1.0, 75.0), (1.0, 75.0), (1.0, 225.0), (1.0, 225.0)];
    assert_eq!(draw(serde_json::json!({})), expected);
    assert_eq!(draw(serde_json::json!({"reverse": true})), expected);
    // A domain that is listed downwards starts at its first number, 20, with
    // 10 px for each number.
    let down = draw(serde_json::json!({"domain": [20, -10]}));
    assert_eq!(down, [(1.0, 150.0), (1.0, 150.0), (1.0, 50.0), (1.0, 50.0)]);
}

#[test]
fn short_bins_need_a_named_end_to_stay_visible() {
    let length = |end: &str| {
        let spec = serde_json::json!({
            "data": {"values": [{"lo": 0, end: 0, "v": 1}, {"lo": 0, end: 10, "v": 2}]},
            "mark": {"type": "tick", "color": "red", "opacity": 1},
            "encoding": {
                "x": {"field": "lo", "type": "quantitative", "bin": "binned"},
                "x2": {"field": end},
                "y": {"field": "v", "type": "quantitative"}
            }
        });
        lengths(&red_places(spec))[0].0
    };
    assert_eq!(length("lo_end"), 0.25);
    assert_eq!(length("hi"), 0.0);
}

#[test]
fn bins_that_ticks_cannot_draw_are_errors() {
    let data =
        serde_json::json!({"values": [{"a": 0, "b": 10, "v": 3}, {"a": 10, "b": 20, "v": 4}]});
    let binned = serde_json::json!({"field": "a", "type": "quantitative", "bin": "binned"});
    let number = serde_json::json!({"field": "v", "type": "quantitative"});
    let end = serde_json::json!({"field": "b"});
    let error = |mark: serde_json::Value, encoding: serde_json::Value| {
        let spec = serde_json::json!({"data": data, "mark": mark, "encoding": encoding});
        let parsed = vegalite::parse(&spec.to_string(), false);
        parsed.err().unwrap_or_else(|| panic!("{spec} is drawn"))
    };
    let sized = serde_json::json!({"type": "tick", "size": 9});
    let tick = serde_json::json!("tick");
    for (mark, encoding, named) in [
        (
            &tick,
            serde_json::json!({"x": binned, "y": number}),
            "encoding.x2",
        ),
        (
            &tick,
            serde_json::json!({"x": binned, "x2": {"datum": 50}, "y": number}),
            "encoding.x2.datum",
        ),
        (
            &sized,
            serde_json::json!({"x": binned, "x2": end, "y": number}),
            "size along encoding.x",
        ),
        (
            &tick,
            serde_json::json!({
                "x": {"field": "v", "bin": true, "type": "quantitative"}, "size": number
            }),
            "encoding.size.field",
        ),
    ] {
        let message = error(mark.clone(), encoding);
        assert!(message.contains(named), "{message}");
    }
}
