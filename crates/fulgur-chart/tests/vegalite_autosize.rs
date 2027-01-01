//! `autosize` and `"container"` sizes of Vega-Lite unit views and layers. The image sizes, and what
//! the view loses to the surroundings, are those of Vega-Lite 6.5.0 / Vega 6.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::{build_scene_checked, chart_size, override_output_size};
use fulgur_chart::model::build_model;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// The spec of three bars with the members of `extra`. The widest y label is `300`,
/// however many ticks the height leaves.
fn bars(extra: Value) -> Value {
    let mut spec = json!({
        "data": {"values": [{"a": "x", "v": 100}, {"a": "y", "v": 200}, {"a": "z", "v": 300}]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "a", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"}
        }
    });
    for (key, value) in extra.as_object().unwrap() {
        spec[key] = value.clone();
    }
    spec
}

fn square(autosize: Value) -> Value {
    bars(json!({"width": 200, "height": 200, "autosize": autosize}))
}

/// `(image, view)` sizes. The model does not place the view of every mark; it is empty then.
fn sizes(spec: &Value) -> ((f64, f64), (f64, f64)) {
    let spec = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let size = chart_size(&spec, &m);
    let area = build_model(&spec, &m)
        .geometry
        .map_or((0.0, 0.0), |geometry| {
            (geometry.plot_area.w, geometry.plot_area.h)
        });
    let round = |value: f64| (value * 1e3).round() / 1e3;
    (
        (round(size.width), round(size.height)),
        (round(area.0 * size.width), round(area.1 * size.height)),
    )
}

/// What the axes take beside the view, without padding.
fn surroundings() -> (f64, f64) {
    let ((width, height), view) = sizes(&square(Value::Null));
    assert_eq!(view, (200.0, 200.0));
    let around = (width - 210.0, height - 210.0);
    assert!(around.0 > 0.0 && around.1 > 0.0, "{around:?}");
    around
}

#[test]
fn fit_shrinks_the_view_into_the_given_size() {
    let (x, y) = surroundings();
    for (autosize, image, view) in [
        (json!("fit"), (210.0, 210.0), (200.0 - x, 200.0 - y)),
        (
            json!({"type": "fit", "contains": "padding"}),
            (200.0, 200.0),
            (190.0 - x, 190.0 - y),
        ),
        (
            json!({"type": "fit", "resize": true}),
            (210.0, 210.0),
            (200.0 - x, 200.0 - y),
        ),
        (json!("fit-x"), (210.0, 210.0 + y), (200.0 - x, 200.0)),
        (
            json!({"type": "fit-y", "contains": "padding"}),
            (210.0 + x, 200.0),
            (200.0, 190.0 - y),
        ),
        (
            json!({"type": "pad", "contains": "padding"}),
            (210.0 + x, 210.0 + y),
            (200.0, 200.0),
        ),
    ] {
        assert_eq!(
            sizes(&square(autosize.clone())),
            (image, view),
            "{autosize}"
        );
    }
}

#[test]
fn none_makes_no_room_around_the_view() {
    assert_eq!(
        sizes(&square(json!("none"))),
        ((210.0, 210.0), (200.0, 200.0))
    );
    assert_eq!(
        sizes(&square(json!({"type": "none", "contains": "padding"}))),
        ((200.0, 200.0), (190.0, 190.0))
    );
}

#[test]
fn a_stepped_side_is_not_fitted() {
    let (x, y) = surroundings();
    let ((width, height), view) = sizes(&bars(json!({"autosize": "fit"})));
    assert_eq!((width, height), (70.0 + x, 310.0));
    assert_eq!(view, (60.0, 300.0 - y));
    // Fitting only the stepped side fits the other one instead.
    let ((_, height), _) = sizes(&bars(json!({"autosize": "fit-x"})));
    assert_eq!(height, 310.0);
}

#[test]
fn a_container_fits_the_default_size() {
    let (x, y) = surroundings();
    let container = |extra: Value| {
        let mut spec = bars(json!({"width": "container", "height": 200}));
        for (key, value) in extra.as_object().unwrap() {
            spec[key] = value.clone();
        }
        sizes(&spec)
    };
    assert_eq!(
        container(json!({})),
        ((300.0, 210.0 + y), (290.0 - x, 200.0))
    );
    assert_eq!(
        container(json!({"height": "container"})),
        ((300.0, 300.0), (290.0 - x, 290.0 - y))
    );
    assert_eq!(
        container(json!({"autosize": "pad"})),
        ((310.0 + x, 210.0 + y), (300.0, 200.0))
    );
    assert_eq!(
        container(json!({"autosize": "fit"})),
        ((300.0, 200.0), (290.0 - x, 190.0 - y))
    );
    // A container is sized like a continuous side, even with categories along it.
    assert_eq!(
        container(json!({"config": {"view": {"continuousWidth": 150, "discreteWidth": 70}}})),
        ((150.0, 210.0 + y), (140.0 - x, 200.0))
    );
}

