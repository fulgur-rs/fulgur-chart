//! `config.view`: the size of views without a `width` or `height`. Expected sizes are those of
//! Vega-Lite 6.5.0 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaCompositionNode};
use serde_json::{Value, json};

const DATA: &str = r#"{"values":[{"a":"x","v":1},{"a":"y","v":2},{"a":"z","v":3}]}"#;

fn nominal() -> Value {
    json!({"field": "a", "type": "nominal"})
}

fn quantitative() -> Value {
    json!({"field": "v", "type": "quantitative"})
}

fn parse(mut spec: Value, view: Value) -> Result<ChartSpec, String> {
    spec["data"] = serde_json::from_str(DATA).unwrap();
    spec["config"] = json!({ "view": view });
    vegalite::parse(&spec.to_string(), true)
}

fn view_of(spec: Value, view: Value) -> (f64, f64) {
    let spec = parse(spec, view).unwrap();
    match &spec.kind {
        ChartKind::VegaComposition(node) => match node.as_ref() {
            VegaCompositionNode::Layer(layer) => (layer.width, layer.height),
            _ => panic!("expected a layer"),
        },
        _ => (spec.width, spec.height),
    }
}

fn unit(mark: &str) -> Value {
    json!({"mark": mark, "encoding": {"x": nominal(), "y": quantitative()}})
}

#[test]
fn unit_views_take_the_configured_sizes() {
    for mark in ["bar", "line", "area", "point", "tick", "rule"] {
        assert_eq!(
            view_of(
                unit(mark),
                json!({"continuousHeight": 120, "continuousWidth": 150})
            ),
            (60.0, 120.0),
            "{mark}"
        );
        assert_eq!(
            view_of(unit(mark), json!({"discreteWidth": 200})),
            (200.0, 300.0),
            "{mark}"
        );
        assert_eq!(
            view_of(
                unit(mark),
                json!({"step": 12, "discreteWidth": {"step": 35}})
            ),
            (105.0, 300.0),
            "{mark}"
        );
        assert_eq!(
            view_of(unit(mark), json!({"step": 12})),
            (36.0, 300.0),
            "{mark}"
        );
    }
}

#[test]
fn an_explicit_size_wins() {
    let mut bar = unit("bar");
    bar["width"] = json!({"step": 9});
    bar["height"] = json!(80);
    assert_eq!(
        view_of(bar, json!({"discreteWidth": 200, "continuousHeight": 90})),
        (27.0, 80.0)
    );
}

#[test]
fn a_side_without_a_scale_takes_the_discrete_size() {
    let tick = json!({"mark": "tick", "encoding": {"y": quantitative()}});
    assert_eq!(
        view_of(tick.clone(), json!({"discreteWidth": 200})),
        (200.0, 300.0)
    );
    assert_eq!(view_of(tick, json!({"step": 50})), (50.0, 300.0));
    // An arc has no position scale and takes the continuous size.
    let arc = json!({"mark": "arc", "encoding": {"theta": quantitative(), "color": nominal()}});
    assert_eq!(
        view_of(arc, json!({"continuousWidth": 150, "discreteWidth": 40})),
        (150.0, 300.0)
    );
}

#[test]
fn offset_bands_take_the_configured_step() {
    let mut bar = unit("bar");
    bar["encoding"]["xOffset"] = json!({"field": "a"});
    let (width, _) = view_of(bar.clone(), json!({"discreteWidth": {"step": 10}}));
    assert!((width - 120.0).abs() < 1e-9, "{width}");
    let (width, _) = view_of(
        bar,
        json!({"discreteWidth": {"step": 10, "for": "position"}}),
    );
    assert!((width - 32.0).abs() < 1e-9, "{width}");
}

