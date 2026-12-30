use fulgur_chart::schema::VegaLiteSpec;
use fulgur_chart::{
    frontend::vegalite,
    ir::{ChartKind, VegaCompositionNode},
};

#[test]
fn vegalite_composition_schema_accepts_each_operator_and_recursive_children() {
    let layer = r#"{
      "layer":[
        {"mark":"bar"},
        {"mark":{"type":"line","point":true}}
      ],
      "data":{"values":[{"day":"Mon","sales":4}]},
      "encoding":{
        "x":{"field":"day","type":"nominal"},
        "y":{"field":"sales","type":"quantitative"}
      },
      "resolve":{
        "scale":{"x":"shared","color":"independent","opacity":"shared"},
        "axis":{"x":"shared"},
        "legend":{"color":"independent"}
      }
    }"#;
    let hconcat = r#"{
      "hconcat":[
        {"mark":"point","encoding":{"x":{"field":"x"},"y":{"field":"y"}}},
        {"mark":"square","encoding":{"x":{"field":"x"},"y":{"field":"y"}}}
      ],
      "data":{"values":[{"x":1,"y":2}]},
      "spacing":12
    }"#;
    let nested_vconcat = r#"{
      "vconcat":[
        {
          "layer":[{"mark":"bar"},{"mark":"line"}],
          "data":{"values":[{"day":"Mon","sales":4}]},
          "encoding":{"x":{"field":"day"},"y":{"field":"sales"}}
        },
        {
          "hconcat":[
            {"mark":"circle","encoding":{"x":{"field":"x"},"y":{"field":"y"}}}
          ],
          "data":{"values":[{"x":1,"y":2}]}
        }
      ]
    }"#;

    assert!(
        serde_json::from_str::<VegaLiteSpec>(layer).is_ok(),
        "typed schema must accept inherited layer data and encoding"
    );
    assert!(
        serde_json::from_str::<VegaLiteSpec>(hconcat).is_ok(),
        "typed schema must accept inherited hconcat data"
    );
    assert!(
        serde_json::from_str::<VegaLiteSpec>(nested_vconcat).is_ok(),
        "typed schema must accept recursively nested composition operators"
    );
}

#[test]
fn vegalite_composition_schema_rejects_empty_arrays_and_unknown_composition_keys() {
    for json in [
        r#"{"layer":[]}"#,
        r#"{"hconcat":[]}"#,
        r#"{"vconcat":[]}"#,
        r#"{"layer":[{"mark":"bar"}],"futureOption":true}"#,
        r#"{"layer":[{"mark":"bar"}],"resolve":{"scale":{"z":"shared"}}}"#,
    ] {
        assert!(
            serde_json::from_str::<VegaLiteSpec>(json).is_err(),
            "composition schema accepted malformed spec: {json}"
        );
    }
}

#[test]
fn vegalite_composition_layers_take_the_first_explicit_view_size() {
    let spec = vegalite::parse(
        r#"{"layer":[
          {"mark":"point","width":100,"data":{"values":[{"x":1,"y":2}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}},
          {"mark":"point","width":120,"data":{"values":[{"x":1,"y":2}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}
        ]}"#,
        true,
    )
    .expect("conflicting layer widths resolve like Vega-Lite");
    let fulgur_chart::ir::ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition expected")
    };
    let fulgur_chart::ir::VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer expected")
    };
    // Vega-Lite warns about the conflict and uses the first width.
    assert_eq!((layer.view_width, layer.view_height), (100.0, 300.0));
}

#[test]
fn vegalite_composition_generated_schema_is_recursive_and_requires_children() {
    let schema =
        serde_json::to_value(schemars::schema_for!(VegaLiteSpec)).expect("schema serializes");
    let definitions = &schema["$defs"];

    for (definition, operator) in [
        ("VlLayerSpec", "layer"),
        ("VlHConcatSpec", "hconcat"),
        ("VlVConcatSpec", "vconcat"),
        ("VlConcatSpec", "concat"),
    ] {
        let children = &definitions[definition]["properties"][operator];
        assert_eq!(
            children["minItems"], 1,
            "{definition}.{operator} must describe at least one child"
        );
        assert!(
            children["items"]["$ref"].as_str().is_some(),
            "{definition}.{operator} must use the recursive child schema"
        );
    }
}

