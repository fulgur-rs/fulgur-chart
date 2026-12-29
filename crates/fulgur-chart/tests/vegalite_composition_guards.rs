//! Composition-wide resource guards for shared legends and shared scale domains.
#![cfg(feature = "default-font")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::{InputLimits, validate_spec};

/// Parsing already runs the composition guard; a rejection at either stage counts.
fn validate(json: &str) -> Result<(), String> {
    let spec = vegalite::parse(json, false)?;
    validate_spec(&spec, &InputLimits::default())
}

fn point_unit() -> &'static str {
    r#"{"mark":"point"}"#
}

fn render_quickly(json: &str) {
    let spec = vegalite::parse(json, false).expect("composition parses");
    validate_spec(&spec, &InputLimits::default()).expect("valid");
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let started = std::time::Instant::now();
    fulgur_chart::layout::build_scene_checked(&spec, &measurer).expect("renders");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "took {:?}",
        started.elapsed()
    );
}

// FCHART-3 / FCHART-5: legends are merged before layout, so a nested layer's scene is not
// searched for them once per leaf.
#[test]
fn accepts_large_layer_sharing_the_legend_of_an_earlier_view() {
    let rows: Vec<String> = (0..1_000)
        .map(|i| format!(r#"{{"x":{i},"y":{i},"c":"c{}"}}"#, i % 10))
        .collect();
    let nested = vec![point_unit(); 255].join(",");
    let encoding = r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"c","type":"nominal"}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{}]}},
        "hconcat":[{{"mark":"point","encoding":{encoding}}},{{"encoding":{encoding},"layer":[{}]}}]}}"#,
        rows.join(","),
        nested
    );
    validate(&json).expect("shared legends cost nothing per leaf");
}

#[test]
fn accepts_large_layer_as_first_concat_child() {
    let rows: Vec<String> = (0..1_000)
        .map(|i| format!(r#"{{"x":{i},"y":{i},"c":"c{}"}}"#, i % 10))
        .collect();
    let nested = vec![point_unit(); 255].join(",");
    let encoding = r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"c","type":"nominal"}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{}]}},
        "hconcat":[{{"encoding":{encoding},"layer":[{}]}},{{"mark":"point","encoding":{encoding}}}]}}"#,
        rows.join(","),
        nested
    );
    validate(&json).expect("large first child");
}

#[test]
fn accepts_large_layer_first_in_nested_concat() {
    let rows: Vec<String> = (0..1_000)
        .map(|i| format!(r#"{{"x":{i},"y":{i},"c":"c{}"}}"#, i % 10))
        .collect();
    let nested = vec![point_unit(); 255].join(",");
    let encoding = r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"c","type":"nominal"}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{}]}},
        "hconcat":[{{"mark":"point","encoding":{encoding}}},{{"hconcat":[{{"encoding":{encoding},"layer":[{}]}}]}}]}}"#,
        rows.join(","),
        nested
    );
    validate(&json).expect("shared legends cost nothing per leaf");
}

#[test]
fn rejects_independent_legends_taller_than_the_scene_limit() {
    let rows: Vec<String> = (0..1_000)
        .map(|i| format!(r#"{{"x":{i},"y":{i},"c":"c{}"}}"#, i % 10))
        .collect();
    let nested = vec![point_unit(); 255].join(",");
    let encoding = r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"c","type":"nominal"}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{}]}},
        "resolve":{{"legend":{{"color":"independent","size":"independent"}}}},
        "hconcat":[{{"mark":"point","encoding":{encoding}}},{{"encoding":{encoding},"layer":[{}]}}]}}"#,
        rows.join(","),
        nested
    );
    // Each layer keeps its own legend, so only a canvas with room for all of them is accepted.
    let err = validate(&json).unwrap_err();
    assert!(err.contains("scene height"), "{err}");
}

