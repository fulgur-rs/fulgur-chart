use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{
    ChartKind, ChartSpec, ErrorMarkKind, ErrorMarkOrient, ErrorPosition, LegendPos,
    LineInterpolation, SizeMode, XPositions,
};
use fulgur_chart::palette::VEGALITE_PALETTE;
use fulgur_chart::temporal::parse_rfc3339_millis;

const BAR_SPEC: &str = r#"{
    "mark": "bar",
    "data": {"values": [{"cat":"A","val":3},{"cat":"B","val":5},{"cat":"C","val":2}]},
    "encoding": {"x": {"field":"cat","type":"nominal"}, "y": {"field":"val","type":"quantitative"}}
}"#;

const DOGFOOD_SHAPE: &str = r##"{
  "$schema":"https://vega.github.io/schema/vega-lite/v5.json",
  "title":"qtest nightly trend",
  "width":720,
  "height":320,
  "background":"white",
  "data":{"values":[
    {"timestamp":"2026-07-21T19:21:53Z","metric":"regressions","value":0}
  ]},
  "mark":{"type":"line","point":true,"interpolate":"monotone"},
  "encoding":{
    "x":{"field":"timestamp","type":"temporal","title":"date"},
    "y":{"field":"value","type":"quantitative","title":"subtests"},
    "color":{"field":"metric","type":"nominal","title":"metric",
             "scale":{"scheme":"tableau10"}}
  },
  "config":{"view":{"stroke":null},
            "axis":{"grid":true,"gridOpacity":0.15}}
}"##;

const DOGFOOD_MULTI_SERIES: &str = r##"{
  "mark":{"type":"line","point":true,"interpolate":"monotone"},
  "data":{"values":[
    {"timestamp":"2026-07-01T19:00:00Z","metric":"regressions","value":3},
    {"timestamp":"2026-06-29T19:00:00Z","metric":"candidates","value":2},
    {"timestamp":"2026-07-01T19:00:00Z","metric":"allowlist","value":6},
    {"timestamp":"2026-06-29T19:00:00Z","metric":"regressions","value":1},
    {"timestamp":"2026-07-01T19:00:00Z","metric":"candidates","value":5},
    {"timestamp":"2026-06-29T19:00:00Z","metric":"allowlist","value":4}
  ]},
  "encoding":{
    "x":{"field":"timestamp","type":"temporal","title":"date"},
    "y":{"field":"value","type":"quantitative","title":"subtests"},
    "color":{"field":"metric","type":"nominal","title":"metric"}
  }
}"##;

const CATEGORICAL_LINE_SHAPE: &str = r#"{
  "mark":"line",
  "data":{"values":[{"category":"a","value":1}]},
  "encoding":{
    "x":{"field":"category","type":"nominal"},
    "y":{"field":"value","type":"quantitative"}
  }
}"#;

#[test]
fn categorical_vegalite_x_grid_is_disabled_by_default() {
    let spec = vegalite::parse(BAR_SPEC, true).unwrap();
    assert!(
        !spec.x_axis.grid.display,
        "Chart.js-specific categorical x grids must not alter Vega-Lite defaults"
    );
}

#[test]
fn scatter_vegalite_x_grid_remains_enabled_by_default() {
    let spec = vegalite::parse(
        r#"{
            "mark": "point",
            "data": {"values": [{"x": 1, "y": 2}]},
            "encoding": {
                "x": {"field": "x", "type": "quantitative"},
                "y": {"field": "y", "type": "quantitative"}
            }
        }"#,
        true,
    )
    .unwrap();
    assert!(
        spec.x_axis.grid.display,
        "Vega-Lite scatter keeps the default grid on its quantitative x axis"
    );
}

#[test]
fn temporal_line_sorts_x_and_nominal_color_domain() {
    let spec = vegalite::parse(DOGFOOD_MULTI_SERIES, true).unwrap();
    let expected = vec![
        parse_rfc3339_millis("timestamp", "2026-06-29T19:00:00Z").unwrap(),
        parse_rfc3339_millis("timestamp", "2026-07-01T19:00:00Z").unwrap(),
    ];
    assert_eq!(
        spec.x_positions,
        XPositions::Temporal {
            unix_millis: expected
        }
    );
    assert_eq!(
        spec.series
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        vec!["allowlist", "candidates", "regressions"]
    );
    assert_eq!(
        spec.series.iter().map(|s| s.stroke[0]).collect::<Vec<_>>(),
        VEGALITE_PALETTE[..3]
    );
    assert_eq!(spec.series[0].values, vec![4.0, 6.0]);
}

#[test]
fn temporal_line_sorts_numeric_color_domain_numerically() {
    let json = r#"{
        "mark":"line",
        "data":{"values":[
            {"timestamp":"2026-07-01T00:00:00Z","metric":10,"value":1},
            {"timestamp":"2026-07-01T00:00:00Z","metric":2,"value":2},
            {"timestamp":"2026-07-02T00:00:00Z","metric":10,"value":3},
            {"timestamp":"2026-07-02T00:00:00Z","metric":2,"value":4}
        ]},
        "encoding":{
            "x":{"field":"timestamp","type":"temporal"},
            "y":{"field":"value","type":"quantitative"},
            "color":{"field":"metric","type":"nominal"}
        }
    }"#;

    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(
        spec.series
            .iter()
            .map(|series| series.name.as_str())
            .collect::<Vec<_>>(),
        vec!["2", "10"]
    );
    assert_eq!(
        spec.series
            .iter()
            .map(|series| series.stroke[0])
            .collect::<Vec<_>>(),
        VEGALITE_PALETTE[..2]
    );
}

#[test]
fn temporal_line_sorts_mixed_color_domain_without_collisions() {
    let json = r#"{
        "mark":"line",
        "data":{"values":[
            {"timestamp":"2026-07-01T00:00:00Z","metric":10,"value":1},
            {"timestamp":"2026-07-01T00:00:00Z","metric":"15","value":2},
            {"timestamp":"2026-07-01T00:00:00Z","metric":2,"value":3},
            {"timestamp":"2026-07-01T00:00:00Z","metric":true,"value":4},
            {"timestamp":"2026-07-01T00:00:00Z","metric":"2","value":5},
            {"timestamp":"2026-07-01T00:00:00Z","metric":false,"value":6},
            {"timestamp":"2026-07-01T00:00:00Z","metric":"true","value":7}
        ]},
        "encoding":{
            "x":{"field":"timestamp","type":"temporal"},
            "y":{"field":"value","type":"quantitative"},
            "color":{"field":"metric","type":"nominal"}
        }
    }"#;

    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.series.len(), 7);
    assert_eq!(
        spec.series
            .iter()
            .map(|series| series.name.as_str())
            .collect::<Vec<_>>(),
        // The order every other mark gives the same values.
        vec!["2", "2", "10", "false", "true", "true", "15"]
    );
    assert_eq!(
        spec.series
            .iter()
            .map(|series| series.stroke[0])
            .collect::<Vec<_>>(),
        VEGALITE_PALETTE[..7]
    );
}

#[test]
fn temporal_line_numeric_color_groups_follow_canonical_f64_semantics() {
    let parse = |values: &str| {
        vegalite::parse(
            &format!(
                r#"{{
                    "mark":"line",
                    "data":{{"values":[{values}]}},
                    "encoding":{{
                        "x":{{"field":"timestamp","type":"temporal"}},
                        "y":{{"field":"value","type":"quantitative"}},
                        "color":{{"field":"metric","type":"nominal"}}
                    }}
                }}"#
            ),
            true,
        )
        .unwrap()
    };
    let forward = parse(
        r#"{"timestamp":"2026-07-01T00:00:00Z","metric":9007199254740992,"value":1},
           {"timestamp":"2026-07-01T00:00:00Z","metric":9007199254740993,"value":2},
           {"timestamp":"2026-07-01T00:00:00Z","metric":2,"value":3},
           {"timestamp":"2026-07-01T00:00:00Z","metric":2.0,"value":4},
           {"timestamp":"2026-07-01T00:00:00Z","metric":9999999999999999999,"value":5},
           {"timestamp":"2026-07-01T00:00:00Z","metric":10000000000000000000,"value":6}"#,
    );
    let reverse = parse(
        r#"{"timestamp":"2026-07-01T00:00:00Z","metric":10000000000000000000,"value":6},
           {"timestamp":"2026-07-01T00:00:00Z","metric":9999999999999999999,"value":5},
           {"timestamp":"2026-07-01T00:00:00Z","metric":2.0,"value":4},
           {"timestamp":"2026-07-01T00:00:00Z","metric":2,"value":3},
           {"timestamp":"2026-07-01T00:00:00Z","metric":9007199254740993,"value":2},
           {"timestamp":"2026-07-01T00:00:00Z","metric":9007199254740992,"value":1}"#,
    );
    let series = |spec: &fulgur_chart::ir::ChartSpec| {
        spec.series
            .iter()
            .map(|series| {
                // Records of one instant keep the data order, which differs here.
                let mut values = series.values.clone();
                values.sort_by(f64::total_cmp);
                (series.name.clone(), values, series.stroke[0])
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(series(&forward), series(&reverse));
    assert_eq!(
        series(&forward),
        vec![
            ("2".to_string(), vec![3.0, 4.0], VEGALITE_PALETTE[0]),
            (
                "9007199254740992".to_string(),
                vec![1.0, 2.0],
                VEGALITE_PALETTE[1]
            ),
            (
                "10000000000000000000".to_string(),
                vec![5.0, 6.0],
                VEGALITE_PALETTE[2],
            ),
        ]
    );
}

fn parse_temporal_numeric_groups(values: &str) -> fulgur_chart::ir::ChartSpec {
    vegalite::parse(
        &format!(
            r#"{{
                "mark":"line",
                "data":{{"values":[{values}]}},
                "encoding":{{
                    "x":{{"field":"timestamp","type":"temporal"}},
                    "y":{{"field":"value","type":"quantitative"}},
                    "color":{{"field":"metric","type":"nominal"}}
                }}
            }}"#
        ),
        true,
    )
    .unwrap()
}

#[test]
fn temporal_line_numeric_group_names_canonicalize_signed_zero() {
    let negative_first = parse_temporal_numeric_groups(
        r#"{"timestamp":"2026-07-01T00:00:00Z","metric":-0,"value":1},
           {"timestamp":"2026-07-01T00:00:00Z","metric":0,"value":2}"#,
    );
    let positive_first = parse_temporal_numeric_groups(
        r#"{"timestamp":"2026-07-01T00:00:00Z","metric":0,"value":2},
           {"timestamp":"2026-07-01T00:00:00Z","metric":-0,"value":1}"#,
    );

    for (spec, values) in [(negative_first, [1.0, 2.0]), (positive_first, [2.0, 1.0])] {
        assert_eq!(spec.series.len(), 1);
        assert_eq!(spec.series[0].name, "0");
        assert_eq!(spec.series[0].values, values);
    }
}

#[test]
fn temporal_line_numeric_group_names_use_ecmascript_formatting() {
    let spec = parse_temporal_numeric_groups(
        r#"{"timestamp":"2026-07-01T00:00:00Z","metric":1e-7,"value":1},
           {"timestamp":"2026-07-01T00:00:00Z","metric":1e21,"value":2},
           {"timestamp":"2026-07-01T00:00:00Z","metric":5e-324,"value":3}"#,
    );

    assert_eq!(
        spec.series
            .iter()
            .map(|series| series.name.as_str())
            .collect::<Vec<_>>(),
        vec!["5e-324", "1e-7", "1e+21"]
    );
}

#[test]
fn temporal_line_numeric_group_names_use_ecmascript_length_for_limits() {
    let json = r#"{
        "mark":"line",
        "data":{"values":[
            {"timestamp":"2026-07-01T00:00:00Z","metric":1e21,"value":1}
        ]},
        "encoding":{
            "x":{"field":"timestamp","type":"temporal"},
            "y":{"field":"value","type":"quantitative"},
            "color":{"field":"metric","type":"nominal"}
        }
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_label_bytes: 20,
        ..fulgur_chart::guard::InputLimits::default()
    };

    let spec = vegalite::parse_with_limits(json, true, &limits).unwrap();
    assert_eq!(spec.series[0].name, "1e+21");
}

#[test]
fn temporal_line_keeps_a_vertex_per_record_at_offset_equivalent_timestamps() {
    let json = r#"{
        "mark":"line",
        "data":{"values":[
            {"timestamp":"2026-07-01T19:00:00Z","metric":"a","value":2},
            {"timestamp":"2026-07-02T04:00:00+09:00","metric":"a","value":3}
        ]},
        "encoding":{"x":{"field":"timestamp","type":"temporal"},"y":{"field":"value"},"color":{"field":"metric"}}
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, vec!["2026-07-01T19:00:00Z"]);
    assert_eq!(spec.series[0].values, vec![2.0, 3.0]);
    assert_eq!(spec.series[0].row_categories(), Some(&[0, 0][..]));
    assert_eq!(
        spec.x_positions,
        XPositions::Temporal {
            unix_millis: vec![parse_rfc3339_millis("timestamp", "2026-07-01T19:00:00Z").unwrap()]
        }
    );
}

#[test]
fn temporal_line_does_not_add_up_duplicate_timestamps() {
    let json = r#"{
        "mark":"line",
        "data":{"values":[
            {"timestamp":"2026-07-01T19:00:00Z","metric":"a","value":1e308},
            {"timestamp":"2026-07-02T04:00:00+09:00","metric":"a","value":1e308}
        ]},
        "encoding":{"x":{"field":"timestamp","type":"temporal"},"y":{"field":"value"},"color":{"field":"metric"}}
    }"#;

    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.series[0].values, vec![1e308, 1e308]);
}

#[test]
fn temporal_line_without_color_builds_one_named_series() {
    let json = r#"{
        "mark":"line",
        "data":{"values":[
            {"timestamp":"2026-07-01T00:00:00Z","value":2},
            {"timestamp":"2026-07-02T00:00:00Z","value":3}
        ]},
        "encoding":{
            "x":{"field":"timestamp","type":"temporal"},
            "y":{"field":"value","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.series.len(), 1);
    assert_eq!(spec.series[0].name, "");
    assert_eq!(spec.series[0].values, vec![2.0, 3.0]);
    assert_eq!(spec.legend, LegendPos::None);
    assert_eq!(spec.legend_title, None);
}

#[test]
fn temporal_line_rejects_invalid_timestamp_values() {
    for timestamp in [r#""not-a-date""#, "true"] {
        let json = format!(
            r#"{{"mark":"line","data":{{"values":[{{"timestamp":{timestamp},"value":1}}]}},"encoding":{{"x":{{"field":"timestamp","type":"temporal"}},"y":{{"field":"value"}}}}}}"#
        );
        let err = vegalite::parse(&json, true).unwrap_err();
        assert!(err.contains("timestamp"), "unexpected error: {err}");
        assert!(err.is_ascii(), "error must be English: {err}");
    }
}

#[test]
fn temporal_line_errors_are_english_in_strict_and_non_strict_modes() {
    let cases = [
        r#"{"timestamp":true,"value":1}"#,
        r#"{"value":1}"#,
        r#"{"timestamp":"2026-07-01T00:00:00Z","value":"one"}"#,
        r#"{"timestamp":"2026-07-01T00:00:00Z"}"#,
    ];
    for strict in [false, true] {
        for record in cases {
            let json = format!(
                r#"{{"mark":"line","data":{{"values":[{record}]}},"encoding":{{"x":{{"field":"timestamp","type":"temporal"}},"y":{{"field":"value","type":"quantitative"}}}}}}"#
            );
            let err = vegalite::parse(&json, strict).unwrap_err();
            assert!(err.is_ascii(), "strict={strict}: {err}");
            assert!(err.len() < 240, "strict={strict}: {err}");
            assert!(
                err.contains("timestamp") || err.contains("value"),
                "strict={strict}: {err}"
            );
        }
    }
}

#[test]
fn temporal_line_errors_bound_long_fields_and_unknown_key_paths() {
    let long_field = format!("field-{}-FIELD_TAIL", "x".repeat(600));
    let field_json = format!(
        r#"{{"mark":"line","data":{{"values":[{{"value":1}}]}},"encoding":{{"x":{{"field":"{long_field}","type":"temporal"}},"y":{{"field":"value"}}}}}}"#
    );
    let field_err = vegalite::parse(&field_json, false).unwrap_err();
    assert!(field_err.len() < 240, "{field_err}");
    assert!(!field_err.contains("FIELD_TAIL"), "{field_err}");

    let long_key = format!("key-{}-KEY_TAIL", "y".repeat(600));
    let key_json = DOGFOOD_SHAPE.replace(
        r#""title":"date""#,
        &format!(r#""title":"date","{long_key}":true"#),
    );
    let key_err = vegalite::parse(&key_json, true).unwrap_err();
    assert!(key_err.len() < 240, "{key_err}");
    assert!(!key_err.contains("KEY_TAIL"), "{key_err}");
}

#[test]
fn temporal_line_custom_limits_reject_dense_product_before_allocation() {
    let limits = fulgur_chart::guard::InputLimits {
        max_series: 1,
        max_categories: 10,
        max_categorical_primitives: 10,
        max_total_data_points: 10,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let err = vegalite::parse_with_limits(DOGFOOD_MULTI_SERIES, true, &limits).unwrap_err();
    assert!(err.contains("series"), "{err}");
    assert!(err.contains("pre-allocation"), "{err}");
}

#[test]
fn temporal_line_passes_over_sparse_pairs_after_sorting() {
    let json = r#"{
        "mark":"line",
        "data":{"values":[
            {"timestamp":"2026-07-02T00:00:00Z","metric":"a","value":1},
            {"timestamp":"2026-07-01T00:00:00Z","metric":"b","value":2},
            {"timestamp":"2026-07-01T00:00:00Z","metric":"a","value":3}
        ]},
        "encoding":{"x":{"field":"timestamp","type":"temporal"},"y":{"field":"value"},"color":{"field":"metric"}}
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.series[0].values, vec![3.0, 1.0]);
    assert_eq!(spec.series[1].values[0], 2.0);
    assert!(spec.series[1].values[1].is_nan());
    let style = spec.series[1].line_style.as_ref().unwrap();
    assert_eq!(style.absent_categories, vec![false, true]);
}

#[test]
fn temporal_line_populates_positioned_ir_metadata() {
    let spec = vegalite::parse(DOGFOOD_SHAPE, true).unwrap();
    assert_eq!(
        spec.x_axis.title.as_ref().map(|title| title.text.as_str()),
        Some("date")
    );
    assert_eq!(
        spec.y_axis.title.as_ref().map(|title| title.text.as_str()),
        Some("subtests")
    );
    assert_eq!(spec.legend, LegendPos::Right);
    assert_eq!(spec.legend_title.as_deref(), Some("metric"));
    assert_eq!(spec.size_mode, SizeMode::PlotArea);
    assert_eq!(spec.series[0].stroke_width, 2.0);
    assert_eq!(
        spec.series[0].interpolation,
        LineInterpolation::Vega(fulgur_chart::ir::VegaCurve::MonotoneX)
    );
    // Vega-Lite's overlay point: a size-30 circle, radius sqrt(30) / 2.
    assert_eq!(spec.series[0].point_radius, Some(30f64.sqrt() / 2.0));
    assert!(spec.x_axis.grid.draw_ticks);
    assert!(spec.y_axis.grid.draw_ticks);
    assert_eq!(spec.x_axis.grid.color.unwrap().a, 0.15);
    assert_eq!(spec.y_axis.grid.color.unwrap().a, 0.15);
    assert_eq!(spec.theme.background.unwrap().a, 1.0);
    assert_eq!(
        (
            spec.theme.background.unwrap().r,
            spec.theme.background.unwrap().g,
            spec.theme.background.unwrap().b
        ),
        (255, 255, 255)
    );
}

#[test]
fn vegalite_error_marks_accept_string_and_object_forms() {
    for mark in [
        r#""errorbar""#,
        r##"{"type":"errorbar","extent":"stderr","color":"#336699","opacity":0.7}"##,
    ] {
        let json = format!(
            r#"{{"mark":{mark},"data":{{"values":[{{"x":"a","y":1}},{{"x":"a","y":3}}]}},"encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}}}}}}"#
        );
        let spec = vegalite::parse(&json, true).unwrap();
        assert_eq!(spec.categories, vec!["a"]);
        // Vega-Lite view: one 20px step wide, the continuous 300px tall.
        assert_eq!(spec.width, 20.0);
        assert_eq!(spec.height, 300.0);
        let ChartKind::ErrorMark(data) = &spec.kind else {
            panic!("errorbar mark did not normalize to ErrorMark")
        };
        assert_eq!(data.kind, ErrorMarkKind::ErrorBar);
        assert_eq!(data.orient, ErrorMarkOrient::Vertical);
        assert_eq!(data.ranges.len(), 1);
        assert_eq!(data.ranges[0].position, ErrorPosition::Category(0));
        assert_eq!(data.ranges[0].center, 2.0);
        assert_eq!(data.ranges[0].lower, 1.0);
        assert_eq!(data.ranges[0].upper, 3.0);
    }
}

#[test]
fn vegalite_errorbar_raw_aggregates_by_position_color_and_detail() {
    let json = r##"{
        "mark":{"type":"errorbar","extent":"stdev"},
        "data":{"values":[
            {"x":"a","y":2,"color":"red","detail":"one"},
            {"x":"a","y":4,"color":"red","detail":"one"},
            {"x":"a","y":1,"color":"red","detail":"two"},
            {"x":"a","y":3,"color":"red","detail":"two"},
            {"x":"b","y":8,"color":"blue","detail":"one"},
            {"x":"b","y":10,"color":"blue","detail":"one"},
            {"x":"b","y":6,"color":"blue","detail":"two"},
            {"x":"b","y":8,"color":"blue","detail":"two"}
        ]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"y","type":"quantitative"},
            "color":{"field":"color","type":"nominal"},
            "detail":{"field":"detail","type":"nominal"}
        }
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, vec!["a", "b"]);
    assert_eq!(
        spec.series
            .iter()
            .map(|series| series.name.as_str())
            .collect::<Vec<_>>(),
        vec!["blue", "red"]
    );
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("errorbar mark did not normalize to ErrorMark")
    };
    assert_eq!(data.ranges.len(), 4);
    assert_eq!(
        data.ranges
            .iter()
            .map(|range| range.detail.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("one"), Some("two"), Some("one"), Some("two")]
    );
    assert_eq!(
        data.ranges
            .iter()
            .map(|range| (range.series_index, range.position))
            .collect::<Vec<_>>(),
        vec![
            (1, ErrorPosition::Category(0)),
            (1, ErrorPosition::Category(0)),
            (0, ErrorPosition::Category(1)),
            (0, ErrorPosition::Category(1)),
        ]
    );
    assert_eq!(
        data.ranges
            .iter()
            .map(|range| range.center)
            .collect::<Vec<_>>(),
        vec![3.0, 2.0, 9.0, 7.0]
    );
}

#[test]
fn vegalite_error_mark_raw_measure_uses_encoded_field() {
    let vertical = r##"{
        "mark":{"type":"errorbar","extent":"stdev"},
        "data":{"values":[{"x":"a","reading":2},{"x":"a","reading":4}]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"reading","type":"quantitative"}
        }
    }"##;
    let spec = vegalite::parse(vertical, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("vertical raw errorbar did not normalize to ErrorMark")
    };
    assert_eq!(data.ranges[0].center, 3.0);

    let horizontal = r##"{
        "mark":{"type":"errorbar","orient":"horizontal","extent":"stdev"},
        "data":{"values":[{"score":2,"row":"a"},{"score":4,"row":"a"}]},
        "encoding":{
            "x":{"field":"score","type":"quantitative"},
            "y":{"field":"row","type":"nominal"}
        }
    }"##;
    let spec = vegalite::parse(horizontal, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("horizontal raw errorbar did not normalize to ErrorMark")
    };
    assert_eq!(data.ranges[0].center, 3.0);
}

#[test]
fn vegalite_errorband_raw_builds_ordered_series_ranges() {
    let json = r##"{
        "mark":{"type":"errorband","extent":"iqr"},
        "data":{"values":[
            {"x":"b","y":4,"color":"second"},
            {"x":"a","y":2,"color":"first"},
            {"x":"b","y":8,"color":"second"},
            {"x":"a","y":6,"color":"first"}
        ]},
        "encoding":{
            "x":{"field":"x","type":"ordinal"},
            "y":{"field":"y","type":"quantitative"},
            "color":{"field":"color","type":"nominal"}
        }
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, vec!["a", "b"]);
    assert_eq!(
        spec.series
            .iter()
            .map(|series| series.name.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "second"]
    );
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("errorband mark did not normalize to ErrorMark")
    };
    assert_eq!(data.kind, ErrorMarkKind::ErrorBand);
    assert_eq!(
        data.ranges
            .iter()
            .map(|range| (
                range.series_index,
                range.position,
                range.center,
                range.lower,
                range.upper
            ))
            .collect::<Vec<_>>(),
        vec![
            (1, ErrorPosition::Category(1), 6.0, 5.0, 7.0),
            (0, ErrorPosition::Category(0), 4.0, 3.0, 5.0),
        ]
    );
}

#[test]
fn vegalite_error_mark_accepts_both_preaggregated_forms() {
    let lower_upper = r##"{
        "mark":{"type":"errorbar","orient":"vertical"},
        "data":{"values":[{"x":"a","low":2,"high":8}]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"low","type":"quantitative"},
            "y2":{"field":"high","type":"quantitative"}
        }
    }"##;
    let center_error = r##"{
        "mark":"errorbar",
        "data":{"values":[{"x":"a","center":10,"upper":2,"lower":-3}]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"center","type":"quantitative"},
            "yError":{"field":"upper","type":"quantitative"},
            "yError2":{"field":"lower","type":"quantitative"}
        }
    }"##;
    let lower_upper_spec = vegalite::parse(lower_upper, true).unwrap();
    let ChartKind::ErrorMark(data) = &lower_upper_spec.kind else {
        panic!("lower/upper form did not normalize to ErrorMark")
    };
    assert_eq!(
        (
            data.ranges[0].center,
            data.ranges[0].lower,
            data.ranges[0].upper
        ),
        (5.0, 2.0, 8.0)
    );
    let center_error_spec = vegalite::parse(center_error, true).unwrap();
    let ChartKind::ErrorMark(data) = &center_error_spec.kind else {
        panic!("center/error form did not normalize to ErrorMark")
    };
    assert_eq!(
        (
            data.ranges[0].center,
            data.ranges[0].lower,
            data.ranges[0].upper
        ),
        (10.0, 7.0, 12.0)
    );

    let mirrored_error = r##"{
        "mark":"errorbar",
        "data":{"values":[{"x":"a","center":10,"upper":2}]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"center","type":"quantitative"},
            "yError":{"field":"upper","type":"quantitative"}
        }
    }"##;
    let mirrored_spec = vegalite::parse(mirrored_error, true).unwrap();
    let ChartKind::ErrorMark(data) = &mirrored_spec.kind else {
        panic!("symmetric error form did not normalize to ErrorMark")
    };
    assert_eq!(
        (
            data.ranges[0].center,
            data.ranges[0].lower,
            data.ranges[0].upper
        ),
        (10.0, 8.0, 12.0)
    );
}