#[test]
fn composed_views_take_the_configured_sizes() {
    let layer = json!({"layer": [unit("bar"), unit("line")]});
    assert_eq!(
        view_of(
            layer.clone(),
            json!({"discreteWidth": 200, "continuousHeight": 90})
        ),
        (200.0, 90.0)
    );
    assert_eq!(view_of(layer, json!({"step": 44})), (132.0, 300.0));

    let side_by_side = json!({"hconcat": [
        unit("bar"),
        {"mark": "point", "encoding": {"x": quantitative(), "y": quantitative()}},
    ]});
    let spec = parse(
        side_by_side,
        json!({"discreteWidth": 200, "continuousHeight": 90, "continuousWidth": 70}),
    )
    .unwrap();
    let ChartKind::VegaComposition(node) = &spec.kind else {
        panic!("expected a composition");
    };
    let VegaCompositionNode::Concat(concat) = node.as_ref() else {
        panic!("expected hconcat");
    };
    let sizes: Vec<_> = concat
        .children
        .iter()
        .map(|child| match child {
            VegaCompositionNode::Unit(unit) => (unit.spec.width, unit.spec.height),
            _ => panic!("expected units"),
        })
        .collect();
    assert_eq!(sizes, [(200.0, 90.0), (70.0, 90.0)]);
}

#[test]
fn strict_mode_rejects_invalid_sizes() {
    for view in [
        json!({"continuousWidth": 0}),
        json!({"continuousHeight": {"step": 20}}),
        json!({"discreteWidth": "wide"}),
        json!({"step": -1}),
        json!({"step": {"step": 20}}),
    ] {
        let error = parse(unit("bar"), view.clone()).unwrap_err();
        assert!(error.contains("config.view."), "{view}: {error}");
    }
}

#[test]
fn binned_ticks_are_counted_for_the_configured_view() {
    let binned = |sizes: Value| {
        let mut spec = json!({
            "mark": "bar",
            "encoding": {
                "x": {"field": "from", "type": "quantitative", "bin": "binned"},
                "x2": {"field": "to"},
                "y": {"field": "v", "type": "quantitative"}
            }
        });
        for (key, value) in sizes.as_object().unwrap() {
            spec[key] = value.clone();
        }
        spec
    };
    let step = |spec: Value, view: Value| {
        let mut spec = spec;
        spec["data"] = json!({"values": (0..100)
            .map(|bin| json!({"from": bin, "to": bin + 1, "v": 1}))
            .collect::<Vec<_>>()});
        spec["config"] = json!({ "view": view });
        let svg =
            fulgur_chart::render::render_chart(&vegalite::parse(&spec.to_string(), true).unwrap());
        // The y labels end at 1.
        svg.split("</text>")
            .filter_map(|text| text.rsplit('>').next()?.parse::<f64>().ok())
            .filter(|label| *label > 1.0)
            .fold(f64::INFINITY, f64::min)
    };
    // About one tick per 40 px: 3 ticks at 120 px, 8 at the default 300 px, 20 at 800 px.
    for (sizes, view, expected) in [
        (json!({"width": 120}), json!({}), 50.0),
        (json!({}), json!({"continuousWidth": 120}), 50.0),
        (json!({}), json!({}), 10.0),
        (json!({}), json!({"continuousWidth": 800}), 5.0),
    ] {
        assert_eq!(step(binned(sizes.clone()), view.clone()), expected);
        for operator in ["layer", "hconcat"] {
            let composed = json!({operator: [binned(sizes.clone())]});
            assert_eq!(step(composed, view.clone()), expected, "{operator}");
        }
    }
    // A fitted view is smaller than the width it was given.
    let fitted = json!({"width": 60, "autosize": "fit-x"});
    assert_eq!(step(binned(json!({"width": 60})), json!({})), 50.0);
    assert_eq!(step(binned(fitted), json!({})), 100.0);
}

#[test]
fn typed_schema_takes_the_view_config_of_compositions() {
    for operator in ["layer", "hconcat", "vconcat"] {
        let spec = |config: Value| {
            json!({
                "data": serde_json::from_str::<Value>(DATA).unwrap(),
                operator: [unit("bar")],
                "config": config,
            })
            .to_string()
        };
        let sized = spec(json!({"view": {"step": 30, "continuousHeight": 90}}));
        vegalite::parse(&sized, true).unwrap();
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&sized).unwrap();
        let unknown = spec(json!({"view": {"stepp": 30}}));
        assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&unknown).is_err());
    }
}