fn layer_of_disjoint_units(units: usize, per_unit: usize, mark: &str, channel: &str) -> String {
    let children: Vec<String> = (0..units)
        .map(|unit| {
            let rows: Vec<String> = (0..per_unit)
                .map(|i| format!(r#"{{"k":"u{unit}v{i}","x":{i},"y":{i}}}"#))
                .collect();
            let encoding = if channel == "color" {
                r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"k","type":"nominal"}}"#
            } else {
                r#"{"x":{"field":"k","type":"nominal"},"y":{"field":"y","type":"quantitative"}}"#
            };
            format!(
                r#"{{"mark":"{mark}","data":{{"values":[{}]}},"encoding":{encoding}}}"#,
                rows.join(",")
            )
        })
        .collect();
    format!(r#"{{"layer":[{}]}}"#, children.join(","))
}

// FCHART-4: the shared color domain is resolved in every leaf. Parsing caps the
// domain at max_series, so the largest accepted shape renders promptly.
#[test]
fn shared_color_domain_across_many_leaves_renders_promptly() {
    render_quickly(&layer_of_disjoint_units(128, 7, "point", "color"));
}

// FCHART-16: disjoint categorical x domains are unioned and cloned into every leaf.
#[test]
fn rejects_shared_position_domain_multiplied_by_leaves() {
    let err = validate(&layer_of_disjoint_units(128, 100, "bar", "x")).unwrap_err();
    assert!(
        err.contains("shared scale domain")
            || err.contains("primitive count")
            // 12,800 shared categories make a view wider than the canvas limit.
            || err.contains("width must be between 1 and 32768 px"),
        "{err}"
    );
}

#[test]
fn small_shared_layers_still_validate() {
    validate(&layer_of_disjoint_units(4, 10, "point", "color")).unwrap();
    validate(&layer_of_disjoint_units(4, 10, "bar", "x")).unwrap();
}

// FCHART-16: shared x and y domains re-grid each rect leaf to their full product.
#[test]
fn rejects_rect_grid_expanded_by_shared_x_and_y_domains() {
    let children: Vec<String> = (0..32)
        .map(|unit| {
            let rows: Vec<String> = (0..100)
                .map(|i| format!(r#"{{"a":"u{unit}x{i}","b":"u{unit}y{i}","v":{i}}}"#))
                .collect();
            format!(
                r#"{{"mark":"rect","data":{{"values":[{}]}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"nominal"}},"color":{{"field":"v","type":"quantitative"}}}}}}"#,
                rows.join(",")
            )
        })
        .collect();
    let json = format!(r#"{{"layer":[{}]}}"#, children.join(","));
    let err = validate(&json).unwrap_err();
    // 3,200 shared categories on each axis make a view larger than the canvas limit.
    assert!(
        err.contains("rect grid cells") || err.contains("width must be between 1 and 32768 px"),
        "{err}"
    );
}

// The x domain is applied before the y domain, so a directly built IR whose shared y
// domain is smaller than its local rows first widens every local row to the shared x
// width. The guard must bound that intermediate grid, not only the final product.
#[test]
fn rejects_rect_grid_intermediate_rows_widened_by_shared_x() {
    use fulgur_chart::guard::validate_vega_composition;
    use fulgur_chart::ir::{ChartKind, VegaCompositionNode, VegaScaleDomain};

    let rows: Vec<String> = (0..10)
        .map(|i| format!(r#"{{"a":"x0","b":"y{i}","v":{i}}}"#))
        .collect();
    let json = format!(
        r#"{{"layer":[{{"mark":"rect","data":{{"values":[{}]}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"nominal"}},"color":{{"field":"v","type":"quantitative"}}}}}}]}}"#,
        rows.join(",")
    );
    let mut spec = vegalite::parse(&json, false).expect("rect layer parses");
    let limits = InputLimits {
        max_categorical_primitives: 1_000,
        ..InputLimits::default()
    };

    fn first_rect_leaf(
        node: &mut VegaCompositionNode,
    ) -> Option<&mut fulgur_chart::ir::VegaCompositionLeaf> {
        match node {
            VegaCompositionNode::Unit(leaf) => Some(leaf),
            VegaCompositionNode::Layer(layer) => {
                layer.children.iter_mut().find_map(first_rect_leaf)
            }
            VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => {
                concat.children.iter_mut().find_map(first_rect_leaf)
            }
        }
    }
    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("expected a composition");
    };
    let leaf = first_rect_leaf(root).expect("rect leaf");
    let ChartKind::VegaRect {
        cells, y_labels, ..
    } = &leaf.spec.kind
    else {
        panic!("expected a rect leaf");
    };
    assert_eq!((cells.len(), y_labels.len()), (10, 10));
    // Final grid: 200 x 1 = 200 cells. Intermediate after the x pass: 200 x 10 = 2,000.
    leaf.scales.x = Some(VegaScaleDomain::Categories(
        (0..200).map(|i| format!("x{i}")).collect(),
    ));
    leaf.scales.y = Some(VegaScaleDomain::Categories(vec!["y0".to_string()]));

    let err = validate_vega_composition(&spec, &limits).unwrap_err();
    assert!(err.contains("rect grid cells"), "{err}");
}

#[test]
fn accepts_large_layer_without_legends_in_shared_concat() {
    let rows: Vec<String> = (0..1_000)
        .map(|i| format!(r#"{{"x":{i},"y":{i}}}"#))
        .collect();
    let nested = vec![point_unit(); 100].join(",");
    let encoding =
        r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{}]}},
        "hconcat":[{{"mark":"point","encoding":{encoding}}},{{"encoding":{encoding},"layer":[{}]}}]}}"#,
        rows.join(","),
        nested
    );
    validate(&json).expect("no legends");
}

#[test]
fn accepts_large_layer_behind_concat_not_sharing_stripped_channel() {
    let rows: Vec<String> = (0..1_000)
        .map(|i| format!(r#"{{"x":{i},"y":{i},"c":"c{}"}}"#, i % 3))
        .collect();
    let nested = vec![point_unit(); 100].join(",");
    let encoding =
        r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}"#;
    let colored = r#"{"mark":"point","encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{}]}},
        "hconcat":[{colored},{{"hconcat":[{{"hconcat":[{{"encoding":{encoding},"layer":[{nested}]}}],"resolve":{{"legend":{{"color":"independent"}}}}}},{colored}]}}]}}"#,
        rows.join(","),
    );
    validate(&json).expect("nested concat keeps its own legends");
}