#[test]
fn vegalite_error_mark_rejects_malformed_ranges() {
    let cases = [
        (
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","low":8,"high":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low"},"y2":{"field":"high"}}}"##,
            "lower endpoint",
        ),
        (
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","center":10,"upper":2,"lower":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"center"},"yError":{"field":"upper"},"yError2":{"field":"lower"}}}"##,
            "error2",
        ),
        (
            r##"{"mark":{"type":"errorbar","extent":"stderr"},"data":{"values":[{"x":"a","y":1},{"x":"a","y2":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"},"y2":{"field":"y2"}}}"##,
            "extent cannot",
        ),
        (
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","low":1,"high":null}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low"},"y2":{"field":"high"}}}"##,
            "finite number",
        ),
        (
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","high":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low"},"y2":{"field":"high"}}}"##,
            "finite number",
        ),
        (
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","low":1e999,"high":2}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low"},"y2":{"field":"high"}}}"##,
            "number out of range",
        ),
        (
            r##"{"mark":{"type":"errorbar","extent":"stdev"},"data":{"values":[{"x":"a","y":1.7e308},{"x":"a","y":-1.7e308}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"##,
            "standard deviation must be finite",
        ),
        (
            r##"{"mark":"errorbar","data":{"values":[{"x":"a"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"}}}"##,
            "missing or null",
        ),
        (
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","y":1e999}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"}}}"##,
            "number out of range",
        ),
    ];
    for (json, expected) in cases {
        let error = vegalite::parse(json, false).unwrap_err();
        assert!(
            error.contains(expected),
            "expected {expected:?}, got {error:?}"
        );
    }
}

#[test]
fn vegalite_error_extent_rejects_single_sample_groups() {
    for extent in ["stderr", "stdev", "ci"] {
        let json = format!(
            r#"{{"mark":{{"type":"errorbar","extent":"{extent}"}},"data":{{"values":[{{"x":"a","y":2}}]}},"encoding":{{"x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}}}}}}"#
        );
        let error = vegalite::parse(&json, true).unwrap_err();
        assert!(error.contains("at least two"), "{extent}: {error}");
    }
}

#[test]
fn vegalite_error_mark_rejects_unsupported_encoding_in_both_modes() {
    let valid = r##"{"mark":"errorbar","data":{"values":[{"x":"a","y":1},{"x":"a","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"##;
    assert!(vegalite::parse(valid, false).is_ok());
    for strict in [false, true] {
        for json in [
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","y":1},{"x":"a","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"},"size":{"field":"y"}}}"##,
            r##"{"mark":{"type":"errorbar","mystery":true},"data":{"values":[{"x":"a","y":1},{"x":"a","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"}}}"##,
            r##"{"mark":{"type":"errorbar","extent":"variance"},"data":{"values":[{"x":"a","y":1},{"x":"a","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"}}}"##,
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","y":1},{"x":"a","y":3}]},"encoding":{"x":{"field":"x","type":"nominal","scale":{}},"y":{"field":"y"}}}"##,
            r##"{"mark":{"type":"errorbar","orient":"diagonal"},"data":{"values":[{"x":"a","y":1},{"x":"a","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"}}}"##,
            r##"{"mark":{"type":"errorbar","rule":{"width":2}},"data":{"values":[{"x":"a","low":1,"high":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low"},"y2":{"field":"high"}}}"##,
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","y":1},{"x":"a","y":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y"},"opacity":{"field":"alpha"}}}"##,
            r##"{"mark":"errorbar","data":{"values":[{"x":"a","low":1,"high":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"datum":1},"y2":{"field":"high"}}}"##,
        ] {
            assert!(
                vegalite::parse(json, strict).is_err(),
                "strict={strict}: {json}"
            );
        }
    }
}

#[test]
fn vegalite_errorband_rejects_duplicate_independent_positions() {
    let json = r##"{
        "mark":"errorband",
        "data":{"values":[{"x":"a","low":1,"high":3},{"x":"a","low":2,"high":4}]},
        "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low"},"y2":{"field":"high"}}
    }"##;
    assert!(vegalite::parse(json, true).is_err());
}

#[test]
fn vegalite_error_mark_rejects_one_dimensional_interpolation() {
    let json = r##"{
        "mark":{"type":"errorband","interpolate":"monotone","tension":0.5},
        "data":{"values":[{"low":1,"high":3}]},
        "encoding":{"y":{"field":"low","type":"quantitative"},"y2":{"field":"high","type":"quantitative"}}
    }"##;
    let error = vegalite::parse(json, false).unwrap_err();
    assert!(error.contains("one-dimensional"), "{error}");
}

#[test]
fn vegalite_error_mark_normalizes_horizontal_numeric_temporal_and_one_dimensional_positions() {
    let horizontal = r##"{
        "mark":{"type":"errorbar","orient":"horizontal"},
        "data":{"values":[{"x":2,"y":"row"},{"x":4,"y":"row"}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"nominal"}}
    }"##;
    let spec = vegalite::parse(horizontal, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("horizontal errorbar did not normalize to ErrorMark")
    };
    assert_eq!(data.orient, ErrorMarkOrient::Horizontal);
    assert_eq!(data.ranges[0].position, ErrorPosition::Category(0));
    assert_eq!(data.ranges[0].center, 3.0);
    assert_eq!(spec.categories, vec!["row"]);

    let quantitative_position = r##"{
        "mark":{"type":"errorbar","orient":"vertical"},
        "data":{"values":[{"x":5,"y":1},{"x":5,"y":3}]},
        "encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"}}
    }"##;
    let spec = vegalite::parse(quantitative_position, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("quantitative errorbar did not normalize to ErrorMark")
    };
    assert_eq!(data.ranges[0].position, ErrorPosition::Quantitative(5.0));
    assert!(spec.categories.is_empty());

    let temporal_position = r##"{
        "mark":"errorbar",
        "data":{"values":[
            {"x":"2026-09-01T00:00:00Z","y":1},
            {"x":"2026-09-01T00:00:00Z","y":3}
        ]},
        "encoding":{"x":{"field":"x","type":"temporal"},"y":{"field":"y","type":"quantitative"}}
    }"##;
    let spec = vegalite::parse(temporal_position, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("temporal errorbar did not normalize to ErrorMark")
    };
    let millis = parse_rfc3339_millis("x", "2026-09-01T00:00:00Z").unwrap();
    assert_eq!(data.ranges[0].position, ErrorPosition::Temporal(millis));
    assert_eq!(
        spec.x_positions,
        XPositions::Temporal {
            unix_millis: vec![millis]
        }
    );

    let one_dimensional = r##"{
        "mark":"errorbar",
        "data":{"values":[{"y":1},{"y":3}]},
        "encoding":{"y":{"field":"y","type":"quantitative"}}
    }"##;
    let spec = vegalite::parse(one_dimensional, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("one-dimensional errorbar did not normalize to ErrorMark")
    };
    assert_eq!(data.ranges[0].position, ErrorPosition::FullAxis);
}

#[test]
fn vegalite_error_mark_resolves_mark_and_part_styles() {
    let styled_errorbar = r##"{
        "mark":{
            "type":"errorbar","color":"#336699","opacity":0.8,"clip":false,
            "rule":{"stroke":"#ff0000","strokeWidth":2,"opacity":0.5,"strokeDash":[3,2]},
            "ticks":{"size":6}
        },
        "data":{"values":[{"x":"a","low":2,"high":8}]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"low","type":"quantitative"},
            "y2":{"field":"high","type":"quantitative"},
            "color":{"value":"#00ff00"},
            "opacity":{"value":0.5}
        }
    }"##;
    let spec = vegalite::parse(styled_errorbar, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("styled errorbar did not normalize to ErrorMark")
    };
    assert!(!data.style.clip);
    assert!((data.style.opacity - 0.5).abs() < f64::EPSILON);
    assert!(data.style.rule.visible);
    assert_eq!(data.style.rule.stroke_width, Some(2.0));
    assert_eq!(data.style.rule.opacity, Some(0.5));
    assert_eq!(data.style.rule.stroke_dash, vec![3.0, 2.0]);
    assert!(data.style.ticks.visible);
    assert_eq!(data.style.ticks.size, Some(6.0));
    assert_eq!(
        (
            spec.series[0].fill[0].r,
            spec.series[0].fill[0].g,
            spec.series[0].fill[0].b
        ),
        (0, 255, 0)
    );

    let default_errorband = r##"{
        "mark":"errorband",
        "data":{"values":[{"x":"a","y":1},{"x":"a","y":3},{"x":"b","y":2},{"x":"b","y":4}]},
        "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}
    }"##;
    let spec = vegalite::parse(default_errorband, true).unwrap();
    let ChartKind::ErrorMark(data) = &spec.kind else {
        panic!("errorband did not normalize to ErrorMark")
    };
    assert!(data.style.band.visible);
    assert_eq!(data.style.band.opacity, Some(0.3));
    assert!(!data.style.borders.visible);
}

#[test]
fn temporal_line_rejects_invalid_channel_titles_in_both_modes() {
    for (channel, original) in [
        ("x", r#""title":"date""#),
        ("y", r#""title":"subtests""#),
        ("color", r#""title":"metric""#),
    ] {
        for (replacement, value_type) in [
            ("42", "number"),
            ("true", "boolean"),
            ("{}", "object"),
            ("[]", "array"),
        ] {
            let json = DOGFOOD_SHAPE.replace(original, &format!(r#""title":{replacement}"#));
            let expected = format!("encoding.{channel}.title must be a string, got {value_type}");
            for strict in [false, true] {
                assert_eq!(
                    vegalite::parse(&json, strict).unwrap_err(),
                    expected,
                    "channel={channel}, strict={strict}"
                );
            }
        }
    }
}

#[test]
fn temporal_line_channel_titles_preserve_string_and_field_fallbacks() {
    // A null or empty title means no title; a missing one names the field.
    for (channel, title, replacement, expected) in [
        ("x", "date", r#""title":null"#, None),
        ("y", "subtests", r#""title":null"#, None),
        ("color", "metric", r#""title":null"#, None),
        ("x", "date", "", Some("timestamp")),
        ("y", "subtests", "", Some("value")),
        ("color", "metric", "", Some("metric")),
        ("x", "date", r#""title":"""#, None),
        ("y", "subtests", r#""title":"""#, None),
        ("color", "metric", r#""title":"""#, None),
    ] {
        let original = format!(r#","title":"{title}""#);
        let json = if replacement.is_empty() {
            DOGFOOD_SHAPE.replace(&original, replacement)
        } else {
            DOGFOOD_SHAPE.replace(&original[1..], replacement)
        };
        for strict in [false, true] {
            let spec = vegalite::parse(&json, strict).unwrap();
            let title = match channel {
                "x" => spec.x_axis.title.map(|title| title.text),
                "y" => spec.y_axis.title.map(|title| title.text),
                "color" => spec.legend_title,
                _ => unreachable!("supported temporal channel"),
            };
            assert_eq!(title.as_deref(), expected, "{channel} {replacement}");
        }
    }
}

#[test]
fn temporal_line_rejects_invalid_background_color() {
    let json = DOGFOOD_SHAPE.replace("\"white\"", "\"not-a-color\"");
    let err = vegalite::parse(&json, true).unwrap_err();
    assert_eq!(err, "background must be a valid color");
}

#[test]
fn dogfood_shape_is_accepted_by_typed_schema_and_strict_parser() {
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(DOGFOOD_SHAPE).unwrap();
    assert!(vegalite::parse(DOGFOOD_SHAPE, true).is_ok());
}

fn line_with_field(
    fixture: &str,
    path: &[&str],
    value: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut json: serde_json::Value = serde_json::from_str(fixture).unwrap();
    let (key, parent_path) = path.split_last().expect("field path must not be empty");
    let mut parent = &mut json;
    for segment in parent_path {
        parent = parent
            .get_mut(*segment)
            .unwrap_or_else(|| panic!("missing fixture path segment: {segment}"));
    }
    let parent = parent
        .as_object_mut()
        .unwrap_or_else(|| panic!("fixture parent is not an object: {parent_path:?}"));
    match value {
        Some(value) => {
            parent.insert((*key).to_string(), value);
        }
        None => {
            parent.remove(*key);
        }
    }
    json
}

#[test]
fn temporal_line_nullable_typed_fields_treat_null_as_omission() {
    let nullable_paths: &[&[&str]] = &[
        &["$schema"],
        &["width"],
        &["height"],
        &["title"],
        &["background"],
        &["config"],
        &["mark", "point"],
        &["mark", "interpolate"],
        &["encoding", "color"],
        &["encoding", "x", "type"],
        &["encoding", "y", "type"],
        &["encoding", "color", "type"],
        &["encoding", "color", "scale"],
        &["config", "view"],
        &["config", "axis"],
        &["config", "view", "stroke"],
        &["config", "axis", "grid"],
        &["config", "axis", "gridOpacity"],
    ];

    let mut failures = Vec::new();
    for path in nullable_paths {
        let fixture = if *path == ["encoding", "x", "type"] {
            CATEGORICAL_LINE_SHAPE
        } else {
            DOGFOOD_SHAPE
        };
        let null_json = line_with_field(fixture, path, Some(serde_json::Value::Null));
        let omitted_json = line_with_field(fixture, path, None);
        let path = path.join(".");

        if let Err(err) =
            serde_json::from_value::<fulgur_chart::schema::VegaLiteSpec>(null_json.clone())
        {
            failures.push(format!("{path}: typed schema rejected null: {err}"));
            continue;
        }

        for strict in [false, true] {
            let omitted = vegalite::parse(&omitted_json.to_string(), strict)
                .unwrap_or_else(|err| panic!("{path}: omitted value failed: {err}"));
            match vegalite::parse(&null_json.to_string(), strict) {
                Ok(actual) if actual == omitted => {}
                Ok(_) => failures.push(format!(
                    "{path}: strict={strict} null did not match omission"
                )),
                Err(err) => failures.push(format!("{path}: strict={strict} rejected null: {err}")),
            }
        }
    }

    assert!(
        failures.is_empty(),
        "nullable temporal-line mismatches:\n{}",
        failures.join("\n")
    );
}

#[test]
fn typed_line_schema_constrains_channel_types() {
    for json in [
        DOGFOOD_SHAPE.replace("\"temporal\"", "\"temporl\""),
        DOGFOOD_SHAPE.replace("\"quantitative\"", "\"nominal\""),
        DOGFOOD_SHAPE.replace("\"nominal\"", "\"quantitative\""),
    ] {
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_err(),
            "typed schema accepted unsupported line channel type"
        );
    }
}

#[test]
fn typed_categorical_line_schema_accepts_point_overlay() {
    let base = r#"{
        "mark":{"type":"line"},
        "data":{"values":[{"x":"a","y":1}]},
        "encoding":{
            "x":{"field":"x","type":"nominal"},
            "y":{"field":"y","type":"quantitative"}
        }
    }"#;
    let with_point = base.replace(r#""type":"line""#, r#""type":"line","point":false"#);
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&with_point).is_ok());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(base).is_ok());
}

#[test]
fn typed_area_schema_accepts_stack_null_and_zero_and_absent() {
    let base = |stack: &str| {
        format!(
            r#"{{"mark":"area","data":{{"values":[{{"x":"a","y":1,"g":"p"}}]}},
               "encoding":{{"x":{{"field":"x","type":"nominal"}},
               "y":{{"field":"y","type":"quantitative"{stack}}},
               "color":{{"field":"g","type":"nominal"}}}}}}"#
        )
    };
    for stack in ["", r#","stack":null"#, r#","stack":"zero""#] {
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&base(stack)).is_ok(),
            "stack variant {stack:?} should be accepted"
        );
    }
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&base(r#","stack":"center""#))
            .is_err(),
        "unsupported stack mode must be rejected"
    );
}

#[test]
fn typed_area_schema_object_mark_accepts_interpolate_and_point() {
    let obj_form = r#"{"mark":{"type":"area","interpolate":"monotone"},
        "data":{"values":[{"x":"a","y":1}]},
        "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#;
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(obj_form).is_ok(),
        "object-form area mark with interpolate should be accepted"
    );

    let with_point = obj_form.replace(r#""type":"area""#, r#""type":"area","point":true"#);
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&with_point).is_ok(),
        "area mark accepts a point overlay"
    );
}

#[test]
fn typed_area_schema_matches_expected_untagged_variant() {
    let cat_area = r#"{"mark":"area","data":{"values":[{"x":"a","y":1}]},
        "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative","stack":"zero"}}}"#;
    assert!(
        matches!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(cat_area),
            Ok(fulgur_chart::schema::VegaLiteSpec::CategoricalArea(_))
        ),
        "mark:\"area\" with nominal x should match CategoricalArea, not another variant"
    );

    let temp_area = r#"{"mark":"area","data":{"values":[{"x":"2020-01-01","y":1}]},
        "encoding":{"x":{"field":"x","type":"temporal"},"y":{"field":"y","type":"quantitative","stack":"zero"}}}"#;
    assert!(
        matches!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(temp_area),
            Ok(fulgur_chart::schema::VegaLiteSpec::TemporalArea(_))
        ),
        "mark:\"area\" with temporal x should match TemporalArea, not another variant"
    );

    let cat_line = r#"{"mark":"line","data":{"values":[{"x":"a","y":1}]},
        "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#;
    assert!(
        matches!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(cat_line),
            Ok(fulgur_chart::schema::VegaLiteSpec::CategoricalLine(_))
        ),
        "mark:\"line\" must still match CategoricalLine, unaffected by new Area variants"
    );
}

#[test]
fn strict_temporal_line_rejects_interpolatee_with_full_key_path() {
    let json = DOGFOOD_SHAPE.replace("\"interpolate\"", "\"interpolatee\"");
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(err.contains("mark.interpolatee"), "unexpected error: {err}");
}

#[test]
fn strict_temporal_line_rejects_grid_opacit_with_full_key_path() {
    let json = DOGFOOD_SHAPE.replace("\"gridOpacity\"", "\"gridOpacit\"");
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(
        err.contains("config.axis.gridOpacit"),
        "unexpected error: {err}"
    );
}

#[test]
fn strict_temporal_line_rejects_scheeme_with_full_key_path() {
    let json = DOGFOOD_SHAPE.replace("\"scheme\"", "\"scheeme\"");
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(
        err.contains("encoding.color.scale.scheeme"),
        "unexpected error: {err}"
    );
}