#[test]
fn vegalite_composition_inherits_and_overrides_data_and_encoding() {
    let json = r#"{
      "data":{"values":[{"day":"Mon","base":4,"current":5}]},
      "encoding":{"x":{"field":"day","type":"nominal"},"y":{"field":"base","type":"quantitative"}},
      "layer":[
        {"mark":"bar"},
        {"mark":"line","encoding":{"y":{"field":"current","type":"quantitative"}}},
        {"mark":"bar","data":{"values":[{"day":"Tue","base":8}]}}
      ]
    }"#;

    let parsed = vegalite::parse(json, true).expect("composition parses");
    let ChartKind::VegaComposition(root) = &parsed.kind else {
        panic!("composition root expected: {:?}", parsed.kind);
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer root expected");
    };
    let leaves = layer
        .children
        .iter()
        .map(|node| match node {
            VegaCompositionNode::Unit(leaf) => &leaf.spec,
            _ => panic!("unit leaf expected"),
        })
        .collect::<Vec<_>>();
    assert_eq!(leaves[0].categories, ["Mon"]);
    assert_eq!(leaves[0].series[0].values, [4.0]);
    assert_eq!(leaves[1].categories, ["Mon"]);
    assert_eq!(leaves[1].series[0].values, [5.0]);
    assert_eq!(leaves[2].categories, ["Tue"]);
    assert_eq!(leaves[2].series[0].values, [8.0]);
}

#[test]
fn vegalite_composition_accepts_boxplot_unit_marks_in_both_modes() {
    let json = r#"{
      "layer":[{"mark":"boxplot"}],
      "data":{"values":[{"value":1}]},
      "encoding":{"y":{"field":"value","type":"quantitative"}}
    }"#;

    for strict in [false, true] {
        let parsed = vegalite::parse(json, strict).expect("boxplot composition parses");
        let ChartKind::VegaComposition(root) = &parsed.kind else {
            panic!("composition root expected: {:?}", parsed.kind);
        };
        let VegaCompositionNode::Layer(layer) = root.as_ref() else {
            panic!("layer root expected");
        };
        let [VegaCompositionNode::Unit(leaf)] = layer.children.as_slice() else {
            panic!("one boxplot leaf expected: {:?}", layer.children);
        };
        assert!(matches!(leaf.spec.kind, ChartKind::VegaBoxPlot(_)));
    }
}

#[test]
fn vegalite_layer_accepts_text_leaf_with_inherited_data() {
    let json = r##"{
      "data":{"values":[
        {"x":1,"y":3,"label":"North","group":"A","size":10},
        {"x":9,"y":7,"label":"South","group":"B","size":20}
      ]},
      "encoding":{
        "x":{"field":"x","type":"quantitative"},
        "y":{"field":"y","type":"quantitative"}
      },
      "layer":[
        {"mark":"point"},
        {"mark":"text","encoding":{"text":{"field":"label"}}}
      ]
    }"##;
    let spec = vegalite::parse(json, true).expect("text mark leaf should share inherited data");
    let ChartKind::VegaComposition(root) = spec.kind else {
        panic!("composition chart kind expected")
    };
    let VegaCompositionNode::Layer(layer) = *root else {
        panic!("layer node expected")
    };
    let VegaCompositionNode::Unit(text) = &layer.children[1] else {
        panic!("second child should be a text unit")
    };
    let ChartKind::VegaText(data) = &text.spec.kind else {
        panic!("text child should keep its dedicated IR")
    };
    assert_eq!(data.marks.len(), 2);
    assert_eq!(data.marks[0].text, "North");
    assert_eq!(data.marks[1].text, "South");
}

#[test]
fn composition_preflight_counts_expanded_text_label_bytes_across_leaves() {
    let json = r#"{"data":{"values":[{"x":0,"y":0,"label":"AB"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}},"layer":[{"mark":{"type":"text","font":"x"}},{"mark":{"type":"text","font":"x"}}]}"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: 3,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("expanded labels across layer leaves exceed the shared budget");
    assert!(error.contains("text label bytes 4"), "{error}");
}

#[test]
fn composition_preflight_counts_expanded_font_attribute_bytes_across_leaves() {
    let json = r#"{"data":{"values":[{"x":0,"y":0,"label":"A"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}},"layer":[{"mark":{"type":"text","font":"&"}},{"mark":{"type":"text","font":"&"}}]}"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: 11,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("expanded font attributes across layer leaves exceed the shared budget");
    assert!(error.contains("bytes 12"), "{error}");

    let exact_limit = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: 12,
        ..Default::default()
    };
    assert!(
        vegalite::parse_with_limits(json, true, &exact_limit).is_ok(),
        "expanded labels and font attributes at the shared limit should parse"
    );
}

#[test]
fn composition_preflight_counts_default_font_attributes_across_leaves() {
    let json = r#"{"data":{"values":[{"x":0,"y":0,"label":"A"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}},"layer":[{"mark":"text"},{"mark":"text"}]}"#;
    let default_font_family = "Noto Sans JP, sans-serif";
    let expanded_bytes = default_font_family.len() * 2 + 2;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: expanded_bytes - 1,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("default font attributes across leaves exceed the shared text budget");
    assert!(
        error.contains(&format!("bytes {expanded_bytes}")),
        "{error}"
    );

    let exact_limit = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: expanded_bytes,
        ..Default::default()
    };
    assert!(
        vegalite::parse_with_limits(json, true, &exact_limit).is_ok(),
        "labels plus default font attributes at the composition limit should parse"
    );
}