#[test]
fn published_schema_and_strict_parser_take_only_positive_sizes() {
    let schema: Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    let step = &schema["$defs"]["VlViewStep"]["properties"]["step"];
    assert_eq!(step["exclusiveMinimum"].as_f64(), Some(0.0));
    for name in ["VlViewSize", "VlDefaultViewSize"] {
        let pixels = &schema["$defs"][name]["anyOf"][0];
        assert_eq!(pixels["type"], "number", "{name}");
        assert_eq!(pixels["exclusiveMinimum"].as_f64(), Some(0.0), "{name}");
    }

    let parse = |key: &str, size: Value| {
        let mut spec = unit("bar");
        spec["data"] = serde_json::from_str(DATA).unwrap();
        spec["config"] = json!({"view": {key: size}});
        vegalite::parse(&spec.to_string(), true)
    };
    for key in ["discreteWidth", "discreteHeight"] {
        for size in [0, -5] {
            assert!(parse(key, json!({"step": size})).is_err(), "{key} {size}");
            assert!(parse(key, json!(size)).is_err(), "{key} {size}");
        }
        assert!(parse(key, json!({"step": 5})).is_ok(), "{key}");
        assert!(parse(key, json!(5)).is_ok(), "{key}");
    }
}

#[test]
fn a_layer_takes_the_continuous_size_when_any_view_has_a_continuous_scale() {
    let points = json!({"mark": "point", "encoding": {"x": quantitative(), "y": quantitative()}});
    let across = json!({"mark": "rule", "encoding": {"y": quantitative()}});
    let down = json!({"mark": "rule", "encoding": {"x": quantitative()}});
    for (config, expected) in [
        (json!({"discreteWidth": 500, "discreteHeight": 500}), 300.0),
        (
            json!({
                "discreteWidth": 80, "continuousWidth": 50,
                "discreteHeight": 80, "continuousHeight": 50,
            }),
            50.0,
        ),
        (
            json!({"step": 90, "continuousWidth": 50, "continuousHeight": 50}),
            50.0,
        ),
    ] {
        for rule in [&across, &down] {
            for layer in [json!([points, rule]), json!([rule, points])] {
                let size = view_of(json!({"layer": layer}), config.clone());
                assert_eq!(size, (expected, expected), "{layer} {config}");
            }
        }
        // Without a scale in any view the discrete size stays.
        let (width, _) = view_of(json!({"layer": [across, across]}), config.clone());
        assert_ne!(width, expected, "{config}");
    }
}

#[test]
fn schema_and_strict_parser_take_an_empty_config_but_not_null() {
    for (config, valid) in [
        (json!({}), true),
        (json!({"view": {}}), true),
        (json!(null), false),
        (json!({"view": null}), false),
    ] {
        for spec in [
            unit("bar"),
            unit("point"),
            unit("line"),
            json!({"layer": [unit("bar")]}),
            json!({"hconcat": [unit("bar")]}),
        ] {
            let mut spec = spec;
            spec["data"] = serde_json::from_str(DATA).unwrap();
            spec["config"] = config.clone();
            let spec = spec.to_string();
            let schema = serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec);
            assert_eq!(schema.is_ok(), valid, "{spec}");
            assert_eq!(vegalite::parse(&spec, true).is_ok(), valid, "{spec}");
        }
    }
}

#[test]
fn published_schema_does_not_take_a_null_config() {
    let schema: Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    for (definition, member, expected) in [
        ("VlLayerSpec", "config", "VlCompositionConfig"),
        ("VlHConcatSpec", "config", "VlCompositionConfig"),
        ("VlVConcatSpec", "config", "VlCompositionConfig"),
        ("VlConcatSpec", "config", "VlCompositionConfig"),
        ("VlRepeatSpec", "config", "VlCompositionConfig"),
        ("VlBarSpec", "config", "VlUnitConfig"),
        ("VlPointSpec", "config", "VlUnitConfig"),
        ("VlCompositionConfig", "view", "VlViewConfig"),
        ("VlUnitConfig", "view", "VlViewConfig"),
    ] {
        let definition = &schema["$defs"][definition];
        let property = &definition["properties"][member];
        assert_eq!(property["$ref"], format!("#/$defs/{expected}"));
        assert!(property.get("anyOf").is_none(), "{property}");
        let required = definition["required"].as_array();
        assert!(required.is_none_or(|names| !names.contains(&json!(member))));
    }
}