#[test]
fn strict_temporal_line_type_errors_do_not_echo_nested_payloads() {
    let payload_marker = "FULL_PAYLOAD_MARKER_".repeat(32);
    let invalid_interpolate = format!(r#"{{"marker":"{payload_marker}"}}"#);
    let json = DOGFOOD_SHAPE.replace("\"monotone\"", &invalid_interpolate);
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(err.contains("mark.interpolate"), "unexpected error: {err}");
    assert!(err.len() < 200, "unbounded error: {err}");
    assert!(
        !err.contains(&payload_marker),
        "error echoed nested payload: {err}"
    );
}

#[test]
fn strict_temporal_line_rejects_unsupported_explicit_values() {
    let err =
        vegalite::parse(&DOGFOOD_SHAPE.replace("\"monotone\"", "\"wiggly\""), true).unwrap_err();
    assert!(err.contains("mark.interpolate"), "unexpected error: {err}");

    let err = vegalite::parse(
        &DOGFOOD_SHAPE.replace("\"tableau10\"", "\"category10\""),
        true,
    )
    .unwrap_err();
    assert!(
        err.contains("encoding.color.scale.scheme"),
        "unexpected error: {err}"
    );

    let err = vegalite::parse(&DOGFOOD_SHAPE.replace("0.15", "1.5"), true).unwrap_err();
    assert!(
        err.contains("config.axis.gridOpacity"),
        "unexpected error: {err}"
    );
}

#[test]
fn non_strict_temporal_line_rejects_unsupported_interpolation() {
    for replacement in ["\"wiggly\"", "42"] {
        let err = vegalite::parse(&DOGFOOD_SHAPE.replace("\"monotone\"", replacement), false)
            .unwrap_err();
        assert!(err.contains("mark.interpolate"), "unexpected error: {err}");
    }
}

#[test]
fn non_strict_temporal_line_rejects_non_boolean_point() {
    let err = vegalite::parse(
        &DOGFOOD_SHAPE.replace(r#""point":true"#, r#""point":"true""#),
        false,
    )
    .unwrap_err();
    assert!(err.contains("mark.point"), "unexpected error: {err}");
}

#[test]
fn non_strict_temporal_line_rejects_out_of_range_grid_opacity() {
    for replacement in ["-0.5", "1.5", "\"opaque\""] {
        let err = vegalite::parse(
            &DOGFOOD_SHAPE.replace(
                r#""gridOpacity":0.15"#,
                &format!(r#""gridOpacity":{replacement}"#),
            ),
            false,
        )
        .unwrap_err();
        assert!(
            err.contains("config.axis.gridOpacity"),
            "unexpected error: {err}"
        );
    }
}

#[test]
fn temporal_line_grid_option_rejects_non_boolean_values_in_both_modes() {
    for (replacement, value_type) in [
        (r#""false""#, "string"),
        ("0", "number"),
        ("{}", "object"),
        ("[]", "array"),
    ] {
        let json = DOGFOOD_SHAPE.replace(r#""grid":true"#, &format!(r#""grid":{replacement}"#));
        let expected = format!("config.axis.grid must be a boolean, got {value_type}");
        for strict in [false, true] {
            match vegalite::parse(&json, strict) {
                Err(err) => assert_eq!(err, expected, "strict={strict}"),
                Ok(_) => panic!("strict={strict}: expected exact error: {expected}"),
            }
        }
    }
}

#[test]
fn temporal_line_rejects_non_object_axis_config_in_both_modes() {
    for replacement in ["42", "\"axis\"", "true", "[]"] {
        let json = DOGFOOD_SHAPE.replace(
            r#""axis":{"grid":true,"gridOpacity":0.15}"#,
            &format!(r#""axis":{replacement}"#),
        );
        for strict in [false, true] {
            match vegalite::parse(&json, strict) {
                Err(err) => assert_eq!(err, "config.axis must be an object", "strict={strict}"),
                Ok(_) => panic!("strict={strict}: expected config.axis object error"),
            }
        }
    }
}

#[test]
fn temporal_line_rejects_non_object_config_in_both_modes() {
    for replacement in [
        serde_json::json!(42),
        serde_json::json!("config"),
        serde_json::json!(true),
        serde_json::json!([]),
    ] {
        let mut json: serde_json::Value = serde_json::from_str(DOGFOOD_SHAPE).unwrap();
        json["config"] = replacement;
        for strict in [false, true] {
            assert_eq!(
                vegalite::parse(&json.to_string(), strict).unwrap_err(),
                "config must be an object",
                "strict={strict}"
            );
        }
    }
}

#[test]
fn temporal_line_config_preserves_missing_null_and_unknown_key_modes() {
    let mut missing: serde_json::Value = serde_json::from_str(DOGFOOD_SHAPE).unwrap();
    missing.as_object_mut().unwrap().remove("config");
    let mut null: serde_json::Value = serde_json::from_str(DOGFOOD_SHAPE).unwrap();
    null["config"] = serde_json::Value::Null;
    for json in [missing, null] {
        for strict in [false, true] {
            vegalite::parse(&json.to_string(), strict).unwrap();
        }
    }

    let mut unknown: serde_json::Value = serde_json::from_str(DOGFOOD_SHAPE).unwrap();
    unknown["config"]
        .as_object_mut()
        .unwrap()
        .insert("futureOption".to_string(), serde_json::json!(true));
    let unknown = unknown.to_string();
    vegalite::parse(&unknown, false).unwrap();
    assert_eq!(
        vegalite::parse(&unknown, true).unwrap_err(),
        "unknown key: config.futureOption"
    );
}

#[test]
fn temporal_line_axis_config_preserves_null_defaults_and_unknown_key_modes() {
    for json in [
        DOGFOOD_SHAPE.replace(
            r#",
            "axis":{"grid":true,"gridOpacity":0.15}"#,
            "",
        ),
        DOGFOOD_SHAPE.replace(
            r#""axis":{"grid":true,"gridOpacity":0.15}"#,
            r#""axis":null"#,
        ),
    ] {
        for strict in [false, true] {
            let spec = vegalite::parse(&json, strict).unwrap();
            assert!(spec.x_axis.grid.display, "strict={strict}");
            assert!(spec.y_axis.grid.display, "strict={strict}");
        }
    }

    let json = DOGFOOD_SHAPE.replace(
        r#""gridOpacity":0.15"#,
        r#""gridOpacity":0.15,"futureOption":true"#,
    );
    assert!(vegalite::parse(&json, false).is_ok());
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(
        err.contains("config.axis.futureOption"),
        "unexpected error: {err}"
    );
}

#[test]
fn temporal_line_grid_option_preserves_false_null_and_omitted_semantics() {
    for (json, expected_display) in [
        (
            DOGFOOD_SHAPE.replace(r#""grid":true"#, r#""grid":false"#),
            false,
        ),
        (
            DOGFOOD_SHAPE.replace(r#""grid":true"#, r#""grid":null"#),
            true,
        ),
        (DOGFOOD_SHAPE.replace(r#""grid":true,"#, ""), true),
    ] {
        for strict in [false, true] {
            let spec = vegalite::parse(&json, strict).unwrap();
            assert_eq!(
                spec.x_axis.grid.display, expected_display,
                "x grid strict={strict}"
            );
            assert_eq!(
                spec.y_axis.grid.display, expected_display,
                "y grid strict={strict}"
            );
        }
    }
}

#[test]
fn temporal_line_rejects_invalid_view_config_in_both_modes() {
    for (json, expected) in [
        (
            DOGFOOD_SHAPE.replace(r#""view":{"stroke":null}"#, r#""view":42"#),
            "config.view must be an object",
        ),
        (
            DOGFOOD_SHAPE.replace(r#""stroke":null"#, r##""stroke":"#ddd""##),
            "config.view.stroke must be null",
        ),
        (
            DOGFOOD_SHAPE.replace(r#""stroke":null"#, r#""stroke":42"#),
            "config.view.stroke must be null",
        ),
        (
            DOGFOOD_SHAPE.replace(r#""stroke":null"#, r#""stroke":false"#),
            "config.view.stroke must be null",
        ),
        (
            DOGFOOD_SHAPE.replace(r#""stroke":null"#, r#""stroke":{}"#),
            "config.view.stroke must be null",
        ),
        (
            DOGFOOD_SHAPE.replace(r#""stroke":null"#, r#""stroke":[]"#),
            "config.view.stroke must be null",
        ),
    ] {
        for strict in [false, true] {
            assert_eq!(
                vegalite::parse(&json, strict).unwrap_err(),
                expected,
                "strict={strict}"
            );
        }
    }
}

#[test]
fn temporal_line_view_config_preserves_null_missing_and_mode_boundaries() {
    for json in [
        DOGFOOD_SHAPE.replace(r#""view":{"stroke":null},"#, ""),
        DOGFOOD_SHAPE.replace(r#""view":{"stroke":null}"#, r#""view":null"#),
    ] {
        for strict in [false, true] {
            vegalite::parse(&json, strict).unwrap();
        }
    }

    let non_strict =
        DOGFOOD_SHAPE.replace(r#""stroke":null"#, r#""stroke":null,"futureOption":true"#);
    vegalite::parse(&non_strict, false).unwrap();
    let strict_typo = DOGFOOD_SHAPE.replace(r#""stroke":null"#, r#""stroke":null,"typo":true"#);
    let err = vegalite::parse(&strict_typo, true).unwrap_err();
    assert!(err.contains("config.view.typo"), "unexpected error: {err}");
}

#[test]
fn temporal_line_treats_null_color_scale_as_absent() {
    let json = DOGFOOD_SHAPE.replace(r#""scale":{"scheme":"tableau10"}"#, r#""scale":null"#);
    for strict in [false, true] {
        vegalite::parse(&json, strict).unwrap();
    }
}

#[test]
fn non_strict_temporal_line_rejects_unsupported_color_scheme() {
    for (json, expected) in [
        (
            DOGFOOD_SHAPE.replace("\"tableau10\"", "\"category10\""),
            "encoding.color.scale.scheme",
        ),
        (
            DOGFOOD_SHAPE.replace("\"tableau10\"", "42"),
            "encoding.color.scale.scheme",
        ),
        (
            DOGFOOD_SHAPE.replace(r#""scale":{"scheme":"tableau10"}"#, r#""scale":{}"#),
            "encoding.color.scale.scheme",
        ),
        (
            DOGFOOD_SHAPE.replace(r#""scale":{"scheme":"tableau10"}"#, r#""scale":42"#),
            "encoding.color.scale",
        ),
    ] {
        let err = vegalite::parse(&json, false).unwrap_err();
        assert!(err.contains(expected), "unexpected error: {err}");
    }
}

#[test]
fn line_rejects_non_string_channel_types_with_exact_cross_mode_errors() {
    for (channel, value, value_type) in [
        ("x", serde_json::json!(42), "number"),
        ("x", serde_json::json!(true), "boolean"),
        ("x", serde_json::json!([]), "array"),
        ("y", serde_json::json!(42), "number"),
        ("y", serde_json::json!(true), "boolean"),
        ("y", serde_json::json!([]), "array"),
        ("color", serde_json::json!(42), "number"),
        ("color", serde_json::json!(true), "boolean"),
        ("color", serde_json::json!([]), "array"),
    ] {
        let json = line_with_field(DOGFOOD_SHAPE, &["encoding", channel, "type"], Some(value));
        let expected = format!("encoding.{channel}.type must be a string, got {value_type}");
        for strict in [false, true] {
            assert_eq!(
                vegalite::parse(&json.to_string(), strict).unwrap_err(),
                expected,
                "channel={channel}, strict={strict}"
            );
        }
    }
}

#[test]
fn line_rejects_unsupported_channel_types_with_exact_cross_mode_errors() {
    for (channel, value, supported) in [
        ("x", "temporl", "temporal, nominal, ordinal"),
        ("y", "nominal", "quantitative"),
        ("color", "quantitative", "nominal, ordinal"),
    ] {
        let json = line_with_field(
            DOGFOOD_SHAPE,
            &["encoding", channel, "type"],
            Some(serde_json::json!(value)),
        );
        let expected = format!("encoding.{channel}.type must be one of: {supported}");
        for strict in [false, true] {
            assert_eq!(
                vegalite::parse(&json.to_string(), strict).unwrap_err(),
                expected,
                "channel={channel}, strict={strict}"
            );
        }
    }
}

#[test]
fn line_channel_types_preserve_missing_null_and_unknown_key_compatibility() {
    for channel in ["x", "y", "color"] {
        for value in [None, Some(serde_json::Value::Null)] {
            let fixture = if channel == "x" {
                CATEGORICAL_LINE_SHAPE
            } else {
                DOGFOOD_SHAPE
            };
            let json = line_with_field(fixture, &["encoding", channel, "type"], value);
            for strict in [false, true] {
                vegalite::parse(&json.to_string(), strict).unwrap_or_else(|err| {
                    panic!("channel={channel}, strict={strict}: unexpected error: {err}")
                });
            }
        }
    }

    let json = line_with_field(
        CATEGORICAL_LINE_SHAPE,
        &["encoding", "x", "futureOption"],
        Some(serde_json::json!(true)),
    );
    vegalite::parse(&json.to_string(), false).unwrap();
    assert_eq!(
        vegalite::parse(&json.to_string(), true).unwrap_err(),
        "unknown key: encoding.x.futureOption"
    );
}

#[test]
fn temporal_line_requires_color_field_in_both_modes() {
    let json = DOGFOOD_SHAPE.replace(r#""field":"metric","#, "");
    for strict in [false, true] {
        assert_eq!(
            vegalite::parse(&json, strict).unwrap_err(),
            "encoding.color.field is required",
            "strict={strict}"
        );
    }

    for (field, value_type) in [
        (serde_json::json!(false), "boolean"),
        (serde_json::json!(42), "number"),
    ] {
        let json = line_with_field(DOGFOOD_SHAPE, &["encoding", "color", "field"], Some(field));
        let expected = format!("encoding.color.field must be a string, got {value_type}");
        for strict in [false, true] {
            assert_eq!(
                vegalite::parse(&json.to_string(), strict).unwrap_err(),
                expected,
                "strict={strict}"
            );
        }
    }

    for color in [serde_json::json!(false), serde_json::json!(42)] {
        let json = line_with_field(DOGFOOD_SHAPE, &["encoding", "color"], Some(color));
        for strict in [false, true] {
            assert_eq!(
                vegalite::parse(&json.to_string(), strict).unwrap_err(),
                "encoding.color must be an object",
                "strict={strict}"
            );
        }
    }

    for color in [None, Some(serde_json::Value::Null)] {
        let json = line_with_field(DOGFOOD_SHAPE, &["encoding", "color"], color);
        for strict in [false, true] {
            vegalite::parse(&json.to_string(), strict)
                .unwrap_or_else(|err| panic!("strict={strict}: unexpected error: {err}"));
        }
    }

    let json = line_with_field(
        DOGFOOD_SHAPE,
        &["encoding", "color", "futureOption"],
        Some(serde_json::json!(true)),
    );
    vegalite::parse(&json.to_string(), false).unwrap();
    assert_eq!(
        vegalite::parse(&json.to_string(), true).unwrap_err(),
        "unknown key: encoding.color.futureOption"
    );
}

#[test]
fn strict_categorical_line_rejects_temporal_only_options() {
    let base = r#"{
        "mark":{"type":"line"},
        "data":{"values":[{"x":"a","y":1},{"x":"b","y":2}]},
        "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}
    }"#;
    for (needle, replacement, expected) in [
        (
            r#""mark":{"type":"line"}"#,
            r#""mark":{"type":"line"},"config":{"axis":{"gridOpacity":0.5}}"#,
            "config",
        ),
        (
            r#""y":{"field":"y","type":"quantitative"}"#,
            r#""y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal","title":"group"}"#,
            "encoding.color.title",
        ),
        (
            r#""y":{"field":"y","type":"quantitative"}"#,
            r#""y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal","scale":{"scheme":"tableau10"}}"#,
            "encoding.color.scale",
        ),
    ] {
        let err = vegalite::parse(&base.replace(needle, replacement), true).unwrap_err();
        assert!(err.contains(expected), "{expected}: {err}");
    }
}

#[test]
fn strict_temporal_line_rejects_non_null_view_stroke() {
    let json = DOGFOOD_SHAPE.replace(r#""stroke":null"#, r##""stroke":"#ddd""##);
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(
        err.contains("config.view.stroke"),
        "unexpected error: {err}"
    );

    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_err(),
        "typed schema must reject non-null config.view.stroke"
    );
}

#[test]
fn strict_temporal_line_reports_nested_type_and_required_key_errors() {
    let cases = [
        (
            DOGFOOD_SHAPE.replace(r#","interpolate":"monotone""#, ""),
            None,
        ),
        (
            DOGFOOD_SHAPE.replace(r#""title":"date""#, r#""title":"date","typo":true"#),
            Some("encoding.x.typo"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""field":"timestamp""#, r#""field":[] "#),
            Some("encoding.x.field"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""field":"timestamp""#, r#""field":false"#),
            Some("encoding.x.field"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""title":"date""#, r#""title":null"#),
            None,
        ),
        (
            DOGFOOD_SHAPE.replace(r#""title":"date""#, r#""title":42"#),
            Some("encoding.x.title"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""title":"metric""#, r#""title":"metric","typo":true"#),
            Some("encoding.color.typo"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""scheme":"tableau10""#, r#""scheme":42"#),
            Some("encoding.color.scale.scheme"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""scale":{"scheme":"tableau10"}"#, r#""scale":{}"#),
            Some("encoding.color.scale.scheme is required"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""stroke":null"#, r#""stroke":null,"typo":true"#),
            Some("config.view.typo"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""gridOpacity":0.15"#, r#""gridOpacity":"opaque""#),
            Some("config.axis.gridOpacity"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""point":true"#, r#""point":{"enabled":true}"#),
            Some("mark.point"),
        ),
        (
            DOGFOOD_SHAPE.replace(r#""grid":true"#, r#""grid":false"#),
            None,
        ),
    ];

    for (json, expected) in cases {
        match expected {
            Some(expected) => {
                let err = vegalite::parse(&json, true).unwrap_err();
                assert!(err.contains(expected), "{expected}: {err}");
            }
            None => {
                vegalite::parse(&json, true).unwrap();
            }
        }
    }
}

#[test]
fn bar_categorical_single_series() {
    let spec = vegalite::parse(BAR_SPEC, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Bar { .. }));
    assert_eq!(spec.categories, vec!["A", "B", "C"]);
    assert_eq!(spec.series.len(), 1);
    assert_eq!(spec.series[0].values, vec![3.0, 5.0, 2.0]);
}

#[test]
fn color_split_creates_one_series_per_group() {
    let json = r#"{
        "mark": "bar",
        "data": {"values": [
            {"cat":"A","val":3,"g":"x"},
            {"cat":"B","val":5,"g":"y"},
            {"cat":"A","val":1,"g":"y"},
            {"cat":"C","val":2,"g":"x"}
        ]},
        "encoding": {
            "x": {"field":"cat","type":"nominal"},
            "y": {"field":"val","type":"quantitative"},
            "color": {"field":"g"}
        }
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 6,
        max_categorical_primitives: 6,
        ..Default::default()
    };
    let spec = vegalite::parse_with_limits(json, false, &limits).unwrap();
    assert_eq!(spec.categories, vec!["A", "B", "C"]);
    assert_eq!(spec.series.len(), 2);
    // 系列名は g の first-seen 順 (x, y)。縦積みは Vega-Lite と同じく降順に下から積むため
    // 系列は y, x の順になり、凡例は legend_options.order で x, y に戻る。
    assert_eq!(spec.legend_options.order, Some(vec![1, 0]));
    assert_eq!(spec.series[1].name, "x");
    assert_eq!(spec.series[0].name, "y");
    // x グループ: A=3, B=欠落, C=2
    assert_same_values(&spec.series[1].values, &[3.0, f64::NAN, 2.0]);
    // y グループ: A=1, B=5, C=欠落
    assert_same_values(&spec.series[0].values, &[1.0, 5.0, f64::NAN]);
}

/// Equal values, where a missing one (NaN) equals another.
fn assert_same_values(actual: &[f64], expected: &[f64]) {
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
}

/// A bar chart of A/x = 3, B/y = 5 and C/x = 2, with `value` added to its value channel.
fn sparse_bar(value: &str) -> ChartSpec {
    let json = format!(
        r#"{{"mark":"bar","data":{{"values":[
            {{"cat":"A","val":3,"g":"x"}},{{"cat":"B","val":5,"g":"y"}},{{"cat":"C","val":2,"g":"x"}}
        ]}},"encoding":{{
            "x":{{"field":"cat","type":"nominal"}},
            "y":{{"field":"val","type":"quantitative"{value}}},
            "color":{{"field":"g","type":"nominal"}}}}}}"#
    );
    vegalite::parse(&json, true).unwrap()
}

#[test]
fn colors_without_a_record_draw_no_bar() {
    let rects = |value: &str| {
        fulgur_chart::render::render_chart(&sparse_bar(value))
            .matches("<rect")
            .count()
    };
    // `zero: false` keeps a bar of zero length for each of the three absent ones.
    assert_eq!(rects("") + 3, rects(r#","scale":{"zero":false}"#));
}

#[test]
fn normalized_stacks_ignore_colors_without_a_record() {
    let spec = sparse_bar(r#","stack":"normalize""#);
    assert_same_values(&spec.series[1].values, &[1.0, f64::NAN, 1.0]);
    assert_same_values(&spec.series[0].values, &[f64::NAN, 1.0, f64::NAN]);
}

#[test]
fn absent_bars_keep_zero_in_a_domain_that_fits_the_data() {
    for scale in [r#"{"zero":false}"#, r#"{"zero":false,"domainMax":9}"#] {
        let spec = sparse_bar(&format!(r#","scale":{scale}"#));
        assert_eq!(spec.series[1].values, [3.0, 0.0, 2.0], "{scale}");
    }
    // A fixed domain does not depend on the bars.
    let spec = sparse_bar(r#","scale":{"domain":[1,9]}"#);
    assert_same_values(&spec.series[1].values, &[3.0, f64::NAN, 2.0]);
}

#[test]
fn sparse_color_bar_preflights_dense_expansion_limit() {
    let values = (0..1_001)
        .map(|index| {
            serde_json::json!({
                "cat": format!("category-{index}"),
                "val": 1,
                "group": format!("group-{}", index % 1_000),
            })
        })
        .collect::<Vec<_>>();
    let value = serde_json::json!({
        "mark": {"type": "bar"},
        "data": {"values": values},
        "encoding": {
            "x": {"field": "cat", "type": "nominal"},
            "y": {"field": "val", "type": "quantitative"},
            "color": {"field": "group", "type": "nominal"},
        }
    });

    let error = vegalite::parse_value(value, false).unwrap_err();
    assert!(error.contains("categorical bar"), "{error}");
    assert!(error.contains("max_categorical_primitives"), "{error}");
}

#[test]
fn categorical_group_sums_keep_record_order() {
    let json = r#"{
        "mark": "bar",
        "data": {"values": [
            {"cat":"A","val":10000000000000000,"g":"x"},
            {"cat":"B","val":7,"g":"y"},
            {"cat":"A","val":1,"g":"x"},
            {"cat":"A","val":-10000000000000000,"g":"x"},
            {"cat":"B","val":2,"g":"y"}
        ]},
        "encoding": {
            "x":{"field":"cat"},"y":{"field":"val"},"color":{"field":"g"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert_eq!(spec.categories, ["A", "B"]);
    // Stacked bottom to top in descending color order: y, then x.
    assert_eq!(spec.series[1].name, "x");
    assert_same_values(&spec.series[1].values, &[0.0, f64::NAN]);
    assert_eq!(spec.series[0].name, "y");
    assert_same_values(&spec.series[0].values, &[f64::NAN, 9.0]);
}

#[test]
fn line_mark_maps_to_line() {
    let json = r#"{
        "mark": "line",
        "data": {"values": [{"cat":"A","val":3},{"cat":"B","val":5}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Line { stacked: false, .. }));
}

const CATEGORICAL_AREA_STACKED: &str = r#"{
    "mark": "area",
    "data": {"values": [
        {"month": "Jan", "kind": "A", "sales": 10},
        {"month": "Jan", "kind": "B", "sales": 5},
        {"month": "Feb", "kind": "A", "sales": 20},
        {"month": "Feb", "kind": "B", "sales": 15}
    ]},
    "encoding": {
        "x": {"field": "month", "type": "ordinal"},
        "y": {"field": "sales", "type": "quantitative"},
        "color": {"field": "kind", "type": "nominal"}
    }
}"#;

#[test]
fn area_with_color_defaults_to_stacked() {
    let spec = vegalite::parse(CATEGORICAL_AREA_STACKED, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Line { stacked: true, .. }));
    assert!(spec.series.iter().all(|s| s.area));
}

#[test]
fn categorical_stacked_area_preflights_series_and_category_limits() {
    let cases = [
        (
            fulgur_chart::guard::InputLimits {
                max_categories: 1,
                ..fulgur_chart::guard::InputLimits::default()
            },
            "max_categories",
        ),
        (
            fulgur_chart::guard::InputLimits {
                max_series: 1,
                ..fulgur_chart::guard::InputLimits::default()
            },
            "max_series",
        ),
        (
            fulgur_chart::guard::InputLimits {
                max_categorical_primitives: 3,
                ..fulgur_chart::guard::InputLimits::default()
            },
            "max_categorical_primitives",
        ),
    ];

    for (limits, expected) in cases {
        let error =
            vegalite::parse_with_limits(CATEGORICAL_AREA_STACKED, false, &limits).unwrap_err();
        assert!(
            error.contains(expected),
            "expected {expected} limit error, got: {error}"
        );
    }
}

#[test]
fn categorical_stacked_area_accepts_shape_at_all_limits() {
    let limits = fulgur_chart::guard::InputLimits {
        max_categories: 2,
        max_series: 2,
        max_categorical_primitives: 4,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let spec = vegalite::parse_with_limits(CATEGORICAL_AREA_STACKED, false, &limits).unwrap();
    assert_eq!(spec.categories.len(), 2);
    assert_eq!(spec.series.len(), 2);
}

#[test]
fn categorical_unstacked_area_keeps_existing_parse_limits_behavior() {
    let json = CATEGORICAL_AREA_STACKED.replace(
        r#""y": {"field": "sales", "type": "quantitative"}"#,
        r#""y": {"field": "sales", "type": "quantitative", "stack": null}"#,
    );
    let limits = fulgur_chart::guard::InputLimits {
        max_categories: 1,
        max_series: 1,
        max_categorical_primitives: 0,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let spec = vegalite::parse_with_limits(&json, false, &limits).unwrap();
    assert!(matches!(spec.kind, ChartKind::Line { stacked: false, .. }));
}

#[test]
fn area_stack_null_disables_stacking() {
    let json = CATEGORICAL_AREA_STACKED.replace(
        r#""y": {"field": "sales", "type": "quantitative"}"#,
        r#""y": {"field": "sales", "type": "quantitative", "stack": null}"#,
    );
    let spec = vegalite::parse(&json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Line { stacked: false, .. }));
}

#[test]
fn area_without_color_is_never_stacked() {
    let json = r#"{
        "mark": "area",
        "data": {"values": [{"x":"a","y":1},{"x":"b","y":2}]},
        "encoding": {
            "x": {"field": "x", "type": "nominal"},
            "y": {"field": "y", "type": "quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Line { stacked: false, .. }));
    assert_eq!(spec.series.len(), 1);
    assert!(spec.series[0].area);
}

#[test]
fn area_stack_zero_is_explicit_stacked() {
    let json = CATEGORICAL_AREA_STACKED.replace(
        r#""y": {"field": "sales", "type": "quantitative"}"#,
        r#""y": {"field": "sales", "type": "quantitative", "stack": "zero"}"#,
    );
    let spec = vegalite::parse(&json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Line { stacked: true, .. }));
}

#[test]
fn single_series_area_matches_line_geometry_besides_fill() {
    // area (no color) must produce the same series shape as an equivalent line mark,
    // differing only in Series.area.
    let area_json = r#"{"mark":"area","data":{"values":[{"x":"a","y":3},{"x":"b","y":7}]},
        "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#;
    let line_json = area_json.replace(r#""mark":"area""#, r#""mark":"line""#);
    let area_spec = vegalite::parse(area_json, false).unwrap();
    let line_spec = vegalite::parse(line_json.as_str(), false).unwrap();
    assert!(area_spec.series[0].area);
    assert!(!line_spec.series[0].area);
    assert_eq!(area_spec.series[0].values, line_spec.series[0].values);
}

#[test]
fn strict_area_rejects_invalid_stack_value() {
    let json = CATEGORICAL_AREA_STACKED.replace(
        r#""y": {"field": "sales", "type": "quantitative"}"#,
        r#""y": {"field": "sales", "type": "quantitative", "stack": "center"}"#,
    );
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(err.contains("encoding.y.stack"), "unexpected error: {err}");
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_err(),
        "typed schema must also reject stack: \"center\""
    );
}

#[test]
fn dogfood_categorical_area_is_accepted_by_typed_schema_and_strict_parser() {
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(CATEGORICAL_AREA_STACKED)
            .is_ok()
    );
    assert!(vegalite::parse(CATEGORICAL_AREA_STACKED, true).is_ok());
}

#[test]
fn strict_categorical_area_rejects_temporal_only_options() {
    let json = CATEGORICAL_AREA_STACKED.replace(
        r#""mark": "area""#,
        r#""mark": {"type": "area", "interpolate": "monotone"}"#,
    );
    // interpolate works on every line and area (vegalite_interpolate.rs).
    for strict in [false, true] {
        let spec = vegalite::parse(&json, strict).unwrap();
        assert!(spec.series.iter().all(|series| series.interpolation
            == LineInterpolation::Vega(fulgur_chart::ir::VegaCurve::MonotoneX)));
    }

    for (replacement, updated, expected) in [
        (
            r#""color": {"field": "kind", "type": "nominal"}"#,
            r#""color": {"field": "kind", "type": "nominal", "title": "Group"}"#,
            "encoding.color.title",
        ),
        (
            r#""color": {"field": "kind", "type": "nominal"}"#,
            r#""color": {"field": "kind", "type": "nominal", "scale": {"scheme": "tableau10"}}"#,
            "encoding.color.scale",
        ),
    ] {
        let json = CATEGORICAL_AREA_STACKED.replace(replacement, updated);
        let err = vegalite::parse(&json, true).unwrap_err();
        assert!(err.contains(expected), "{expected}: {err}");
    }
}

#[test]
fn strict_categorical_area_rejects_config() {
    let json = CATEGORICAL_AREA_STACKED.replacen(
        r#""mark": "area""#,
        r#""mark": "area", "config": null"#,
        1,
    );
    let err = vegalite::parse(&json, true).unwrap_err();
    assert!(err.contains("config"), "unexpected error: {err}");
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_err(),
        "typed schema must also reject top-level config on categorical area"
    );
}

#[test]
fn point_mark_maps_to_scatter_with_points() {
    let json = r#"{
        "mark": "point",
        "data": {"values": [{"x":1,"y":2},{"x":3,"y":4}]},
        "encoding": {"x": {"field":"x","type":"quantitative"}, "y": {"field":"y","type":"quantitative"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Scatter));
    assert_eq!(spec.series.len(), 1);
    let pts = &spec.series[0].points;
    assert_eq!(pts.len(), 2);
    assert_eq!((pts[0].x, pts[0].y), (1.0, 2.0));
    assert_eq!((pts[1].x, pts[1].y), (3.0, 4.0));
}

#[test]
fn point_mark_size_encoding_maps_scaled_area_to_bubble_radius() {
    let json = r#"{
        "mark": {"type": "point"},
        "data": {"values": [
            {"x":1,"y":2,"group":"A","size":10},
            {"x":3,"y":4,"group":"A","size":20},
            {"x":5,"y":6,"group":"B","size":30}
        ]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"y","type":"quantitative"},
            "color": {"field":"group","type":"nominal"},
            "size": {"field":"size","type":"quantitative"}
        }
    }"#;

    let spec = vegalite::parse(json, true).unwrap();
    assert!(matches!(spec.kind, ChartKind::Bubble));
    assert_eq!(spec.series.len(), 2);
    assert_eq!(spec.series[0].name, "A");
    assert_eq!(spec.series[1].name, "B");
    assert!(spec.x_axis.begin_at_zero && spec.y_axis.begin_at_zero);

    // Vega-Lite's default point size range is 4..361 px² for the default 20 px step.
    // The size scale starts at zero, so 10, 20 and 30 map to areas 123, 242 and 361 px².
    for (series, point, expected_area) in [
        (&spec.series[0], 0, 123.0),
        (&spec.series[0], 1, 242.0),
        (&spec.series[1], 0, 361.0),
    ] {
        let radius = series.points[point].r.unwrap();
        assert!(
            ((2.0 * radius).powi(2) - expected_area).abs() < 1e-10,
            "expected area {expected_area}, got radius {radius}"
        );
    }

    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(json).unwrap();
}

#[test]
fn point_mark_size_encoding_rejects_non_numeric_field_values() {
    let json = r#"{
        "mark": "point",
        "data": {"values": [{"x":1,"y":2,"size":"large"}]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"y","type":"quantitative"},
            "size": {"field":"size","type":"quantitative"}
        }
    }"#;
    let err = vegalite::parse(json, false).unwrap_err();
    assert!(err.contains("numbers"), "unexpected error: {err}");
}

#[test]
fn point_mark_size_schema_matches_quantitative_type_validation() {
    let inferred = r#"{
        "mark": "point",
        "data": {"values": [{"x":1,"y":2,"size":10}]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"y","type":"quantitative"},
            "size": {"field":"size"}
        }
    }"#;
    let _inferred_spec: fulgur_chart::schema::VegaLiteSpec =
        serde_json::from_str(inferred).unwrap();
    assert!(matches!(
        vegalite::parse(inferred, true).unwrap().kind,
        ChartKind::Bubble
    ));

    let nominal = inferred.replace(
        "\"field\":\"size\"",
        "\"field\":\"size\",\"type\":\"nominal\"",
    );
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&nominal).is_err());
    assert!(vegalite::parse(&nominal, true).is_err());
}

#[test]
fn arc_mark_maps_to_pie_with_theta_sums() {
    let json = r#"{
        "mark": "arc",
        "data": {"values": [
            {"cat":"A","val":3},
            {"cat":"B","val":5},
            {"cat":"A","val":2}
        ]},
        "encoding": {"theta": {"field":"val"}, "color": {"field":"cat"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Pie { .. }));
    assert_eq!(spec.categories, vec!["A", "B"]);
    assert_eq!(spec.series.len(), 1);
    // A = 3+2 = 5, B = 5
    assert_eq!(spec.series[0].values, vec![5.0, 5.0]);
}

#[test]
fn mark_object_form_accepted() {
    let json = r#"{
        "mark": {"type": "bar"},
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Bar { .. }));
}

#[test]
fn strict_accepts_known_keys() {
    assert!(vegalite::parse(BAR_SPEC, true).is_ok());
}

#[test]
fn strict_rejects_unknown_top_level_key() {
    let json = r#"{
        "mark": "bar",
        "wat": 1,
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}}
    }"#;
    assert!(vegalite::parse(json, true).is_err());
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn parse_is_deterministic() {
    let a = vegalite::parse(BAR_SPEC, false).unwrap();
    let b = vegalite::parse(BAR_SPEC, false).unwrap();
    assert_eq!(a, b);
}

#[test]
fn unknown_mark_errors() {
    let json = r#"{
        "mark": "wedge",
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}}
    }"#;
    assert!(vegalite::parse(json, false).is_err());
}

#[test]
fn url_data_errors() {
    let json = r#"{
        "mark": "bar",
        "data": {"url": "data.csv"},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}}
    }"#;
    assert!(vegalite::parse(json, false).is_err());
}

#[test]
fn render_smoke_produces_svg() {
    let spec = vegalite::parse(BAR_SPEC, false).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(svg.starts_with("<svg"));
}

#[test]
fn category_field_non_scalar_errors() {
    // x の値が object → カテゴリ値にできず Err(空カテゴリへの統合を防ぐ)。
    let json = r#"{"mark":"bar","data":{"values":[{"cat":{"nested":1},"val":3}]},
        "encoding":{"x":{"field":"cat"},"y":{"field":"val"}}}"#;
    assert!(vegalite::parse(json, false).is_err());
}

#[test]
fn typo_missing_or_nonnumeric_field_errors() {
    // y.field の typo → 全 0 の誤チャートを防ぐため Err。
    let typo = r#"{"mark":"bar","data":{"values":[{"cat":"A","val":3}]},
        "encoding":{"x":{"field":"cat"},"y":{"field":"vall"}}}"#;
    assert!(vegalite::parse(typo, false).is_err());
    // y が文字列(非数値) → Err。
    let nonnum = r#"{"mark":"bar","data":{"values":[{"cat":"A","val":"x"}]},
        "encoding":{"x":{"field":"cat"},"y":{"field":"val"}}}"#;
    assert!(vegalite::parse(nonnum, false).is_err());
    // 必須 x.field 未指定 → Err。
    let missing = r#"{"mark":"bar","data":{"values":[{"cat":"A","val":3}]},
        "encoding":{"y":{"field":"val"}}}"#;
    assert!(vegalite::parse(missing, false).is_err());
}

#[test]
fn line_with_sparse_color_passes_over_missing_records() {
    // (cat, color) の行が無いところは 0 にも途切れにもせず、線が素通りする。
    let json = r#"{
        "mark": "line",
        "data": {"values": [{"cat":"A","val":3,"g":"x"},{"cat":"B","val":5,"g":"y"}]},
        "encoding": {"x":{"field":"cat"},"y":{"field":"val"},"color":{"field":"g"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    for (series, absent) in spec.series.iter().zip([[false, true], [true, false]]) {
        let missing: Vec<bool> = series.values.iter().map(|value| value.is_nan()).collect();
        assert_eq!(missing, absent);
        assert_eq!(
            series.line_style.as_ref().unwrap().absent_categories,
            absent
        );
    }
}

#[test]
fn line_with_dense_color_preflights_product_limit() {
    let json = r#"{
        "mark": "line",
        "data": {"values": [
            {"cat":"A","val":1,"g":"x"},{"cat":"B","val":2,"g":"x"},
            {"cat":"A","val":3,"g":"y"},{"cat":"B","val":4,"g":"y"}
        ]},
        "encoding": {
            "x":{"field":"cat"},"y":{"field":"val"},"color":{"field":"g"}
        }
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 3,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, false, &limits).unwrap_err();
    assert!(error.contains("max_categorical_primitives"), "{error}");
}

#[test]
fn line_with_dense_color_ok() {
    // 全 (cat,color) が揃っていれば 2 系列で OK。
    let json = r#"{
        "mark": "line",
        "data": {"values": [
            {"cat":"A","val":3,"g":"x"},{"cat":"B","val":5,"g":"x"},
            {"cat":"A","val":2,"g":"y"},{"cat":"B","val":4,"g":"y"}
        ]},
        "encoding": {"x":{"field":"cat"},"y":{"field":"val"},"color":{"field":"g"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert_eq!(spec.series.len(), 2);
}

#[test]
fn honors_width_height_title() {
    // VL の width/height/title を ChartSpec に反映する(strict 許可と整合)。
    let json = r#"{
        "mark": "bar",
        "width": 400, "height": 300, "title": "売上",
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert_eq!(spec.width, 400.0);
    assert_eq!(spec.height, 300.0);
    assert_eq!(spec.title, None);
    assert_eq!(
        spec.chartjs_title.as_ref().map(|title| title.text.clone()),
        Some(vec!["売上".to_string()])
    );
}

#[test]
fn strict_accepts_supported_aggregate_and_rejects_it_elsewhere() {
    // bar の y aggregate は集計してから描画するので strict でも受理する。
    let json = r#"{
        "mark": "bar",
        "data": {"values": [{"cat":"A","val":3},{"cat":"A","val":5}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val","aggregate":"mean"}}
    }"#;
    for strict in [false, true] {
        assert_eq!(
            vegalite::parse(json, strict).unwrap().series[0].values,
            vec![4.0]
        );
    }
    // 未対応チャネル(bar の color)の aggregate は誤った集計を黙認しないよう拒否する。
    let json = r#"{
        "mark": "bar",
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"},
                     "color": {"field":"val","aggregate":"mean"}}
    }"#;
    assert!(vegalite::parse(json, true).is_err());
}

#[test]
fn circle_mark_maps_to_scatter_with_points() {
    let json = r#"{
        "mark": "circle",
        "data": {"values": [{"x":1,"y":2},{"x":3,"y":4}]},
        "encoding": {"x": {"field":"x","type":"quantitative"}, "y": {"field":"y","type":"quantitative"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Scatter));
    assert_eq!(spec.series.len(), 1);
    let pts = &spec.series[0].points;
    assert_eq!(pts.len(), 2);
    assert_eq!((pts[0].x, pts[0].y), (1.0, 2.0));
    assert_eq!((pts[1].x, pts[1].y), (3.0, 4.0));
}

#[test]
fn circle_mark_object_form_accepted() {
    let json = r#"{
        "mark": {"type": "circle"},
        "data": {"values": [{"x":1,"y":2}]},
        "encoding": {"x": {"field":"x"}, "y": {"field":"y"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(spec.kind, ChartKind::Scatter));
}

#[test]
fn circle_mark_renders_svg() {
    let json = r#"{
        "mark": "circle",
        "data": {"values": [{"x":1,"y":2},{"x":3,"y":4}]},
        "encoding": {"x": {"field":"x","type":"quantitative"}, "y": {"field":"y","type":"quantitative"}}
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(svg.starts_with("<svg"));
    // scatter renderer emits one <circle> per point.
    assert_eq!(svg.matches("<circle ").count(), 2);
}

#[test]
fn square_mark_schema_and_size_encoding_use_square_area() {
    let json = r#"{
        "mark": "square",
        "data": {"values": [
            {"x":1,"y":2,"group":"A","size":10},
            {"x":3,"y":4,"group":"A","size":20},
            {"x":5,"y":6,"group":"B","size":30}
        ]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"y","type":"quantitative"},
            "color": {"field":"group","type":"nominal"},
            "size": {"field":"size","type":"quantitative"}
        }
    }"#;

    let spec = vegalite::parse(json, true).unwrap();
    assert!(spec.x_axis.begin_at_zero && spec.y_axis.begin_at_zero);
    assert_eq!(spec.series.len(), 2);
    assert_eq!(spec.series[0].name, "A");
    assert_eq!(spec.series[1].name, "B");
    assert_eq!(spec.series[0].points.len(), 2);
    assert_eq!(spec.series[1].points.len(), 1);

    // Vega-Lite size is pixel area. The default 4..361 range is mapped to a
    // square's half-side, so (2 * r)^2 recovers the encoded area.
    for (series, point, expected_area) in [
        (&spec.series[0], 0, 123.0),
        (&spec.series[0], 1, 242.0),
        (&spec.series[1], 0, 361.0),
    ] {
        let half_side = series.points[point].r.unwrap();
        assert!(
            ((2.0 * half_side).powi(2) - expected_area).abs() < 1e-10,
            "expected square area {expected_area}, got half-side {half_side}"
        );
    }

    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(json).unwrap();
}

#[test]
fn square_mark_object_form_renders_filled_squares_with_default_area() {
    let json = r#"{
        "mark": {"type":"square"},
        "data": {"values": [{"x":1,"y":2},{"x":3,"y":4}]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"y","type":"quantitative"}
        }
    }"#;

    let spec = vegalite::parse(json, true).unwrap();
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(json).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(svg.starts_with("<svg"));
    assert_eq!(svg.matches("<circle ").count(), 0);

    let paths: Vec<&str> = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|part| part.split('\"').next())
        .collect();
    assert_eq!(paths.len(), 2, "each square should render as one path");
    for path in paths {
        let coordinates: Vec<f64> = path
            .split_whitespace()
            .filter_map(|token| token.parse().ok())
            .collect();
        assert_eq!(coordinates.len(), 8, "unexpected square path: {path}");
        let width = coordinates[2] - coordinates[0];
        let height = coordinates[5] - coordinates[1];
        assert!((width - height).abs() < 0.01, "not square: {path}");
        assert!(
            (width - 30.0_f64.sqrt()).abs() < 0.01,
            "default size should be 30px²: {path}"
        );
    }
}

#[test]
fn square_mark_ignores_shape_channel_in_non_strict_and_rejects_it_in_strict() {
    let json = r#"{
        "mark": "square",
        "data": {"values": [{"x":1,"y":2,"shape":"triangle"}]},
        "encoding": {
            "x": {"field":"x"},
            "y": {"field":"y"},
            "shape": {"field":"shape"}
        }
    }"#;

    let spec = vegalite::parse(json, false).unwrap();
    assert_eq!(spec.series[0].points.len(), 1);
    assert!(vegalite::parse(json, true).is_err());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json).is_err());

    let mark_property = r#"{
        "mark": {"type":"square","shape":"triangle"},
        "data": {"values": [{"x":1,"y":2}]},
        "encoding": {"x": {"field":"x"}, "y": {"field":"y"}}
    }"#;
    assert!(vegalite::parse(mark_property, true).is_err());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(mark_property).is_err());
}

#[test]
fn square_example_spec_parses() {
    let json = include_str!("../../../examples/specs/vegalite-square.json");
    let spec = vegalite::parse(json, true).unwrap();
    assert!(matches!(spec.kind, ChartKind::Square));
    assert_eq!(spec.series.len(), 2);
}

#[test]
fn strict_circle_rejects_shape_encoding() {
    // 構造的 shape 非対応の invariant を strict パーサで pin する。
    // 現状 check_unknown_keys の encoding allow-list は shape を含まない
    // ため強制されるが、allow-list ドリフトで壊れないようテストで固定する。
    let json = r#"{
        "mark": "circle",
        "data": {"values": [{"x":1,"y":2}]},
        "encoding": {"x": {"field":"x"}, "y": {"field":"y"}, "shape": {"field":"c"}}
    }"#;
    assert!(vegalite::parse(json, true).is_err());
}

#[test]
fn strict_bar_rejects_theta_encoding() {
    let json = r#"{
        "mark": "bar",
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}, "theta": {"field":"c"}}
    }"#;
    // strict では VlBarEncoding が受理しない theta を拒否する。
    assert!(vegalite::parse(json, true).is_err());
    // 非 strict では現状通り黙って許容(挙動維持)。
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_line_rejects_theta_encoding() {
    let json = r#"{
        "mark": "line",
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}, "theta": {"field":"c"}}
    }"#;
    assert!(vegalite::parse(json, true).is_err());
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_point_rejects_theta_encoding() {
    let json = r#"{
        "mark": "point",
        "data": {"values": [{"x":1,"y":2}]},
        "encoding": {"x": {"field":"x","type":"quantitative"}, "y": {"field":"y","type":"quantitative"}, "theta": {"field":"c"}}
    }"#;
    assert!(vegalite::parse(json, true).is_err());
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_arc_accepts_x_encoding() {
    // arc の allow-list は [theta, color, x, y] を含むので strict でも OK。
    let json = r#"{
        "mark": "arc",
        "data": {"values": [{"cat":"A","val":3},{"cat":"B","val":5}]},
        "encoding": {"theta": {"field":"val"}, "color": {"field":"cat"}, "x": {"field":"cat"}}
    }"#;
    assert!(vegalite::parse(json, true).is_ok());
}

