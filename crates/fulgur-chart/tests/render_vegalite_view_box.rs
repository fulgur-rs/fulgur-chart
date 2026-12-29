//! The rectangle behind Vega-Lite views: `config.view` and `view`.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaCompositionNode, VegaViewBox};
use fulgur_chart::layout::build_scene;
use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn bars() -> Value {
    json!({
        "data": {"values": [{"a": "A", "b": 28}, {"a": "B", "b": 55}, {"a": "C", "b": 43}]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "a", "type": "nominal"},
            "y": {"field": "b", "type": "quantitative"}
        }
    })
}

fn pie() -> Value {
    json!({
        "data": {"values": [{"a": "A", "b": 28}, {"a": "B", "b": 55}]},
        "mark": "arc",
        "encoding": {
            "theta": {"field": "b", "type": "quantitative"},
            "color": {"field": "a", "type": "nominal"}
        }
    })
}

fn with(mut spec: Value, key: &str, value: Value) -> Value {
    spec[key] = value;
    spec
}

/// Parse in strict mode, which the typed schema must agree with.
fn parse(spec: &Value) -> ChartSpec {
    serde_json::from_value::<VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("typed schema: {error}: {spec}"));
    vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}: {spec}"))
}

fn view_box(spec: &Value) -> Option<VegaViewBox> {
    let spec = parse(spec);
    match spec.kind {
        ChartKind::VegaComposition(root) => match *root {
            VegaCompositionNode::Layer(layer) => layer.view_box,
            VegaCompositionNode::Unit(leaf) => leaf.spec.view_box,
            VegaCompositionNode::Concat(_) => panic!("a concatenation has no view"),
        },
        _ => spec.view_box,
    }
    .map(|view_box| *view_box)
}

fn svg(spec: &Value) -> String {
    let spec = parse(spec);
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    render_svg(&build_scene(&spec, &m), "sans-serif")
}

fn image_size(svg: &str) -> (f64, f64) {
    let side = |name: &str| {
        let start = svg.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        svg[start..].split('"').next().unwrap().parse().unwrap()
    };
    (side("width"), side("height"))
}

