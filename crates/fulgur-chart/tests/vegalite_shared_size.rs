//! View sizes of layered and concatenated Vega-Lite views that share a position scale.
//! The expected sizes were read from Vega-Lite 6.5 charts drawn by Vega 6.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, VegaCompositionNode};
use serde_json::{Value, json};

const STEP: fn(u32) -> Value = |step| json!({"step": step});

/// A bar of four categories, `width` wide.
fn bar(width: Value) -> Value {
    let mut unit = json!({"mark": "bar", "encoding": {
        "x": {"field": "k", "type": "nominal"},
        "y": {"field": "v", "type": "quantitative"},
    }});
    if !width.is_null() {
        unit["width"] = width;
    }
    unit
}

fn line(width: Value) -> Value {
    let mut unit = bar(width);
    unit["mark"] = json!("line");
    unit
}

/// [`bar`] with its bands split into four groups.
fn grouped(width: Value) -> Value {
    let mut unit = bar(width);
    unit["encoding"]["xOffset"] = json!({"field": "k"});
    unit
}

/// The width of every unit view of a composition.
fn widths(composition: Value) -> Vec<f64> {
    fn collect(node: &VegaCompositionNode, widths: &mut Vec<f64>) {
        match node {
            VegaCompositionNode::Unit(leaf) => widths.push(leaf.spec.width),
            VegaCompositionNode::Layer(layer) => {
                layer
                    .children
                    .iter()
                    .for_each(|child| collect(child, widths));
            }
            VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
                concat
                    .children
                    .iter()
                    .for_each(|child| collect(child, widths));
            }
        }
    }
    let mut spec = composition;
    spec["data"] = json!({"values": [
        {"k": "a", "v": 1}, {"k": "b", "v": 2}, {"k": "c", "v": 3}, {"k": "d", "v": 4},
    ]});
    let strict = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let ChartKind::VegaComposition(root) = &strict.kind else {
        panic!("composition");
    };
    let mut widths = Vec::new();
    collect(root, &mut widths);
    widths
}

fn assert_all(composition: Value, expected: f64) {
    let label = composition.to_string();
    for width in widths(composition) {
        assert!(
            (width - expected).abs() < 1e-9,
            "{label}: {width}, not {expected}"
        );
    }
}

fn layer(units: &[Value]) -> Value {
    json!({"layer": units})
}

fn stacked(units: &[Value]) -> Value {
    json!({"vconcat": units, "resolve": {"scale": {"x": "shared"}}})
}

#[test]
fn a_step_on_one_view_applies_to_every_view_of_the_scale() {
    for compose in [layer, stacked] {
        assert_all(compose(&[bar(STEP(30)), line(Value::Null)]), 120.0);
        assert_all(compose(&[line(Value::Null), bar(STEP(30))]), 120.0);
        // The largest step wins, and a step wins over a number.
        assert_all(compose(&[bar(STEP(30)), bar(STEP(50))]), 200.0);
        assert_all(
            compose(&[bar(STEP(50)), bar(STEP(30)), bar(Value::Null)]),
            200.0,
        );
        assert_all(compose(&[bar(STEP(30)), bar(json!(100))]), 120.0);
    }
    // Through a nested layer too.
    let nested = json!({"layer": [bar(Value::Null), bar(STEP(30))]});
    assert_all(stacked(&[bar(Value::Null), nested]), 120.0);
}

#[test]
fn the_first_number_applies_to_every_view_of_the_scale() {
    for compose in [layer, stacked] {
        assert_all(compose(&[bar(json!(100)), bar(json!(200))]), 100.0);
        assert_all(compose(&[bar(json!(100)), bar(Value::Null)]), 100.0);
    }
    let point = |width: u32| {
        json!({"mark": "point", "width": width, "encoding": {
            "x": {"field": "v", "type": "quantitative"},
            "y": {"field": "k", "type": "nominal"},
        }})
    };
    // Beside each other as well, and on a continuous scale.
    let beside = json!({"hconcat": [point(100), point(200)],
        "resolve": {"scale": {"x": "shared"}}});
    assert_all(beside, 100.0);
}

#[test]
fn a_view_without_the_scale_takes_the_shared_size() {
    let bare = json!({"mark": "tick", "encoding": {
        "y": {"field": "v", "type": "quantitative"},
    }});
    assert_all(stacked(&[bar(STEP(30)), bare.clone()]), 120.0);
    assert_all(stacked(&[bare, bar(STEP(30))]), 120.0);
}

#[test]
fn independent_scales_keep_their_own_steps() {
    let views = json!({"vconcat": [bar(STEP(30)), bar(STEP(50)), bar(Value::Null)]});
    assert_eq!(widths(views), [120.0, 200.0, 80.0]);
}

#[test]
fn grouped_bars_share_the_step_of_a_category() {
    for compose in [layer, stacked] {
        // The first view decides the padding around the categories: 4 or 4.2 steps.
        assert_all(compose(&[bar(STEP(30)), grouped(Value::Null)]), 120.0);
        assert_all(compose(&[grouped(Value::Null), bar(STEP(30))]), 126.0);
        assert_all(compose(&[bar(Value::Null), grouped(Value::Null)]), 80.0);
        assert_all(compose(&[grouped(Value::Null), bar(Value::Null)]), 420.0);
        // A step per group makes the category step 30 * 4, less the first view's padding.
        assert_all(compose(&[grouped(STEP(30)), bar(Value::Null)]), 630.0);
        assert_all(
            compose(&[bar(Value::Null), grouped(STEP(30))]),
            30.0 * 4.0 / 0.9 * 4.0,
        );
        assert_all(compose(&[line(Value::Null), grouped(STEP(30))]), 480.0);
    }
    let position = json!({"step": 30, "for": "position"});
    assert_all(layer(&[grouped(position)]), 126.0);
}