#[test]
fn strict_arc_rejects_unknown_encoding_channel() {
    // arc の allow-list に含まれない channel(size)は strict で拒否される。
    // arc 側からも invariant を pin して、将来の allow-list ドリフトを検出する。
    let json = r#"{
        "mark": "arc",
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"theta": {"field":"val"}, "color": {"field":"cat"}, "size": {"field":"val"}}
    }"#;
    assert!(vegalite::parse(json, true).is_err());
    // 非 strict では現状通り黙って許容(挙動維持)。
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_object_form_mark_dispatches_allow_list() {
    // object 形の mark(`{"type": "bar"}`)からも mark 名を読めることを pin する。
    // read_mark_name の object 分岐が strict 経路で使われる保証。
    let json = r#"{
        "mark": {"type": "bar"},
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}, "theta": {"field":"c"}}
    }"#;
    assert!(vegalite::parse(json, true).is_err());
}

#[test]
fn strict_unknown_mark_falls_through_to_parse_error() {
    // 未対応 mark は check_unknown_keys で早期 Err にせず、後段の
    // parse_mark へフォールスルーする。エラー文言も encoding.* ではなく
    // mark 名についてのものであることを確認して invariant を pin する。
    let json = r#"{
        "mark": "unknownX",
        "data": {"values": [{"cat":"A","val":3}]},
        "encoding": {"x": {"field":"cat"}, "y": {"field":"val"}, "theta": {"field":"c"}}
    }"#;
    let err = vegalite::parse(json, true).unwrap_err();
    assert!(
        err.contains("mark") && !err.contains("encoding."),
        "expected mark-name error, got: {err}"
    );
}

#[test]
fn rect_ir_variant_exists() {
    use fulgur_chart::ir::{ChartKind, Color};
    let kind = ChartKind::VegaRect {
        x_labels: vec!["A".to_string(), "B".to_string()],
        y_labels: vec!["X".to_string()],
        cells: vec![vec![
            Some(Color {
                r: 10,
                g: 20,
                b: 30,
                a: 1.0,
            }),
            None,
        ]],
    };
    assert!(matches!(kind, ChartKind::VegaRect { .. }));
}

#[test]
fn rect_mark_quantitative_maps_to_vegarect() {
    // 2x2 grid, quantitative color.
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"day":"Mon","hour":"AM","v":1},
            {"day":"Tue","hour":"AM","v":3},
            {"day":"Mon","hour":"PM","v":5},
            {"day":"Tue","hour":"PM","v":7}
        ]},
        "encoding": {
            "x": {"field":"day","type":"nominal"},
            "y": {"field":"hour","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let (x_labels, y_labels, cells) = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } => (x_labels.clone(), y_labels.clone(), cells.clone()),
        _ => panic!("expected VegaRect, got {:?}", spec.kind),
    };
    // first-seen order
    assert_eq!(x_labels, vec!["Mon", "Tue"]);
    assert_eq!(y_labels, vec!["AM", "PM"]);
    // 2 rows x 2 cols
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[0].len(), 2);
    // min (v=1) at (Mon, AM) → the first color of yellowgreenblue
    let c00 = cells[0][0].expect("cell should not be None");
    assert_eq!(
        (c00.r, c00.g, c00.b),
        (239, 249, 189),
        "min cell should take the first color"
    );
    // max (v=7) at (Tue, PM) → the last color
    let c11 = cells[1][1].expect("cell should not be None");
    assert_eq!(
        (c11.r, c11.g, c11.b),
        (28, 49, 133),
        "max cell should be Tableau steel-blue"
    );
}

#[test]
fn rect_mark_object_form_accepted() {
    let json = r#"{
        "mark": {"type": "rect"},
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"}, "color": {"field":"v"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    assert!(matches!(
        spec.kind,
        fulgur_chart::ir::ChartKind::VegaRect { .. }
    ));
}

#[test]
fn rect_mark_nominal_color_uses_palette_roundrobin() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","c":"cat0"},
            {"x":"B","y":"X","c":"cat1"},
            {"x":"A","y":"Y","c":"cat0"}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"c","type":"nominal"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    // Vega-Lite Tableau10 first color: #4c78a8 (76, 120, 168)
    // Vega-Lite Tableau10 second color: #f58518 (245, 133, 24)
    let cat0_color = cells[0][0].expect("cell (A,X) present"); // cat0 → palette[0]
    let cat1_color = cells[0][1].expect("cell (B,X) present"); // cat1 → palette[1]
    let cat0_color_again = cells[1][0].expect("cell (A,Y) present"); // cat0 → palette[0]
    assert_eq!((cat0_color.r, cat0_color.g, cat0_color.b), (76, 120, 168));
    assert_eq!((cat1_color.r, cat1_color.g, cat1_color.b), (245, 133, 24));
    assert_eq!(cat0_color, cat0_color_again, "same category → same color");
    // (B, Y) は未出現 → None
    assert!(cells[1][1].is_none(), "missing (B,Y) should be None");
}

#[test]
fn rect_mark_drops_null_color_values() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","c":null},{"x":"B","y":"X","c":1}]},
        "encoding": {"x": {"field":"x"}, "y": {"field":"y"}, "color": {"field":"c"}}
    }"#;
    let ChartKind::VegaRect { x_labels, .. } = vegalite::parse(json, false).unwrap().kind else {
        panic!("expected a heatmap");
    };
    assert_eq!(x_labels, ["B"]);
}

#[test]
fn rect_mark_aggregate_mean() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":2},
            {"x":"A","y":"X","v":4},
            {"x":"B","y":"X","v":10}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative","aggregate":"mean"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    // (A, X) mean = (2 + 4) / 2 = 3.0 → min
    // (B, X) mean = 10 → max
    // range = 10 - 3 = 7, (A,X) t = 0.0 → first color
    let ax = cells[0][0].expect("cell (A,X)");
    assert_eq!(
        (ax.r, ax.g, ax.b),
        (239, 249, 189),
        "mean=3 → min → first color"
    );
    // (B, X) is at column index 1, row 0
    let bx = cells[0][1].expect("cell (B,X)");
    assert_eq!(
        (bx.r, bx.g, bx.b),
        (28, 49, 133),
        "mean=10 → max → Tableau blue"
    );
}

#[test]
fn rect_mark_aggregate_sum() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":2},
            {"x":"A","y":"X","v":4},
            {"x":"B","y":"X","v":10}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative","aggregate":"sum"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    // (A, X) sum = 6, (B, X) sum = 10, range = 4
    // (A,X) t=0 → first color, (B,X) t=1 → last color
    let ax = cells[0][0].expect("cell (A,X)");
    assert_eq!((ax.r, ax.g, ax.b), (239, 249, 189));
    let bx = cells[0][1].expect("cell (B,X)");
    assert_eq!((bx.r, bx.g, bx.b), (28, 49, 133));
}

#[test]
fn rect_mark_aggregate_mean_vs_sum_are_distinguishable() {
    // 3 x-buckets so the aggregated (A,X) can land at intermediate positions.
    // Data:
    //   (A,X): [10, 10] — mean=10, sum=20
    //   (B,X): [15]      — mean=15, sum=15
    //   (C,X): [5]       — mean=5,  sum=5
    // Mean: range [5, 15], (A,X)=10 → t=0.5 → intermediate color
    // Sum:  range [5, 20], (A,X)=20 → t=1.0 → the last color
    let json_mean = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":10},
            {"x":"A","y":"X","v":10},
            {"x":"B","y":"X","v":15},
            {"x":"C","y":"X","v":5}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative","aggregate":"mean"}
        }
    }"#;
    let json_sum = json_mean.replace(r#""aggregate":"mean""#, r#""aggregate":"sum""#);

    let mean_cells = match &vegalite::parse(json_mean, false).unwrap().kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    let sum_cells = match &vegalite::parse(&json_sum, false).unwrap().kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };

    // (A,X) is at row 0, col 0.
    let mean_ax = mean_cells[0][0].expect("mean (A,X) present");
    let sum_ax = sum_cells[0][0].expect("sum (A,X) present");
    // Mean: (A,X) is intermediate (not blue).
    assert_ne!(
        (mean_ax.r, mean_ax.g, mean_ax.b),
        (28, 49, 133),
        "mean (A,X) should not be at max endpoint"
    );
    // Sum: (A,X) becomes the max (t=1.0) → Tableau blue.
    assert_eq!(
        (sum_ax.r, sum_ax.g, sum_ax.b),
        (28, 49, 133),
        "sum (A,X) should be at max endpoint"
    );
    // And they must differ.
    assert_ne!(
        mean_ax, sum_ax,
        "mean and sum should produce different colors here"
    );
}

#[test]
fn rect_mark_aggregate_none_preserves_last_finite_numeric() {
    // Explicit quantitative + no aggregate + a bool follows a number at the same cell.
    // With bucket-based None, the finite numeric value survives (not clobbered by the non-numeric).
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":7},
            {"x":"A","y":"X","v":true},
            {"x":"B","y":"X","v":1}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    // (A,X) uses v=7 (last finite numeric); (B,X) uses v=1.
    // range [1, 7], (A,X)=7 → max → last color; (B,X)=1 → min → first color.
    let ax = cells[0][0].expect("(A,X) should be Some");
    assert_eq!((ax.r, ax.g, ax.b), (28, 49, 133));
    let bx = cells[0][1].expect("(B,X) should be Some");
    assert_eq!((bx.r, bx.g, bx.b), (239, 249, 189));
}

#[test]
fn strict_rect_rejects_size_encoding() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"}, "color": {"field":"v"},
            "size": {"field":"v"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "size should be rejected in strict"
    );
    assert!(
        vegalite::parse(json, false).is_ok(),
        "size should be tolerated in non-strict"
    );
}

#[test]
fn strict_rect_rejects_tooltip_encoding() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"}, "color": {"field":"v"},
            "tooltip": {"field":"v"}
        }
    }"#;
    assert!(vegalite::parse(json, true).is_err());
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_rect_rejects_x2_encoding() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"}, "color": {"field":"v"},
            "x2": {"field":"x2"}
        }
    }"#;
    assert!(vegalite::parse(json, true).is_err());
}

#[test]
fn strict_rect_rejects_y2_encoding() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"}, "color": {"field":"v"},
            "y2": {"field":"y2"}
        }
    }"#;
    assert!(vegalite::parse(json, true).is_err());
}

#[test]
fn strict_rect_rejects_quantitative_x() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":1,"y":2,"v":3}]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"y"},
            "color": {"field":"v"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "quantitative x should be rejected in strict"
    );
    // 非 strict では文字列化して受理される(既存の緩さと同型)。
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_rect_rejects_quantitative_y() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":2,"v":3}]},
        "encoding": {
            "x": {"field":"x"},
            "y": {"field":"y","type":"quantitative"},
            "color": {"field":"v"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "quantitative y should be rejected in strict"
    );
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_rect_rejects_temporal_axis_type() {
    // rect の x/y は nominal / ordinal のみ受理。temporal は sequence として
    // 意味的に不定なので strict では明示 Err にする。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x","type":"temporal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "temporal x axis type should be rejected in strict"
    );
    // 非 strict は既存の緩さを維持。
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_rect_rejects_typo_axis_type() {
    // "nomial" は "nominal" の typo。strict では silently カテゴリ扱いにせず
    // 明示 Err にする。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nomial"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "typo axis type should be rejected in strict"
    );
}

#[test]
fn strict_rect_rejects_temporal_color_type() {
    // rect の color type は quantitative / nominal / ordinal のみ受理。
    // temporal は infer に落ちる前に strict Err にする。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"temporal"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "temporal color type should be rejected in strict"
    );
    // 非 strict は infer で扱う(既存挙動)。
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_rect_rejects_unsupported_aggregate() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"},
            "color": {"field":"v","aggregate":"count"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "aggregate=count should be rejected"
    );
    // 無視すると別の値を描いてしまうので、非 strict でも Err。
    assert_eq!(
        vegalite::parse(json, false).unwrap_err(),
        "encoding.color.aggregate must be mean, sum, min or max on rect marks for now"
    );
}

#[test]
fn strict_rect_rejects_nominal_color_with_aggregate() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","c":"cat0"}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"},
            "color": {"field":"c","type":"nominal","aggregate":"sum"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "nominal + aggregate should be rejected in strict"
    );
}

#[test]
fn strict_rect_rejects_non_string_aggregate() {
    // aggregate が数値など非文字列のとき、strict は明示 Err にする。
    // (as_str で None になり silently 無視されるバグを pin する。)
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"},
            "color": {"field":"v","aggregate":1}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "non-string aggregate should be rejected in strict"
    );
}

#[test]
fn strict_rect_rejects_inferred_nominal_with_aggregate() {
    // encoding.color.type 省略 + データが文字列 → 推論で nominal → aggregate は無効。
    // 現状 check_unknown_keys は explicit nominal しか reject しないので、
    // 推論経由のケースを pin する。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","c":"cat0"}]},
        "encoding": {
            "x": {"field":"x"}, "y": {"field":"y"},
            "color": {"field":"c","aggregate":"sum"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "inferred nominal + aggregate should be rejected in strict"
    );
    // 非 strict では既存の緩さを維持(aggregate 指定は silently 無視される)。
    assert!(vegalite::parse(json, false).is_ok());
}

#[test]
fn strict_rect_rejects_non_string_axis_type() {
    // Round 2 の non-string aggregate と同様、axis type の非文字列 (数値/bool/null 等)
    // も strict では明示 Err にする(as_str で silently None に落ちるバグを pin)。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x","type":1},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "non-string x axis type should be rejected in strict"
    );
}

#[test]
fn strict_rect_rejects_non_string_color_type() {
    let json = r#"{
        "mark": "rect",
        "data": {"values": [{"x":"A","y":"X","v":1}]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":1}
        }
    }"#;
    assert!(
        vegalite::parse(json, true).is_err(),
        "non-string color type should be rejected in strict"
    );
}

#[test]
fn rect_mark_renders_svg_with_expected_rect_count() {
    // 2x2 grid, all cells present → 4 rects.
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":1},
            {"x":"B","y":"X","v":2},
            {"x":"A","y":"Y","v":3},
            {"x":"B","y":"Y","v":4}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(svg.starts_with("<svg"));
    let rect_count = svg.matches("<rect").count();
    // 4 cells, the vegalite_theme white background and the bar of the legend.
    assert_eq!(
        rect_count, 6,
        "expected 4 cells + background + legend, got {rect_count}"
    );
    // Axis labels appear.
    assert!(svg.contains(">A<"));
    assert!(svg.contains(">B<"));
    assert!(svg.contains(">X<"));
    assert!(svg.contains(">Y<"));
}

#[test]
fn rect_mark_skips_missing_cells() {
    // (B, Y) missing → 3 cells, None cell does not emit <rect>.
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":1},
            {"x":"B","y":"X","v":2},
            {"x":"A","y":"Y","v":3}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    let rect_count = svg.matches("<rect").count();
    // 3 cells (one None skipped), the background and the bar of the legend.
    assert_eq!(
        rect_count, 5,
        "expected 3 cells + background + legend, got {rect_count}"
    );
}