#[test]
fn config_autosize_is_the_default() {
    let mut spec = square(Value::Null);
    spec["config"] = json!({"autosize": "fit"});
    assert_eq!(sizes(&spec).0, (210.0, 210.0));
    // Each part of it stands until the spec sets that part.
    spec["config"] = json!({"autosize": {"type": "none", "contains": "padding"}});
    spec["autosize"] = json!({"type": "fit"});
    assert_eq!(sizes(&spec).0, (200.0, 200.0));
}

#[test]
fn every_mark_fits() {
    let point = json!({"field": "v", "type": "quantitative"});
    for mark in ["line", "area", "point", "tick", "rule", "trail", "text"] {
        let mut spec = square(json!("fit"));
        spec["mark"] = json!(mark);
        if mark == "text" {
            spec["encoding"]["text"] = point.clone();
        }
        let (image, view) = sizes(&spec);
        assert_eq!(image, (210.0, 210.0), "{mark}");
        assert!(view.0 < 200.0 && view.1 <= 200.0, "{mark}: {view:?}");
    }
    // A pie, alone and with labels.
    let arc = json!({"mark": "arc", "encoding": {
        "theta": point, "color": {"field": "a", "type": "nominal"}}});
    let mut alone = square(json!("fit"));
    alone["mark"] = arc["mark"].clone();
    alone["encoding"] = arc["encoding"].clone();
    let mut labelled = alone.clone();
    labelled.as_object_mut().unwrap().remove("mark");
    labelled["layer"] = json!([
        {"mark": "arc"},
        {"mark": {"type": "text", "radius": 50}, "encoding": {"text": point}}
    ]);
    labelled["config"] = json!({"padding": 10});
    assert_eq!(sizes(&alone).0, (210.0, 210.0));
    assert_eq!(sizes(&labelled).0, (220.0, 220.0));
}

#[test]
fn an_output_size_wins_over_autosize() {
    let m = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for autosize in ["fit", "none", "pad"] {
        let mut spec = vegalite::parse(&square(json!(autosize)).to_string(), true).unwrap();
        override_output_size(&mut spec, Some(400.0), None);
        let natural = if autosize == "pad" {
            210.0 + surroundings().1
        } else {
            210.0
        };
        let size = chart_size(&spec, &m);
        assert_eq!((size.width, size.height), (400.0, natural), "{autosize}");
    }
}

#[test]
fn invalid_autosizes_are_rejected() {
    for autosize in [
        json!("grow"),
        json!(5),
        json!({"type": "fill"}),
        json!({"contains": "axes"}),
        json!({"resize": 1}),
        json!({"fit": true}),
    ] {
        let error = vegalite::parse(&square(autosize.clone()).to_string(), true).unwrap_err();
        assert!(error.starts_with("autosize"), "{autosize}: {error}");
    }
}

/// The published schema takes the size members of `config` on marks without other config.
#[test]
fn typed_schema_accepts_size_config_on_a_bar() {
    for config in [
        serde_json::json!({"autosize": "fit"}),
        serde_json::json!({"view": {"continuousHeight": 100}}),
    ] {
        let json = serde_json::json!({
            "mark": "bar",
            "data": {"values": [{"x": "A", "y": 1}]},
            "encoding": {
                "x": {"field": "x", "type": "nominal"},
                "y": {"field": "y", "type": "quantitative"}
            },
            "config": config
        })
        .to_string();
        fulgur_chart::frontend::vegalite::parse(&json, true).unwrap();
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).unwrap();
    }
}

#[test]
fn a_side_that_is_not_fitted_grows_with_its_title() {
    let title = "a title that is a good deal longer than the view it stands above";
    let titled = |autosize: &str| {
        sizes(&bars(json!({
            "width": 200, "height": 200, "autosize": autosize, "title": title
        })))
    };
    let (natural, _) = titled("pad");
    let (image, view) = titled("fit-y");
    assert!(natural.0 > 300.0, "{natural:?}");
    assert_eq!(image, (natural.0, 210.0));
    assert_eq!(view.0, 200.0);
}