#[test]
fn shared_measurement_scales_infer_horizontal_boxplot_and_error_mark_types() {
    let horizontal_boxplot = r#"{
      "resolve":{"scale":{"x":"shared"}},
      "hconcat":[
        {
          "mark":"boxplot",
          "data":{"values":[
            {"group":"A","value":1},
            {"group":"A","value":2},
            {"group":"A","value":3},
            {"group":"A","value":4}
          ]},
          "encoding":{"x":{"field":"value"},"y":{"field":"group"}}
        },
        {
          "mark":"point",
          "data":{"values":[{"x":2,"y":3}]},
          "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}
        }
      ]
    }"#;
    let horizontal_error_mark = r#"{
      "resolve":{"scale":{"x":"shared"}},
      "hconcat":[
        {
          "mark":{"type":"errorbar","orient":"horizontal"},
          "data":{"values":[{"group":"A","value":1},{"group":"A","value":3}]},
          "encoding":{"x":{"field":"value"},"y":{"field":"group"}}
        },
        {
          "mark":"point",
          "data":{"values":[{"x":2,"y":3}]},
          "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}
        }
      ]
    }"#;

    for json in [horizontal_boxplot, horizontal_error_mark] {
        let parsed = vegalite::parse(json, false).expect("horizontal measurement scale is shared");
        assert!(matches!(parsed.kind, ChartKind::VegaComposition(_)));
    }
}

#[test]
fn vegalite_composition_rejects_unsupported_nodes_in_both_modes() {
    let cases = [
        (
            r#"{"layer":[{"mark":"bar"},{"mark":"line","transform":[{"extent":"v","param":"e"}]}],"data":{"values":[{"x":"A","y":1}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}"#,
            "layer[1].transform",
        ),
        (
            r#"{"layer":[{"mark":"bar","data":{"url":"https://example.test/data.json"},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}]}"#,
            "layer[0].data.url",
        ),
        (
            r#"{"mark":"bar","layer":[{"mark":"line"}]}"#,
            "mark cannot be combined with a composition operator",
        ),
        (
            r#"{"layer":[{"mark":"arc","data":{"values":[{"category":"a","value":1}]},"encoding":{"theta":{"field":"value"},"color":{"field":"category"}}}]}"#,
            "layer[0] uses a mark that cannot share a Cartesian layer frame",
        ),
    ];

    for strict in [false, true] {
        for (json, expected_path) in cases {
            let error = vegalite::parse(json, strict).unwrap_err();
            assert!(
                error.contains(expected_path),
                "strict={strict}, expected {expected_path:?} in {error:?}"
            );
        }
    }
}

#[test]
fn composition_guard_counts_reused_data_and_primitives_across_leaves() {
    let json = r#"{
      "data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},
      "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}},
      "layer":[{"mark":"bar"},{"mark":"bar"}]
    }"#;
    let point_limit = fulgur_chart::guard::InputLimits {
        max_total_data_points: 3,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, false, &point_limit).unwrap_err();
    assert!(error.contains("max_total_data_points"), "{error}");

    let parsed = vegalite::parse(json, false).expect("input parses before primitive guard");
    let primitive_limit = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 3,
        ..Default::default()
    };
    let error = fulgur_chart::guard::validate_spec(&parsed, &primitive_limit).unwrap_err();
    assert!(
        error.contains("primitive") || error.contains("limit"),
        "{error}"
    );

    let depth_limit = fulgur_chart::guard::InputLimits {
        max_vega_composition_depth: 1,
        ..Default::default()
    };
    assert!(vegalite::parse_with_limits(
        r#"{"layer":[{"mark":"bar","data":{"values":[{"x":"A","y":1}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}]}"#,
        false,
        &depth_limit,
    )
    .is_ok());
    let nested = r#"{"layer":[{"layer":[{"mark":"bar","data":{"values":[{"x":"A","y":1}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}]}]}"#;
    let error = vegalite::parse_with_limits(nested, false, &depth_limit).unwrap_err();
    assert!(error.contains("max_vega_composition_depth"), "{error}");
}