#[test]
fn rect_mark_rejects_quantitative_with_non_numeric_color() {
    // encoding.color.type: "quantitative" は数値を要求。文字列/bool の場合、
    // 黙って空チャートを返さず明示 Err にする(bar/line の validate_numeric と同型)。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":"foo"},
            {"x":"B","y":"X","v":"bar"}
        ]},
        "encoding": {
            "x": {"field":"x"},
            "y": {"field":"y"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let err = vegalite::parse(json, false).unwrap_err();
    assert!(
        err.contains("数値") || err.contains("v"),
        "expected numeric-type error, got: {err}"
    );
}

#[test]
fn rect_mark_equal_values_use_the_middle_color() {
    // range が 0 (全値同一) のとき、全セルは スケールの中央の色(Vega と同じ)。
    // 白セルが白背景に埋没しないよう HI を採用する invariant を pin する。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":5},
            {"x":"B","y":"X","v":5},
            {"x":"A","y":"Y","v":5},
            {"x":"B","y":"Y","v":5}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    for row in &cells {
        for cell in row {
            let c = cell.expect("all cells should be Some ");
            assert_eq!(
                (c.r, c.g, c.b),
                (69, 180, 194),
                "degenerate min==max should resolve every cell to the middle color"
            );
        }
    }
}

#[test]
fn rect_hi_color_matches_vegalite_palette_head() {
    // RECT_COLOR_HI は Vega-Lite テーマの palette[0] (Tableau10 steel-blue) と揃える
    // 前提。パレット定数の drift を pin する。
    let palette_head = fulgur_chart::palette::vegalite_theme().palette[0];
    assert_eq!(
        (palette_head.r, palette_head.g, palette_head.b),
        (76, 120, 168),
        "vegalite palette[0] must remain (76, 120, 168); RECT_COLOR_HI depends on this"
    );
}

#[test]
fn rect_mark_aggregate_mean_running_avoids_overflow() {
    // [1e308, 1e308] の mean は数学的には 1e308。単純 sum → 除算だと intermediate が
    // inf に overflow して cell が None に落ちる。running mean は finite を返す。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":1.0e308},
            {"x":"A","y":"X","v":1.0e308}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative","aggregate":"mean"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    // 単一有限セル → 中央の色 (69, 180, 194)。
    // 重要なのは None (overflow 起因) にならないこと。
    let ax = cells[0][0].expect("(A,X) should not be None due to sum overflow");
    assert_eq!((ax.r, ax.g, ax.b), (69, 180, 194));
}

#[test]
fn rect_mark_interpolates_over_an_overflowing_range() {
    // max - min が inf に overflow するケース → 全セル HI (白 埋没を防ぐ)。
    // 現状 lerp が NaN → 0 → LO で silently 全白になるバグを pin する。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":-1.0e308},
            {"x":"B","y":"X","v":1.0e308}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    let ax = cells[0][0].expect("(A,X) should be Some");
    let bx = cells[0][1].expect("(B,X) should be Some");
    assert_eq!((ax.r, ax.g, ax.b), (239, 249, 189));
    assert_eq!((bx.r, bx.g, bx.b), (28, 49, 133));
}

#[test]
fn rect_mark_inspect_model_reports_labels() {
    // build_model_core は spec.series/categories が空だと datasets=0/x_ticks=0 になるが、
    // VegaRect は x/y_labels に情報が入っているので特殊対応で正しい counts を返す。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":1},
            {"x":"B","y":"X","v":2},
            {"x":"A","y":"Y","v":3}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let model = fulgur_chart::model::build_model_core(&spec);
    assert_eq!(model.meta.r#type, "vegaRect");
    assert_eq!(
        model.counts.x_ticks, 2,
        "x_ticks should reflect x_labels len"
    );
    assert_eq!(
        model.counts.y_ticks, 2,
        "y_ticks should reflect y_labels len"
    );
    assert_eq!(model.counts.datasets, 1);
    assert_eq!(model.counts.legend_items, 0);
}

#[test]
fn rect_mark_rejects_oversized_x_labels_at_parse_time() {
    // x_labels の数が max_categories を超える spec は、guard::validate_spec を通す前に
    // parse 時点で reject される(build_rect が dense に確保するため pre-allocation 検査)。
    let n = fulgur_chart::guard::InputLimits::default().max_categories + 1;
    let mut values = String::with_capacity(64 * n);
    values.push('[');
    for i in 0..n {
        if i > 0 {
            values.push(',');
        }
        values.push_str(&format!(r#"{{"x":"x{i}","y":"y","v":1}}"#));
    }
    values.push(']');
    let json = format!(
        r#"{{
            "mark": "rect",
            "data": {{"values": {values}}},
            "encoding": {{
                "x": {{"field":"x","type":"nominal"}},
                "y": {{"field":"y","type":"nominal"}},
                "color": {{"field":"v","type":"quantitative"}}
            }}
        }}"#
    );
    let err = vegalite::parse(&json, false).unwrap_err();
    assert!(
        err.contains("x_labels") && err.contains("pre-allocation"),
        "expected pre-allocation guard error, got: {err}"
    );
}

#[test]
fn rect_mark_aggregate_mean_opposite_signs_uses_fallback() {
    // [1e308, -1e308] の真の mean は 0。running mean は (v - mean) が -inf に
    // なり非有限になるが、naive sum / len にフォールバックすると 0 (finite) が
    // 得られる。二段構えで silently None にしないことを pin する。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":1.0e308},
            {"x":"A","y":"X","v":-1.0e308}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative","aggregate":"mean"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    // Single finite cell → the middle color.
    let ax = cells[0][0].expect("(A,X) mean should be 0 (finite via fallback), not None");
    assert_eq!((ax.r, ax.g, ax.b), (69, 180, 194));
}

#[test]
fn rect_mark_aggregate_mean_extreme_cancellation_uses_divide_then_sum() {
    // [1e308, 1e308, -1e308, -1e308] の真の mean は 0 だが、
    // running mean は -inf に、naive sum は inf に落ちる。三段目の
    // divide-then-sum (v / n を先にする) で個々の項を有限範囲に収め、
    // sum を取って正しい mean = 0 を得る。silently None にしない invariant を pin。
    let json = r#"{
        "mark": "rect",
        "data": {"values": [
            {"x":"A","y":"X","v":1.0e308},
            {"x":"A","y":"X","v":1.0e308},
            {"x":"A","y":"X","v":-1.0e308},
            {"x":"A","y":"X","v":-1.0e308}
        ]},
        "encoding": {
            "x": {"field":"x","type":"nominal"},
            "y": {"field":"y","type":"nominal"},
            "color": {"field":"v","type":"quantitative","aggregate":"mean"}
        }
    }"#;
    let spec = vegalite::parse(json, false).unwrap();
    let cells = match &spec.kind {
        fulgur_chart::ir::ChartKind::VegaRect { cells, .. } => cells.clone(),
        _ => panic!("expected VegaRect"),
    };
    // Single finite cell (mean=0) → degenerate → HI (Tableau steel-blue).
    // 重要なのは None に落ちないこと。
    let ax = cells[0][0].expect("mean should be finite (0), not None from double-overflow");
    assert_eq!((ax.r, ax.g, ax.b), (69, 180, 194));
}

#[test]
fn rect_mark_rejects_excessive_records_at_parse_time() {
    // 小さい grid でも records.len() が上限を超えたら pre-aggregation で reject。
    // ここでは max_categorical_primitives + 1 件の (A,X,v) を作り、同一セルへの
    // 重複観測を pin する。1 セルにしか反映されないのに bucket が数百万件の f64 を
    // 抱えるメモリ圧を parse 時点で潰す。
    let n = fulgur_chart::guard::InputLimits::default().max_categorical_primitives + 1;
    let mut values = String::with_capacity(24 * n);
    values.push('[');
    for i in 0..n {
        if i > 0 {
            values.push(',');
        }
        values.push_str(r#"{"x":"A","y":"X","v":1}"#);
    }
    values.push(']');
    let json = format!(
        r#"{{
            "mark": "rect",
            "data": {{"values": {values}}},
            "encoding": {{
                "x": {{"field":"x","type":"nominal"}},
                "y": {{"field":"y","type":"nominal"}},
                "color": {{"field":"v","type":"quantitative"}}
            }}
        }}"#
    );
    let err = vegalite::parse(&json, false).unwrap_err();
    assert!(
        err.contains("records") && err.contains("pre-aggregation"),
        "expected pre-aggregation guard error, got: {err}"
    );
}

#[test]
fn rect_mark_parse_with_limits_respects_relaxed_max_categorical_primitives() {
    // default caps は max_categories = 100k / max_categorical_primitives = 1M。
    // default だと max_categories + 1 = 100_001 x_labels は pre-allocation guard で
    // reject されるが、relaxed limits (max_categories = n+10, max_categorical_primitives
    // = n+10) を渡すと accept される。API-additive の parse_with_limits が caller
    // limits を尊重することを pin する。
    let default_limits = fulgur_chart::guard::InputLimits::default();
    let n = default_limits.max_categories + 1;
    let mut values = String::with_capacity(64 * n);
    values.push('[');
    for i in 0..n {
        if i > 0 {
            values.push(',');
        }
        values.push_str(&format!(r#"{{"x":"x{i}","y":"y","v":1}}"#));
    }
    values.push(']');
    let json = format!(
        r#"{{
            "mark": "rect",
            "data": {{"values": {values}}},
            "encoding": {{
                "x": {{"field":"x","type":"nominal"}},
                "y": {{"field":"y","type":"nominal"}},
                "color": {{"field":"v","type":"quantitative"}}
            }}
        }}"#
    );

    // Default parse は既存 pre-allocation guard で拒否する。
    assert!(
        vegalite::parse(&json, false).is_err(),
        "default limits should reject n+1 x_labels"
    );

    // parse_with_limits に relaxed caps を渡すと受理される。
    let relaxed = fulgur_chart::guard::InputLimits {
        max_categories: n + 10,
        max_categorical_primitives: n + 10,
        ..default_limits
    };
    let spec = vegalite::parse_with_limits(&json, false, &relaxed).unwrap();
    match spec.kind {
        ChartKind::VegaRect { x_labels, .. } => {
            assert_eq!(
                x_labels.len(),
                n,
                "relaxed parse should retain all x_labels"
            );
        }
        _ => panic!("expected VegaRect"),
    }
}

/// `is_area` は x の temporal/categorical を問わず一律で発火するため、mark:"area" は
/// temporal x(build_temporal_line 経由)でも到達可能。Step 1-6 のテストは categorical
/// のみを対象にしていたため、この temporal 経路は base task の新規コードでありながら
/// 無テストだった(コミット前レビューで指摘、ここでカバーする)。
const TEMPORAL_AREA_STACKED: &str = r#"{
    "mark": "area",
    "data": {"values": [
        {"t": "2020-01-01T00:00:00Z", "v": 1, "g": "A"},
        {"t": "2020-01-01T00:00:00Z", "v": 2, "g": "B"},
        {"t": "2020-01-02T00:00:00Z", "v": 3, "g": "A"},
        {"t": "2020-01-02T00:00:00Z", "v": 4, "g": "B"}
    ]},
    "encoding": {
        "x": {"field": "t", "type": "temporal"},
        "y": {"field": "v", "type": "quantitative"},
        "color": {"field": "g", "type": "nominal"}
    }
}"#;

#[test]
fn area_mark_point_and_line_overlays_are_accepted() {
    for base in [TEMPORAL_AREA_STACKED, CATEGORICAL_AREA_STACKED] {
        for (overlay, point, line) in [
            ("", false, false),
            (r#", "point": true"#, true, false),
            (r#", "line": true"#, false, true),
            (r#", "point": true, "line": true"#, true, true),
            (r#", "point": false, "line": null"#, false, false),
        ] {
            let json = base.replace(
                r#""mark": "area""#,
                &format!(r#""mark": {{"type": "area"{overlay}}}"#),
            );
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json)
                .unwrap_or_else(|error| panic!("typed schema rejected {overlay}: {error}"));
            let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
            for series in &spec.series {
                let radius = series.point_radius.unwrap();
                assert_eq!(radius > 0.0, point, "{overlay}");
                let show_line = series
                    .line_style
                    .as_ref()
                    .is_none_or(|style| style.show_line);
                assert_eq!(show_line, line, "{overlay}");
                // The area itself fades to 0.7 under an overlay.
                let expected_alpha = if point || line { 0.7 } else { 1.0 };
                assert!(
                    (series.fill[0].a - expected_alpha).abs() < 1e-6,
                    "{overlay}"
                );
                assert_eq!(series.stroke[0].a, 1.0, "{overlay}");
            }
        }
    }
}

#[test]
fn area_mark_overlays_must_be_booleans() {
    for key in ["point", "line"] {
        let json = CATEGORICAL_AREA_STACKED.replace(
            r#""mark": "area""#,
            &format!(r#""mark": {{"type": "area", "{key}": 1}}"#),
        );
        let error = vegalite::parse(&json, false).unwrap_err();
        assert!(error.contains(&format!("mark.{key}")), "{error}");
    }
}

/// Code-review followup (Task 5 review, issue 2): strict mode's area channel
/// allowlist was gated only on mark name, not on temporal vs categorical, so it
/// rejected `encoding.{x,y}.title` / `encoding.color.{title,scale}` on temporal area
/// even though the typed schema (`VlTemporalXChannel` / `VlTemporalAreaYChannel` /
/// `VlTemporalColorChannel`) accepts them and non-strict parsing already honors them
/// (axis/legend titles get set). Fixed by widening the allowlist only when
/// `channel_type(encoding, "x") == Some("temporal")`.
#[test]
fn strict_temporal_area_accepts_interpolation_axis_and_color_options() {
    let json = r#"{
        "mark": {"type": "area", "interpolate": "monotone"},
        "data": {"values": [
            {"t": "2020-01-01T00:00:00Z", "v": 1, "g": "A"},
            {"t": "2020-01-01T00:00:00Z", "v": 2, "g": "B"},
            {"t": "2020-01-02T00:00:00Z", "v": 3, "g": "A"},
            {"t": "2020-01-02T00:00:00Z", "v": 4, "g": "B"}
        ]},
        "encoding": {
            "x": {"field": "t", "type": "temporal", "title": "Date"},
            "y": {"field": "v", "type": "quantitative", "title": "Value"},
            "color": {"field": "g", "type": "nominal", "title": "Group",
                      "scale": {"scheme": "tableau10"}}
        }
    }"#;
    let spec =
        vegalite::parse(json, true).unwrap_or_else(|err| panic!("strict must accept: {err}"));
    assert_eq!(
        spec.x_axis.title.as_ref().map(|t| t.text.as_str()),
        Some("Date"),
        "encoding.x.title must actually be honored, not just tolerated"
    );
    assert_eq!(
        spec.y_axis.title.as_ref().map(|t| t.text.as_str()),
        Some("Value")
    );
    assert_eq!(spec.legend_title.as_deref(), Some("Group"));
    assert!(
        matches!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json),
            Ok(fulgur_chart::schema::VegaLiteSpec::TemporalArea(_))
        ),
        "typed schema must also accept this as TemporalArea"
    );
}

/// Categorical axes take a channel title too.
#[test]
fn strict_categorical_area_accepts_x_title() {
    let json = CATEGORICAL_AREA_STACKED.replace(
        r#""x": {"field": "month", "type": "ordinal"}"#,
        r#""x": {"field": "month", "type": "ordinal", "title": "Month"}"#,
    );
    let spec = vegalite::parse(&json, true).unwrap();
    assert_eq!(spec.x_axis.title.unwrap().text, "Month");
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_ok());
}

#[test]
fn geoshape_schema_accepts_geojson_encoding_and_all_projection_names() {
    let projection_types = [
        "albers",
        "albersUsa",
        "azimuthalEqualArea",
        "azimuthalEquidistant",
        "conicConformal",
        "conicEqualArea",
        "conicEquidistant",
        "equalEarth",
        "equirectangular",
        "gnomonic",
        "identity",
        "mercator",
        "naturalEarth1",
        "orthographic",
        "stereographic",
        "transverseMercator",
    ];
    for projection in projection_types {
        let json = format!(
            r#"{{
                "mark":"geoshape",
                "data":{{"values":[]}},
                "encoding":{{"shape":{{"field":"geometry","type":"geojson"}}}},
                "projection":{{"type":"{projection}","center":[0,0],"rotate":[0,0,0],
                    "clipAngle":90,"clipExtent":[[0,0],[320,200]],"parallels":[20,40],
                    "pointRadius":4.5,"precision":0.5,"scale":100,"translate":[160,100],
                    "reflectX":false,"reflectY":false}},
                "width":320,"height":200,"title":"Map","background":"white"
            }}"#
        );
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_ok(),
            "typed schema rejected projection {projection}"
        );
        let runtime = format!(
            r#"{{"mark":"geoshape","data":{{"values":[]}},"encoding":{{}},"projection":{{"type":"{projection}"}}}}"#
        );
        assert!(
            vegalite::parse(&runtime, true).is_ok(),
            "runtime parser rejected projection {projection}"
        );
    }
}

#[test]
fn geoshape_parses_record_and_feature_collection_inputs() {
    let record = r##"{
        "mark":"geoshape",
        "data":{"values":[
            {"geometry":{"type":"Polygon","coordinates":[[[0,0],[5,0],[5,5],[0,0]]]},"name":"first"},
            {"geometry":{"type":"Point","coordinates":[10,10]},"name":"second"}
        ]},
        "encoding":{"shape":{"field":"geometry","type":"geojson"}}
    }"##;
    let spec = vegalite::parse(record, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(data.features.len(), 2);
    assert_eq!(
        data.features[0].geometry.as_ref().unwrap().kind_name(),
        "Polygon"
    );
    assert_eq!(
        data.features[1].geometry.as_ref().unwrap().kind_name(),
        "Point"
    );

    let feature_array = r##"{
        "mark":"geoshape",
        "data":{"values":[
            {"type":"Feature","properties":{"name":"first"},"geometry":{"type":"LineString","coordinates":[[0,0],[1,1]]}},
            {"type":"Feature","properties":{"name":"second"},"geometry":null}
        ]},
        "encoding":{"color":{"field":"name","type":"nominal"}}
    }"##;
    let spec = vegalite::parse(feature_array, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(data.features.len(), 2);
    assert_eq!(
        data.features[0].geometry.as_ref().unwrap().kind_name(),
        "LineString"
    );
    assert!(data.features[1].geometry.is_none());

    let collection = r##"{
        "mark":"geoshape",
        "data":{"values":{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"name":"first"},"geometry":{"type":"Point","coordinates":[1,2]}},
            {"type":"Feature","properties":{"name":"second"},"geometry":null}
        ]}},
        "encoding":{"color":{"field":"name","type":"nominal"}}
    }"##;
    let spec = vegalite::parse(collection, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(data.features.len(), 2);
    assert_eq!(
        data.features[0].geometry.as_ref().unwrap().kind_name(),
        "Point"
    );
    assert!(data.features[1].geometry.is_none());
    assert_eq!(
        data.features
            .iter()
            .map(|feature| feature.fill)
            .collect::<Vec<_>>(),
        [Some(VEGALITE_PALETTE[0]), Some(VEGALITE_PALETTE[1])]
    );
}

#[test]
fn geoshape_feature_collection_shape_field_selects_property_then_falls_back_to_geometry() {
    let json = r##"{
        "mark":"geoshape",
        "data":{"values":{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"shape":{"type":"Point","coordinates":[1,2]},"value":1},"geometry":{"type":"LineString","coordinates":[[10,10],[20,20]]}},
            {"type":"Feature","properties":{"value":3},"geometry":{"type":"LineString","coordinates":[[30,30],[40,40]]}}
        ]}},
        "encoding":{
            "shape":{"field":"shape","type":"geojson"},
            "color":{"field":"value","type":"quantitative"}
        }
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(data.features.len(), 2);
    assert_eq!(
        data.features[0].geometry.as_ref().unwrap().kind_name(),
        "Point",
        "shape.field in Feature properties should select the geometry"
    );
    assert_eq!(
        data.features[1].geometry.as_ref().unwrap().kind_name(),
        "LineString",
        "features without the selected property should use geometry"
    );
    assert!(data.features.iter().all(|feature| feature.fill.is_some()));
}

#[test]
fn geoshape_record_type_property_is_not_mistaken_for_geojson_type() {
    let json = r##"{
        "mark":"geoshape",
        "data":{"values":[
            {"type":"county","geometry":{"type":"Polygon","coordinates":[[[0,0],[5,0],[5,5],[0,0]]]},"name":"first"}
        ]},
        "encoding":{"shape":{"field":"geometry","type":"geojson"}}
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(data.features.len(), 1);
    assert_eq!(
        data.features[0].geometry.as_ref().unwrap().kind_name(),
        "Polygon"
    );
}

#[test]
fn geoshape_choropleth_uses_record_before_feature_properties() {
    let json = r##"{
        "mark":"geoshape",
        "data":{"values":[
            {"geometry":{"type":"Feature","properties":{"value":100},"geometry":{"type":"Polygon","coordinates":[[[-20,-5],[-10,-5],[-10,5],[-20,-5]]]}},"value":0},
            {"geometry":{"type":"Feature","properties":{"value":10},"geometry":{"type":"Polygon","coordinates":[[[10,-5],[20,-5],[20,5],[10,-5]]]}}}
        ]},
        "encoding":{
            "shape":{"field":"geometry","type":"geojson"},
            "color":{"field":"value","type":"quantitative"}
        }
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(
        data.features
            .iter()
            .map(|feature| feature.fill)
            .collect::<Vec<_>>(),
        [
            Some(fulgur_chart::ir::Color {
                r: 239,
                g: 249,
                b: 189,
                a: 1.0
            }),
            Some(fulgur_chart::ir::Color {
                r: 28,
                g: 49,
                b: 133,
                a: 1.0
            }),
        ],
        "record.value=0 must win over the first feature's properties.value=100"
    );
    assert!(data.style.fill.is_none());
}

#[test]
fn geoshape_quantitative_color_handles_overflowing_domain_range() {
    let json = r##"{
        "mark":"geoshape",
        "data":{"values":[
            {"type":"Feature","properties":{"value":-1e308},"geometry":{"type":"Point","coordinates":[-10,0]}},
            {"type":"Feature","properties":{"value":0},"geometry":{"type":"Point","coordinates":[0,0]}},
            {"type":"Feature","properties":{"value":1e308},"geometry":{"type":"Point","coordinates":[10,0]}}
        ]},
        "encoding":{"color":{"field":"value","type":"quantitative"}}
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(
        data.features
            .iter()
            .map(|feature| feature.fill)
            .collect::<Vec<_>>(),
        [
            Some(fulgur_chart::ir::Color {
                r: 239,
                g: 249,
                b: 189,
                a: 1.0
            }),
            Some(fulgur_chart::ir::Color {
                r: 69,
                g: 180,
                b: 194,
                a: 1.0
            }),
            Some(fulgur_chart::ir::Color {
                r: 28,
                g: 49,
                b: 133,
                a: 1.0
            }),
        ]
    );
}

#[cfg(feature = "geo")]
#[test]
fn geoshape_projected_primitives_obey_custom_render_limits() {
    let json = r##"{
        "mark":"geoshape",
        "data":{"values":[{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[-40,0],[40,0],[-40,10],[40,10],[-40,20]]}}]},
        "encoding":{},
        "projection":{"type":"orthographic","clipAngle":30,"scale":70,"translate":[160,100]},
        "width":320,"height":200
    }"##;
    let limits = fulgur_chart::guard::InputLimits {
        max_geo_primitives: 3,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let spec = vegalite::parse_with_limits(json, true, &limits).unwrap();
    let error = fulgur_chart::render::render_chart_with_font_and_limits(
        &spec,
        fulgur_chart::font::DEFAULT_FONT,
        &limits,
    )
    .unwrap_err();
    assert!(
        error.contains("projected primitive count exceeds limit 3"),
        "{error}"
    );
    let png_error = fulgur_chart::raster_direct::render_chart_to_png_with_limits(
        &spec,
        0.01,
        fulgur_chart::font::DEFAULT_FONT,
        &limits,
    )
    .unwrap_err();
    assert!(
        png_error.contains("projected primitive count exceeds limit 3"),
        "{png_error}"
    );
}

#[test]
fn geoshape_uses_vega_lite_default_mark_color() {
    let json = r##"{
        "mark":"geoshape",
        "data":{"values":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[0,0]}}]}
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(
        data.style.fill,
        Some(fulgur_chart::ir::Color {
            r: 76,
            g: 120,
            b: 168,
            a: 1.0
        })
    );
}

#[test]
fn geoshape_constant_color_and_mark_style_precedence_are_preserved() {
    let json = r##"{
        "mark":{"type":"geoshape","fill":"red","color":"green","stroke":"black","strokeWidth":2},
        "data":{"values":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[0,0]}}]},
        "encoding":{"color":{"value":"blue"}},
        "width":321,"height":201,"title":{"text":"Map"},"background":"white"
    }"##;
    serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json).unwrap();
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!((spec.width, spec.height), (321.0, 201.0));
    assert_eq!(
        spec.chartjs_title.as_ref().map(|title| title.text.clone()),
        Some(vec!["Map".to_string()])
    );
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(
        data.style.fill,
        Some(fulgur_chart::ir::Color {
            r: 0,
            g: 0,
            b: 255,
            a: 1.0
        })
    );
    assert_eq!(
        data.style.stroke,
        Some(fulgur_chart::ir::Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0
        })
    );
    assert_eq!(data.style.stroke_width, 2.0);
}

#[test]
fn geoshape_missing_choropleth_values_remain_unfilled() {
    let json = r##"{
        "mark":{"type":"geoshape","fill":"red","stroke":"black"},
        "data":{"values":[
            {"shape":{"type":"Polygon","coordinates":[[[0,0],[5,0],[5,5],[0,0]]]},"value":2},
            {"shape":{"type":"Polygon","coordinates":[[[10,0],[15,0],[15,5],[10,0]]]}}
        ]},
        "encoding":{"shape":{"field":"shape"},"color":{"field":"value","type":"quantitative"}}
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert!(data.features[0].fill.is_some());
    assert!(data.features[1].fill.is_none());
    assert!(data.style.fill.is_none());
    assert!(data.style.stroke.is_some());
}

#[test]
fn geoshape_projection_names_are_case_insensitive_and_identity_reflection_is_parsed() {
    let json = r#"{
        "mark":"geoshape",
        "data":{"values":[]},
        "encoding":{},
        "projection":{"type":"NATURALEARTH1"}
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert_eq!(
        data.projection.projection_type,
        fulgur_chart::ir::GeoProjectionType::NaturalEarth1
    );

    let json = r#"{
        "mark":"geoshape",
        "data":{"values":[]},
        "encoding":{},
        "projection":{"type":"identity","reflectX":true,"reflectY":true,"scale":2,"translate":[3,4]}
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    assert!(data.projection.reflect_x);
    assert!(data.projection.reflect_y);
    assert_eq!(data.projection.scale, Some(2.0));
    assert_eq!(data.projection.translate, Some([3.0, 4.0]));
}

#[test]
fn geoshape_projection_parses_common_projection_properties() {
    let json = r#"{
        "mark":"geoshape",
        "data":{"values":[]},
        "encoding":{},
        "projection":{
            "type":"conicEqualArea","center":[2,3],"rotate":[4,5],
            "clipAngle":80,"clipExtent":[[0,0],[100,100]],"parallels":[10,20],
            "pointRadius":2,"precision":1,"scale":100,"translate":[50,50]
        }
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    let ChartKind::GeoShape { data } = spec.kind else {
        panic!("expected geoshape chart kind");
    };
    let projection = data.projection;
    assert_eq!(projection.center, Some([2.0, 3.0]));
    assert_eq!(projection.rotate, Some([4.0, 5.0, 0.0]));
    assert_eq!(projection.clip_angle, Some(80.0));
    assert_eq!(projection.clip_extent, Some([[0.0, 0.0], [100.0, 100.0]]));
    assert_eq!(projection.parallels, Some([10.0, 20.0]));
    assert_eq!(projection.point_radius, 2.0);
    assert_eq!(projection.precision, Some(1.0));
    assert_eq!(projection.scale, Some(100.0));
    assert_eq!(projection.translate, Some([50.0, 50.0]));
}

#[test]
fn geoshape_precision_is_accepted_for_albers_usa_and_identity() {
    for projection_type in ["albersUsa", "identity"] {
        let json = format!(
            r#"{{"mark":"geoshape","data":{{"values":[]}},"encoding":{{}},"projection":{{"type":"{projection_type}","precision":0.25}}}}"#
        );
        let spec = vegalite::parse(&json, true)
            .unwrap_or_else(|error| panic!("{projection_type} should accept precision: {error}"));
        let ChartKind::GeoShape { data } = spec.kind else {
            panic!("expected geoshape chart kind");
        };
        assert_eq!(data.projection.precision, Some(0.25));
    }
}

#[test]
fn geoshape_rejects_url_topojson_and_unknown_projection() {
    let cases = [
        (
            r#"{"mark":"geoshape","data":{"url":"states.json"},"encoding":{}}"#,
            "data.url",
        ),
        (
            r#"{"mark":"geoshape","data":{"values":[],"format":{"type":"topojson"}},"encoding":{}}"#,
            "TopoJSON",
        ),
        (
            r#"{"mark":"geoshape","data":{"values":[]},"encoding":{},"projection":{"type":"mollweide"}}"#,
            "projection.type",
        ),
        (
            r#"{"mark":"geoshape","data":{"values":[]},"encoding":{},"projection":{"clipExtent":[[0,0],null]}}"#,
            "projection.clipExtent[1]",
        ),
    ];
    for (json, expected_error) in cases {
        for strict in [false, true] {
            let error = vegalite::parse(json, strict).unwrap_err();
            assert!(
                error.contains(expected_error),
                "strict={strict} expected {expected_error:?} in {error:?}"
            );
        }
    }
}

