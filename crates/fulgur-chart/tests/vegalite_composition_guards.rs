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

// FCHART-3 / FCHART-5: a nested layer whose scene is rescanned once per leaf.
#[test]
fn rejects_nested_layer_with_excessive_legend_scan_work() {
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
    let err = validate(&json).unwrap_err();
    assert!(err.contains("legend work"), "{err}");
}

// A concat never rescans or strips its first child, so a large layer placed first is not
// charged legend scan work it never performs.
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
    validate(&json).expect("first concat child is not rescanned");
}

// A nested concat that is itself stripped by its parent recurses into its first child too,
// so a large layer placed first inside it must still be charged.
#[test]
fn rejects_large_layer_first_in_nested_scanned_concat() {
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
    let err = validate(&json).unwrap_err();
    assert!(err.contains("legend work"), "{err}");
}

// A concat with only independent legends never strips its children, so a large layer
// placed second is not charged legend scan work.
#[test]
fn accepts_large_layer_in_concat_with_independent_legends() {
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
    validate(&json).expect("independent concat legends are never stripped");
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

// FCHART-4: the shared color domain is drawn as a legend in every leaf. Parsing caps the
// domain at max_series, and legend label matching is now hashed, so the largest accepted
// shape renders promptly.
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

// FCHART-3: a nested layer's axis labels stay in its scene, so the legend strip scan
// visits them once per leaf. A rect leaf with many axis labels must count toward the
// scan estimate even though it draws few marks.
#[test]
fn rejects_layer_scan_dominated_by_axis_labels() {
    use fulgur_chart::guard::validate_vega_composition;
    use fulgur_chart::ir::{ChartKind, VegaCompositionNode};

    let rect = r#"{"mark":"rect","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"nominal"},"color":{"field":"c","type":"nominal"}}}"#;
    let layer = vec![rect; 20].join(",");
    let json = format!(
        r#"{{"data":{{"values":[{{"a":"x0","b":"y0","v":1,"c":"c0"}}]}},
        "hconcat":[{{"mark":"point","encoding":{{"x":{{"field":"v","type":"quantitative"}},"y":{{"field":"v","type":"quantitative"}},"color":{{"field":"c","type":"nominal"}}}}}},{{"layer":[{layer}]}}]}}"#
    );
    let mut spec = vegalite::parse(&json, false).expect("composition parses");
    let limits = InputLimits {
        max_categorical_primitives: 1_000,
        ..InputLimits::default()
    };
    validate_vega_composition(&spec, &limits).expect("small layer is accepted");

    fn first_rect_leaf(
        node: &mut VegaCompositionNode,
    ) -> Option<&mut fulgur_chart::ir::VegaCompositionLeaf> {
        match node {
            VegaCompositionNode::Unit(leaf) => {
                matches!(leaf.spec.kind, ChartKind::VegaRect { .. }).then_some(leaf)
            }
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
    leaf.scales.x = None;
    // Give the layer a shared color legend so the concat strips it as a duplicate.
    leaf.spec.legend_title = Some("c".to_string());
    leaf.spec.legend_options.title_display = true;
    let ChartKind::VegaRect {
        x_labels, cells, ..
    } = &mut leaf.spec.kind
    else {
        panic!("expected a rect leaf");
    };
    // 20 leaves × ~300 axis labels exceeds the 4,000 scan budget; the single drawn cell
    // per leaf does not.
    *x_labels = (0..300).map(|i| format!("x{i}")).collect();
    for row in cells.iter_mut() {
        row.resize(300, None);
    }

    let err = validate_vega_composition(&spec, &limits).unwrap_err();
    assert!(err.contains("legend work"), "{err}");
}

// A concat only strips a later child when that child repeats a shared legend, so a large
// layer without color or size legends placed second is not charged legend scan work.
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
    validate(&json).expect("no legends means no strip scan");
}

// A concat strip only reaches descendants through concats that share the stripped channel,
// so a nested concat that shares only size legends stops a color strip.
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
    validate(&json).expect("color strip does not reach a concat with independent color legends");
}

// FCHART-4: once a named series enables a leaf's legend, every series (unnamed ones included)
// draws an entry even without points, so a rescanned layer of such leaves counts them toward
// the scan estimate.
#[test]
fn rejects_layer_scan_dominated_by_local_legends() {
    use fulgur_chart::guard::validate_vega_composition;
    use fulgur_chart::ir::{ChartKind, LegendPos, VegaCompositionNode};

    // Only the first series is named; the rest are unnamed but still drawn in the legend.
    fn add_local_legends(node: &mut VegaCompositionNode, entries: usize) {
        match node {
            VegaCompositionNode::Unit(leaf) => {
                let template = leaf.spec.series[0].clone();
                leaf.spec.legend = LegendPos::Right;
                leaf.spec.series = (0..entries)
                    .map(|i| {
                        let mut series = template.clone();
                        series.name = if i == 0 {
                            "s0".to_string()
                        } else {
                            String::new()
                        };
                        series.points.clear();
                        series
                    })
                    .collect();
            }
            VegaCompositionNode::Layer(layer) => layer
                .children
                .iter_mut()
                .for_each(|child| add_local_legends(child, entries)),
            VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => concat
                .children
                .iter_mut()
                .for_each(|child| add_local_legends(child, entries)),
        }
    }

    let units = vec![point_unit(); 20].join(",");
    let json = format!(
        r#"{{"data":{{"values":[{{"x":1,"y":1}}]}},
        "encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}}}},
        "layer":[{{"layer":[{units}],"resolve":{{"legend":{{"color":"independent"}}}}}},{}]}}"#,
        point_unit()
    );
    let mut spec = vegalite::parse(&json, false).expect("composition parses");
    let limits = InputLimits {
        max_categorical_primitives: 1_000,
        ..InputLimits::default()
    };
    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("expected a composition");
    };
    let VegaCompositionNode::Layer(outer) = root.as_mut() else {
        panic!("expected a layer");
    };
    let inner = &mut outer.children[0];

    add_local_legends(inner, 2);
    validate_vega_composition(&spec, &limits).expect("small local legends are accepted");

    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        unreachable!();
    };
    let VegaCompositionNode::Layer(outer) = root.as_mut() else {
        unreachable!();
    };
    add_local_legends(&mut outer.children[0], 20);
    let error = validate_vega_composition(&spec, &limits).expect_err("local legends are scanned");
    assert!(error.contains("legend work"), "{error}");
}