#[test]
fn ticks_follow_the_fitted_view() {
    // Vega asks for ceil(height / 40) ticks: 60 px gives two steps, the 40 px or less that
    // are left of it only one.
    let ticks = |mark: &str, height: u32, autosize: &Value, layer: bool| {
        let mut spec = bars(json!({"width": 200, "height": height, "autosize": autosize}));
        spec["mark"] = json!(mark);
        spec["data"]["values"] = json!([{"a": "x", "v": 0}, {"a": "y", "v": 10}]);
        if layer {
            spec = layered(&spec);
        }
        let spec = vegalite::parse(&spec.to_string(), true).unwrap();
        let svg = fulgur_chart::render::render_chart(&spec);
        ["0", "5", "10"].map(|label| svg.contains(&format!(">{label}</text>")))
    };
    let (all, ends) = ([true, true, true], [true, false, true]);
    for mark in ["line", "area", "trail", "bar", "point"] {
        for (height, autosize, labels) in [
            (60, json!("pad"), all),
            (60, json!("fit"), ends),
            (60, json!("fit-y"), ends),
            (45, json!("none"), all),
            // The padding leaves 35 px of the 45.
            (45, json!({"type": "none", "contains": "padding"}), ends),
        ] {
            for layer in [false, true] {
                assert_eq!(
                    ticks(mark, height, &autosize, layer),
                    labels,
                    "{mark} {autosize} {layer}"
                );
            }
        }
    }
}

#[test]
fn a_container_in_a_composition_has_the_default_size() {
    fn view(width: Value) -> Value {
        bars(json!({"width": width, "height": 100}))
    }
    fn layer(width: Value) -> Value {
        json!({"width": width, "layer": [view(Value::Null)]})
    }
    let size = |operator: &str, child: Value| {
        let mut spec = json!({});
        spec[operator] = json!([child]);
        sizes(&spec).0
    };
    for operator in ["layer", "hconcat", "vconcat"] {
        for child in [view, layer] as [fn(Value) -> Value; 2] {
            assert_eq!(
                size(operator, child(json!("container"))),
                size(operator, child(json!(300))),
                "{operator}"
            );
        }
        let error = vegalite::parse(&json!({operator: [view(json!("full"))]}).to_string(), true);
        assert!(error.unwrap_err().contains("width"));
    }
    // The typed schema and the parser agree on it.
    let spec = layer(json!("container")).to_string();
    vegalite::parse(&spec, true).unwrap();
    serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec).unwrap();
}

/// The unit spec as a layer whose own members decide the size.
fn layered(unit: &Value) -> Value {
    let mut layer = unit.clone();
    let members = layer.as_object_mut().unwrap();
    let (mark, encoding) = (members.remove("mark"), members.remove("encoding"));
    layer["layer"] = json!([{"mark": mark, "encoding": encoding}]);
    layer
}