#[test]
fn geoshape_format_property_picks_the_features_and_nested_fields_color_them() {
    let geometry = r#"{"type":"Polygon","coordinates":[[[0,0],[0,1],[1,1],[1,0],[0,0]]]}"#;
    let parse = |data: &str, field: &str| {
        let json = format!(
            r#"{{"mark":"geoshape","data":{data},"encoding":{{"color":{{"field":"{field}","type":"quantitative","title":"d"}}}}}}"#
        );
        vegalite::parse(&json, true).map(|spec| {
            let ChartKind::GeoShape { data } = spec.kind else {
                panic!("expected geoshape chart kind");
            };
            data.features
                .iter()
                .map(|feature| feature.fill)
                .collect::<Vec<_>>()
        })
    };
    let features = format!(
        r#"[{{"type":"Feature","properties":{{"density":1}},"geometry":{geometry}}},
            {{"type":"Feature","properties":{{"density":9}},"geometry":{geometry}}}]"#
    );
    let collection = format!(r#"{{"type":"FeatureCollection","features":{features}}}"#);
    let expected = parse(&format!(r#"{{"values":{features}}}"#), "density").unwrap();
    assert_eq!(expected.len(), 2);
    assert_ne!(expected[0], expected[1]);
    for data in [
        format!(r#"{{"values":{features}}}"#),
        format!(r#"{{"values":{collection}}}"#),
        format!(r#"{{"values":{collection},"format":{{"property":"features"}}}}"#),
        format!(r#"{{"values":{collection},"format":{{"type":"json","property":"features"}}}}"#),
        format!(r#"{{"values":{{"map":{collection}}},"format":{{"property":"map.features"}}}}"#),
    ] {
        assert_eq!(
            parse(&data, "properties.density").unwrap(),
            expected,
            "{data}"
        );
    }
    let missing = format!(r#"{{"values":{collection},"format":{{"property":"shapes"}}}}"#);
    let error = parse(&missing, "properties.density").unwrap_err();
    assert!(error.contains("data.format.property"), "{error}");
    let error = parse(&format!(r#"{{"values":{features}}}"#), "properties.area").unwrap_err();
    assert!(error.contains("properties.area"), "{error}");
}

#[cfg(feature = "geo")]
#[test]
fn geoshape_fixture_renders_svg_and_png() {
    let spec = vegalite::parse(
        include_str!("../../../examples/specs/vegalite_geoshape.json"),
        true,
    )
    .unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(svg.contains("<path"), "expected projected polygon paths");
    assert!(svg.contains("d=\"M "), "expected finite SVG path data");
    assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");

    let png = fulgur_chart::raster_direct::render_chart_to_png(
        &spec,
        1.0,
        fulgur_chart::font::DEFAULT_FONT,
    )
    .expect("geoshape PNG should render");
    let image = tiny_skia::Pixmap::decode_png(&png).expect("geoshape PNG should decode");
    // The 480x280 view plus 5 px of padding, the outline that sticks out of the fitted map,
    // the 17 px title above it and the legend beside it.
    assert_eq!((image.width(), image.height()), (548, 307));
}

#[cfg(feature = "geo")]
#[test]
fn clipped_geoshape_holes_stay_unfilled_in_svg_and_png() {
    let json = r##"{
        "mark":{"type":"geoshape","fill":"#0000ff"},
        "data":{"values":[{
            "type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[
                [[-50,-20],[50,-20],[50,20],[-50,20],[-50,-20]],
                [[-10,-3],[-10,3],[-4,3],[-4,-3],[-10,-3]],
                [[4,-3],[4,3],[10,3],[10,-3],[4,-3]]
            ]}
        }]},
        "encoding":{},
        "projection":{"type":"orthographic","clipAngle":30,"scale":150,"translate":[160,100]},
        "width":320,"height":200,"background":"white"
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(svg.contains("<path"), "expected projected polygon output");

    let png = fulgur_chart::raster_direct::render_chart_to_png(
        &spec,
        1.0,
        fulgur_chart::font::DEFAULT_FONT,
    )
    .expect("clipped GeoJSON polygon should render");
    let image = tiny_skia::Pixmap::decode_png(&png).expect("PNG should decode");
    let land = image
        .pixel(165, 100)
        .expect("land sample is inside the image");
    let hole = image
        .pixel(178, 100)
        .expect("hole sample is inside the image");
    assert!(
        land.blue() > land.red(),
        "land between holes should be blue: {land:?}"
    );
    assert_eq!(
        (hole.red(), hole.green(), hole.blue()),
        (255, 255, 255),
        "the second hole should expose the white background: {hole:?}"
    );
}

#[cfg(feature = "geo")]
#[test]
fn antimeridian_polygon_does_not_fill_the_clipped_complement() {
    let json = r##"{
        "mark":{"type":"geoshape","fill":"#0000ff"},
        "data":{"values":{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[
                [[170,-20],[-170,-20],[-170,20],[170,20],[170,-20]]
            ]}}
        ]}},
        "encoding":{},
        "projection":{"type":"orthographic","rotate":[90,0,0],"scale":70,"translate":[160,100]},
        "width":320,"height":200,"background":"white"
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let png = fulgur_chart::raster_direct::render_chart_to_png(
        &spec,
        1.0,
        fulgur_chart::font::DEFAULT_FONT,
    )
    .expect("partially clipped date-line polygon should render");
    let image = tiny_skia::Pixmap::decode_png(&png).expect("PNG should decode");
    let shell_pixel = (80..110)
        .flat_map(|x| (60..140).map(move |y| (x, y)))
        .find_map(|(x, y)| {
            let pixel = image.pixel(x, y)?;
            (pixel.blue() > pixel.red()).then_some((x, y, pixel))
        });
    assert!(
        shell_pixel.is_some(),
        "the visible shell sliver should contain blue pixels"
    );
    let complement = image
        .pixel(160, 100)
        .expect("complement sample should be on canvas");
    assert_eq!(
        (complement.red(), complement.green(), complement.blue()),
        (255, 255, 255),
        "the clipped complement must not be filled: {complement:?}"
    );
}

#[cfg(feature = "geo")]
#[test]
fn antimeridian_polygon_renders_only_its_small_spherical_region() {
    let json = r##"{
        "mark":{"type":"geoshape","fill":"#0000ff"},
        "data":{"values":{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[
                [[170,-20],[-170,-20],[-170,20],[170,20],[170,-20]],
                [[175,-5],[175,5],[-175,5],[-175,-5],[175,-5]]
            ]}}
        ]}},
        "encoding":{},
        "projection":{"type":"orthographic","rotate":[180,0,0],"scale":70,"translate":[160,100]},
        "width":320,"height":200,"background":"white"
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(
        svg.contains("<path"),
        "the date-line polygon should produce a path"
    );

    let png = fulgur_chart::raster_direct::render_chart_to_png(
        &spec,
        1.0,
        fulgur_chart::font::DEFAULT_FONT,
    )
    .expect("date-line polygon should render");
    let image = tiny_skia::Pixmap::decode_png(&png).expect("PNG should decode");
    let land = image
        .pixel(160, 80)
        .expect("land sample should be on canvas");
    assert!(
        land.blue() > land.red(),
        "the polygon shell should be filled: {land:?}"
    );
    let hole = image
        .pixel(160, 100)
        .expect("hole sample should be on canvas");
    assert_eq!(
        (hole.red(), hole.green(), hole.blue()),
        (255, 255, 255),
        "the antimeridian hole should remain empty: {hole:?}"
    );
    let outside = image
        .pixel(210, 100)
        .expect("outside sample should be on canvas");
    assert_eq!(
        (outside.red(), outside.green(), outside.blue()),
        (255, 255, 255),
        "the exterior complement must not be filled: {outside:?}"
    );
}

#[cfg(feature = "geo")]
#[test]
fn geoshape_zero_stroke_width_is_invisible_in_svg_and_png() {
    let json = r##"{
        "mark":{"type":"geoshape","stroke":"#ff0000","strokeWidth":0},
        "data":{"values":[{
            "type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[20,100],[300,100]]}
        }]},
        "encoding":{},
        "projection":{"type":"identity","scale":1,"translate":[0,0]},
        "width":320,"height":200,"background":"white"
    }"##;
    let spec = vegalite::parse(json, true).unwrap();
    let svg = fulgur_chart::render::render_chart(&spec);
    assert!(svg.contains("<path"), "expected line path output");
    assert!(
        !svg.contains("stroke=\"#ff0000\""),
        "zero-width stroke must be omitted"
    );

    let png = fulgur_chart::raster_direct::render_chart_to_png(
        &spec,
        1.0,
        fulgur_chart::font::DEFAULT_FONT,
    )
    .expect("zero-width line should render");
    let image = tiny_skia::Pixmap::decode_png(&png).expect("PNG should decode");
    let pixel = image
        .pixel(100, 100)
        .expect("line sample is inside the image");
    assert_eq!(
        (pixel.red(), pixel.green(), pixel.blue()),
        (255, 255, 255),
        "zero-width line must not draw a raster hairline: {pixel:?}"
    );
}
#[test]
fn vegalite_trail_schema_accepts_string_and_object_marks() {
    let specs = [
        r#"{"mark":"trail","data":{"values":[{"x":"a","y":1}]},
           "encoding":{"x":{"field":"x","type":"nominal"},
                       "y":{"field":"y","type":"quantitative"}}}"#,
        r#"{"mark":{"type":"trail"},"data":{"values":[{"x":"a","y":1}]},
           "encoding":{"x":{"field":"x","type":"nominal"},
                       "y":{"field":"y","type":"quantitative"}}}"#,
    ];

    for json in specs {
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json).is_ok(),
            "typed schema should accept trail mark form: {json}"
        );
        assert!(
            vegalite::parse(json, true).is_ok(),
            "strict parser should accept trail mark form: {json}"
        );
    }
}

#[test]
fn vegalite_trail_sizes_each_record_and_scales_across_groups() {
    let json = r#"{
      "mark":"trail",
      "data":{"values":[
        {"x":"a","y":1,"group":"A","weight":10},
        {"x":"a","y":2,"group":"A","weight":20},
        {"x":"b","y":1,"group":"A","weight":10},
        {"x":"a","y":1,"group":"B","weight":100},
        {"x":"b","y":1,"group":"B","weight":10}
      ]},
      "encoding":{
        "x":{"field":"x","type":"nominal"},
        "y":{"field":"y","type":"quantitative"},
        "color":{"field":"group","type":"nominal"},
        "size":{"field":"weight","type":"quantitative"}
      }
    }"#;

    let spec = vegalite::parse(json, true).expect("trail size encoding should parse");
    assert!(matches!(spec.kind, ChartKind::Trail));
    assert_eq!(
        fulgur_chart::model::build_model_core(&spec).meta.r#type,
        "trail"
    );
    assert_eq!(
        spec.series[0].series_type,
        fulgur_chart::ir::SeriesType::Line
    );
    assert_eq!(spec.categories, ["a", "b"]);
    assert_eq!(spec.series.len(), 2);
    assert_eq!(spec.series[0].values, [1.0, 2.0, 1.0]);
    // The size scale runs from zero to the largest size, 100.
    let close = |widths: &[f64], expected: &[f64]| {
        widths.len() == expected.len()
            && widths
                .iter()
                .zip(expected)
                .all(|(width, expected)| (width - expected).abs() < 1e-12)
    };
    assert!(close(spec.series[0].trail_widths_slice(), &[1.3, 1.6, 1.3]));
    assert!(close(spec.series[1].trail_widths_slice(), &[4.0, 1.3]));
}

#[test]
fn vegalite_trail_size_defaults_to_one_and_constant_encoding_to_the_maximum() {
    let base = r#"{"mark":"trail","data":{"values":[{"x":"a","y":1,"size":7},{"x":"b","y":2,"size":7}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"}}}"#;
    let no_size = vegalite::parse(base, true).expect("trail without size should parse");
    assert_eq!(no_size.series[0].trail_widths_slice(), &[1.0, 1.0]);

    let null_size = base.replace(
        r#""y":{"field":"y","type":"quantitative"}"#,
        r#""y":{"field":"y","type":"quantitative"},"size":null"#,
    );
    let null_size = vegalite::parse(&null_size, true).expect("null size should be omitted");
    assert_eq!(null_size.series[0].trail_widths_slice(), &[1.0, 1.0]);

    let constant_size = base.replace(
        r#""y":{"field":"y","type":"quantitative"}"#,
        r#""y":{"field":"y","type":"quantitative"},"size":{"field":"size"}"#,
    );
    let constant_size = vegalite::parse(&constant_size, true).expect("constant size should parse");
    assert_eq!(constant_size.series[0].trail_widths_slice(), &[4.0, 4.0]);
}

#[test]
fn vegalite_trail_rejects_unsupported_mark_and_size_options_in_both_modes() {
    let base = r#"{"mark":MARK,"data":{"values":[{"x":"a","y":1,"size":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"},"size":SIZE}}"#;
    for (mark, size, expected) in [
        (r#"{"type":"trail","point":true}"#, "null", "mark.point"),
        (
            r#"{"type":"trail","interpolate":"monotone"}"#,
            "null",
            "mark.interpolate",
        ),
        (
            "\"trail\"",
            r#"{"field":"size","scale":{"zero":false}}"#,
            "encoding.size.scale",
        ),
        (
            "\"trail\"",
            r#"{"field":"size","unknown":true}"#,
            "encoding.size.unknown",
        ),
        (r#"{"type":"trail","unknown":true}"#, "null", "mark.unknown"),
    ] {
        let json = base.replace("MARK", mark).replace("SIZE", size);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err("unsupported option must fail");
            assert!(
                error.contains(expected),
                "expected {expected:?} in {error:?}"
            );
        }
    }
}

#[test]
fn vegalite_trail_rejects_y_stacking_in_both_modes() {
    let json = r#"{"mark":"trail","data":{"values":[{"x":"a","y":1}]} ,"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative","stack":"zero"}}}"#;
    for strict in [false, true] {
        let error = vegalite::parse(json, strict).expect_err("trail stacking is unsupported");
        assert!(
            error.contains("encoding.y.stack"),
            "unexpected error: {error}"
        );
    }
}

#[test]
fn vegalite_temporal_trail_sorts_timestamps_and_keeps_widths_aligned() {
    let json = r#"{
      "mark":"trail",
      "data":{"values":[
        {"date":"2024-01-02T00:00:00Z","y":2,"size":2},
        {"date":"2024-01-01T00:00:00Z","y":1,"size":1},
        {"date":"2024-01-02T00:00:00Z","y":3,"size":3}
      ]},
      "encoding":{
        "x":{"field":"date","type":"temporal"},
        "y":{"field":"y","type":"quantitative"},
        "size":{"field":"size","type":"quantitative"}
      }
    }"#;

    let spec = vegalite::parse(json, true).expect("temporal trail should parse");
    assert!(matches!(spec.kind, ChartKind::Trail));
    assert!(matches!(spec.x_positions, XPositions::Temporal { .. }));
    assert!(matches!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json),
        Ok(fulgur_chart::schema::VegaLiteSpec::TemporalTrail(_))
    ));
    assert_eq!(spec.series[0].values, [1.0, 2.0, 3.0]);
    assert_eq!(spec.series[0].row_categories(), Some(&[0, 1, 1][..]));
    assert_eq!(spec.series[0].trail_widths_slice(), &[2.0, 3.0, 4.0]);
    assert_eq!(spec.categories.len(), 2);
}

#[test]
fn vegalite_temporal_trail_passes_over_sparse_color_groups() {
    let json = r#"{
      "mark":"trail",
      "data":{"values":[
        {"date":"2024-01-01T00:00:00Z","y":1,"group":"A"},
        {"date":"2024-01-02T00:00:00Z","y":2,"group":"A"},
        {"date":"2024-01-01T00:00:00Z","y":3,"group":"B"}
      ]},
      "encoding":{
        "x":{"field":"date","type":"temporal"},
        "y":{"field":"y","type":"quantitative"},
        "color":{"field":"group","type":"nominal"}
      }
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    let style = spec.series[1].line_style.as_ref().unwrap();
    assert_eq!(style.absent_categories, vec![false, true]);
}

#[test]
fn vegalite_trail_size_scales_finite_extreme_and_negative_values() {
    let json = r#"{"mark":"trail","data":{"values":[{"x":"a","y":1,"size":-1.7976931348623157e308},{"x":"b","y":2,"size":1.7976931348623157e308}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"},"size":{"field":"size"}}}"#;
    let spec = vegalite::parse(json, true).expect("finite extreme size domain should parse");
    assert_eq!(spec.series[0].trail_widths_slice(), &[1.0, 4.0]);
    assert!(
        spec.series[0]
            .trail_widths_slice()
            .iter()
            .all(|width| width.is_finite())
    );
}

#[test]
fn vegalite_trail_size_requires_quantitative_finite_values_and_existing_field() {
    let base = r#"{"mark":"trail","data":{"values":[{"x":"a","y":1,"size":"wide"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"},"size":SIZE}}"#;
    for (size, expected) in [
        (r#"{"field":"size","type":"nominal"}"#, "encoding.size.type"),
        (r#"{"field":"missing"}"#, "size field missing"),
        (
            r#"{"field":"size"}"#,
            "size field size must contain numbers",
        ),
    ] {
        let json = base.replace("SIZE", size);
        let error = vegalite::parse(&json, true).expect_err("invalid trail size must fail");
        assert!(
            error.contains(expected),
            "expected {expected:?} in {error:?}"
        );
    }
}

#[test]
fn vegalite_categorical_trail_passes_over_sparse_color_groups() {
    let json = r#"{"mark":"trail","data":{"values":[{"x":"a","y":1,"group":"A"},{"x":"b","y":2,"group":"A"},{"x":"a","y":3,"group":"B"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    let style = spec.series[1].line_style.as_ref().unwrap();
    assert_eq!(style.absent_categories, vec![false, true]);
}

#[test]
fn vegalite_trail_preflights_dense_width_allocation() {
    let json = r#"{"mark":"trail","data":{"values":[{"x":"a","y":1},{"x":"b","y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"}}}"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 1,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("width allocation above the configured dense limit must fail");
    assert!(
        error.contains("trail dense product"),
        "unexpected error: {error}"
    );
}

#[test]
fn vegalite_trail_aggregates_a_large_categorical_domain() {
    let point_count = 10_000;
    let values = (0..point_count)
        .flat_map(|index| {
            [
                format!(r#"{{"x":"{index}","y":1,"group":"A","size":{index}}}"#),
                format!(
                    r#"{{"x":"{index}","y":2,"group":"B","size":{}}}"#,
                    index + point_count
                ),
            ]
        })
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        r#"{{"mark":"trail","data":{{"values":[{values}]}},"encoding":{{"x":{{"field":"x"}},"y":{{"field":"y","type":"quantitative"}},"color":{{"field":"group"}},"size":{{"field":"size"}}}}}}"#
    );

    let spec = vegalite::parse(&json, true).expect("large categorical Trail should parse");
    assert_eq!(spec.categories.len(), point_count);
    assert_eq!(spec.series.len(), 2);
    assert_eq!(spec.series[0].name, "A");
    assert_eq!(spec.series[1].name, "B");
    assert_eq!(spec.series[0].values[0], 1.0);
    assert_eq!(spec.series[1].values[point_count - 1], 2.0);
    assert_eq!(spec.series[0].trail_widths_slice()[0], 1.0);
    assert_eq!(spec.series[1].trail_widths_slice()[point_count - 1], 4.0);
}

#[test]
fn vegalite_trail_does_not_add_up_duplicate_positions() {
    for (field, kind) in [("x", "nominal"), ("date", "temporal")] {
        let json = format!(
            r#"{{"mark":"trail","data":{{"values":[{{"x":"a","date":"2024-01-01T00:00:00Z","y":1e308,"size":1e308}},{{"x":"a","date":"2024-01-01T00:00:00Z","y":1e308,"size":1e308}}]}},"encoding":{{"x":{{"field":"{field}","type":"{kind}"}},"y":{{"field":"y","type":"quantitative"}},"size":{{"field":"size"}}}}}}"#
        );
        let spec = vegalite::parse(&json, true).expect("each record is its own vertex");
        assert_eq!(spec.series[0].values, [1e308, 1e308]);
        assert_eq!(spec.series[0].trail_widths_slice(), &[4.0, 4.0]);
    }
}

#[test]
fn vegalite_error_mark_schema_accepts_both_mark_forms() {
    let string_mark = r##"{
      "mark":"errorbar",
      "data":{"values":[{"group":"A","value":1},{"group":"A","value":3}]},
      "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
    }"##;
    let object_mark = r##"{
      "mark":{"type":"errorband","extent":"ci","interpolate":"basis","tension":0.4},
      "data":{"values":[{"group":"A","value":1},{"group":"A","value":3}]},
      "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
    }"##;

    let string_spec = serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(string_mark)
        .expect("typed schema must accept the string errorbar mark");
    let object_spec = serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(object_mark)
        .expect("typed schema must accept the object errorband mark with mark-specific properties");
    assert!(matches!(
        string_spec,
        fulgur_chart::schema::VegaLiteSpec::ErrorBar(_)
    ));
    assert!(matches!(
        object_spec,
        fulgur_chart::schema::VegaLiteSpec::ErrorBand(_)
    ));
}

#[test]
fn vegalite_error_mark_schema_accepts_range_channels() {
    let lower_upper = r##"{
      "mark":"errorbar",
      "data":{"values":[{"group":"A","low":1,"high":3,"series":"one"}]},
      "encoding":{
        "x":{"field":"group","type":"nominal"},
        "y":{"field":"low","type":"quantitative"},
        "y2":{"field":"high","type":"quantitative"},
        "color":{"field":"series","type":"nominal"},
        "detail":{"field":"group"},
        "opacity":{"value":0.6}
      }
    }"##;
    let center_error = r##"{
      "mark":"errorbar",
      "data":{"values":[{"group":"A","center":2,"upper":1,"lower":-1}]},
      "encoding":{
        "x":{"field":"center","type":"quantitative"},
        "xError":{"field":"upper","type":"quantitative"},
        "xError2":{"field":"lower","type":"quantitative"},
        "y":{"field":"group","type":"nominal"}
      }
    }"##;

    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(lower_upper).is_ok(),
        "typed schema must accept lower/upper field channels with color, detail, and constant opacity"
    );
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(center_error).is_ok(),
        "typed schema must accept asymmetric center/error field channels"
    );
}

#[test]
fn vegalite_error_mark_generated_schema_constrains_detail_and_dash() {
    let schema =
        serde_json::to_value(schemars::schema_for!(fulgur_chart::schema::VegaLiteSpec)).unwrap();
    let definitions = &schema["$defs"];
    let detail = &definitions["VlErrorMarkEncoding"]["properties"]["detail"];
    assert_eq!(detail["anyOf"][0]["$ref"], "#/$defs/VlErrorDetailChannel");
    assert_eq!(
        definitions["VlErrorDetailChannel"]["properties"]["type"]["anyOf"][0]["$ref"],
        "#/$defs/VlCategoricalType"
    );
    assert_eq!(
        definitions["VlCategoricalType"]["enum"],
        serde_json::json!(["nominal", "ordinal"])
    );
    for style in ["VlErrorBarPartStyle", "VlErrorBandPartStyle"] {
        assert_eq!(
            definitions[style]["properties"]["strokeDash"]["items"]["minimum"],
            0.0
        );
    }

    for strict in [false, true] {
        let invalid_detail = r##"{"mark":"errorbar","data":{"values":[{"x":"a","low":1,"high":2,"site":"A"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low","type":"quantitative"},"y2":{"field":"high"},"detail":{"field":"site","type":"quantitative"}}}"##;
        let invalid_dash = r##"{"mark":{"type":"errorband","band":{"strokeDash":[1,-1]}},"data":{"values":[{"x":"a","low":1,"high":2},{"x":"b","low":2,"high":3}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"low","type":"quantitative"},"y2":{"field":"high"}}}"##;
        assert!(vegalite::parse(invalid_detail, strict).is_err());
        assert!(vegalite::parse(invalid_dash, strict).is_err());
    }
}

#[test]
fn vegalite_error_mark_schema_rejects_unknown_part_keys() {
    let valid_errorbar = r##"{
      "mark":{"type":"errorbar","ticks":{"stroke":"#334455","strokeWidth":1,"size":5}},
      "data":{"values":[{"group":"A","value":1}]},
      "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
    }"##;
    let unknown_errorbar = valid_errorbar.replace("\"size\":5", "\"size\":5,\"futureOption\":true");
    let valid_errorband = r##"{
      "mark":{"type":"errorband","band":{"opacity":0.25,"stroke":"#334455"}},
      "data":{"values":[{"group":"A","value":1}]},
      "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
    }"##;
    let unknown_errorband =
        valid_errorband.replace("\"opacity\":0.25", "\"opacity\":0.25,\"futureOption\":true");
    let unsupported_band_size =
        valid_errorband.replace("\"opacity\":0.25", "\"opacity\":0.25,\"size\":5");

    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(valid_errorbar).is_ok());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(valid_errorband).is_ok());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&unknown_errorbar).is_err());
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&unknown_errorband).is_err()
    );
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&unsupported_band_size).is_err()
    );
}

#[test]
fn vegalite_boxplot_schema_accepts_string_and_object_mark() {
    let string_mark = r##"{
      "mark":"boxplot",
      "data":{"values":[{"group":"A","value":1}]},
      "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
    }"##;
    let object_mark = r##"{
      "mark":{"type":"boxplot","extent":"min-max","orient":"vertical","clip":true,
              "box":{"fill":"#ddeeff","strokeWidth":1},"outliers":false},
      "data":{"values":[{"group":"A","value":1}]},
      "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
    }"##;

    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(string_mark).is_ok(),
        "typed schema must accept the string boxplot mark"
    );
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(object_mark).is_ok(),
        "typed schema must accept the boxplot object mark and component styles"
    );
}

#[test]
fn vegalite_boxplot_schema_accepts_supported_encoding_channels() {
    let json = r##"{
      "mark":"boxplot",
      "data":{"values":[{"group":"A","series":"one","detail":"left","value":1,"size":4}]},
      "encoding":{
        "x":{"field":"group","type":"nominal"},
        "y":{"field":"value","type":"quantitative"},
        "color":{"field":"series","type":"nominal"},
        "detail":{"field":"detail","type":"ordinal"},
        "size":{"field":"size","type":"quantitative"},
        "opacity":{"value":0.5}
      }
    }"##;

    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json).is_ok(),
        "typed schema must accept boxplot position, grouping, size, and opacity channels"
    );
}

#[test]
fn vegalite_boxplot_schema_rejects_unknown_mark_and_part_keys() {
    let valid = r##"{
      "mark":{"type":"boxplot","box":{"color":"#334455","strokeDash":[1,2],"size":5}},
      "data":{"values":[{"group":"A","value":1}]},
      "encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}
    }"##;
    let unknown_mark = valid.replace(
        "\"type\":\"boxplot\"",
        "\"type\":\"boxplot\",\"futureOption\":true",
    );
    let unknown_part = valid.replace("\"size\":5", "\"size\":5,\"futureOption\":true");

    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(valid).is_ok());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&unknown_mark).is_err());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&unknown_part).is_err());
}

#[test]
fn vegalite_boxplot_infers_horizontal_and_vertical_orientation() {
    let horizontal = vegalite::parse(
        r#"{"mark":"boxplot","data":{"values":[{"value":1,"group":"a"},{"value":2,"group":"a"}]},"encoding":{"x":{"field":"value","type":"quantitative"},"y":{"field":"group","type":"nominal"}}}"#,
        true,
    )
    .unwrap();
    let vertical = vegalite::parse(
        r#"{"mark":"boxplot","data":{"values":[{"value":1,"group":"a"},{"value":2,"group":"a"}]},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}}"#,
        true,
    )
    .unwrap();

    assert!(format!("{:?}", horizontal.kind).contains("orient: Horizontal"));
    assert!(format!("{:?}", vertical.kind).contains("orient: Vertical"));
}

#[test]
fn vegalite_boxplot_rejects_conflicting_orient() {
    let error = vegalite::parse(
        r#"{"mark":{"type":"boxplot","orient":"horizontal"},"data":{"values":[{"group":"a","value":1}]},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}}"#,
        true,
    )
    .unwrap_err();
    assert!(error.contains("orient"), "unexpected error: {error}");
}