#[test]
fn composition_guard_aggregates_stroke_dash_expansion_across_error_marks() {
    let dash = vec!["1"; 64].join(",");
    let json = format!(
        r##"{{"data":{{"values":[{{"x":"A","low":2,"high":8}}]}},"encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"low","type":"quantitative"}},"y2":{{"field":"high"}}}},"layer":[{{"mark":{{"type":"errorbar","rule":{{"strokeDash":[{dash}]}},"ticks":false}}}},{{"mark":{{"type":"errorbar","rule":{{"strokeDash":[{dash}]}},"ticks":false}}}}]}}"##
    );
    let mut spec = vegalite::parse(&json, false).expect("two errorbar leaves parse");
    let ChartKind::VegaComposition(root) = &mut spec.kind else {
        panic!("composition root expected");
    };
    let VegaCompositionNode::Layer(layer) = root.as_mut() else {
        panic!("layer root expected");
    };
    let expanded_ranges = 7_813;
    for child in &mut layer.children {
        let VegaCompositionNode::Unit(leaf) = child else {
            panic!("errorbar leaf expected");
        };
        let center = leaf.spec.series[0].values[0];
        let ChartKind::ErrorMark(data) = &mut leaf.spec.kind else {
            panic!("error mark kind expected");
        };
        let range = data.ranges[0].clone();
        data.ranges = vec![range; expanded_ranges];
        leaf.spec.series[0].values = vec![center; expanded_ranges];
    }

    let error = fulgur_chart::guard::validate_vega_composition(
        &spec,
        &fulgur_chart::guard::InputLimits::default(),
    )
    .unwrap_err();
    assert!(
        error.contains("composition strokeDash expansion"),
        "{error}"
    );
    assert!(error.contains("1000064"), "{error}");
}

#[test]
fn composition_preflights_sparse_bar_expansion_across_leaves() {
    let json = r#"{
      "encoding": {
        "x": {"field":"cat","type":"nominal"},
        "y": {"field":"val","type":"quantitative"},
        "color": {"field":"group","type":"nominal"}
      },
      "layer": [
        {"mark":"bar","data":{"values":[
          {"cat":"A","val":1,"group":"x"},
          {"cat":"B","val":1,"group":"y"}
        ]}},
        {"mark":{"type":"bar"},"data":{"values":[
          {"cat":"A","val":1,"group":"x"},
          {"cat":"B","val":1,"group":"y"}
        ]}}
      ]
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 5,
        max_categorical_primitives: 5,
        ..Default::default()
    };

    let error = vegalite::parse_with_limits(json, false, &limits).unwrap_err();
    assert!(error.contains("categorical bar"), "{error}");
    assert!(error.contains("8"), "{error}");
}

#[test]
fn composition_guard_aggregates_geoshape_points_and_primitives_across_views() {
    let json = r#"{
      "data":{"values":{"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[1,2]}}
      ]}},
      "hconcat":[{"mark":"geoshape"},{"mark":"geoshape"}]
    }"#;

    let point_limit = fulgur_chart::guard::InputLimits {
        max_total_data_points: 1,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, false, &point_limit).unwrap_err();
    assert!(error.contains("max_total_data_points"), "{error}");

    let primitive_limit = fulgur_chart::guard::InputLimits {
        max_geo_primitives: 1,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, false, &primitive_limit).unwrap_err();
    assert!(error.contains("max_geo_primitives"), "{error}");
}

#[test]
fn composition_guard_counts_actual_boxplot_primitives_across_views() {
    let json = r##"{
      "data":{"values":[
        {"group":"A","value":1},
        {"group":"A","value":2},
        {"group":"A","value":3},
        {"group":"A","value":4}
      ]},
      "hconcat":[
        {"mark":{"type":"boxplot","extent":"min-max","box":{"stroke":"#000000"}},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}},
        {"mark":{"type":"boxplot","extent":"min-max","box":{"stroke":"#000000"}},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}},
        {"mark":{"type":"boxplot","extent":"min-max","box":{"stroke":"#000000"}},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}}
      ]
    }"##;
    // Each view draws two whiskers, a box with its outline, and a median.
    let limits = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 14,
        ..Default::default()
    };

    let error = vegalite::parse_with_limits(json, false, &limits).unwrap_err();
    assert!(error.contains("max_categorical_primitives"), "{error}");
}

#[test]
fn size_legend_title_respects_label_limit() {
    let json = r#"{
      "hconcat":[{
        "mark":"point",
        "data":{"values":[{"x":1,"y":2,"amount":3}]},
        "encoding":{
          "x":{"field":"x","type":"quantitative"},
          "y":{"field":"y","type":"quantitative"},
          "size":{"field":"amount","type":"quantitative","legend":{"title":"large title"}}
        }
      }]
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_label_bytes: 4,
        ..Default::default()
    };

    let error = vegalite::parse_with_limits(json, false, &limits).unwrap_err();
    assert!(error.contains("legend text length"), "{error}");
}

#[test]
fn vegalite_composition_schema_accepts_text_mark_layer_leaf() {
    let json = r#"{
      "data":{"values":[{"x":1,"y":2,"label":"A"}]},
      "encoding":{
        "x":{"field":"x","type":"quantitative"},
        "y":{"field":"y","type":"quantitative"}
      },
      "layer":[
        {"mark":"point"},
        {"mark":"text","encoding":{"text":{"field":"label"}}}
      ]
    }"#;

    assert!(
        serde_json::from_str::<VegaLiteSpec>(json).is_ok(),
        "typed schema should accept text as a composition mark"
    );
}