// A subtree nested past max_vega_composition_depth must be rejected before it is laid out.
#[test]
fn rejects_deep_shared_layer_chain_under_concat() {
    use fulgur_chart::guard::validate_vega_composition;
    use fulgur_chart::ir::{ChartKind, VegaCompositionNode};

    let encoding = r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"c","type":"nominal"}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{{"x":1,"y":1,"c":"c0"}}]}},
        "hconcat":[{{"mark":"point","encoding":{encoding}}},{{"layer":[{{"mark":"point","encoding":{encoding}}}]}}]}}"#
    );
    let mut spec = vegalite::parse(&json, false).expect("composition parses");
    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("expected a composition");
    };
    let VegaCompositionNode::HConcat(concat) = root.as_mut() else {
        panic!("expected hconcat");
    };
    let template = concat.children[1].clone();
    let mut chain = template.clone();
    for _ in 0..64 {
        let mut wrapper = template.clone();
        let VegaCompositionNode::Layer(layer) = &mut wrapper else {
            panic!("expected layer");
        };
        layer.children = vec![chain];
        chain = wrapper;
    }
    concat.children[1] = chain;

    let err = validate_vega_composition(&spec, &InputLimits::default()).unwrap_err();
    assert!(err.contains("max_vega_composition_depth"), "{err}");
}

// A layer's sole child is never rescaled or stripped by that layer, so wrapping a large
// layer in a single-child layer does not charge legend scan work.
#[test]
fn accepts_large_layer_as_sole_child_of_layer() {
    let rows: Vec<String> = (0..1_000)
        .map(|i| format!(r#"{{"x":{i},"y":{i}}}"#))
        .collect();
    let nested = vec![point_unit(); 100].join(",");
    let encoding =
        r#"{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}"#;
    let json = format!(
        r#"{{"data":{{"values":[{}]}},"encoding":{encoding},"layer":[{{"layer":[{}]}}]}}"#,
        rows.join(","),
        nested
    );
    render_quickly(&json);
}

#[test]
fn composition_legends_count_toward_the_input_limits() {
    let json = r#"{"data":{"values":[{"x":1,"y":1,"c":"north"}]},
        "layer":[{"mark":"point","encoding":{"x":{"field":"x","type":"quantitative"},
            "y":{"field":"y","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}]}"#;
    let mut spec = vegalite::parse(json, true).expect("composition parses");
    let fulgur_chart::ir::ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("expected a composition");
    };
    let legends = &mut root.legends_mut().legends;
    let entry = legends[0].entries[0].clone();
    legends[0].entries = vec![entry; 600];
    let limits = InputLimits {
        max_categorical_primitives: 1_000,
        ..InputLimits::default()
    };
    let err = fulgur_chart::guard::validate_vega_composition(&spec, &limits).unwrap_err();
    assert!(err.contains("primitives"), "{err}");

    let fulgur_chart::ir::ChartKind::VegaComposition(root) = &mut spec.kind else {
        unreachable!()
    };
    let legends = &mut root.legends_mut().legends;
    legends[0].entries.truncate(1);
    legends[0].entries[0].label = "x".repeat(limits.max_label_bytes + 1);
    let err = fulgur_chart::guard::validate_vega_composition(&spec, &limits).unwrap_err();
    assert!(err.contains("legend text length"), "{err}");
}