#[test]
fn vegalite_boxplot_groups_category_color_and_detail_in_first_seen_order() {
    let spec = vegalite::parse(
        r#"{"mark":"boxplot","data":{"values":[{"category":"A","color":"red","detail":"first","value":1},{"category":"A","color":"blue","detail":"second","value":2},{"category":"A","color":"red","detail":"third","value":3},{"category":"B","color":"red","detail":"first","value":4},{"category":"A","color":"red","detail":"first","value":5}]},"encoding":{"x":{"field":"category","type":"nominal"},"y":{"field":"value","type":"quantitative"},"color":{"field":"color","type":"nominal"},"detail":{"field":"detail","type":"nominal"}}}"#,
        true,
    )
    .unwrap();
    let debug = format!("{:?}", spec.kind);
    let first = debug.find("detail_label: Some(\"first\")").unwrap();
    let second = debug.find("detail_label: Some(\"second\")").unwrap();
    let third = debug.find("detail_label: Some(\"third\")").unwrap();
    let later_category = debug.rfind("category_index: Some(1)").unwrap();
    assert!(first < second && second < third && third < later_category);
}

#[test]
fn vegalite_boxplot_rejects_transform_and_summary_in_both_modes() {
    let inputs = [
        (
            r#"{"mark":"boxplot","transform":[{"extent":"v","param":"e"}],"data":{"values":[{"value":1}]},"encoding":{"y":{"field":"value","type":"quantitative"}}}"#,
            "transform",
        ),
        (
            r#"{"mark":"boxplot","data":{"values":[{"group":"a","lower":1,"upper":4}]},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"lower","type":"quantitative"},"y2":{"field":"upper"}}}"#,
            "pre-aggregated",
        ),
    ];
    for strict in [false, true] {
        for (json, expected) in inputs {
            let error = vegalite::parse(json, strict).unwrap_err();
            assert!(
                error.contains(expected),
                "expected {expected:?} in error {error:?}"
            );
        }
    }
}

#[test]
fn vegalite_boxplot_rejects_unknown_or_nonnumeric_measurement_fields() {
    let invalid = [
        r#"{"mark":"boxplot","data":{"values":[{"group":"a"}]},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}}"#,
        r#"{"mark":"boxplot","data":{"values":[{"group":"a","value":"bad"}]},"encoding":{"x":{"field":"group","type":"nominal"},"y":{"field":"value","type":"quantitative"}}}"#,
    ];
    for json in invalid {
        let nonstrict = vegalite::parse(json, false).unwrap_err();
        let strict = vegalite::parse(json, true).unwrap_err();
        assert!(
            nonstrict.contains("boxplot"),
            "unexpected error: {nonstrict}"
        );
        assert!(strict.contains("boxplot"), "unexpected error: {strict}");
    }
}

#[test]
fn vegalite_boxplot_rejects_nonfinite_statistical_results() {
    let error = vegalite::parse(
        r#"{"mark":"boxplot","data":{"values":[{"value":-1e308},{"value":1e308}]},"encoding":{"y":{"field":"value","type":"quantitative"}}}"#,
        true,
    )
    .unwrap_err();
    assert!(error.contains("finite"), "unexpected error: {error}");
}

#[test]
fn vegalite_boxplot_schema_accepts_position_scales() {
    let valid = r#"{"mark":"boxplot","data":{"values":[{"value":1}]},"encoding":{"y":{"field":"value","type":"quantitative","scale":{"domain":[0,10]}}}}"#;
    let zero = valid.replace("\"domain\":[0,10]", "\"zero\":true");
    let invalid = valid.replace("\"domain\":[0,10]", "\"clamp\":true");
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&zero).is_ok());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(valid).is_ok());
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&invalid).is_err());
}

#[test]
fn vegalite_boxplot_rejects_unsupported_data_keys_in_both_modes() {
    let base = serde_json::json!({
        "mark": "boxplot",
        "data": {"values": [{"group": "A", "value": 1}, {"group": "A", "value": 2}]},
        "encoding": {
            "x": {"field": "group", "type": "nominal"},
            "y": {"field": "value", "type": "quantitative"}
        }
    });
    for (key, value) in [
        ("format", serde_json::json!({"parse": {"value": "boolean"}})),
        ("unsupported", serde_json::json!(true)),
    ] {
        let mut spec = base.clone();
        spec["data"][key] = value;
        let json = serde_json::to_string(&spec).unwrap();
        for strict in [false, true] {
            assert!(
                vegalite::parse(&json, strict).is_err(),
                "data.{key} must be rejected in strict={strict} mode"
            );
        }
    }
}

#[test]
fn vegalite_boxplot_treats_schema_null_options_as_omitted_in_both_modes() {
    for scale in [serde_json::json!({}), serde_json::json!({"domain": null})] {
        let spec = serde_json::json!({
            "mark": {
                "type": "boxplot",
                "extent": null,
                "orient": null,
                "size": null,
                "color": null,
                "opacity": null,
                "clip": null,
                "box": {
                    "color": null,
                    "fill": null,
                    "stroke": null,
                    "strokeWidth": null,
                    "strokeDash": null,
                    "opacity": null,
                    "size": null
                },
                "median": null,
                "outliers": null,
                "rule": null,
                "ticks": null
            },
            "data": {"values": [{"value": 1}, {"value": 2}]},
            "encoding": {
                "x": null,
                "y": {"field": "value", "type": null, "scale": scale},
                "color": null,
                "detail": null,
                "size": null,
                "opacity": null
            },
            "background": null
        });
        let json = serde_json::to_string(&spec).unwrap();
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json).is_ok(),
            "typed schema should accept optional null fields: {json}"
        );
        for strict in [false, true] {
            let parsed = vegalite::parse(&json, strict).unwrap_or_else(|error| {
                panic!("schema-valid null options must be omitted in strict={strict}: {error}")
            });
            assert!(matches!(parsed.kind, ChartKind::VegaBoxPlot(_)));
        }
    }
}

#[test]
fn vegalite_text_parses_field_value_and_literal_sources() {
    let specs = [
        r#"{"mark":"text","data":{"values":[{"x":1,"y":2,"label":"North"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"text":{"field":"label"}}}"#,
        r#"{"mark":{"type":"text","font":"sans-serif","fontSize":14,"align":"left"},"data":{"values":[{"x":1,"y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"value":"fixed"}}}"#,
        r#"{"mark":{"type":"text","text":"literal"},"data":{"values":[{"x":1,"y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}"#,
    ];

    for json in specs {
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json).is_ok(),
            "typed schema should accept text mark: {json}"
        );
        let parsed = vegalite::parse(json, true);
        assert!(parsed.is_ok(), "text mark should parse: {json}: {parsed:?}");
    }
}

#[test]
fn vegalite_text_rejects_multiple_text_sources() {
    let json = r#"{"mark":{"type":"text","text":"literal"},"data":{"values":[{"x":1,"y":2,"label":"field"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}}}"#;

    for strict in [false, true] {
        let error = vegalite::parse(json, strict).expect_err("ambiguous text source is rejected");
        assert!(
            error.contains("text source"),
            "expected a text-source error in strict={strict}: {error}"
        );
    }
}

#[test]
fn vegalite_text_rejects_expanded_label_bytes_over_limit() {
    let json = r#"{"mark":"text","data":{"values":[{"x":1,"y":2},{"x":2,"y":3}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"value":"abc"}}}"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: 5,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("expanded literal labels exceed the total byte budget");
    assert!(error.contains("label bytes 6"), "{error}");
}

#[test]
fn vegalite_text_rejects_expanded_font_attribute_bytes_over_limit() {
    let json = r#"{"mark":{"type":"text","font":"&"},"data":{"values":[{"x":1,"y":2,"label":"A"},{"x":2,"y":3,"label":"B"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}}}"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: 11,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("escaped font family bytes across marks exceed the total byte budget");
    assert!(error.contains("bytes 12"), "{error}");

    let exact_limit = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: 12,
        ..Default::default()
    };
    let parsed = vegalite::parse_with_limits(json, true, &exact_limit)
        .expect("expanded labels and font attributes at the limit should parse");
    let ChartKind::VegaText(data) = parsed.kind else {
        panic!("VegaText expected")
    };
    assert_eq!(data.marks.len(), 2);
}

#[test]
fn vegalite_text_rejects_font_family_over_label_limit() {
    let json = r#"{"mark":{"type":"text","font":"long"},"data":{"values":[]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"value":"A"}}}"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_label_bytes: 3,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("font family exceeds the individual string budget even with no rows");
    assert!(error.contains("mark.font"), "{error}");
}

#[test]
fn vegalite_text_preflights_default_font_attribute_bytes() {
    let json = r#"{"mark":"text","data":{"values":[{"x":1,"y":2,"label":"A"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}}}"#;
    let default_font_family = "Noto Sans JP, sans-serif";
    let expanded_bytes = default_font_family.len() + 1;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: expanded_bytes - 1,
        ..Default::default()
    };
    let error = vegalite::parse_with_limits(json, true, &limits)
        .expect_err("default font attribute bytes are included in the expanded text budget");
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
        "labels plus default font attributes at the limit should parse"
    );
}

#[test]
fn vegalite_text_rejects_unsupported_inputs() {
    let base = serde_json::json!({
        "mark":"text",
        "data":{"values":[{"x":1,"y":2,"label":"A"}]},
        "encoding":{
            "x":{"field":"x","type":"quantitative"},
            "y":{"field":"y","type":"quantitative"},
            "text":{"field":"label"}
        }
    });
    let mut cases = Vec::new();

    let mut binned = base.clone();
    binned["encoding"]["x"]["bin"] = serde_json::json!(true);
    cases.push(("binned x", binned));

    let mut polar = base.clone();
    polar["encoding"]["theta"] = serde_json::json!({"field":"x"});
    cases.push(("polar position", polar));

    let mut geographic = base.clone();
    geographic["projection"] = serde_json::json!({"type":"mercator"});
    cases.push(("geographic position", geographic));

    let mut condition = base.clone();
    condition["encoding"]["text"]["condition"] =
        serde_json::json!({"test":"datum.x > 0","value":"positive"});
    cases.push(("conditional text", condition));

    let mut nested_lines = base;
    nested_lines["data"]["values"][0]["label"] = serde_json::json!([["line one"], "line two"]);
    cases.push(("nested text lines", nested_lines));

    for (description, value) in cases {
        let json = serde_json::to_string(&value).unwrap();
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict)
                .expect_err("unsupported text feature should fail during parsing");
            assert!(
                error.contains("text mark"),
                "{description} must have a text-specific error in strict={strict}: {error}"
            );
        }
    }
}

#[test]
fn vegalite_text_resolves_color_size_opacity_and_font_properties() {
    let json = r##"{
      "mark":{
        "type":"text","font":"serif","fontSize":12,"fontWeight":"bold",
        "fontStyle":"italic","align":"right","baseline":"top",
        "angle":30,"dx":2,"dy":-3
      },
      "data":{"values":[
        {"x":0,"y":0,"label":"A","group":"first","size":10,"opacity":0},
        {"x":10,"y":5,"label":"B","group":"second","size":20,"opacity":1}
      ]},
      "encoding":{
        "x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"},
        "color":{"field":"group","type":"nominal"},
        "size":{"field":"size","type":"quantitative"},
        "opacity":{"field":"opacity","type":"quantitative"}
      }
    }"##;

    let parsed = vegalite::parse(json, true).expect("text style channels parse");
    let ChartKind::VegaText(data) = parsed.kind else {
        panic!("VegaText expected")
    };
    assert_eq!(data.marks.len(), 2);
    assert_eq!(data.marks[0].text, "A");
    // The size scale starts at zero, so 10 of 20 is halfway through 8..40.
    assert_eq!(data.marks[0].size, 24.0);
    assert_eq!(data.marks[1].size, 40.0);
    assert_eq!(
        (
            data.marks[0].fill.r,
            data.marks[0].fill.g,
            data.marks[0].fill.b
        ),
        (
            VEGALITE_PALETTE[0].r,
            VEGALITE_PALETTE[0].g,
            VEGALITE_PALETTE[0].b
        )
    );
    assert_eq!(
        (
            data.marks[1].fill.r,
            data.marks[1].fill.g,
            data.marks[1].fill.b
        ),
        (
            VEGALITE_PALETTE[1].r,
            VEGALITE_PALETTE[1].g,
            VEGALITE_PALETTE[1].b
        )
    );
    assert!((data.marks[0].fill.a - 0.3).abs() < 1e-6);
    assert!((data.marks[1].fill.a - 0.8).abs() < 1e-6);
    assert_eq!(data.marks[0].font_family.as_deref(), Some("serif"));
    assert_eq!(data.marks[0].font_weight.as_deref(), Some("bold"));
    assert_eq!(data.marks[0].font_style.as_deref(), Some("italic"));
    assert_eq!(data.marks[0].align, fulgur_chart::ir::VegaTextAlign::Right);
    assert_eq!(data.marks[0].baseline, fulgur_chart::ir::TextBaseline::Top);
    assert_eq!(data.marks[0].angle, Some(30.0));
    assert_eq!(data.marks[0].dx, 2.0);
    assert_eq!(data.marks[0].dy, -3.0);

    let constants = r##"{
      "mark":"text","data":{"values":[{"x":1,"y":2}]},
      "encoding":{
        "x":{"field":"x"},"y":{"field":"y"},"text":{"value":"fixed"},
        "color":{"value":"#ff0000"},"size":{"value":18},"opacity":{"value":0.25}
      }
    }"##;
    let parsed = vegalite::parse(constants, true).expect("constant channels parse");
    let ChartKind::VegaText(data) = parsed.kind else {
        panic!("VegaText expected")
    };
    assert_eq!(data.marks[0].size, 18.0);
    assert_eq!(data.marks[0].fill.r, 255);
    assert_eq!(data.marks[0].fill.g, 0);
    assert_eq!(data.marks[0].fill.b, 0);
    assert!((data.marks[0].fill.a - 0.25).abs() < 1e-6);
}

#[test]
fn vegalite_text_rejects_ambiguous_style_channel_sources() {
    let base = serde_json::json!({
        "mark":"text",
        "data":{"values":[{"x":1,"y":2,"label":"A","group":"G","size":4,"alpha":0.5}]},
        "encoding":{
            "x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}
        }
    });
    for (name, field, value) in [
        ("color", "group", serde_json::json!("#ff0000")),
        ("size", "size", serde_json::json!(16)),
        ("opacity", "alpha", serde_json::json!(0.5)),
    ] {
        let mut spec = base.clone();
        spec["encoding"][name] = serde_json::json!({"field":field,"value":value});
        let json = serde_json::to_string(&spec).unwrap();
        let error = vegalite::parse(&json, false).expect_err("field and value are ambiguous");
        assert!(
            error.contains("field or value, not both"),
            "unexpected {name} error: {error}"
        );
    }
}

#[test]
fn vegalite_tick_schema_accepts_string_and_object_marks_with_config() {
    let string_mark = serde_json::json!({
        "mark": "tick",
        "data": {"values": [{"x": 2, "group": "A"}]},
        "encoding": {
            "x": {"field": "x", "type": "quantitative", "title": "Measurement"},
            "y": {"field": "group", "type": "nominal"}
        },
        "config": {"tick": {"bandSize": 14, "thickness": 2}}
    });
    let object_mark = serde_json::json!({
        "mark": {"type": "tick", "orient": "vertical", "size": 9},
        "data": {"values": [{"x": "A", "y": 3}]},
        "encoding": {
            "x": {"field": "x", "type": "ordinal"},
            "y": {"field": "y", "type": "quantitative"}
        }
    });

    for value in [string_mark, object_mark] {
        serde_json::from_value::<fulgur_chart::schema::VegaLiteSpec>(value.clone())
            .expect("tick string and object forms should be in the public schema");
        let json = serde_json::to_string(&value).unwrap();
        vegalite::parse(&json, true).expect("strict tick spec should parse");
    }

    let unknown_tick_config = serde_json::json!({
        "mark": "tick",
        "data": {"values": [{"x": 1}]},
        "encoding": {"x": {"field": "x", "type": "quantitative"}},
        "config": {"tick": {"unknown": 1}}
    });
    assert!(
        serde_json::from_value::<fulgur_chart::schema::VegaLiteSpec>(unknown_tick_config).is_err()
    );
}

#[test]
fn vegalite_tick_requires_inline_data_and_supported_position_channels() {
    let invalid_specs = [
        (
            serde_json::json!({
                "mark": "tick",
                "data": {"url": "points.json"},
                "encoding": {"x": {"field": "x", "type": "quantitative"}}
            }),
            "URL data",
        ),
        (
            serde_json::json!({
                "mark": "tick",
                "data": {"values": [{"x": 1}]},
                "transform": [{"extent": "x", "param": "e"}],
                "encoding": {"x": {"field": "x", "type": "quantitative"}}
            }),
            "transform",
        ),
        (
            serde_json::json!({
                "mark": "tick",
                "data": {"values": [{"x": 1}]},
                "encoding": {"x": {"field": "x", "type": "geojson"}}
            }),
            "encoding.x.type",
        ),
        (
            serde_json::json!({
                "mark": "tick",
                "data": {"values": [{"x": 1}]},
                "encoding": {"color": {"value": "red"}}
            }),
            "encoding.x or encoding.y",
        ),
    ];

    for (value, expected_error) in invalid_specs {
        let json = serde_json::to_string(&value).unwrap();
        let error = vegalite::parse(&json, false).expect_err("unsupported tick input must fail");
        assert!(
            error.contains(expected_error),
            "expected error containing {expected_error:?}, got {error:?}"
        );
    }
}

#[test]
fn vegalite_tick_guard_counts_each_record_and_rejects_invalid_style_values() {
    let json = r#"{
        "mark": {"type": "tick", "size": 6},
        "data": {"values": [{"x": 1}, {"x": 2}]},
        "encoding": {"x": {"field": "x", "type": "quantitative"}}
    }"#;
    let spec =
        vegalite::parse(json, false).expect("tick data should parse before custom-limit checks");

    let point_limit = fulgur_chart::guard::InputLimits {
        max_total_data_points: 1,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let error = fulgur_chart::guard::validate_spec(&spec, &point_limit)
        .expect_err("tick records count toward max_total_data_points");
    assert!(error.contains("max_total_data_points"), "{error}");

    let primitive_limit = fulgur_chart::guard::InputLimits {
        max_categorical_primitives: 1,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let error = fulgur_chart::guard::validate_spec(&spec, &primitive_limit)
        .expect_err("one tick rectangle per record counts toward primitive limits");
    assert!(error.contains("max_categorical_primitives"), "{error}");
}

#[test]
fn vegalite_tick_category_and_label_limits_are_preflighted() {
    let cases = [
        (
            r#"{"mark":"tick","data":{"values":[{"x":"a","y":"b"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"nominal"}}}"#,
            fulgur_chart::guard::InputLimits {
                max_categories: 1,
                ..fulgur_chart::guard::InputLimits::default()
            },
            "max_categories",
        ),
        (
            r#"{"mark":"tick","data":{"values":[{"x":1,"group":"a"},{"x":2,"group":"b"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"color":{"field":"group","type":"nominal"}}}"#,
            fulgur_chart::guard::InputLimits {
                max_series: 1,
                ..fulgur_chart::guard::InputLimits::default()
            },
            "max_series",
        ),
        (
            r#"{"mark":"tick","data":{"values":[{"x":"long-label"}]},"encoding":{"x":{"field":"x","type":"nominal"}}}"#,
            fulgur_chart::guard::InputLimits {
                max_label_bytes: 4,
                ..fulgur_chart::guard::InputLimits::default()
            },
            "max_label_bytes",
        ),
    ];

    for (json, limits, limit_name) in cases {
        let error = vegalite::parse_with_limits(json, false, &limits)
            .expect_err("tick category limits must be rejected during preflight");
        assert!(
            error.contains(limit_name) && error.contains("pre-allocation"),
            "expected a pre-allocation {limit_name} error, got {error:?}"
        );
    }
}

#[test]
fn vegalite_tick_shared_composition_domains_are_preflighted() {
    let json = r#"{
        "layer": [
            {
                "mark": "tick",
                "data": {"values": [{"x": 1, "group": "a"}]},
                "encoding": {
                    "x": {"field": "x", "type": "quantitative"},
                    "color": {"field": "group", "type": "nominal"}
                }
            },
            {
                "mark": "tick",
                "data": {"values": [{"x": 2, "group": "b"}]},
                "encoding": {
                    "x": {"field": "x", "type": "quantitative"},
                    "color": {"field": "group", "type": "nominal"}
                }
            }
        ]
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_series: 1,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let error = vegalite::parse_with_limits(json, false, &limits)
        .expect_err("shared tick color domains must obey max_series before allocation");
    assert!(
        error.contains("max_series") && error.contains("pre-allocation"),
        "expected a pre-allocation shared-domain limit error, got {error:?}"
    );

    let colliding_categories = r#"{
        "layer": [
            {
                "mark": "tick",
                "data": {"values": [{"x": 1}]},
                "encoding": {"x": {"field": "x", "type": "nominal"}}
            },
            {
                "mark": "tick",
                "data": {"values": [{"x": "1"}]},
                "encoding": {"x": {"field": "x", "type": "nominal"}}
            }
        ]
    }"#;
    let error = vegalite::parse(colliding_categories, false)
        .expect_err("JSON values with colliding labels must not share a tick position");
    assert!(
        error.contains("conflicting JSON value types"),
        "expected a shared category type collision error, got {error:?}"
    );

    let position_json = r#"{
        "layer": [
            {
                "mark": "tick",
                "data": {"values": [{"x": "a", "y": "u"}]},
                "encoding": {
                    "x": {"field": "x", "type": "nominal"},
                    "y": {"field": "y", "type": "nominal"}
                }
            },
            {
                "mark": "tick",
                "data": {"values": [{"x": "b", "y": "v"}]},
                "encoding": {
                    "x": {"field": "x", "type": "nominal"},
                    "y": {"field": "y", "type": "nominal"}
                }
            }
        ]
    }"#;
    let position_limits = fulgur_chart::guard::InputLimits {
        max_categories: 2,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let error = vegalite::parse_with_limits(position_json, false, &position_limits)
        .expect_err("shared x/y category unions must obey max_categories");
    assert!(
        error.contains("max_categories") && error.contains("pre-allocation"),
        "expected a pre-allocation shared position-domain error, got {error:?}"
    );
}

#[test]
fn vegalite_tick_composition_preflights_leaf_limits_before_resolving_scales() {
    let json = r#"{
        "layer": [
            {
                "mark": "tick",
                "data": {"values": [{"x": "long-label"}]},
                "encoding": {"x": {"field": "x", "type": "nominal"}}
            },
            {
                "mark": "bar",
                "data": {"values": [{"x": 1, "y": 2}]},
                "encoding": {
                    "x": {"field": "x", "type": "quantitative"},
                    "y": {"field": "y", "type": "quantitative"}
                }
            }
        ]
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_label_bytes: 4,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let error = vegalite::parse_with_limits(json, false, &limits)
        .expect_err("tick leaf limits must be checked before shared scale resolution");
    assert!(
        error.contains("max_label_bytes") && error.contains("pre-allocation"),
        "expected the tick preflight error before a shared scale type error, got {error:?}"
    );
}

#[test]
fn vegalite_tick_rejects_unimplemented_scale_range_overrides() {
    for (json, expected) in [
        (
            r##"{"mark":"tick","config":{"scale":{"minBandSize":4}},"data":{"values":[{"x":1,"size":2}]},"encoding":{"x":{"field":"x","type":"quantitative"},"size":{"field":"size","type":"quantitative"}}}"##,
            "config.scale",
        ),
        (
            r##"{"mark":"tick","config":{"scale":{"maxOpacity":0.9}},"data":{"values":[{"x":1,"opacity":0.5}]},"encoding":{"x":{"field":"x","type":"quantitative"},"opacity":{"field":"opacity","type":"quantitative"}}}"##,
            "config.scale",
        ),
    ] {
        let error =
            vegalite::parse(json, true).expect_err("unimplemented overrides must be explicit");
        assert!(error.contains(expected), "{error}");
    }
}

// ────────────────────────────────────────────────
// encoding-level aggregate
// ────────────────────────────────────────────────

fn render_vl(json: &str, strict: bool) -> String {
    fulgur_chart::render::render_chart(&vegalite::parse(json, strict).unwrap())
}

#[test]
fn bar_count_aggregate_counts_records_per_category() {
    let json = r#"{
        "mark": "bar",
        "data": {"values": [
            {"fruit":"apple"},{"fruit":"pear"},{"fruit":"apple"},{"fruit":"apple"}
        ]},
        "encoding": {
            "x": {"field":"fruit","type":"nominal"},
            "y": {"aggregate":"count","type":"quantitative"}
        }
    }"#;
    for strict in [false, true] {
        let spec = vegalite::parse(json, strict).unwrap();
        assert_eq!(spec.categories, vec!["apple", "pear"]);
        assert_eq!(spec.series[0].values, vec![3.0, 1.0]);
    }
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(json).unwrap();
}

#[test]
fn bar_mean_aggregate_with_color_matches_pre_aggregated_input() {
    let aggregated = r#"{
        "mark": "bar",
        "data": {"values": [
            {"m":"Jan","s":"a","v":1},{"m":"Jan","s":"a","v":3},
            {"m":"Jan","s":"b","v":10},{"m":"Feb","s":"a","v":4},
            {"m":"Feb","s":"b","v":6},{"m":"Feb","s":"b","v":8}
        ]},
        "encoding": {
            "x": {"field":"m","type":"nominal"},
            "y": {"field":"v","type":"quantitative","aggregate":"mean"},
            "color": {"field":"s","type":"nominal"}
        }
    }"#;
    let pre_aggregated = r#"{
        "mark": "bar",
        "data": {"values": [
            {"m":"Jan","s":"a","mean_v":2},{"m":"Jan","s":"b","mean_v":10},
            {"m":"Feb","s":"a","mean_v":4},{"m":"Feb","s":"b","mean_v":7}
        ]},
        "encoding": {
            "x": {"field":"m","type":"nominal"},
            "y": {"field":"mean_v","type":"quantitative","title":"Mean of v"},
            "color": {"field":"s","type":"nominal"}
        }
    }"#;
    assert_eq!(render_vl(aggregated, true), render_vl(pre_aggregated, true));
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(aggregated).unwrap();
}

#[test]
fn line_median_aggregate_matches_pre_aggregated_input() {
    let aggregated = r#"{
        "mark": "line",
        "data": {"values": [
            {"d":"Mon","v":1},{"d":"Mon","v":9},{"d":"Mon","v":4},
            {"d":"Tue","v":2},{"d":"Tue","v":6}
        ]},
        "encoding": {
            "x": {"field":"d","type":"ordinal"},
            "y": {"field":"v","type":"quantitative","aggregate":"median"}
        }
    }"#;
    let spec = vegalite::parse(aggregated, true).unwrap();
    assert_eq!(spec.series[0].values, vec![4.0, 4.0]);
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(aggregated).unwrap();
}

#[test]
fn arc_theta_count_aggregate_counts_slices() {
    let json = r#"{
        "mark": "arc",
        "data": {"values": [{"c":"A"},{"c":"B"},{"c":"A"}]},
        "encoding": {
            "theta": {"aggregate":"count"},
            "color": {"field":"c","type":"nominal"}
        }
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert!(matches!(spec.kind, ChartKind::Pie { .. }));
    assert_eq!(spec.categories, vec!["A", "B"]);
    assert_eq!(spec.series[0].values, vec![2.0, 1.0]);
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(json).unwrap();
}