/// The size of the image and where its bars stand on it.
fn drawn(spec: &Value, output: (Option<f64>, Option<f64>)) -> Vec<[f64; 4]> {
    fn bars_of(items: &[Prim], (dx, dy): (f64, f64), found: &mut Vec<[f64; 4]>) {
        for item in items {
            match item {
                Prim::Rect { x, y, w, h, .. } => found.push([dx + x, dy + y, *w, *h]),
                Prim::Group {
                    translate_x,
                    translate_y,
                    children,
                    ..
                } => bars_of(children, (dx + translate_x, dy + translate_y), found),
                _ => {}
            }
        }
    }
    let mut parsed =
        vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    override_output_size(&mut parsed, output.0, output.1);
    let scene = build_scene_checked(&parsed, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .unwrap_or_else(|e| panic!("{spec}: {e}"));
    let mut found = vec![[0.0, 0.0, scene.width, scene.height]];
    bars_of(&scene.items, (0.0, 0.0), &mut found);
    found
}

#[test]
fn a_layer_is_fitted_like_its_view_alone() {
    let mut specs = Vec::new();
    for autosize in ["pad", "fit", "fit-x", "fit-y", "none"] {
        for contains in ["content", "padding"] {
            let autosize = json!({"type": autosize, "contains": contains});
            specs.push(square(autosize.clone()));
            specs.push(bars(json!({"autosize": autosize})));
            specs.push(bars(
                json!({"width": 200, "height": 150, "config": {"autosize": autosize}}),
            ));
        }
    }
    for size in [
        json!({"width": "container"}),
        json!({"height": "container"}),
        json!({"width": "container", "height": "container"}),
        json!({"width": "container", "autosize": "pad"}),
    ] {
        specs.push(bars(size));
    }
    for spec in &specs {
        for output in [
            (None, None),
            (Some(400.0), Some(400.0)),
            (Some(150.0), Some(300.0)),
        ] {
            let (unit, layer) = (drawn(spec, output), drawn(&layered(spec), output));
            assert_eq!(unit.len(), layer.len(), "{spec}");
            // An output size counts the surroundings of a layer in whole pixels, like Vega,
            // but those of a unit view exactly.
            let tolerance = if output == (None, None) { 1e-6 } else { 1.0 };
            for (unit, layer) in unit.iter().flatten().zip(layer.iter().flatten()) {
                assert!(
                    (unit - layer).abs() < tolerance,
                    "{spec} at {output:?}: {unit} is {layer} in a layer"
                );
            }
        }
    }
}

#[test]
fn a_shared_scale_takes_the_first_size_of_its_views() {
    let sized = |width: Value| bars(json!({"width": width, "height": 100}));
    let compose = |operator: &str, views: Vec<Value>| {
        let mut spec = json!({});
        spec[operator] = json!(views);
        drawn(&spec, (None, None))
    };
    // The first size of a shared scale decides, whichever kind it is.
    for (first, second, width) in [(json!("container"), 100, 300), (json!(100), 300, 100)] {
        assert_eq!(
            compose("layer", vec![sized(first), sized(json!(second))])[0],
            compose("layer", vec![sized(json!(width))])[0]
        );
    }
    let shared = compose("layer", vec![sized(json!(100)), sized(json!("container"))]);
    assert_eq!(shared[0], compose("layer", vec![sized(json!(100))])[0]);
}

/// Image sizes of Vega-Lite 6.5.0 / Vega 6 with a padding of 5.
#[test]
fn a_size_on_one_view_of_a_layer_is_fitted() {
    let point = |size: Value, discrete: &str, other: &str| {
        let mut encoding = json!({});
        encoding[discrete] = json!({"field": "a", "type": "nominal"});
        encoding[other] = json!({"field": "b", "type": "quantitative"});
        let mut view = json!({"mark": "point", "encoding": encoding});
        view.as_object_mut()
            .unwrap()
            .extend(size.as_object().unwrap().clone());
        view
    };
    let layer = |root: Value, first: Value, second: Value| {
        let mut spec = json!({"autosize": "fit", "layer": [first, second],
            "data": {"values": [{"a": "A", "b": 28}, {"a": "B", "b": 55}, {"a": "C", "b": 43}]}});
        spec.as_object_mut()
            .unwrap()
            .extend(root.as_object().unwrap().clone());
        let size = drawn(&spec, (None, None))[0];
        (size[2], size[3])
    };
    let x = |size: Value| point(size, "x", "y");
    let y = |size: Value| point(size, "y", "x");
    let tall = json!({"height": 200});
    let nested = json!({"width": 200, "layer": [x(json!({}))]});
    for (root, first, second, expected) in [
        (
            tall.clone(),
            x(json!({"width": 200})),
            x(json!({})),
            (210.0, 210.0),
        ),
        (tall.clone(), nested, x(json!({})), (210.0, 210.0)),
        (
            tall.clone(),
            x(json!({"width": "container"})),
            x(json!({})),
            (310.0, 210.0),
        ),
        (
            json!({"width": 200}),
            y(json!({"height": 150})),
            y(json!({})),
            (210.0, 160.0),
        ),
    ] {
        assert_eq!(layer(root, first, second), expected);
    }
    // A step on any view still decides the side, which is not fitted then.
    let stepped = layer(
        tall,
        x(json!({"width": 200})),
        x(json!({"width": {"step": 90}})),
    );
    assert!(stepped.0 > 280.0 && stepped.1 == 210.0, "{stepped:?}");
}

/// With independent scales one view sizes the layer, so only its own step matters.
#[test]
fn an_unused_step_of_an_independent_scale_does_not_stop_fitting() {
    let point = |size: Value, kind: &str| {
        let mut view = json!({"mark": "point", "encoding": {
            "x": {"field": if kind == "nominal" { "a" } else { "b" }, "type": kind},
            "y": {"field": "b", "type": "quantitative"}}});
        view.as_object_mut()
            .unwrap()
            .extend(size.as_object().unwrap().clone());
        view
    };
    let width = |layers: Vec<Value>| {
        let spec = json!({"autosize": "fit", "height": 200, "layer": layers,
            "resolve": {"scale": {"x": "independent"}},
            "data": {"values": [{"a": "A", "b": 28}, {"a": "B", "b": 55}, {"a": "C", "b": 43}]}});
        let size = drawn(&spec, (None, None))[0];
        assert_eq!(size[3], 210.0);
        size[2]
    };
    let nominal = |size: Value| point(size, "nominal");
    let pixels = || nominal(json!({"width": 200}));
    let step = || nominal(json!({"width": {"step": 90}}));
    let default = || nominal(json!({}));
    let nested = |view: Value| json!({"layer": [view, default()]});
    let independent = |first: Value, second: Value| json!({"layer": [first, second], "resolve": {"scale": {"x": "independent"}}});

    for fitted in [
        vec![pixels(), step()],
        vec![default(), pixels(), step()],
        vec![nested(pixels()), step()],
        vec![independent(pixels(), step()), step()],
    ] {
        assert_eq!(width(fitted), 210.0);
    }
    for stepped in [
        vec![step(), pixels()],
        vec![nested(step()), pixels()],
        vec![independent(step(), pixels()), pixels()],
    ] {
        assert!(width(stepped) > 280.0);
    }
    // Without a size the largest view decides: 300 px against three steps of 20 px.
    let continuous = point(json!({}), "quantitative");
    assert_eq!(width(vec![default(), continuous]), 310.0);
    // Three steps and the room around them.
    let steps = width(vec![default(), default()]);
    assert!(steps > 70.0 && steps < 120.0, "{steps}");
}

/// A view without a channel is one step long, which is no reason to fit the steps of the
/// other views.
#[test]
fn a_layer_with_a_rule_keeps_the_steps_of_its_bars() {
    let bar = json!({"mark": "bar", "encoding": {
        "x": {"field": "a", "type": "nominal"}, "y": {"field": "b", "type": "quantitative"}}});
    let rule = json!({"mark": "rule", "encoding": {"y": {"field": "b", "type": "quantitative"}}});
    let nested = json!({"layer": [rule]});
    let image = |autosize: &str, root: Value, layers: [&Value; 2]| {
        let mut spec = json!({"autosize": autosize, "layer": layers,
            "resolve": {"scale": {"x": "independent"}}, "data": {"values": [{"a": "A", "b": 28}]}});
        spec.as_object_mut()
            .unwrap()
            .extend(root.as_object().unwrap().clone());
        drawn(&spec, (None, None))[0][2]
    };
    for (root, layers) in [
        (json!({}), [&bar, &rule]),
        (json!({}), [&rule, &bar]),
        (json!({"width": {"step": 30}}), [&bar, &rule]),
        (json!({"width": {"step": 30}}), [&rule, &bar]),
        (json!({"width": {"step": 30}}), [&nested, &bar]),
    ] {
        let padded = image("pad", root.clone(), layers);
        assert!(padded > 50.0, "{padded}");
        assert_eq!(image("fit", root, layers), padded);
    }
    // Without any stepped scale the side is fitted, as in a unit view.
    assert_eq!(image("fit", json!({}), [&rule, &rule]), 30.0);
}

#[test]
fn a_concatenation_is_never_fitted() {
    let concat = |autosize: Value| {
        json!({"autosize": autosize, "hconcat": [
            bars(json!({"width": 100, "height": 100})),
            bars(json!({"width": 100, "height": 100}))
        ]})
    };
    let padded = drawn(&concat(json!("pad")), (None, None));
    for autosize in ["fit", "none"] {
        assert_eq!(drawn(&concat(json!(autosize)), (None, None)), padded);
    }
    let error = vegalite::parse(&concat(json!("grow")).to_string(), true).unwrap_err();
    assert!(error.starts_with("autosize"), "{error}");
}

#[test]
fn only_the_top_level_of_a_composition_takes_autosize() {
    let spec = json!({"hconcat": [bars(json!({"autosize": "fit"}))]}).to_string();
    let error = vegalite::parse(&spec, true).unwrap_err();
    assert!(error.contains("hconcat[0].autosize"), "{error}");
    vegalite::parse(&spec, false).unwrap();
}