// A legend title that is not displayed does not enable a leaf's legend, so unnamed series
// add no legend entries.
#[test]
fn hidden_legend_title_adds_no_legend_entries() {
    use fulgur_chart::guard::validate_vega_composition;
    use fulgur_chart::ir::{ChartKind, LegendPos, VegaCompositionNode};

    let json = format!(
        r#"{{"data":{{"values":[{{"x":1,"y":1}}]}},
        "encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"quantitative"}}}},
        "layer":[{}]}}"#,
        point_unit()
    );
    let mut spec = vegalite::parse(&json, false).expect("composition parses");
    let limits = InputLimits {
        max_categorical_primitives: 30,
        ..InputLimits::default()
    };
    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("expected a composition");
    };
    let VegaCompositionNode::Layer(layer) = root.as_mut() else {
        panic!("expected a layer");
    };
    let VegaCompositionNode::Unit(leaf) = &mut layer.children[0] else {
        panic!("expected a unit");
    };
    let template = leaf.spec.series[0].clone();
    leaf.spec.legend = LegendPos::Right;
    leaf.spec.legend_title = Some("hidden".to_string());
    leaf.spec.legend_options.title_display = false;
    leaf.spec.series = (0..20)
        .map(|_| {
            let mut series = template.clone();
            series.name.clear();
            series.points.clear();
            series
        })
        .collect();
    validate_vega_composition(&spec, &limits).expect("no legend is drawn");
}

fn first_leaf_matching(
    node: &mut fulgur_chart::ir::VegaCompositionNode,
    pred: fn(&fulgur_chart::ir::ChartKind) -> bool,
) -> Option<&mut fulgur_chart::ir::VegaCompositionLeaf> {
    use fulgur_chart::ir::VegaCompositionNode;
    match node {
        VegaCompositionNode::Unit(leaf) => pred(&leaf.spec.kind).then_some(leaf),
        VegaCompositionNode::Layer(layer) => layer
            .children
            .iter_mut()
            .find_map(|child| first_leaf_matching(child, pred)),
        VegaCompositionNode::HConcat(concat) | VegaCompositionNode::VConcat(concat) => concat
            .children
            .iter_mut()
            .find_map(|child| first_leaf_matching(child, pred)),
    }
}

// FCHART-3: tick leaves draw their own category axis labels, which the legend strip scan
// visits once per leaf, so they count toward the scan estimate.
#[test]
fn rejects_layer_scan_dominated_by_tick_axis_labels() {
    use fulgur_chart::guard::validate_vega_composition;
    use fulgur_chart::ir::ChartKind;

    let tick = r#"{"mark":"tick","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}"#;
    let layer = vec![tick; 20].join(",");
    let json = format!(
        r#"{{"data":{{"values":[{{"a":"x0","v":1,"c":"c0"}}]}},
        "hconcat":[{{"mark":"point","encoding":{{"x":{{"field":"v","type":"quantitative"}},"y":{{"field":"v","type":"quantitative"}},"color":{{"field":"c","type":"nominal"}}}}}},{{"layer":[{layer}]}}]}}"#
    );
    let mut spec = vegalite::parse(&json, false).expect("composition parses");
    let limits = InputLimits {
        max_categorical_primitives: 1_000,
        ..InputLimits::default()
    };
    validate_vega_composition(&spec, &limits).expect("small layer is accepted");

    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("expected a composition");
    };
    let leaf = first_leaf_matching(root, |kind| matches!(kind, ChartKind::VegaTick(_)))
        .expect("tick leaf");
    leaf.scales.x = None;
    leaf.spec.legend_title = Some("c".to_string());
    leaf.spec.legend_options.title_display = true;
    let ChartKind::VegaTick(data) = &mut leaf.spec.kind else {
        panic!("expected a tick leaf");
    };
    data.x_categories = (0..300).map(|i| format!("x{i}")).collect();

    let err = validate_vega_composition(&spec, &limits).unwrap_err();
    assert!(err.contains("legend work"), "{err}");
}

// Legend probes on concat children recurse into shared layers, so a subtree nested past
// max_vega_composition_depth must be rejected by the depth check, not probed.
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