#[test]
fn rule_rejects_stringified_category_collisions_on_shared_composition_scales() {
    let specs = [
        r##"{"layer":[
          {"mark":"rule","data":{"values":[{"x":1}]},"encoding":{"x":{"field":"x","type":"nominal"}}},
          {"mark":"rule","data":{"values":[{"x":"1"}]},"encoding":{"x":{"field":"x","type":"nominal"}}}
        ]}"##,
        r##"{"layer":[
          {"mark":"rule","data":{"values":[{"x":1,"group":1}]},"encoding":{"x":{"field":"x","type":"quantitative"},"color":{"field":"group","type":"nominal"}}},
          {"mark":"point","data":{"values":[{"x":2,"y":3,"group":"1"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}
        ]}"##,
        r##"{"layer":[
          {"mark":"point","data":{"values":[{"x":1,"y":1,"group":1}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}},
          {"mark":"point","data":{"values":[{"x":2,"y":2,"group":"1"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}},
          {"mark":"rule","data":{"values":[{"x":3,"group":1}]},"encoding":{"x":{"field":"x","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}
        ]}"##,
        r##"{"layer":[
          {"mark":"rule","data":{"values":[{"start":2,"end":1,"y":1}]},"encoding":{"x":{"field":"start","type":"nominal"},"x2":{"field":"end"},"y":{"field":"y","type":"quantitative"}}},
          {"mark":"bar","data":{"values":[{"x":"1","y":1}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}
        ]}"##,
        r##"{"layer":[
          {"mark":"rule","data":{"values":[{"x":3,"start":2,"end":1}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"start","type":"nominal"},"y2":{"field":"end"}}},
          {"mark":"bar","data":{"values":[{"x":1,"y":"1"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"nominal"}}}
        ]}"##,
    ];

    for json in specs {
        let result = vegalite::parse(json, true);

        assert!(
            result
                .as_ref()
                .is_err_and(|error| error.contains("JSON value types")),
            "shared rule scales should reject colliding category labels, got {result:?}"
        );
    }

    let independent_scales = r##"{"layer":[
      {"mark":"rule","data":{"values":[{"x":1}]},"encoding":{"x":{"field":"x","type":"nominal"}}},
      {"mark":"rule","data":{"values":[{"x":"1"}]},"encoding":{"x":{"field":"x","type":"nominal"}}}
    ],"resolve":{"scale":{"x":"independent"}}}"##;
    assert!(vegalite::parse(independent_scales, true).is_ok());
}

#[test]
fn vegalite_composition_resolves_aggregate_per_layer_after_inheritance() {
    let aggregated = r#"{
      "data":{"values":[{"d":"Mon","v":2},{"d":"Mon","v":4},{"d":"Tue","v":9}]},
      "encoding":{"x":{"field":"d","type":"nominal"}},
      "layer":[
        {"mark":"bar","encoding":{"y":{"field":"v","type":"quantitative","aggregate":"sum"}}},
        {"mark":"line","encoding":{"y":{"field":"v","type":"quantitative","aggregate":"sum"}}}
      ]
    }"#;
    let pre_aggregated = r#"{
      "data":{"values":[{"d":"Mon","sum_v":6},{"d":"Tue","sum_v":9}]},
      "encoding":{"x":{"field":"d","type":"nominal"}},
      "layer":[
        {"mark":"bar","encoding":{"y":{"field":"sum_v","type":"quantitative","title":"Sum of v"}}},
        {"mark":"line","encoding":{"y":{"field":"sum_v","type":"quantitative","title":"Sum of v"}}}
      ]
    }"#;
    for strict in [false, true] {
        let render = |json: &str| {
            fulgur_chart::render::render_chart(&vegalite::parse(json, strict).unwrap())
        };
        assert_eq!(render(aggregated), render(pre_aggregated));
    }
}

#[test]
fn horizontal_bar_shares_value_x_and_category_y_scales_in_a_layer() {
    let json = r#"{
      "data":{"values":[{"c":"A","v":28},{"c":"B","v":55},{"c":"C","v":43}]},
      "encoding":{
        "y":{"field":"c","type":"nominal"},
        "x":{"field":"v","type":"quantitative"}
      },
      "layer":[{"mark":"bar"},{"mark":"tick"}]
    }"#;
    for strict in [false, true] {
        let parsed = vegalite::parse(json, strict).expect("horizontal bar + tick layer parses");
        let ChartKind::VegaComposition(root) = &parsed.kind else {
            panic!("composition root expected: {:?}", parsed.kind);
        };
        let VegaCompositionNode::Layer(layer) = root.as_ref() else {
            panic!("layer root expected");
        };
        let VegaCompositionNode::Unit(bar) = &layer.children[0] else {
            panic!("bar unit expected");
        };
        assert!(matches!(
            bar.spec.kind,
            ChartKind::Bar {
                horizontal: true,
                ..
            }
        ));
        assert!(matches!(
            bar.scales.x,
            Some(fulgur_chart::ir::VegaScaleDomain::Numeric { .. })
        ));
        assert!(matches!(
            &bar.scales.y,
            Some(fulgur_chart::ir::VegaScaleDomain::Categories(categories))
                if categories == &["A", "B", "C"]
        ));
    }
}