#[test]
fn point_aggregate_groups_by_the_other_position_channel() {
    let aggregated = r#"{
        "mark": "point",
        "data": {"values": [{"x":1,"y":2},{"x":1,"y":6},{"x":3,"y":5}]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"y","type":"quantitative","aggregate":"max"}
        }
    }"#;
    // Vega-Lite fades symbols only when nothing is aggregated.
    let pre_aggregated = r#"{
        "mark": {"type":"point","opacity":1},
        "data": {"values": [{"x":1,"max_y":6},{"x":3,"max_y":5}]},
        "encoding": {
            "x": {"field":"x","type":"quantitative"},
            "y": {"field":"max_y","type":"quantitative","title":"Max of y"}
        }
    }"#;
    assert_eq!(render_vl(aggregated, true), render_vl(pre_aggregated, true));
    let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(aggregated).unwrap();
}

#[test]
fn aggregate_errors_are_reported_in_both_modes() {
    let unsupported_op = r#"{
        "mark": "bar",
        "data": {"values": [{"a":"x","b":1}]},
        "encoding": {"x": {"field":"a"}, "y": {"field":"b","aggregate":"values"}}
    }"#;
    let unsupported_channel = r#"{
        "mark": "bar",
        "data": {"values": [{"a":"x","b":1}]},
        "encoding": {"x": {"field":"a","aggregate":"count"}, "y": {"field":"b","aggregate":"sum"}}
    }"#;
    for strict in [false, true] {
        assert_eq!(
            vegalite::parse(unsupported_op, strict).unwrap_err(),
            "encoding.y.aggregate \"values\" is not supported"
        );
        assert_eq!(
            vegalite::parse(unsupported_channel, strict).unwrap_err(),
            "encoding.x.aggregate is not supported for bar marks (supported channels: y)"
        );
    }
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(unsupported_op).is_err());
}

#[test]
fn temporal_line_mean_aggregate_merges_equivalent_timestamps_before_averaging() {
    let json = r#"{
        "mark": "line",
        "data": {"values": [
            {"t":"2026-07-01T19:00:00Z","v":2},
            {"t":"2026-07-02T04:00:00+09:00","v":3}
        ]},
        "encoding": {
            "x": {"field":"t","type":"temporal"},
            "y": {"field":"v","type":"quantitative","aggregate":"mean"}
        }
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.series[0].values, vec![2.5]);
}

#[test]
fn aggregate_checks_the_record_limit_before_reducing_rows() {
    let json = r#"{
        "mark": "bar",
        "data": {"values": [{"a":"x"},{"a":"x"},{"a":"x"}]},
        "encoding": {"x": {"field":"a"}, "y": {"aggregate":"count"}}
    }"#;
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 2,
        ..Default::default()
    };
    assert_eq!(
        vegalite::parse_with_limits(json, false, &limits).unwrap_err(),
        "aggregate record count 3 exceeds max_total_data_points limit 2 (pre-aggregation)"
    );
}

#[test]
fn field_less_count_keeps_channel_options_in_schema_and_strict_parser() {
    for json in [
        r#"{
            "mark": "line",
            "data": {"values": [{"t":"2026-07-01T00:00:00Z"},{"t":"2026-07-01T00:00:00Z"}]},
            "encoding": {
                "x": {"field":"t","type":"temporal"},
                "y": {"aggregate":"count","type":"quantitative","title":"件数"}
            }
        }"#,
        r#"{
            "mark": "area",
            "data": {"values": [{"d":"a","c":"s"},{"d":"a","c":"t"},{"d":"b","c":"s"},{"d":"b","c":"t"}]},
            "encoding": {
                "x": {"field":"d","type":"nominal"},
                "y": {"aggregate":"count","stack":null},
                "color": {"field":"c","type":"nominal"}
            }
        }"#,
    ] {
        let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(json).unwrap();
        vegalite::parse(json, true).unwrap();
    }
}

/// temporal area の encoding.color.scale は strict で scheme 以外のキーを拒否する
/// (range 等は黙って無視されるため。typed schema の deny_unknown_fields と揃える)。
#[test]
fn strict_temporal_area_rejects_unknown_color_scale_keys() {
    let with_scheme = TEMPORAL_AREA_STACKED.replace(
        r#""color": {"field": "g", "type": "nominal"}"#,
        r#""color": {"field": "g", "type": "nominal", "scale": {"scheme": "tableau10"}}"#,
    );
    assert!(vegalite::parse(&with_scheme, true).is_ok());

    let with_range = TEMPORAL_AREA_STACKED.replace(
        r#""color": {"field": "g", "type": "nominal"}"#,
        r#""color": {"field": "g", "type": "nominal", "scale": {"scheme": "tableau10", "range": ["red"]}}"#,
    );
    let err = vegalite::parse(&with_range, true).unwrap_err();
    assert!(err.contains("encoding.color.scale"), "{err}");
    assert!(
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&with_range).is_err(),
        "typed schema rejects the same document"
    );
}

const STACKED_BAR_SPEC: &str = r#"{
    "mark": "bar",
    "data": {"values": [
        {"q":"Q1","sales":120,"region":"East"},
        {"q":"Q2","sales":150,"region":"East"},
        {"q":"Q1","sales":80,"region":"West"},
        {"q":"Q2","sales":50,"region":"West"}
    ]},
    "encoding": {
        "x": {"field":"q","type":"nominal"},
        "y": {"field":"sales","type":"quantitative"STACK},
        "color": {"field":"region","type":"nominal"}
    }
}"#;

fn parse_stacked_bar(stack: &str, strict: bool) -> Result<fulgur_chart::ir::ChartSpec, String> {
    vegalite::parse(&STACKED_BAR_SPEC.replace("STACK", stack), strict)
}

#[test]
fn vegalite_bar_with_color_stacks_by_default() {
    for strict in [false, true] {
        let spec = parse_stacked_bar("", strict).expect("stacked bar parses");
        assert!(matches!(
            spec.kind,
            ChartKind::Bar {
                horizontal: false,
                placement_stacked: true,
                value_stacked: true,
                group_explicit_stacks: false,
                implicit_value_stacks: false,
            }
        ));
        assert_eq!(spec.series.len(), 2);
        // Stacked bottom to top in descending color order, as in Vega-Lite.
        assert_eq!(spec.series[1].values, vec![120.0, 150.0]);
        assert_eq!(spec.series[0].values, vec![80.0, 50.0]);
        assert!(spec.x_axis.offset, "bar x categories are band-centered");
    }
    let explicit = parse_stacked_bar(r#","stack":"zero""#, true).expect("stack zero parses");
    assert!(matches!(
        explicit.kind,
        ChartKind::Bar {
            value_stacked: true,
            ..
        }
    ));
}

#[test]
fn vegalite_bar_stack_null_overlays_series() {
    for stack in [r#","stack":null"#, r#","stack":false"#] {
        let spec = parse_stacked_bar(stack, true).expect("overlay bar parses");
        assert!(matches!(
            spec.kind,
            ChartKind::Bar {
                placement_stacked: true,
                value_stacked: false,
                ..
            }
        ));
    }
}

#[test]
fn vegalite_bar_stack_normalize_divides_by_band_total() {
    let spec = parse_stacked_bar(r#","stack":"normalize""#, true).expect("normalize parses");
    assert!(matches!(
        spec.kind,
        ChartKind::Bar {
            value_stacked: true,
            ..
        }
    ));
    assert_close(&spec.series[1].values, &[0.6, 0.75]);
    assert_close(&spec.series[0].values, &[0.4, 0.25]);
}

fn assert_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 1e-12, "{actual:?} vs {expected:?}");
    }
}

#[test]
fn vegalite_bar_stack_normalize_survives_overflowing_band_sums() {
    let spec = r#"{
        "mark": "bar",
        "data": {"values": [
            {"q":"Q1","v":1e308,"g":"a"},
            {"q":"Q1","v":1e308,"g":"b"},
            {"q":"Q2","v":0,"g":"a"},
            {"q":"Q2","v":0,"g":"b"}
        ]},
        "encoding": {
            "x": {"field":"q","type":"nominal"},
            "y": {"field":"v","type":"quantitative","stack":"normalize"},
            "color": {"field":"g","type":"nominal"}
        }
    }"#;
    let spec = vegalite::parse(spec, true).expect("normalize parses");
    assert_close(&spec.series[0].values, &[0.5, 0.0]);
    assert_close(&spec.series[1].values, &[0.5, 0.0]);
}

#[test]
fn vegalite_bar_rejects_unsupported_stack_values() {
    for strict in [false, true] {
        let center = parse_stacked_bar(r#","stack":"center""#, strict).expect_err("center");
        assert!(center.contains("center"), "{center}");
        let bogus = parse_stacked_bar(r#","stack":"bogus""#, strict).expect_err("bogus");
        assert!(bogus.contains("encoding.y.stack"), "{bogus}");
        let numeric = parse_stacked_bar(r#","stack":1"#, strict).expect_err("number");
        assert!(numeric.contains("encoding.y.stack"), "{numeric}");
        let truthy = parse_stacked_bar(r#","stack":true"#, strict).expect("true stacks");
        assert!(matches!(
            truthy.kind,
            ChartKind::Bar {
                value_stacked: true,
                ..
            }
        ));
    }
}

#[test]
fn vegalite_single_series_bar_is_band_centered() {
    let spec = vegalite::parse(BAR_SPEC, true).expect("bar parses");
    assert!(spec.x_axis.offset);
}

#[test]
fn vegalite_bar_typed_schema_accepts_supported_stack_values() {
    for stack in [
        "",
        r#","stack":"zero""#,
        r#","stack":"normalize""#,
        r#","stack":true"#,
        r#","stack":false"#,
        r#","stack":null"#,
    ] {
        let spec = STACKED_BAR_SPEC.replace("STACK", stack);
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec).is_ok(),
            "typed schema must accept bar stack {stack:?}"
        );
    }
    for stack in [r#","stack":"bogus""#, r#","stack":1"#] {
        let spec = STACKED_BAR_SPEC.replace("STACK", stack);
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec).is_err(),
            "typed schema must reject bar stack {stack:?}"
        );
    }
}

#[test]
fn vegalite_bar_typed_schema_round_trip_keeps_null_stack_overlaid() {
    let spec = STACKED_BAR_SPEC.replace("STACK", r#","stack":null"#);
    let typed: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(&spec).unwrap();
    let round_tripped = serde_json::to_string(&typed).unwrap();
    let parsed = vegalite::parse(&round_tripped, true).expect("round-tripped spec parses");
    assert!(
        matches!(
            parsed.kind,
            ChartKind::Bar {
                value_stacked: false,
                ..
            }
        ),
        "{round_tripped}"
    );
}

const HORIZONTAL_BAR_SPEC: &str = r#"{
    MARK,
    "data": {"values": [
        {"q":"Q1","sales":120,"region":"East"},
        {"q":"Q2","sales":150,"region":"East"},
        {"q":"Q1","sales":80,"region":"West"},
        {"q":"Q2","sales":50,"region":"West"}
    ]},
    "encoding": {
        "y": {"field":"q"YTYPE},
        "x": {"field":"sales"XTYPE STACK},
        "color": {"field":"region","type":"nominal"}
    }
}"#;

fn horizontal_bar(
    mark: &str,
    typed: bool,
    stack: &str,
    strict: bool,
) -> Result<fulgur_chart::ir::ChartSpec, String> {
    let (y_type, x_type) = if typed {
        (r#","type":"nominal""#, r#","type":"quantitative""#)
    } else {
        ("", "")
    };
    vegalite::parse(
        &HORIZONTAL_BAR_SPEC
            .replace("MARK", mark)
            .replace("YTYPE", y_type)
            .replace("XTYPE", x_type)
            .replace("STACK", stack),
        strict,
    )
}

fn is_horizontal_bar(spec: &fulgur_chart::ir::ChartSpec) -> bool {
    matches!(
        spec.kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    )
}

#[test]
fn vegalite_bar_quantitative_x_and_nominal_y_is_horizontal() {
    for strict in [false, true] {
        let spec = horizontal_bar(r#""mark":"bar""#, true, "", strict).expect("horizontal bar");
        assert!(matches!(
            spec.kind,
            ChartKind::Bar {
                horizontal: true,
                placement_stacked: true,
                value_stacked: true,
                group_explicit_stacks: false,
                implicit_value_stacks: false,
            }
        ));
        assert_eq!(spec.categories, vec!["Q1", "Q2"]);
        assert_eq!(spec.series[0].values, vec![120.0, 150.0]);
        assert_eq!(spec.series[1].values, vec![80.0, 50.0]);
        // x is the value axis, y the band axis.
        assert!(spec.x_axis.begin_at_zero);
        assert!(!spec.x_axis.offset);
        assert!(spec.y_axis.offset);
        assert!(!spec.y_axis.begin_at_zero);
        assert!(spec.x_axis.grid.display);
        assert!(!spec.y_axis.grid.display);
    }
}

#[test]
fn vegalite_bar_orientation_is_inferred_from_data_without_types() {
    let spec = horizontal_bar(r#""mark":"bar""#, false, "", true).expect("untyped bar");
    assert!(is_horizontal_bar(&spec));
    assert_eq!(spec.categories, vec!["Q1", "Q2"]);
}

#[test]
fn vegalite_bar_mark_orient_overrides_inference() {
    let vertical = vegalite::parse(
        &STACKED_BAR_SPEC.replace("STACK", "").replace(
            r#""mark": "bar""#,
            r#""mark": {"type":"bar","orient":"vertical"}"#,
        ),
        true,
    )
    .expect("vertical orient");
    assert!(!is_horizontal_bar(&vertical));
    // Numeric y would default to vertical bars; orient forces y to be the band axis.
    let numeric_y = r#"{
        "mark": MARK,
        "data": {"values": [{"year":2020,"sales":5},{"year":2021,"sales":7}]},
        "encoding": {"y": {"field":"year"}, "x": {"field":"sales"}}
    }"#;
    let inferred = vegalite::parse(&numeric_y.replace("MARK", r#""bar""#), true).expect("bar");
    assert!(!is_horizontal_bar(&inferred));
    let forced = vegalite::parse(
        &numeric_y.replace("MARK", r#"{"type":"bar","orient":"horizontal"}"#),
        true,
    )
    .expect("horizontal orient");
    assert!(is_horizontal_bar(&forced));
    assert_eq!(forced.categories, vec!["2020", "2021"]);
    assert_eq!(forced.series[0].values, vec![5.0, 7.0]);
    let bad = horizontal_bar(
        r#""mark":{"type":"bar","orient":"diagonal"}"#,
        true,
        "",
        false,
    )
    .expect_err("bad orient");
    assert!(bad.contains("mark.orient"), "{bad}");
}

#[test]
fn vegalite_horizontal_bar_reads_stack_from_x_channel() {
    for strict in [false, true] {
        let normalized = horizontal_bar(r#""mark":"bar""#, true, r#","stack":"normalize""#, strict)
            .expect("normalize");
        assert_close(&normalized.series[0].values, &[0.6, 0.75]);
        let overlay =
            horizontal_bar(r#""mark":"bar""#, true, r#","stack":null"#, strict).expect("overlay");
        assert!(matches!(
            overlay.kind,
            ChartKind::Bar {
                horizontal: true,
                value_stacked: false,
                ..
            }
        ));
        let center = horizontal_bar(r#""mark":"bar""#, true, r#","stack":"center""#, strict)
            .expect_err("center");
        assert!(center.contains("encoding.x.stack"), "{center}");
    }
}

#[test]
fn vegalite_horizontal_bar_typed_schema_accepts_orient_and_x_stack() {
    for spec in [
        horizontal_bar_json(
            r#""mark":{"type":"bar","orient":"horizontal"}"#,
            r#","stack":"normalize""#,
        ),
        horizontal_bar_json(r#""mark":"bar""#, r#","stack":null"#),
    ] {
        assert!(
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec).is_ok(),
            "{spec}"
        );
    }
    let bad = horizontal_bar_json(r#""mark":{"type":"bar","orient":"diagonal"}"#, "");
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&bad).is_err());
}

fn horizontal_bar_json(mark: &str, stack: &str) -> String {
    HORIZONTAL_BAR_SPEC
        .replace("MARK", mark)
        .replace("YTYPE", r#","type":"nominal""#)
        .replace("XTYPE", r#","type":"quantitative""#)
        .replace("STACK", stack)
}

#[test]
fn vegalite_bar_strict_rejects_stack_on_the_band_channel() {
    let vertical = STACKED_BAR_SPEC.replace("STACK", "").replace(
        r#""x": {"field":"q","type":"nominal"}"#,
        r#""x": {"field":"q","type":"nominal","stack":"normalize"}"#,
    );
    let error = vegalite::parse(&vertical, true).expect_err("x.stack on vertical bar");
    assert!(error.contains("encoding.x.stack"), "{error}");
    assert!(vegalite::parse(&vertical, false).is_ok());

    let horizontal = horizontal_bar_json(r#""mark":"bar""#, "").replace(
        r#""y": {"field":"q","type":"nominal"}"#,
        r#""y": {"field":"q","type":"nominal","stack":"normalize"}"#,
    );
    let error = vegalite::parse(&horizontal, true).expect_err("y.stack on horizontal bar");
    assert!(error.contains("encoding.y.stack"), "{error}");
    assert!(vegalite::parse(&horizontal, false).is_ok());
}

const GROUPED_BAR_SPEC: &str = r#"{
    "mark": "bar",
    "data": {"values": [
        {"q":"Q1","sales":120,"region":"East"},
        {"q":"Q2","sales":150,"region":"East"},
        {"q":"Q1","sales":80,"region":"West"},
        {"q":"Q2","sales":50,"region":"West"}
    ]},
    "encoding": {ENCODING}
}"#;

fn grouped_bar(encoding: &str, strict: bool) -> Result<fulgur_chart::ir::ChartSpec, String> {
    vegalite::parse(&GROUPED_BAR_SPEC.replace("ENCODING", encoding), strict)
}

#[test]
fn vegalite_bar_x_offset_groups_series_side_by_side() {
    let encoding = r#""x": {"field":"q","type":"nominal"},
        "y": {"field":"sales","type":"quantitative"},
        "xOffset": {"field":"region"},
        "color": {"field":"region","type":"nominal"}"#;
    for strict in [false, true] {
        let spec = grouped_bar(encoding, strict).expect("grouped bar");
        assert!(matches!(
            spec.kind,
            ChartKind::Bar {
                horizontal: false,
                placement_stacked: false,
                value_stacked: false,
                group_explicit_stacks: false,
                implicit_value_stacks: false,
            }
        ));
        assert!(spec.x_axis.offset);
        assert_eq!(spec.series.len(), 2);
        assert_eq!(spec.series[0].values, vec![120.0, 150.0]);
        assert_eq!(spec.series[1].values, vec![80.0, 50.0]);
        assert_ne!(spec.series[0].fill, spec.series[1].fill);
        assert_eq!(spec.legend, fulgur_chart::ir::LegendPos::Right);
    }
}

#[test]
fn vegalite_bar_x_offset_without_color_uses_one_color_and_no_legend() {
    let encoding = r#""x": {"field":"q","type":"nominal"},
        "y": {"field":"sales","type":"quantitative"},
        "xOffset": {"field":"region","type":"nominal"}"#;
    let spec = grouped_bar(encoding, true).expect("offset-only grouped bar");
    assert_eq!(spec.series.len(), 2);
    assert_eq!(spec.series[0].fill, spec.series[1].fill);
    assert_eq!(spec.legend, fulgur_chart::ir::LegendPos::None);
}

#[test]
fn vegalite_horizontal_bar_groups_with_y_offset() {
    let encoding = r#""y": {"field":"q","type":"nominal"},
        "x": {"field":"sales","type":"quantitative"},
        "yOffset": {"field":"region"},
        "color": {"field":"region"}"#;
    let spec = grouped_bar(encoding, true).expect("horizontal grouped bar");
    assert!(matches!(
        spec.kind,
        ChartKind::Bar {
            horizontal: true,
            placement_stacked: false,
            value_stacked: false,
            group_explicit_stacks: false,
            implicit_value_stacks: false,
        }
    ));
    assert_eq!(spec.categories, vec!["Q1", "Q2"]);
}

#[test]
fn vegalite_bar_offset_rejects_unsupported_combinations() {
    let mismatched = r#""x": {"field":"q"}, "y": {"field":"sales"},
        "xOffset": {"field":"region"}, "color": {"field":"q"}"#;
    for strict in [false, true] {
        let error = grouped_bar(mismatched, strict).expect_err("offset != color");
        assert!(error.contains("xOffset"), "{error}");
    }
    let wrong_axis = r#""x": {"field":"q"}, "y": {"field":"sales"},
        "yOffset": {"field":"region"}, "color": {"field":"region"}"#;
    let error = grouped_bar(wrong_axis, true).expect_err("yOffset on vertical bar");
    assert!(error.contains("encoding.yOffset"), "{error}");
    assert!(grouped_bar(wrong_axis, false).is_ok());
}

#[test]
fn vegalite_bar_typed_schema_accepts_offset_channels() {
    let spec = GROUPED_BAR_SPEC.replace(
        "ENCODING",
        r#""x": {"field":"q","type":"nominal"},
        "y": {"field":"sales","type":"quantitative"},
        "xOffset": {"field":"region","type":"nominal"},
        "color": {"field":"region","type":"nominal"}"#,
    );
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec).is_ok());
}

#[test]
fn vegalite_bar_null_offsets_mean_omitted() {
    for (offset, horizontal) in [
        (r#""xOffset": null, "yOffset": null"#, false),
        (r#""yOffset": null"#, true),
    ] {
        let (x, y) = if horizontal {
            (
                r#""x": {"field":"sales","type":"quantitative"}"#,
                r#""y": {"field":"q","type":"nominal"}"#,
            )
        } else {
            (
                r#""x": {"field":"q","type":"nominal"}"#,
                r#""y": {"field":"sales","type":"quantitative"}"#,
            )
        };
        let spec = GROUPED_BAR_SPEC.replace(
            "ENCODING",
            &format!(r#"{x}, {y}, {offset}, "color": {{"field":"region","type":"nominal"}}"#),
        );
        for strict in [false, true] {
            let parsed = vegalite::parse(&spec, strict)
                .unwrap_or_else(|error| panic!("{offset} strict={strict}: {error}"));
            // No offset: the default stacked bar.
            assert!(
                matches!(
                    parsed.kind,
                    ChartKind::Bar {
                        value_stacked: true,
                        ..
                    }
                ),
                "{offset}: {:?}",
                parsed.kind
            );
        }
    }
}

#[test]
fn vegalite_composition_typed_schema_accepts_offset_channels() {
    let json = r#"{
      "data": {"values": [{"q":"Q1","r":"E","s":3},{"q":"Q1","r":"W","s":5}]},
      "hconcat": [
        {"mark": "bar", "encoding": {"x": {"field":"q","type":"nominal"},
          "xOffset": {"field":"r"}, "y": {"field":"s","type":"quantitative"},
          "color": {"field":"r"}}},
        {"encoding": {"y": {"field":"q","type":"nominal"}, "yOffset": {"field":"r"},
          "x": {"field":"s","type":"quantitative"}, "color": {"field":"r"}},
         "layer": [{"mark": "bar"}]}
      ]
    }"#;
    assert!(serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(json).is_ok());
    for strict in [false, true] {
        vegalite::parse(json, strict).expect("grouped bars compose");
    }
}

/// bar の y aggregate は main の stack 指定と併用でき、typed schema も同じ形を受理する。
#[test]
fn bar_aggregate_accepts_stack_in_typed_schema_and_strict() {
    for json in [
        r#"{
            "mark": "bar",
            "data": {"values": [{"d":"a","c":"s"},{"d":"a","c":"t"},{"d":"b","c":"s"}]},
            "encoding": {
                "x": {"field":"d","type":"nominal"},
                "y": {"aggregate":"count","type":"quantitative","stack":"normalize"},
                "color": {"field":"c","type":"nominal"}
            }
        }"#,
        r#"{
            "mark": "bar",
            "data": {"values": [{"d":"a","c":"s","v":1},{"d":"a","c":"t","v":2}]},
            "encoding": {
                "x": {"field":"d","type":"nominal"},
                "y": {"field":"v","type":"quantitative","aggregate":"sum","stack":null},
                "color": {"field":"c","type":"nominal"}
            }
        }"#,
    ] {
        let _: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(json).unwrap();
        for strict in [false, true] {
            vegalite::parse(json, strict).unwrap();
        }
    }
}

/// The published schema takes `config.padding` on the marks the parser takes it on.
#[test]
fn typed_schema_accepts_config_padding_on_every_unit_mark() {
    for mark in ["bar", "point", "text", "circle", "square", "tick"] {
        let mut json = serde_json::json!({
            "mark": mark,
            "data": {"values": [{"x": "A", "y": 1, "t": "a"}]},
            "encoding": {
                "x": {"field": "x", "type": "nominal"},
                "y": {"field": "y", "type": "quantitative"},
                "text": {"field": "t"}
            },
            "config": {"padding": 20}
        });
        if mark != "text" {
            json["encoding"].as_object_mut().unwrap().remove("text");
        }
        let json = json.to_string();
        vegalite::parse(&json, true).unwrap_or_else(|e| panic!("{mark}: {e}"));
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json)
            .unwrap_or_else(|e| panic!("{mark}: {e}"));
    }
}

#[test]
fn point_color_groups_keep_record_order() {
    let json = r#"{
        "mark":"point",
        "data":{"values":[
            {"g":"b","x":1,"y":10},{"g":1,"x":2,"y":20},{"g":"","x":3,"y":30},
            {"g":"b","x":4,"y":40},{"g":1.0,"x":5,"y":50},{"g":"","x":6,"y":60}
        ]},
        "encoding":{"x":{"field":"x","type":"quantitative"},
                    "y":{"field":"y","type":"quantitative"},
                    "color":{"field":"g","type":"nominal","sort":null}}
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    let groups: Vec<(&str, Vec<f64>)> = spec
        .series
        .iter()
        .map(|series| {
            (
                series.name.as_str(),
                series.points.iter().map(|point| point.x).collect(),
            )
        })
        .collect();
    // 1 and 1.0 are one category.
    assert_eq!(
        groups,
        [
            ("b", vec![1.0, 4.0]),
            ("1", vec![2.0, 5.0]),
            ("", vec![3.0, 6.0]),
        ]
    );
}

#[test]
fn arc_sums_repeated_categories() {
    let json = r#"{
        "mark":"arc",
        "data":{"values":[
            {"g":"b","v":1},{"g":"a","v":2},{"g":"b","v":4},{"g":"a","v":8},{"g":"","v":16}
        ]},
        "encoding":{"theta":{"field":"v","type":"quantitative"},
                    "color":{"field":"g","type":"nominal","sort":null}}
    }"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, ["b", "a", ""]);
    assert_eq!(spec.series[0].values, [5.0, 10.0, 16.0]);
}

#[test]
fn point_color_groups_are_limited_before_series_are_built() {
    let limits = fulgur_chart::guard::InputLimits {
        max_series: 2,
        ..Default::default()
    };
    let spec = |mark: &str, groups: usize| {
        let values: Vec<_> = (0..groups)
            .map(|i| serde_json::json!({"g": format!("g{i}"), "x": i, "y": i}))
            .collect();
        serde_json::json!({
            "mark": mark,
            "data": {"values": values},
            "encoding": {
                "x": {"field": "x", "type": "quantitative"},
                "y": {"field": "y", "type": "quantitative"},
                "color": {"field": "g", "type": "nominal"}
            }
        })
        .to_string()
    };
    for mark in ["point", "circle", "square"] {
        let at_limit = vegalite::parse_with_limits(&spec(mark, 2), false, &limits).unwrap();
        assert_eq!(at_limit.series.len(), 2, "{mark}");
        let error = vegalite::parse_with_limits(&spec(mark, 3), false, &limits).unwrap_err();
        assert!(
            error.contains("point series count 3 exceeds max_series limit 2"),
            "{mark}: {error}"
        );
    }
}