/// How many grey rectangles there are.
fn outlines(svg: &str) -> usize {
    svg.split("<path ")
        .filter(|path| path.contains(r##" Z" "##) && path.contains(r##"stroke="#dddddd""##))
        .count()
}

#[test]
fn a_view_with_positions_has_a_thin_grey_outline() {
    let view_box = view_box(&bars()).unwrap();
    assert_eq!(
        view_box.stroke.map(|color| (color.r, color.a)),
        Some((0xdd, 1.0))
    );
    assert_eq!(
        (view_box.stroke_width, view_box.offset, view_box.reach),
        (1.0, 0.5, 0.5)
    );
    assert_eq!(view_box.fill, None);
}

#[test]
fn a_view_without_positions_has_none() {
    assert_eq!(view_box(&pie()), None);
    // config.view is only for views with positions.
    let config = json!({"view": {"stroke": "red", "fill": "blue"}});
    assert_eq!(view_box(&with(pie(), "config", config)), None);
    let own = view_box(&with(pie(), "view", json!({"stroke": "red"}))).unwrap();
    assert_eq!(own.stroke.unwrap().r, 0xff);
    let cell = view_box(&with(pie(), "view", json!({"style": "cell"}))).unwrap();
    assert_eq!(cell.stroke.unwrap().r, 0xdd);
}

#[test]
fn an_outline_can_be_turned_off() {
    for config in [
        json!({"view": {"stroke": null}}),
        json!({"view": {"stroke": ""}}),
    ] {
        assert_eq!(view_box(&with(bars(), "config", config)), None);
    }
    assert_eq!(
        view_box(&with(bars(), "view", json!({"stroke": null}))),
        None
    );
    assert_eq!(
        view_box(&with(bars(), "view", json!({"style": "view"}))),
        None
    );
    // A transparent outline still takes room.
    let spec = with(bars(), "config", json!({"view": {"stroke": "transparent"}}));
    let view_box = view_box(&spec).unwrap();
    assert_eq!((view_box.stroke, view_box.reach), (None, 0.5));
}

#[test]
fn the_view_wins_over_the_config() {
    let spec = with(
        bars(),
        "config",
        json!({"view": {"stroke": "red", "strokeWidth": 3, "fill": "#0000ff", "opacity": 0.5}}),
    );
    let spec = with(
        spec,
        "view",
        json!({"stroke": "#00ff00", "fillOpacity": 0.5}),
    );
    let view_box = view_box(&spec).unwrap();
    let stroke = view_box.stroke.unwrap();
    assert_eq!((stroke.r, stroke.g, stroke.a), (0, 0xff, 0.5));
    let fill = view_box.fill.unwrap();
    assert_eq!((fill.b, fill.a), (0xff, 0.25));
    assert_eq!((view_box.stroke_width, view_box.offset), (3.0, 0.0));
}

#[test]
fn a_layer_has_one_outline_by_the_styles_of_its_marks() {
    let bar = json!({"mark": "bar", "encoding": bars()["encoding"]});
    let text = json!({"mark": {"type": "text", "text": "hi"}, "encoding": {}});
    let layer = |layers: Value| {
        json!({
            "data": bars()["data"],
            "layer": layers,
            "config": {"view": {"fill": "red"}}
        })
    };
    // Later styles win, and that of a view without positions is transparent.
    let first = view_box(&layer(json!([bar, text]))).unwrap();
    assert_eq!((first.fill, first.reach), (None, 0.5));
    let last = view_box(&layer(json!([text, bar]))).unwrap();
    assert!(last.fill.is_some());
    assert_eq!(outlines(&svg(&layer(json!([bar, bar])))), 1);
}

#[test]
fn an_outline_stands_behind_the_grid() {
    let svg = svg(&bars());
    assert_eq!(outlines(&svg), 1, "{svg}");
    assert!(
        svg.find("<path").unwrap() < svg.find("<line").unwrap(),
        "{svg}"
    );
}

#[test]
fn outlines_take_room_only_beside_other_views() {
    let config = json!({"view": {"strokeWidth": 11}});
    assert_eq!(
        image_size(&svg(&with(bars(), "config", config.clone()))),
        image_size(&svg(&bars()))
    );
    let two = json!({"vconcat": [bars(), bars()]});
    let (width, height) = image_size(&svg(&two));
    let wide = image_size(&svg(&with(two, "config", config)));
    assert_eq!(wide, (width + 10.0, height + 20.0));
}

#[test]
fn every_part_of_a_facet_has_an_outline() {
    let mut spec = with(bars(), "view", json!({"stroke": "red"}));
    spec["encoding"]["row"] = json!({"field": "a", "type": "nominal"});
    assert_eq!(svg(&spec).matches(r##"stroke="#ff0000""##).count(), 3);
}

#[test]
fn a_clipped_view_is_all_of_the_image() {
    for key in ["view", "config"] {
        let clip = json!({"clip": true});
        let value = if key == "view" {
            clip
        } else {
            json!({ "view": clip })
        };
        let spec = with(with(bars(), key, value), "title", json!("T"));
        assert_eq!(image_size(&svg(&spec)), (70.0, 310.0));
    }
}

#[test]
fn dashes_caps_joins_and_corners_are_drawn() {
    let config = json!({"view": {
        "strokeDash": [4, 2], "strokeDashOffset": 1, "strokeCap": "round", "strokeJoin": "bevel",
        "cornerRadius": 8, "fill": "blue"
    }});
    let svg = svg(&with(bars(), "config", config));
    for part in [
        r#"stroke-dasharray="4 2""#,
        r#"stroke-linecap="round""#,
        r#"stroke-linejoin="bevel""#,
        // One corner of 8px.
        "M 16.5 8.5 L 60.5 8.5 C",
    ] {
        assert!(svg.contains(part), "{part}: {svg}");
    }
    // A low limit cuts the miters of right angles.
    let limit = json!({"view": {"strokeMiterLimit": 1}});
    let cut = view_box(&with(bars(), "config", limit)).unwrap();
    assert_eq!(cut.join, fulgur_chart::ir::LineJoin::Bevel);
}

#[test]
fn values_that_nothing_draws_are_errors() {
    for (view, expected) in [
        (json!({"stroke": 1}), "stroke must be a valid color"),
        (json!({"fill": "nope"}), "fill must be a valid color"),
        (
            json!({"strokeWidth": -1}),
            "strokeWidth must be a non-negative number",
        ),
        (
            json!({"opacity": 2}),
            "opacity must be a number from 0 to 1",
        ),
        (json!({"strokeCap": "flat"}), "strokeCap must be"),
        (json!({"strokeDash": [-1]}), "strokeDash must be an array"),
        (json!({"clip": 1}), "clip must be true or false"),
        (json!({"cursor": 5}), "cursor must be a name"),
        (
            json!({"fill": {"expr": "'red'"}}),
            "fill does not support expressions",
        ),
    ] {
        for (key, value) in [("view", view.clone()), ("config", json!({ "view": view }))] {
            let error = vegalite::parse(&with(bars(), key, value).to_string(), false).unwrap_err();
            assert!(error.contains(&format!("view.{expected}")), "{error}");
        }
    }
    let unknown = with(bars(), "view", json!({"foo": 1})).to_string();
    assert!(
        vegalite::parse(&unknown, true)
            .unwrap_err()
            .contains("view.foo")
    );
    vegalite::parse(&unknown, false).unwrap();
    let style = with(bars(), "view", json!({"style": ["cell", "guide-label"]}));
    assert!(serde_json::from_value::<VegaLiteSpec>(style.clone()).is_err());
    let error = vegalite::parse(&style.to_string(), true).unwrap_err();
    assert!(error.contains("view.style \"guide-label\""), "{error}");
    vegalite::parse(&style.to_string(), false).unwrap();
}

#[test]
fn a_view_with_a_null_style_has_no_outline() {
    assert_eq!(
        view_box(&with(bars(), "view", json!({"style": null}))),
        None
    );
}

#[test]
fn the_views_of_a_facet_cover_the_axes_they_share() {
    let mut spec = with(bars(), "view", json!({"stroke": "red", "strokeWidth": 9}));
    spec["encoding"]["column"] = json!({"field": "a", "type": "nominal"});
    let svg = svg(&spec);
    let axis = svg.rfind(r##"stroke="#888888""##).expect("an axis line");
    assert!(axis < svg.find(r##"stroke="#ff0000""##).unwrap(), "{svg}");
}