#[test]
fn untyped_and_typed_horizontal_bars_share_scales_in_a_layer() {
    // 片方は type 省略 (データから横棒と推論)、もう片方は明示 type。
    // 共有スケールの種類判定も横棒の推論に合わせる必要がある。
    for untyped_mark in [r#""bar""#, r#"{"type":"bar","orient":"horizontal"}"#] {
        let json = format!(
            r#"{{
          "data":{{"values":[{{"c":"A","v":28}},{{"c":"B","v":55}}]}},
          "layer":[
            {{"mark":{untyped_mark},"encoding":{{"x":{{"field":"v"}},"y":{{"field":"c"}}}}}},
            {{"mark":"bar","encoding":{{
              "x":{{"field":"v","type":"quantitative"}},
              "y":{{"field":"c","type":"nominal"}}
            }}}}
          ]
        }}"#
        );
        for strict in [false, true] {
            let parsed = vegalite::parse(&json, strict)
                .unwrap_or_else(|error| panic!("{untyped_mark} strict={strict}: {error}"));
            let ChartKind::VegaComposition(root) = &parsed.kind else {
                panic!("composition root expected: {:?}", parsed.kind);
            };
            let VegaCompositionNode::Layer(layer) = root.as_ref() else {
                panic!("layer root expected");
            };
            for child in &layer.children {
                let VegaCompositionNode::Unit(bar) = child else {
                    panic!("bar unit expected");
                };
                assert!(matches!(
                    bar.spec.kind,
                    ChartKind::Bar {
                        horizontal: true,
                        ..
                    }
                ));
                assert!(matches!(
                    bar.scales.x,
                    Some(fulgur_chart::ir::VegaScaleDomain::Numeric { .. })
                ));
            }
        }
    }
}

#[test]
fn layer_views_count_the_categories_of_the_shared_domain() {
    // Each layer has two categories; the shared x domain has four, so the default view is
    // four 20px steps wide, as in Vega-Lite.
    let spec = vegalite::parse(
        r#"{"layer":[
          {"mark":"bar","data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}},
          {"mark":"bar","data":{"values":[{"x":"C","y":1},{"x":"D","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}
        ]}"#,
        true,
    )
    .unwrap();
    let fulgur_chart::ir::ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition expected")
    };
    let fulgur_chart::ir::VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer expected")
    };
    assert_eq!((layer.view_width, layer.view_height), (80.0, 300.0));
}

#[test]
fn concat_views_count_the_categories_of_a_shared_domain() {
    // Each view has two categories; the shared x domain has four, so every view is four
    // 20px steps wide, as Vega-Lite sizes a vconcat sharing x. A nested layer grows too.
    let bars = |a: &str, b: &str| {
        format!(
            r#"{{"mark":"bar","data":{{"values":[{{"x":"{a}","y":1}},{{"x":"{b}","y":2}}]}},"encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}}}}}}"#
        )
    };
    for kind in ["vconcat", "hconcat"] {
        let spec = vegalite::parse(
            &format!(
                r#"{{"resolve":{{"scale":{{"x":"shared"}}}},"{kind}":[{},{{"layer":[{}]}}]}}"#,
                bars("A", "B"),
                bars("C", "D")
            ),
            true,
        )
        .unwrap_or_else(|error| panic!("{kind}: {error}"));
        let fulgur_chart::ir::ChartKind::VegaComposition(root) = &spec.kind else {
            panic!("composition expected")
        };
        let fulgur_chart::ir::VegaCompositionNode::Concat(concat) = root.as_ref() else {
            panic!("concat expected")
        };
        let fulgur_chart::ir::VegaCompositionNode::Unit(leaf) = &concat.children[0] else {
            panic!("unit expected")
        };
        assert_eq!((leaf.spec.width, leaf.spec.height), (80.0, 300.0), "{kind}");
        let fulgur_chart::ir::VegaCompositionNode::Layer(layer) = &concat.children[1] else {
            panic!("layer expected")
        };
        assert_eq!(
            (layer.view_width, layer.view_height),
            (80.0, 300.0),
            "{kind}"
        );
        let fulgur_chart::ir::VegaCompositionNode::Unit(inner) = &layer.children[0] else {
            panic!("unit expected")
        };
        assert_eq!(inner.spec.width, 80.0, "{kind}");
    }
}

#[test]
fn concat_sharing_reaches_nested_concats_and_respects_nested_resolution() {
    use fulgur_chart::ir::VegaCompositionNode as Node;
    let bars = |a: &str, b: &str| {
        format!(
            r#"{{"mark":"bar","data":{{"values":[{{"x":"{a}","y":1}},{{"x":"{b}","y":2}}]}},"encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}}}}}}"#
        )
    };
    let parse = |json: String| {
        let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
        let fulgur_chart::ir::ChartKind::VegaComposition(root) = spec.kind else {
            panic!("composition expected")
        };
        *root
    };
    let children = |node: &Node| match node {
        Node::Concat(concat) => concat.children.clone(),
        _ => panic!("concat expected"),
    };
    let unit_width = |node: &Node| match node {
        Node::Unit(leaf) => leaf.spec.width,
        _ => panic!("unit expected"),
    };
    let layer_view = |node: &Node| match node {
        Node::Layer(layer) => layer.view_width,
        _ => panic!("layer expected"),
    };

    // A nested vconcat that shares x too takes part in the shared scale: all six categories
    // size every view. Without a `resolve` of its own its views keep their own scales, as in
    // Vega-Lite.
    let nested = |resolve: &str| {
        parse(format!(
            r#"{{"resolve":{{"scale":{{"x":"shared"}}}},"vconcat":[{{{resolve}"vconcat":[{},{}]}},{}]}}"#,
            bars("A", "B"),
            bars("C", "D"),
            bars("E", "F")
        ))
    };
    let widths = |root: &Node| {
        let outer = children(root);
        let inner = children(&outer[0]);
        [
            unit_width(&inner[0]),
            unit_width(&inner[1]),
            unit_width(&outer[1]),
        ]
    };
    assert_eq!(widths(&nested("")), [40.0; 3]);
    let root = nested(r#""resolve":{"scale":{"x":"shared"}},"#);
    assert_eq!(widths(&root), [120.0; 3]);
    let outer = children(&root);
    let Node::Concat(inner_concat) = &outer[0] else {
        unreachable!()
    };
    assert!(inner_concat.width >= 120.0, "{}", inner_concat.width);

    // A nested hconcat sharing y keeps its own shared y count when the parent shares
    // only x: each view stays four 20px steps tall.
    let rects = |a: &str, b: &str, y1: &str, y2: &str| {
        format!(
            r#"{{"mark":"point","data":{{"values":[{{"x":"{a}","y":"{y1}"}},{{"x":"{b}","y":"{y2}"}}]}},"encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"nominal"}}}}}}"#
        )
    };
    let root = parse(format!(
        r#"{{"resolve":{{"scale":{{"x":"shared","y":"independent"}}}},"vconcat":[{{"resolve":{{"scale":{{"x":"shared","y":"shared"}}}},"hconcat":[{},{}]}},{}]}}"#,
        rects("A", "B", "P", "Q"),
        rects("C", "D", "R", "S"),
        rects("E", "F", "T", "U")
    ));
    let outer = children(&root);
    let inner = children(&outer[0]);
    let unit_height = |node: &Node| match node {
        Node::Unit(leaf) => leaf.spec.height,
        _ => panic!("unit expected"),
    };
    assert_eq!([unit_height(&inner[0]), unit_height(&inner[1])], [80.0; 2]);
    assert_eq!(unit_width(&inner[0]), 120.0);

    // A layer that resolves x independently keeps its own two categories.
    let root = parse(format!(
        r#"{{"resolve":{{"scale":{{"x":"shared"}}}},"vconcat":[{},{},{{"resolve":{{"scale":{{"x":"independent"}}}},"layer":[{}]}}]}}"#,
        bars("A", "B"),
        bars("C", "D"),
        bars("E", "F")
    ));
    let outer = children(&root);
    assert_eq!(unit_width(&outer[0]), 80.0);
    assert_eq!(layer_view(&outer[2]), 40.0);

    // A step width on a nested layer counts the shared categories and, like in Vega-Lite,
    // applies to every view of the shared scale.
    let root = parse(format!(
        r#"{{"resolve":{{"scale":{{"x":"shared"}}}},"vconcat":[{},{{"width":{{"step":40}},"layer":[{}]}}]}}"#,
        bars("A", "B"),
        bars("C", "D")
    ));
    let outer = children(&root);
    assert_eq!(unit_width(&outer[0]), 160.0);
    assert_eq!(layer_view(&outer[1]), 160.0);
}

#[test]
fn nested_layers_keep_their_first_step_request() {
    // Vega-Lite keeps the first child's step (10px per category) for the nested layer;
    // the unsized sibling's default 20px step must not win once the layer is wrapped.
    let bar = r#"{"mark":"bar","data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#;
    let stepped = bar.replacen('{', r#"{"width":{"step":10},"#, 1);
    let spec = vegalite::parse(
        &format!(r#"{{"layer":[{{"layer":[{stepped},{bar}]}}]}}"#),
        true,
    )
    .unwrap();
    let fulgur_chart::ir::ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition expected")
    };
    let fulgur_chart::ir::VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer expected")
    };
    assert_eq!(layer.view_width, 20.0);
}

#[test]
fn concat_views_accept_step_sizes() {
    for strict in [false, true] {
        let spec = vegalite::parse(
            r#"{"hconcat":[{"mark":"bar","width":{"step":40},
              "data":{"values":[{"x":"A","y":1},{"x":"B","y":2},{"x":"C","y":3}]},
              "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}]}"#,
            strict,
        )
        .unwrap_or_else(|error| panic!("strict {strict}: {error}"));
        let fulgur_chart::ir::ChartKind::VegaComposition(root) = &spec.kind else {
            panic!("composition expected")
        };
        let fulgur_chart::ir::VegaCompositionNode::Concat(concat) = root.as_ref() else {
            panic!("hconcat expected")
        };
        let fulgur_chart::ir::VegaCompositionNode::Unit(leaf) = &concat.children[0] else {
            panic!("unit expected")
        };
        assert_eq!((leaf.spec.width, leaf.spec.height), (120.0, 300.0));
    }
}

#[test]
fn typed_schema_accepts_step_view_sizes() {
    for spec in [
        r#"{"mark":"bar","width":{"step":40},"height":200,
          "data":{"values":[{"x":"A","y":1}]},
          "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#,
        r#"{"hconcat":[{"mark":"bar","width":{"step":40,"for":"position"},
          "data":{"values":[{"x":"A","y":1}]},
          "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}]}"#,
    ] {
        assert!(
            serde_json::from_str::<VegaLiteSpec>(spec).is_ok(),
            "typed schema must accept step sizes: {spec}"
        );
        vegalite::parse(spec, true).unwrap_or_else(|error| panic!("{spec}: {error}"));
    }
}

#[test]
fn titled_nested_layers_keep_the_view_size_of_their_siblings() {
    let spec = vegalite::parse(
        r#"{"width":300,"height":200,"data":{"values":[{"a":"A","b":1},{"a":"B","b":3}]},
          "layer":[
            {"title":"Inner","layer":[{"mark":"bar","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}}]},
            {"mark":"line","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}}
          ]}"#,
        false,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition expected")
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer expected")
    };
    let VegaCompositionNode::Layer(nested) = &layer.children[0] else {
        panic!("nested layer expected")
    };
    let VegaCompositionNode::Unit(line) = &layer.children[1] else {
        panic!("unit expected")
    };
    assert_eq!((nested.width, nested.height), (300.0, 200.0));
    assert_eq!((line.spec.width, line.spec.height), (300.0, 200.0));
    // Titles stand around the view and take nothing from it.
    assert_eq!((nested.view_width, nested.view_height), (300.0, 200.0));
}

#[test]
fn tick_and_text_units_accept_step_heights() {
    // Vega-Lite 6.5.0 sizes both views 300×80.
    for (mark, extra) in [("tick", ""), ("text", r#","text":{"field":"t"}"#)] {
        let source = format!(
            r#"{{"mark":"{mark}","height":{{"step":40}},
              "data":{{"values":[{{"x":1,"y":"A","t":"hi"}},{{"x":2,"y":"B","t":"yo"}}]}},
              "encoding":{{"x":{{"field":"x","type":"quantitative"}},"y":{{"field":"y","type":"nominal"}}{extra}}}}}"#
        );
        for strict in [false, true] {
            let spec = vegalite::parse(&source, strict)
                .unwrap_or_else(|error| panic!("{mark} strict {strict}: {error}"));
            assert_eq!((spec.width, spec.height), (300.0, 80.0), "{mark}");
        }
    }
}

fn root_layer_view(source: &str) -> (f64, f64) {
    let spec = vegalite::parse(source, false).unwrap_or_else(|error| panic!("{error}"));
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("composition expected")
    };
    let VegaCompositionNode::Layer(layer) = root.as_ref() else {
        panic!("layer expected")
    };
    (layer.view_width, layer.view_height)
}

#[test]
fn nested_layers_grow_with_the_shared_domain() {
    // Vega-Lite 6.5.0: two nested layers with A/B and C/D share a 4-step x scale (80 px).
    let view = root_layer_view(
        r#"{"layer":[
          {"layer":[{"mark":"bar","data":{"values":[{"x":"A","y":1},{"x":"B","y":2}]},
            "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}]},
          {"layer":[{"mark":"bar","data":{"values":[{"x":"C","y":1},{"x":"D","y":2}]},
            "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}]}]}"#,
    );
    assert_eq!(view, (80.0, 300.0));
}

#[test]
fn a_null_size_is_not_the_first_explicit_size() {
    // Vega-Lite 6.5.0 takes the second layer's 100 px.
    let view = root_layer_view(
        r#"{"data":{"values":[{"x":1,"y":1}]},"layer":[
          {"mark":"point","width":null,"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}},
          {"mark":"point","width":100,"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}}]}"#,
    );
    assert_eq!(view, (100.0, 300.0));
}
